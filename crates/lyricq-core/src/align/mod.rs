//! Alignment: turn recognized speech (or acoustic scores) plus the user's lyrics into word times.
//!
//! The v1 `whisper` backend works in two steps:
//! 1. a [`Recognizer`] transcribes the audio into tokens with timestamps;
//! 2. [`match_words`] aligns the normalized recognized text to the normalized lyrics with a
//!    semi-global Needleman–Wunsch alignment, so recognition errors only cost local accuracy.
//!
//! Words without a match are interpolated between their matched neighbours ([`fill_gaps`]),
//! weighted by character count and kept inside voiced regions.
#[cfg(feature = "separate")]
pub mod ctc;
pub mod vad;
pub mod voice;
#[cfg(feature = "whisper")]
pub mod whisper;

use crate::audio::Mono;
use crate::error::Result;
use crate::text;
use vad::Vad;

/// Progress callback receiving a percentage (0–100). Shared so native callbacks can hold it.
pub type ProgressFn = std::sync::Arc<dyn Fn(f32) + Send + Sync>;

/// A recognized token with its time span.
#[derive(Clone, Debug, PartialEq)]
pub struct RecToken {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Recognizer confidence in `[0, 1]`.
    pub prob: f32,
}

/// Something that turns 16 kHz mono audio into timed tokens.
pub trait Recognizer {
    /// Backend name for the timeline metadata, e.g. `whisper`.
    fn backend(&self) -> &str;
    /// Model name for the timeline metadata.
    fn model(&self) -> Option<String>;
    /// Transcribe `samples` (16 kHz mono). `language` is an ISO 639-1 code or `None` to detect.
    /// `prompt` biases recognition towards the expected lyrics. `progress` receives 0–100.
    fn recognize(
        &mut self,
        samples: &[f32],
        language: Option<&str>,
        prompt: &str,
        progress: ProgressFn,
    ) -> Result<Vec<RecToken>>;
}

/// Something that places the known lyrics on an isolated voice, without recognizing it first.
pub trait ForcedAligner {
    /// One entry per word; `None` for words it cannot place. `starts_line[i]` is true when word
    /// `i` starts a line. The confidence is 1, or 0 when the start of the word is doubtful.
    fn align(
        &self,
        voice: &Mono,
        words: &[String],
        starts_line: &[bool],
        progress: ProgressFn,
    ) -> Result<Vec<Option<WordTime>>>;
}

/// Timing for one lyric word.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WordTime {
    pub start_ms: u64,
    pub end_ms: u64,
    pub confidence: f32,
}

/// Tokens sharing one onset in runs at least this long are dropped (see [`drop_collapsed`]).
pub const COLLAPSE_RUN: usize = 4;

/// Drop runs of [`COLLAPSE_RUN`] or more consecutive tokens with the same onset.
///
/// When whisper hallucinates (typically a repetition loop that replays an earlier chorus for
/// the rest of the song) the DTW timestamps collapse onto a single frame. Healthy output has at
/// most two tokens per onset, so a longer run cannot be timed and only misleads the alignment.
pub fn drop_collapsed(tokens: &[RecToken]) -> Vec<RecToken> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let mut j = i;
        while j < tokens.len() && tokens[j].start_ms == tokens[i].start_ms {
            j += 1;
        }
        if j - i < COLLAPSE_RUN {
            out.extend_from_slice(&tokens[i..j]);
        }
        i = j;
    }
    out
}

/// Minimum share of a word's characters that must match for the match to count.
const MIN_MATCH_FRACTION: f32 = 0.4;

// Alignment scores.
const MATCH: i32 = 2;
const MISMATCH: i32 = -1;
const GAP: i32 = -1;

/// Align recognized tokens to lyric words. Returns one entry per word: `Some` when at least one
/// character of the word matched recognized text, `None` otherwise.
pub fn match_words(words: &[String], tokens: &[RecToken]) -> Vec<Option<WordTime>> {
    // Lyric characters with the index of their word.
    let mut lyr: Vec<(char, usize)> = Vec::new();
    for (wi, w) in words.iter().enumerate() {
        lyr.extend(text::norm_chars(w).into_iter().map(|c| (c, wi)));
    }
    // Recognized characters with a time span (token span split evenly over its characters).
    let mut rec: Vec<(char, u64, u64, f32)> = Vec::new();
    for t in tokens {
        let chars = text::norm_chars(&t.text);
        if chars.is_empty() {
            continue;
        }
        let span = t.end_ms.saturating_sub(t.start_ms) as f64 / chars.len() as f64;
        for (k, c) in chars.into_iter().enumerate() {
            let s = t.start_ms + (span * k as f64).round() as u64;
            let e = t.start_ms + (span * (k + 1) as f64).round() as u64;
            rec.push((c, s, e.max(s), t.prob));
        }
    }

    let mut out: Vec<Option<WordTime>> = vec![None; words.len()];
    if lyr.is_empty() || rec.is_empty() {
        return out;
    }
    let pairs = semi_global_align(
        &lyr.iter().map(|x| x.0).collect::<Vec<_>>(),
        &rec.iter().map(|x| x.0).collect::<Vec<_>>(),
    );

    // Aggregate matched characters per word.
    let mut total = vec![0usize; words.len()];
    for &(_, wi) in &lyr {
        total[wi] += 1;
    }
    // Matched characters per word, in order.
    let mut hits: Vec<Vec<(u64, u64, f32)>> = vec![Vec::new(); words.len()];
    for (li, ri) in pairs {
        let (_, wi) = lyr[li];
        let (_, s, e, p) = rec[ri];
        hits[wi].push((s, e, p));
    }
    for (wi, h) in hits.into_iter().enumerate() {
        // Characters of one word can be matched to recognized text far apart (the alignment
        // may skip over intervening text). Keep the largest cluster of nearby characters.
        let cluster = largest_cluster(&h);
        if cluster.is_empty() {
            continue;
        }
        let n = cluster.len();
        let frac = n as f32 / total[wi].max(1) as f32;
        // A word of three or more characters that matched less than 40% is more likely a
        // coincidental character than the word itself.
        if total[wi] >= 3 && frac < MIN_MATCH_FRACTION {
            continue;
        }
        let s = cluster.iter().map(|c| c.0).min().unwrap_or(0);
        let e = cluster.iter().map(|c| c.1).max().unwrap_or(s);
        let mean_p = cluster.iter().map(|c| c.2).sum::<f32>() / n as f32;
        out[wi] = Some(WordTime {
            start_ms: s,
            end_ms: e.max(s),
            confidence: (frac * (0.5 + 0.5 * mean_p)).clamp(0.0, 1.0),
        });
    }
    out
}

/// Characters further apart than this belong to different clusters.
const CLUSTER_GAP_MS: u64 = 1_000;

/// The largest run of consecutive hits whose onsets are within [`CLUSTER_GAP_MS`] of each other.
/// Ties go to the later cluster (closer to the rest of the word's line in practice).
fn largest_cluster(hits: &[(u64, u64, f32)]) -> &[(u64, u64, f32)] {
    let mut best = 0..0;
    let mut start = 0;
    for i in 0..=hits.len() {
        let split =
            i == hits.len() || (i > 0 && hits[i].0.saturating_sub(hits[i - 1].0) > CLUSTER_GAP_MS);
        if split && i > start {
            if i - start >= best.len() {
                best = start..i;
            }
            start = i;
        }
    }
    &hits[best]
}

/// Semi-global alignment of `a` (lyrics, must be fully aligned) against `b` (recognized text,
/// free leading and trailing gaps). Returns index pairs of matching characters, in order.
fn semi_global_align(a: &[char], b: &[char]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    // Traceback: 0 = diagonal, 1 = up (gap in b), 2 = left (gap in a).
    let mut tb = vec![0u8; (n + 1) * w];
    let mut prev: Vec<i32> = vec![0; w]; // free leading gaps in b
    let mut cur: Vec<i32> = vec![0; w];
    for i in 1..=n {
        cur[0] = GAP * i as i32;
        tb[i * w] = 1;
        for j in 1..=m {
            let diag = prev[j - 1]
                + if a[i - 1] == b[j - 1] {
                    MATCH
                } else {
                    MISMATCH
                };
            let up = prev[j] + GAP;
            let left = cur[j - 1] + GAP;
            let (best, dir) = if diag >= up && diag >= left {
                (diag, 0)
            } else if up >= left {
                (up, 1)
            } else {
                (left, 2)
            };
            cur[j] = best;
            tb[i * w + j] = dir;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    // Free trailing gaps in b: best cell in the last row.
    let (mut j, _) = prev
        .iter()
        .enumerate()
        .max_by(|x, y| x.1.cmp(y.1).then(y.0.cmp(&x.0)))
        .map(|(j, s)| (j, *s))
        .unwrap_or((0, 0));
    let mut i = n;
    let mut pairs = Vec::new();
    while i > 0 && j > 0 {
        match tb[i * w + j] {
            0 => {
                if a[i - 1] == b[j - 1] {
                    pairs.push((i - 1, j - 1));
                }
                i -= 1;
                j -= 1;
            }
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    pairs.reverse();
    pairs
}

/// Drop matched words that sit far away from the other matched words of their line, e.g. a
/// line's first word matched to similar-sounding text in the intro. `line_of[i]` is the line of
/// word `i`. Only the outermost matched words of a line are checked; this repeats until stable.
pub fn reject_line_outliers(words: &[String], line_of: &[usize], matched: &mut [Option<WordTime>]) {
    let n = words.len();
    let mut start = 0;
    while start < n {
        let mut end = start;
        while end < n && line_of[end] == line_of[start] {
            end += 1;
        }
        loop {
            let idx: Vec<usize> = (start..end).filter(|&i| matched[i].is_some()).collect();
            if idx.len() < 2 {
                break;
            }
            let allowed = |a: usize, b: usize| {
                // Characters sung between the two words, at a generous pace, plus slack.
                let chars: u64 = (a + 1..b).map(|k| text::weight(&words[k]) as u64).sum();
                2_500 + chars * 300
            };
            let gap = |a: usize, b: usize| {
                let (ta, tb) = (matched[a].expect("matched"), matched[b].expect("matched"));
                tb.start_ms.saturating_sub(ta.end_ms)
            };
            let (f, f2) = (idx[0], idx[1]);
            let (l2, l) = (idx[idx.len() - 2], idx[idx.len() - 1]);
            if gap(f, f2) > allowed(f, f2) {
                matched[f] = None;
            } else if gap(l2, l) > allowed(l2, l) {
                matched[l] = None;
            } else {
                break;
            }
        }
        start = end;
    }
}

/// Typical duration of one normalized character when nothing better is known.
const MS_PER_CHAR: u64 = 110;

/// Fill unmatched words. `line_start[i]` is true when word `i` starts a lyric line.
/// Matched words keep their times; runs of unmatched words are spread over the gap between
/// their neighbours, weighted by character count and kept inside voiced audio.
pub fn fill_gaps(
    words: &[String],
    line_start: &[bool],
    matched: &[Option<WordTime>],
    vad: &Vad,
    duration_ms: u64,
) -> Vec<WordTime> {
    let n = words.len();
    let weights: Vec<u64> = words.iter().map(|w| text::weight(w) as u64).collect();
    let mut out: Vec<Option<WordTime>> = matched.to_vec();
    let mut i = 0;
    while i < n {
        if out[i].is_some() {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < n && out[i].is_none() {
            i += 1;
        }
        let run = run_start..i;
        let need: u64 = weights[run.clone()].iter().sum::<u64>() * MS_PER_CHAR;
        let prev_end = run_start
            .checked_sub(1)
            .and_then(|p| out[p])
            .map(|t| t.end_ms);
        let next_start = out.get(i).copied().flatten().map(|t| t.start_ms);
        let (lo, hi) = match (prev_end, next_start) {
            (Some(a), Some(b)) => {
                let (a, b) = (a.min(b), b.max(a));
                if b - a > need * 3 / 2 {
                    // Long gap: hug the side the run belongs to. A run that starts a line
                    // belongs to the next phrase, otherwise it trails the previous one.
                    if line_start[run_start] {
                        (b.saturating_sub(need).max(a), b)
                    } else {
                        (a, (a + need).min(b))
                    }
                } else {
                    (a, b)
                }
            }
            (None, Some(b)) => (b.saturating_sub(need), b),
            (Some(a), None) => (a, (a + need).min(duration_ms.max(a))),
            (None, None) => (0, need.min(duration_ms)),
        };
        let total: u64 = weights[run.clone()].iter().sum::<u64>().max(1);
        let mut acc = 0u64;
        for k in run {
            let s = vad.at_voiced_fraction(lo, hi, acc as f64 / total as f64);
            acc += weights[k];
            let e = vad.at_voiced_fraction(lo, hi, acc as f64 / total as f64);
            out[k] = Some(WordTime {
                start_ms: s,
                end_ms: e.max(s),
                confidence: 0.0,
            });
        }
    }
    out.into_iter()
        .map(|t| t.expect("every word filled"))
        .collect()
}

/// Minimum word duration after post-processing.
pub const MIN_WORD_MS: u64 = 80;

/// Make word times monotonic and non-overlapping, enforce a minimum length where there is room,
/// and cut word ends that run into a long silence.
pub fn tidy(times: &mut [WordTime], vad: &Vad, duration_ms: u64) {
    let n = times.len();
    for i in 0..n {
        if i > 0 && times[i].start_ms < times[i - 1].start_ms {
            times[i].start_ms = times[i - 1].start_ms;
        }
        times[i].start_ms = times[i].start_ms.min(duration_ms);
        times[i].end_ms = times[i].end_ms.clamp(times[i].start_ms, duration_ms);
    }
    for i in 0..n {
        let next_start = times.get(i + 1).map_or(duration_ms, |t| t.start_ms);
        let t = &mut times[i];
        if let Some(sil) = vad.silence_start(t.start_ms + MIN_WORD_MS, t.end_ms, 300) {
            t.end_ms = sil;
        }
        t.end_ms = t.end_ms.min(next_start);
        if t.end_ms < t.start_ms + MIN_WORD_MS {
            t.end_ms = (t.start_ms + MIN_WORD_MS).min(next_start).max(t.start_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(text: &str, s: u64, e: u64) -> RecToken {
        RecToken {
            text: text.into(),
            start_ms: s,
            end_ms: e,
            prob: 1.0,
        }
    }

    fn w(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn exact_match_takes_token_times() {
        let words = w(&["hello", "world"]);
        let toks = [tok(" hello", 1000, 1500), tok(" world", 1600, 2000)];
        let m = match_words(&words, &toks);
        assert_eq!(m[0].unwrap().start_ms, 1000);
        assert_eq!(m[0].unwrap().end_ms, 1500);
        assert_eq!(m[1].unwrap().start_ms, 1600);
        assert!(m[1].unwrap().confidence > 0.99);
    }

    #[test]
    fn misrecognition_and_extra_text_are_tolerated() {
        let words = w(&["너를", "처음", "만난", "날"]);
        // "처음" misheard as "저음", plus hallucinated text before and after.
        let toks = [
            tok("음악", 0, 500),
            tok("너를", 1000, 1400),
            tok(" 저음", 1500, 1900),
            tok(" 만난", 2000, 2400),
            tok(" 날", 2500, 2800),
            tok(" 감사합니다", 9000, 9500),
        ];
        let m = match_words(&words, &toks);
        assert_eq!(m[0].unwrap().start_ms, 1000);
        let t1 = m[1].unwrap();
        assert!(t1.start_ms >= 1500 && t1.end_ms <= 1900, "{t1:?}");
        assert!(t1.confidence < 1.0);
        assert_eq!(m[3].unwrap().start_ms, 2500);
        assert!(m[3].unwrap().end_ms <= 2800);
    }

    #[test]
    fn isolated_first_word_is_rejected() {
        let words = w(&["aa", "bb", "cc"]);
        let t = |s| {
            Some(WordTime {
                start_ms: s,
                end_ms: s + 300,
                confidence: 1.0,
            })
        };
        let mut m = vec![t(3_000), t(16_000), t(16_500)];
        reject_line_outliers(&words, &[0, 0, 0], &mut m);
        assert!(m[0].is_none());
        assert!(m[1].is_some() && m[2].is_some());
        // Words in different lines are never compared.
        let mut m = vec![t(3_000), t(16_000), t(16_500)];
        reject_line_outliers(&words, &[0, 1, 1], &mut m);
        assert!(m[0].is_some());
    }

    #[test]
    fn scattered_characters_keep_the_main_cluster() {
        // "abcd" matches "a" early and "bcd" much later: the word belongs to the later cluster.
        let words = w(&["abcd"]);
        let m = match_words(
            &words,
            &[
                tok("a", 1_000, 1_100),
                tok("xxxx", 2_000, 9_000),
                tok("bcd", 10_000, 10_300),
            ],
        );
        let t = m[0].unwrap();
        assert_eq!(t.start_ms, 10_000);
        assert!(t.confidence < 0.8);
    }

    #[test]
    fn collapsed_timestamps_are_dropped() {
        let mut toks: Vec<RecToken> = (0..5).map(|_| tok(" loop", 5_000, 5_000)).collect();
        toks.insert(0, tok(" a", 1_000, 1_200));
        toks.push(tok(" b", 6_000, 6_200));
        toks.push(tok(" c", 6_000, 6_300));
        let kept = drop_collapsed(&toks);
        let texts: Vec<_> = kept.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, [" a", " b", " c"]);
    }

    #[test]
    fn weak_partial_match_is_dropped() {
        let words = w(&["everything"]);
        let m = match_words(&words, &[tok("eve", 0, 300)]);
        assert!(m[0].is_none());
    }

    #[test]
    fn unmatched_words_are_interpolated() {
        let words = w(&["aa", "bb", "cc", "dd"]);
        let matched = vec![
            Some(WordTime {
                start_ms: 0,
                end_ms: 200,
                confidence: 1.0,
            }),
            None,
            None,
            Some(WordTime {
                start_ms: 600,
                end_ms: 800,
                confidence: 1.0,
            }),
        ];
        let vad = Vad::all_voiced(1000);
        let t = fill_gaps(&words, &[true, false, false, false], &matched, &vad, 1000);
        assert_eq!(t[1].start_ms, 200);
        assert_eq!(t[1].end_ms, 400);
        assert_eq!(t[2].start_ms, 400);
        assert_eq!(t[2].end_ms, 600);
        assert_eq!(t[1].confidence, 0.0);
    }

    #[test]
    fn long_gap_run_hugs_next_line() {
        let words = w(&["aa", "bb", "cc"]);
        let matched = vec![
            Some(WordTime {
                start_ms: 0,
                end_ms: 200,
                confidence: 1.0,
            }),
            None,
            Some(WordTime {
                start_ms: 20_000,
                end_ms: 20_200,
                confidence: 1.0,
            }),
        ];
        let vad = Vad::all_voiced(30_000);
        let t = fill_gaps(&words, &[true, true, false], &matched, &vad, 30_000);
        assert_eq!(t[1].end_ms, 20_000);
        assert!(t[1].start_ms > 19_000);
    }

    #[test]
    fn tidy_fixes_overlap_and_min_length() {
        let vad = Vad::all_voiced(5000);
        let mut t = vec![
            WordTime {
                start_ms: 1000,
                end_ms: 1600,
                confidence: 1.0,
            },
            WordTime {
                start_ms: 1500,
                end_ms: 1510,
                confidence: 1.0,
            },
            WordTime {
                start_ms: 1400,
                end_ms: 2000,
                confidence: 1.0,
            },
        ];
        tidy(&mut t, &vad, 5000);
        assert_eq!(t[0].end_ms, 1500);
        assert_eq!(t[1].start_ms, 1500);
        assert_eq!(t[2].start_ms, 1500);
        assert!(t
            .windows(2)
            .all(|p| p[0].end_ms <= p[1].start_ms.max(p[0].start_ms)));
    }
}

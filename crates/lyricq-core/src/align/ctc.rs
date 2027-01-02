//! Forced alignment of the known lyrics with a CTC acoustic model.
//!
//! The recognizer transcribes freely and its word times are often 0.2-1 s late inside continuous
//! singing. Here the lyrics are given: the model scores every character in every 20 ms of the
//! vocal stem, and a Viterbi search finds the best place for the whole text in order.
//!
//! Model: Meta Omnilingual ASR, CTC 300M (Apache-2.0), one character set for every language.
use super::{ForcedAligner, ProgressFn, WordTime};
use crate::audio::{self, Mono};
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tract_onnx::prelude::*;
use unicode_normalization::UnicodeNormalization;

/// Letters and digits of the model's vocabulary at their index; other entries are U+FFFD.
const CHARS: &str = include_str!("omniasr_chars.txt");
const BLANK: usize = 0;
/// The model's word separator; as good as silence here.
const SEPARATOR: usize = 4;

const RATE: u32 = audio::MODEL_SAMPLE_RATE;
/// Samples per output frame (20 ms).
const HOP: usize = 320;
const FRAME_MS: u64 = 20;
/// Samples per model window, and how many of them at each edge only give context.
const WINDOW: usize = 20 * RATE as usize;
const EDGE: usize = 2 * RATE as usize;
const STEP: usize = WINDOW - 2 * EDGE;
/// Each run needs a few hundred megabytes, so not every core of a large machine gets one.
const MAX_WORKERS: usize = 8;

/// Scored windows produced by one worker: window index and its rows.
type WorkerOutput = Result<Vec<(usize, Vec<f32>)>>;

/// Log-probability penalty per frame for sounds between lines that are not in the lyrics.
const EXTRA_SOUND: f32 = -3.0;
/// The same for a lyric character the model does not know: any other character fits.
const UNKNOWN_CHAR: f32 = -1.0;

/// Letters of one word further apart than this were not sung as one word: the first ones landed
/// on an earlier sound.
const SCATTERED_MS: u64 = 600;

pub struct CtcAligner {
    plan: Arc<TypedRunnableModel>,
    index: HashMap<char, usize>,
    threads: usize,
}

impl CtcAligner {
    /// Load and optimize the ONNX model.
    pub fn load(path: &Path) -> Result<Self> {
        let err = |e: TractError| Error::Model(format!("{}: {e}", path.display()));
        // The file declares symbolic shapes that contradict the fixed window.
        let plan = tract_onnx::onnx()
            .with_ignore_value_info(true)
            .with_ignore_output_shapes(true)
            .model_for_path(path)
            .map_err(err)?
            .with_input_fact(0, f32::fact([1, WINDOW]).into())
            .map_err(err)?
            .into_optimized()
            .map_err(err)?
            .into_runnable()
            .map_err(err)?;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        Ok(Self {
            plan,
            index: char_index(),
            threads: threads.min(MAX_WORKERS),
        })
    }

    /// Score the characters in `columns` (model indices) for every frame of `samples`.
    fn score(&self, samples: &[f32], columns: &[usize], progress: &ProgressFn) -> Result<Scores> {
        let frames = samples.len() / HOP;
        let windows = samples.len().div_ceil(STEP);
        let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let results: Vec<WorkerOutput> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..self.threads.min(windows).max(1))
                .map(|_| {
                    s.spawn(|| {
                        let mut out = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= windows {
                                break;
                            }
                            out.push((i, self.run_window(samples, i, columns)?));
                            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                            progress(d as f32 * 100.0 / windows as f32);
                        }
                        Ok(out)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(Error::Other("alignment worker panicked".into())))
                })
                .collect()
        });
        let width = columns.len() + 2;
        let mut data = vec![0.0f32; frames * width];
        for r in results {
            for (i, part) in r? {
                let at = i * STEP / HOP * width;
                let n = part.len().min(data.len().saturating_sub(at));
                data[at..at + n].copy_from_slice(&part[..n]);
            }
        }
        Ok(Scores { width, data })
    }

    /// The rows of [`Scores`] for the `STEP` samples from `i * STEP`.
    fn run_window(&self, samples: &[f32], i: usize, columns: &[usize]) -> Result<Vec<f32>> {
        let mut input = vec![0.0f32; WINDOW];
        // The window starts EDGE samples early; before the song there is silence.
        let (from, skip) = (
            (i * STEP).saturating_sub(EDGE),
            EDGE.saturating_sub(i * STEP),
        );
        let n = samples.len().saturating_sub(from).min(WINDOW - skip);
        input[skip..skip + n].copy_from_slice(&samples[from..from + n]);
        let err = |e: TractError| Error::Model(format!("alignment model: {e}"));
        let input = Tensor::from_shape(&[1, WINDOW], &input).map_err(err)?;
        let out = self.plan.run(tvec!(input.into())).map_err(err)?;
        let view = out[0].to_plain_array_view::<f32>().map_err(err)?;
        let (shape, logits) = (view.shape(), view.as_slice().unwrap_or_default());
        let first = EDGE / HOP;
        if shape.len() != 3 || shape[2] != CHARS.chars().count() || shape[1] < first + STEP / HOP {
            return Err(Error::Model(format!(
                "alignment model: unexpected output shape {shape:?}"
            )));
        }
        let mut rows = Vec::with_capacity(STEP / HOP * (columns.len() + 2));
        for row in logits.chunks_exact(shape[2]).skip(first).take(STEP / HOP) {
            let max = row.iter().copied().fold(f32::MIN, f32::max);
            let total = max + row.iter().map(|v| (v - max).exp()).sum::<f32>().ln();
            let silence = ((row[BLANK] - total).exp() + (row[SEPARATOR] - total).exp()).ln();
            let any = row[BLANK + 1..].iter().copied().fold(f32::MIN, f32::max) - total;
            rows.extend([silence, any]);
            rows.extend(columns.iter().map(|&c| row[c] - total));
        }
        Ok(rows)
    }
}

impl ForcedAligner for CtcAligner {
    fn align(
        &self,
        voice: &Mono,
        words: &[String],
        starts_line: &[bool],
        progress: ProgressFn,
    ) -> Result<Vec<Option<WordTime>>> {
        let resampled;
        let voice = if voice.sample_rate == RATE {
            voice
        } else {
            resampled = audio::resample(voice, RATE)?;
            &resampled
        };
        let mut columns: Vec<usize> = Vec::new();
        let (mut chars, mut word_of) = (Vec::new(), Vec::new());
        for (w, word) in words.iter().enumerate() {
            let mut line_start = starts_line[w];
            for c in letters(word) {
                let column = self.index.get(&c).map(|&id| {
                    columns.iter().position(|&x| x == id).unwrap_or_else(|| {
                        columns.push(id);
                        columns.len() - 1
                    })
                });
                chars.push(LyricChar { column, line_start });
                word_of.push(w);
                line_start = false;
            }
        }
        let scores = self.score(&voice.samples, &columns, &progress)?;
        Ok(word_times(
            &viterbi(&scores, &chars),
            &chars,
            &word_of,
            words.len(),
        ))
    }
}

/// Times of `words` words from the frames of their letters. `word_of[i]` is the word of letter `i`.
fn word_times(
    spans: &[(usize, usize)],
    chars: &[LyricChar],
    word_of: &[usize],
    words: usize,
) -> Vec<Option<WordTime>> {
    let mut out: Vec<Option<WordTime>> = vec![None; words];
    for (i, &(first, last)) in spans.iter().enumerate() {
        let (w, start_ms) = (word_of[i], first as u64 * FRAME_MS);
        let one_letter = (i == 0 || word_of[i - 1] != w) && word_of.get(i + 1) != Some(&w);
        let t = out[w].get_or_insert(WordTime {
            start_ms,
            end_ms: start_ms,
            confidence: 1.0,
        });
        t.end_ms = (last as u64 + 1) * FRAME_MS;
        // A word of one letter is compared with the next word of its line.
        let same = |j: usize| word_of[j] == w || (one_letter && !chars[j].line_start);
        if i + 1 < spans.len() && same(i + 1) {
            let apart = (spans[i + 1].0 - first) as u64 * FRAME_MS;
            if apart >= SCATTERED_MS {
                t.confidence = 0.0;
            }
        }
    }
    out
}

fn char_index() -> HashMap<char, usize> {
    CHARS
        .chars()
        .enumerate()
        .filter(|&(_, c)| c != char::REPLACEMENT_CHARACTER)
        .map(|(i, c)| (c, i))
        .collect()
}

/// Lowercase letters and digits of `word`, composed like the model's vocabulary (whole Hangul
/// syllables, unlike [`crate::text::norm_chars`]).
fn letters(word: &str) -> Vec<char> {
    word.nfkc()
        .flat_map(char::to_lowercase)
        .nfc()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Log-probabilities per frame: silence, the best of everything else, then the lyric characters.
struct Scores {
    width: usize,
    data: Vec<f32>,
}

#[derive(Clone, Copy)]
struct LyricChar {
    /// Column among the lyric characters; `None` when the model does not know the character.
    column: Option<usize>,
    line_start: bool,
}

/// First and last frame of every character on the best path through the whole text. Empty when
/// there is not enough audio for the text.
///
/// States alternate: gap 0, char 0, gap 1, char 1, ..., gap n. A gap may be skipped, except
/// between two equal characters, which CTC could not tell from one long character.
fn viterbi(scores: &Scores, chars: &[LyricChar]) -> Vec<(usize, usize)> {
    let n = chars.len();
    let frames = scores.data.len() / scores.width.max(1);
    let states = 2 * n + 1;
    if n == 0 || frames < n {
        return Vec::new();
    }
    let gap_may_be_skipped: Vec<bool> = (0..n)
        .map(|k| k > 0 && (chars[k].column.is_none() || chars[k].column != chars[k - 1].column))
        .collect();
    // How many states back each best predecessor is.
    let mut back = vec![0u8; frames * states];
    let mut prev = vec![f32::NEG_INFINITY; states];
    let mut cur = prev.clone();
    for (t, row) in scores.data.chunks_exact(scores.width).enumerate() {
        let (silence, any) = (row[0], row[1]);
        for s in 0..states {
            let k = s / 2;
            let emission = if s % 2 == 1 {
                chars[k].column.map_or(any + UNKNOWN_CHAR, |c| row[c + 2])
            } else if k == n || chars[k].line_start {
                silence.max(any + EXTRA_SOUND)
            } else {
                silence
            };
            let (mut best, mut step) = (prev[s], 0);
            if t == 0 {
                best = if s < 2 { 0.0 } else { f32::NEG_INFINITY };
            } else {
                if s >= 1 && prev[s - 1] > best {
                    (best, step) = (prev[s - 1], 1);
                }
                if s % 2 == 1 && gap_may_be_skipped[k] && prev[s - 2] > best {
                    (best, step) = (prev[s - 2], 2);
                }
            }
            cur[s] = best + emission;
            back[t * states + s] = step;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    let mut s = if prev[states - 1] >= prev[states - 2] {
        states - 1
    } else {
        states - 2
    };
    if prev[s] == f32::NEG_INFINITY {
        return Vec::new();
    }
    let mut spans = vec![(0, 0); n];
    for t in (0..frames).rev() {
        if s % 2 == 1 {
            let span = &mut spans[s / 2];
            if span.1 == 0 {
                span.1 = t;
            }
            span.0 = t;
        }
        s -= back[t * states + s] as usize;
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames given as the character heard in each: `.` silence, `?` something not in the lyrics.
    fn heard(frames: &str, columns: &[char]) -> Scores {
        let mut data = Vec::new();
        for f in frames.chars() {
            let p = |yes: bool| if yes { -0.1 } else { -8.0 };
            data.extend([p(f == '.'), p(f != '.')]);
            data.extend(columns.iter().map(|&c| p(c == f)));
        }
        Scores {
            width: columns.len() + 2,
            data,
        }
    }

    fn lyric(text: &str, columns: &[char]) -> Vec<LyricChar> {
        let mut line_start = true;
        let mut out = Vec::new();
        for c in text.chars() {
            if c == '/' {
                line_start = true;
                continue;
            }
            let column = columns.iter().position(|&x| x == c);
            out.push(LyricChar { column, line_start });
            line_start = false;
        }
        out
    }

    #[test]
    fn characters_land_where_they_are_heard() {
        let cols = ['a', 'b'];
        let spans = viterbi(&heard("..aab..ab.", &cols), &lyric("ab/ab", &cols));
        assert_eq!(spans, [(2, 3), (4, 4), (7, 7), (8, 8)]);
    }

    #[test]
    fn repeated_characters_need_a_gap() {
        let cols = ['a'];
        let spans = viterbi(&heard(".aaa..a.", &cols), &lyric("aa", &cols));
        assert_eq!(spans, [(1, 3), (6, 6)]);
    }

    #[test]
    fn unknown_characters_and_extra_sounds_are_absorbed() {
        let cols = ['a', 'b'];
        // An ad lib between the lines, and a lyric character (x) the model does not know.
        let spans = viterbi(&heard("a?b....???...ab", &cols), &lyric("axb/ab", &cols));
        assert_eq!(spans, [(0, 0), (1, 1), (2, 2), (13, 13), (14, 14)]);
    }

    #[test]
    fn scattered_words_are_doubtful() {
        let cols = ['a', 'b'];
        let chars = lyric("ab/ab/a/b", &cols);
        let far = SCATTERED_MS as usize / FRAME_MS as usize;
        let frames = [0, 10, 100, 100 + far, 300, 900];
        let spans: Vec<_> = frames.iter().map(|&f| (f, f + 1)).collect();
        let t = word_times(&spans, &chars, &[0, 0, 1, 1, 2, 3], 5);
        let sure: Vec<_> = t.iter().map(|t| t.map(|t| t.confidence)).collect();
        // The last two are one-letter lines of their own; the fifth word has no letters.
        assert_eq!(sure, [Some(1.0), Some(0.0), Some(1.0), Some(1.0), None]);
        assert_eq!(t[0].unwrap().end_ms, 12 * FRAME_MS);
        // A one-letter word followed by the rest of its line much later.
        let t = word_times(&spans[2..4], &lyric("ab", &cols), &[0, 1], 2);
        assert_eq!(t[0].unwrap().confidence, 0.0);
    }

    #[test]
    fn too_little_audio_gives_nothing() {
        let cols = ['a', 'b'];
        assert!(viterbi(&heard("a", &cols), &lyric("ab", &cols)).is_empty());
        assert!(viterbi(&heard("", &cols), &lyric("ab", &cols)).is_empty());
        assert!(viterbi(&heard("aa", &cols), &[]).is_empty());
    }

    #[test]
    fn vocabulary_matches_the_normalized_lyrics() {
        let index = char_index();
        assert_eq!(CHARS.chars().count(), 10_288);
        // Decomposed Hangul, full-width and capital letters are brought to the model's form.
        for c in letters("\u{1100}\u{1161}Ａz9 あ!").iter() {
            assert!(index.contains_key(c), "{c:?}");
        }
        assert_eq!(letters("\u{1100}\u{1161}B!"), ['가', 'b']);
    }
}

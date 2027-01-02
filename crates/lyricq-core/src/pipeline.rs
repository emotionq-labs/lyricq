//! End-to-end alignment: audio + lyrics → [`Timeline`].
use crate::align::{
    self, vad::Vad, voice::Prior, voice::VoiceLevel, ForcedAligner, ProgressFn, RecToken,
    Recognizer, WordTime,
};
use crate::audio::{self, Mono, Multi};
use crate::error::{Error, Result};
use crate::lyrics::Lyrics;
use crate::text;
use crate::timeline::{
    AudioInfo, EngineInfo, Level, Line, Syllable, Timeline, Word, SCHEMA_VERSION,
};
use std::path::Path;
use std::sync::Arc;

/// Version of this library, recorded in every timeline.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct AlignOptions {
    /// ISO 639-1 language code; `None` or `auto` guesses from the lyrics script and otherwise lets
    /// the recognizer detect it.
    pub language: Option<String>,
    pub level: Level,
    /// Pass the beginning of the lyrics to the recognizer as a prompt.
    pub prompt: bool,
    /// Shift every timestamp by this many milliseconds.
    pub offset_ms: i64,
    /// The audio is an isolated vocal stem: line starts snap to nearby voice onsets.
    /// [`align_file`] sets this when it separates the vocals itself.
    pub vocals_only: bool,
    /// With a separator: recognize the full mix and use the vocal stem only to place line starts
    /// and ends. Better with the `small` model, which gains nothing from separated vocals.
    pub recognize_mix: bool,
}

impl Default for AlignOptions {
    fn default() -> Self {
        Self {
            language: None,
            level: Level::Line,
            prompt: true,
            offset_ms: 0,
            vocals_only: false,
            recognize_mix: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Decode,
    /// Vocal separation (only when a separator is used).
    Separate,
    Recognize,
    Align,
}

/// Progress callback: stage plus percentage within the stage.
pub type StageProgress = Arc<dyn Fn(Stage, f32) + Send + Sync>;

pub fn no_progress() -> StageProgress {
    Arc::new(|_, _| {})
}

/// Language actually used: explicit code, or a guess from the lyrics script.
pub fn resolve_language(opts: &AlignOptions, lyrics: &Lyrics) -> Option<String> {
    match opts.language.as_deref() {
        Some(l) if !l.is_empty() && !l.eq_ignore_ascii_case("auto") => Some(l.to_ascii_lowercase()),
        _ => text::guess_language(&lyrics.plain_text()).map(str::to_string),
    }
}

/// Opening lyrics used as a recognition prompt, kept well under whisper's prompt limit.
pub fn prompt_text(lyrics: &Lyrics) -> String {
    truncate_prompt(&lyrics.plain_text().replace('\n', " "))
}

/// Whole words of `plain` up to 100 characters for CJK text, 350 otherwise.
fn truncate_prompt(plain: &str) -> String {
    let cjk = text::guess_language(plain).is_some();
    let limit = if cjk { 100 } else { 350 };
    let mut out = String::new();
    for word in plain.split_whitespace() {
        if out.chars().count() + word.chars().count() + 1 > limit {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Isolates the vocals of a mix before recognition.
pub trait VocalSeparator {
    /// Vocal stem of `audio` (any rate and channel count in, any rate out).
    fn vocals(&self, audio: &Multi, progress: ProgressFn) -> Result<Multi>;
}

#[cfg(feature = "separate")]
impl VocalSeparator for crate::separate::Separator {
    fn vocals(&self, audio: &Multi, progress: ProgressFn) -> Result<Multi> {
        crate::separate::Separator::vocals(self, audio, progress)
    }
}

/// Decode `audio_path`, isolate the vocals when a separator is given, and return 16 kHz mono
/// audio ready for recognition.
pub fn load_audio(
    audio_path: &Path,
    separator: Option<&dyn VocalSeparator>,
    progress: StageProgress,
) -> Result<Mono> {
    let audio = decode(audio_path, &progress)?;
    let mono = match separator {
        Some(sep) => vocal_stem(&audio, sep, progress)?,
        None => audio.to_mono(),
    };
    audio::resample(&mono, audio::MODEL_SAMPLE_RATE)
}

fn decode(path: &Path, progress: &StageProgress) -> Result<Multi> {
    progress(Stage::Decode, 0.0);
    let audio = audio::read_audio(path)?;
    progress(Stage::Decode, 100.0);
    Ok(audio)
}

fn vocal_stem(audio: &Multi, sep: &dyn VocalSeparator, progress: StageProgress) -> Result<Mono> {
    progress(Stage::Separate, 0.0);
    let p = progress.clone();
    let vocals = sep.vocals(audio, Arc::new(move |pct| p(Stage::Separate, pct)))?;
    progress(Stage::Separate, 100.0);
    Ok(vocals.to_mono())
}

/// Decode `audio_path` (separating the vocals when a separator is given) and align `lyrics` to it.
/// `aligner` refines the times on the separated vocals, so it needs a separator.
pub fn align_file(
    audio_path: &Path,
    lyrics: &Lyrics,
    recognizer: &mut dyn Recognizer,
    separator: Option<&dyn VocalSeparator>,
    aligner: Option<&dyn ForcedAligner>,
    opts: &AlignOptions,
    progress: StageProgress,
) -> Result<Timeline> {
    let on_mix = opts.recognize_mix && separator.is_some();
    let (audio, stem) = match separator {
        Some(sep) if on_mix => {
            let mix = decode(audio_path, &progress)?;
            let stem = vocal_stem(&mix, sep, progress.clone())?;
            let rate = audio::MODEL_SAMPLE_RATE;
            let stem = audio::resample(&stem, rate)?;
            (audio::resample(&mix.to_mono(), rate)?, Some(stem))
        }
        _ => (load_audio(audio_path, separator, progress.clone())?, None),
    };
    let file = audio_path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let opts = AlignOptions {
        vocals_only: !on_mix && (opts.vocals_only || separator.is_some()),
        ..opts.clone()
    };
    let mut tl = align_audio(
        &audio,
        stem.as_ref(),
        &file,
        lyrics,
        recognizer,
        aligner,
        &opts,
        progress,
    )?;
    tl.engine.separation = separator.is_some();
    Ok(tl)
}

/// Align `lyrics` to already-decoded 16 kHz mono audio. `stem` is the isolated voice of the same
/// song, used by `aligner` and to place line starts and ends; `audio` itself serves when it is a
/// stem ([`AlignOptions::vocals_only`]). Without a stem `aligner` is not used.
#[allow(clippy::too_many_arguments)]
pub fn align_audio(
    audio: &Mono,
    stem: Option<&Mono>,
    file_name: &str,
    lyrics: &Lyrics,
    recognizer: &mut dyn Recognizer,
    aligner: Option<&dyn ForcedAligner>,
    opts: &AlignOptions,
    progress: StageProgress,
) -> Result<Timeline> {
    if lyrics.lines.is_empty() {
        return Err(Error::Lyrics("no lyric lines".into()));
    }
    let language = resolve_language(opts, lyrics);
    let prompt = if opts.prompt {
        prompt_text(lyrics)
    } else {
        String::new()
    };
    let words = Words::new(lyrics);
    if words.text.is_empty() {
        return Err(Error::Lyrics("lyrics contain no words".into()));
    }
    let duration = audio.duration_ms();
    let vad = Vad::detect(&audio.samples, audio.sample_rate);
    let stem = stem.or(opts.vocals_only.then_some(audio));
    let voice = stem.map(|s| VoiceLevel::new(&s.samples, s.sample_rate));
    // Recognize `[lo, hi)` ms, skipping leading silence: whisper tends to give up on a window
    // that opens with many seconds of silence, which separated vocals often do.
    let mut recognize_span =
        |lo: u64, hi: u64, prompt: &str, p: ProgressFn| -> Result<Vec<RecToken>> {
            let sr = audio.sample_rate as u64;
            let a = ((lo * sr / 1000) as usize).min(audio.samples.len());
            let b = ((hi * sr / 1000) as usize).clamp(a, audio.samples.len());
            if std::env::var_os("LYRICQ_DEBUG_TOKENS").is_some() {
                eprintln!(
                    "recognize [{lo}-{hi} ms] {} samples, prompt {} chars",
                    b - a,
                    prompt.chars().count()
                );
            }
            let mut tokens = align::drop_collapsed(&recognizer.recognize(
                &audio.samples[a..b],
                language.as_deref(),
                prompt,
                p,
            )?);
            for t in &mut tokens {
                t.start_ms += lo;
                t.end_ms += lo;
            }
            Ok(tokens)
        };
    // Recognize `[lo, hi)` ms, skipping leading silence: whisper tends to give up on a window
    // that opens with many seconds of silence, which separated vocals often do. With `split`,
    // windows longer than 30 s are cut into equal parts of at most 30 s, so each is decoded as
    // a single segment (see the recognizer).
    let mut recognize =
        |lo: u64, hi: u64, prompt: &str, split: bool, p: ProgressFn| -> Result<Vec<RecToken>> {
            let lo = vad
                .first_voiced(lo, hi)
                .map_or(lo, |v| v.saturating_sub(LEAD_IN_MS).max(lo));
            let parts = if split {
                hi.saturating_sub(lo).div_ceil(MAX_RETRY_PART_MS).max(1)
            } else {
                1
            };
            let step = hi.saturating_sub(lo).div_ceil(parts);
            let mut tokens = Vec::new();
            for k in 0..parts {
                let (a, b) = (lo + k * step, (lo + (k + 1) * step).min(hi));
                // The prompt describes the whole window; only the first part gets it.
                let part_prompt = if k == 0 { prompt } else { "" };
                tokens.extend(recognize_span(a, b, part_prompt, p.clone())?);
            }
            Ok(tokens)
        };
    let p = progress.clone();
    let rec_progress: ProgressFn = Arc::new(move |pct| p(Stage::Recognize, pct * 0.8));
    let mut tokens = recognize(0, duration, &prompt, false, rec_progress)?;
    debug_tokens("pass 1", &tokens);

    // Gap pass: whisper sometimes writes a repeated phrase once and skips the repeats, leaving
    // seconds of singing without tokens; a few stray tokens then anchor the wrong repeats.
    // Re-recognize every long interior gap without a prompt and merge its tokens before
    // matching, so the final match sees the whole song. Variants measured worse on the
    // benchmark (see HISTORY): filtering gaps by the first match, a lyrics prompt, extra context.
    let gaps = token_gaps(&tokens, GAP_RETRY_MS);
    if !gaps.is_empty() {
        for (gi, &(lo, hi)) in gaps.iter().enumerate() {
            // On a vocal stem the VAD tells instrumental breaks from singing; re-recognizing a
            // break only yields hallucinations ("Thank you."). On a full mix every gap looks
            // voiced, so this never skips there.
            if opts.vocals_only
                && (vad.voiced_ms(lo, hi) as f64) < GAP_MIN_VOICED * (hi - lo) as f64
            {
                debug_tokens(&format!("gap [{lo}-{hi} ms] skipped: unvoiced"), &[]);
                continue;
            }
            let p = progress.clone();
            let base = 70.0 + 10.0 * gi as f32 / gaps.len() as f32;
            let gap_progress: ProgressFn = Arc::new(move |_| p(Stage::Recognize, base));
            let extra: Vec<RecToken> = recognize(lo, hi, "", true, gap_progress)?
                .into_iter()
                .filter(|t| t.start_ms >= lo && t.start_ms < hi)
                .collect();
            debug_tokens(&format!("gap [{lo}-{hi} ms]"), &extra);
            tokens.extend(extra);
        }
        tokens.sort_by_key(|t| t.start_ms);
    }
    let mut matched = words.match_tokens(&tokens, 0..words.text.len());

    // Second pass: re-recognize just the audio between good anchors for runs of lines that
    // found (almost) no match, e.g. a final chorus the first pass skipped or hallucinated over.
    let runs = weak_line_runs(lyrics, &words, &matched);
    for (ri, run) in runs.iter().enumerate() {
        let (lo, hi) = words.window(run.clone(), &matched, duration);
        if hi.saturating_sub(lo) < MIN_RETRY_WINDOW_MS {
            continue;
        }
        let run_prompt = lyrics.lines[run.clone()]
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        // With the run's lyrics as prompt first; without it if that did not help (a prompt
        // can also trigger repetition loops).
        let prompts: Vec<&str> = if opts.prompt {
            vec![run_prompt.as_str(), ""]
        } else {
            vec![""]
        };
        let word_range = words.range_of_lines(run.clone());
        let count = |m: &[Option<WordTime>]| word_range.clone().filter(|&i| m[i].is_some()).count();
        // Confidence-weighted coverage, so a confident partial match is not replaced by more,
        // but wrong, matches.
        let score = |m: &[Option<WordTime>]| -> f32 {
            word_range
                .clone()
                .filter_map(|i| m[i].map(|t| t.confidence * text::weight(&words.text[i]) as f32))
                .sum()
        };
        for prompt in prompts {
            let base = 80.0 + 20.0 * ri as f32 / runs.len() as f32;
            let p = progress.clone();
            let retry_progress: ProgressFn = Arc::new(move |_| p(Stage::Recognize, base));
            let retry = recognize(lo, hi, prompt, true, retry_progress)?;
            debug_tokens(
                &format!(
                    "retry lines {}-{} [{lo}-{hi} ms]{}",
                    run.start + 1,
                    run.end,
                    if prompt.is_empty() { " no prompt" } else { "" }
                ),
                &retry,
            );
            let again = words.match_tokens(&retry, word_range.clone());
            if score(&again) > score(&matched) {
                for i in word_range.clone() {
                    matched[i] = again[i];
                }
            }
            // Good enough: most words of the run are matched now.
            if count(&matched) * 4 >= word_range.len() * 3 {
                break;
            }
        }
    }
    progress(Stage::Recognize, 100.0);

    progress(Stage::Align, 0.0);
    let aligned = match (aligner, stem) {
        (Some(a), Some(stem)) => {
            let p = progress.clone();
            let p: ProgressFn = Arc::new(move |pct| p(Stage::Align, pct));
            a.align(stem, &words.text, &words.starts_line, p)?
        }
        _ => Vec::new(),
    };
    let engine = EngineInfo {
        backend: recognizer.backend().to_string(),
        model: recognizer.model(),
        separation: false,
        level: opts.level,
        lyricq: VERSION.to_string(),
    };
    let tl = assemble(
        lyrics,
        &words,
        matched,
        &aligned,
        &vad,
        voice.as_ref(),
        AudioInfo {
            file: file_name.to_string(),
            duration_ms: duration,
        },
        engine,
        language,
        opts,
    )?;
    progress(Stage::Align, 100.0);
    Ok(tl)
}

/// Lyric words flattened across lines.
struct Words {
    text: Vec<String>,
    line_of: Vec<usize>,
    starts_line: Vec<bool>,
}

impl Words {
    fn new(lyrics: &Lyrics) -> Self {
        let (mut text, mut line_of, mut starts_line) = (Vec::new(), Vec::new(), Vec::new());
        for (li, line) in lyrics.lines.iter().enumerate() {
            for (k, w) in text::words(&line.text).into_iter().enumerate() {
                text.push(w);
                line_of.push(li);
                starts_line.push(k == 0);
            }
        }
        Self {
            text,
            line_of,
            starts_line,
        }
    }

    /// Word indices belonging to `lines`.
    fn range_of_lines(&self, lines: std::ops::Range<usize>) -> std::ops::Range<usize> {
        let a = self.line_of.partition_point(|&l| l < lines.start);
        let b = self.line_of.partition_point(|&l| l < lines.end);
        a..b
    }

    /// Match `tokens` against the words in `range` only; other entries stay `None`.
    fn match_tokens(
        &self,
        tokens: &[RecToken],
        range: std::ops::Range<usize>,
    ) -> Vec<Option<WordTime>> {
        let mut out = vec![None; self.text.len()];
        let sub = align::match_words(&self.text[range.clone()], tokens);
        out[range.clone()].copy_from_slice(&sub);
        align::reject_line_outliers(&self.text, &self.line_of, &mut out);
        out
    }

    /// Audio window between the last matched word before `lines` and the first matched word after.
    fn window(
        &self,
        lines: std::ops::Range<usize>,
        matched: &[Option<WordTime>],
        duration: u64,
    ) -> (u64, u64) {
        let r = self.range_of_lines(lines);
        let lo = matched[..r.start]
            .iter()
            .rev()
            .flatten()
            .next()
            .map_or(0, |t| t.end_ms);
        let hi = matched[r.end..]
            .iter()
            .flatten()
            .next()
            .map_or(duration, |t| t.start_ms);
        (lo, hi.max(lo))
    }
}

/// With `LYRICQ_DEBUG_TOKENS=1`, print recognized tokens to stderr (development aid).
fn debug_tokens(label: &str, tokens: &[RecToken]) {
    if std::env::var_os("LYRICQ_DEBUG_TOKENS").is_some() {
        eprintln!("--- {label}");
        for t in tokens {
            eprintln!(
                "{:>8} {:>8} {:.2} {:?}",
                t.start_ms, t.end_ms, t.prob, t.text
            );
        }
    }
}

/// Gaps between words of the same line up to this length are closed.
const LEGATO_GAP_MS: u64 = 1_000;

/// Shortest audio window worth a second recognition pass.
const MIN_RETRY_WINDOW_MS: u64 = 2_000;
/// Interior silences between recognized tokens at least this long are recognized again.
const GAP_RETRY_MS: u64 = 4_000;

/// On a vocal stem, gaps voiced for less than this fraction are instrumental breaks and are not
/// re-recognized. 0.5 already drops a sung gap (measured), so keep the margin.
const GAP_MIN_VOICED: f64 = 0.3;

/// Interior gaps `[end of a token, start of the next)` of at least `min_ms`.
fn token_gaps(tokens: &[RecToken], min_ms: u64) -> Vec<(u64, u64)> {
    tokens
        .windows(2)
        .filter_map(|w| {
            let (lo, hi) = (w[0].end_ms, w[1].start_ms);
            (hi >= lo + min_ms).then_some((lo, hi))
        })
        .collect()
}

/// Retry and gap windows are cut into parts no longer than this (whisper's chunk length).
const MAX_RETRY_PART_MS: u64 = 30_000;

/// Audio kept before the first voiced frame of a recognition window.
const LEAD_IN_MS: u64 = 1_000;

/// Line confidence below which a line is re-recognized in the second pass.
const RETRY_BELOW: f32 = 0.5;

/// Runs of consecutive lines whose confidence (character-weighted, unmatched words count as 0)
/// is below [`RETRY_BELOW`].
fn weak_line_runs(
    lyrics: &Lyrics,
    words: &Words,
    matched: &[Option<WordTime>],
) -> Vec<std::ops::Range<usize>> {
    let weak: Vec<bool> = (0..lyrics.lines.len())
        .map(|li| {
            let r = words.range_of_lines(li..li + 1);
            let total: usize = r.clone().map(|i| text::weight(&words.text[i])).sum();
            let score: f32 = r
                .filter_map(|i| {
                    matched[i].map(|t| t.confidence * text::weight(&words.text[i]) as f32)
                })
                .sum();
            total > 0 && score < RETRY_BELOW * total as f32
        })
        .collect();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < weak.len() {
        if weak[i] {
            let s = i;
            while i < weak.len() && weak[i] {
                i += 1;
            }
            runs.push(s..i);
        } else {
            i += 1;
        }
    }
    runs
}

/// Build the timeline from recognized tokens in a single pass. Pure function: no model or audio
/// decoding needed.
pub fn build_timeline(
    lyrics: &Lyrics,
    tokens: &[RecToken],
    vad: &Vad,
    audio: AudioInfo,
    engine: EngineInfo,
    language: Option<String>,
    opts: &AlignOptions,
) -> Result<Timeline> {
    let words = Words::new(lyrics);
    if words.text.is_empty() {
        return Err(Error::Lyrics("lyrics contain no words".into()));
    }
    let matched = words.match_tokens(tokens, 0..words.text.len());
    assemble(
        lyrics,
        &words,
        matched,
        &[],
        vad,
        None,
        audio,
        engine,
        language,
        opts,
    )
}

#[allow(clippy::too_many_arguments)]
fn assemble(
    lyrics: &Lyrics,
    w: &Words,
    matched: Vec<Option<WordTime>>,
    aligned: &[Option<WordTime>],
    vad: &Vad,
    voice: Option<&VoiceLevel>,
    audio: AudioInfo,
    engine: EngineInfo,
    language: Option<String>,
    opts: &AlignOptions,
) -> Result<Timeline> {
    let duration = audio.duration_ms;
    let (words, line_of, starts_line) = (&w.text, &w.line_of, &w.starts_line);
    if matched.iter().all(Option::is_none) {
        return Err(Error::Align(
            "no recognized text matched the lyrics (wrong language, instrumental track, or lyrics for another song?)".into(),
        ));
    }
    let mut times = align::fill_gaps(words, starts_line, &matched, vad, duration);
    align::tidy(&mut times, vad, duration);
    if opts.vocals_only {
        snap_line_starts(&mut times, starts_line, vad);
    }
    let from_aligner = take_aligned(&mut times, aligned, line_of);
    if from_aligner.contains(&true) {
        align::tidy(&mut times, vad, duration);
    }
    if let Some(voice) = voice {
        place_lines(&mut times, starts_line, &from_aligner, voice, duration);
    }
    // Sung words run into each other: within a line, close small gaps so each word lasts until
    // the next one starts (what karaoke highlighting expects).
    for i in 0..times.len().saturating_sub(1) {
        if line_of[i] == line_of[i + 1] {
            let next = times[i + 1].start_ms;
            if next > times[i].end_ms && next - times[i].end_ms <= LEGATO_GAP_MS {
                times[i].end_ms = next;
            }
        }
    }

    let mut lines: Vec<Line> = Vec::with_capacity(lyrics.lines.len());
    let mut wi = 0;
    for (li, src) in lyrics.lines.iter().enumerate() {
        let mut out_words = Vec::new();
        let (mut conf_sum, mut conf_w) = (0.0f32, 0usize);
        while wi < words.len() && line_of[wi] == li {
            let t: WordTime = times[wi];
            let wt = text::weight(&words[wi]);
            conf_sum += t.confidence * wt as f32;
            conf_w += wt;
            let syllables = if opts.level == Level::Syllable {
                split_syllables(&words[wi], t.start_ms, t.end_ms)
            } else {
                Vec::new()
            };
            out_words.push(Word {
                text: words[wi].clone(),
                start_ms: t.start_ms,
                end_ms: t.end_ms,
                confidence: round2(t.confidence),
                syllables,
            });
            wi += 1;
        }
        let (start, end) = match (out_words.first(), out_words.last()) {
            (Some(f), Some(l)) => (f.start_ms, l.end_ms),
            _ => (0, 0),
        };
        lines.push(Line {
            text: src.text.clone(),
            start_ms: start,
            end_ms: end,
            confidence: round2(if conf_w == 0 {
                0.0
            } else {
                conf_sum / conf_w as f32
            }),
            singer: src.singer.clone(),
            backing: src.backing.clone(),
            stanza: src.stanza,
            words: out_words,
        });
    }
    // A short pause belongs to the line before it, so lines do not flicker off and on. Before a
    // longer one the line ends with the voice, or briefly after its last word when there is no
    // stem to hear the end on.
    for i in 0..lines.len() {
        let next = lines.get(i + 1).map_or(duration, |l| l.start_ms);
        let last = i + 1 == lines.len();
        let l = &mut lines[i];
        if !last && next > l.end_ms && next - l.end_ms <= LINE_GAP_MS {
            l.end_ms = next;
        } else if voice.is_none() {
            l.end_ms = (l.end_ms + TAIL_MS)
                .min(next.max(l.end_ms))
                .min(duration.max(l.end_ms));
        }
    }

    let mut tl = Timeline {
        version: SCHEMA_VERSION,
        audio,
        language,
        engine,
        meta: lyrics.meta.clone(),
        lines,
    };
    if opts.level == Level::Line {
        tl.truncate_to(Level::Line);
    }
    tl.apply_offset(VOICE_START_SHIFT_MS + opts.offset_ms);
    Ok(tl)
}

/// Pauses between lines up to this length are closed.
const LINE_GAP_MS: u64 = 2_000;
/// How long a line stays after its last word when its end cannot be heard.
const TAIL_MS: u64 = 300;

/// Added to every timestamp so lines start when the voice does: recognizer onsets (after the DTW
/// correction) and energy onsets both land on the breath before a phrase (docs/HISTORY.md, "Voice
/// start calibration" and "Line timing on the vocal stem"). `offset_ms = -170` restores the
/// earlier, subtitle-style lead-in.
pub const VOICE_START_SHIFT_MS: i64 = 170;

/// Use the forced aligner's times for every line where they can be trusted, and tell for which
/// words that was. It knows the text, so it is the more precise one; but it has to put every line
/// somewhere, also lines that are not sung. So when it doubts the start of the line or is far from
/// the recognizer, the recognizer wins if it heard the line well. Confidences stay the recognizer's: a line it did not hear is still worth a check.
fn take_aligned(
    times: &mut [WordTime],
    aligned: &[Option<WordTime>],
    line_of: &[usize],
) -> Vec<bool> {
    let mut taken = vec![false; times.len()];
    if aligned.len() != times.len() {
        return taken;
    }
    let mut a = 0;
    while a < times.len() {
        let b = a + line_of[a..].partition_point(|&l| l == line_of[a]);
        if let Some(words) = aligned[a..b].iter().copied().collect::<Option<Vec<_>>>() {
            let shift = (VOICE_START_SHIFT_MS + ALIGNER_LATE_MS) as u64;
            let apart =
                (times[a].start_ms + VOICE_START_SHIFT_MS as u64).abs_diff(words[0].start_ms);
            let sure = times[a..b].iter().map(|t| t.confidence).sum::<f32>() / (b - a) as f32;
            let trusted = words[0].confidence > 0.0 && apart <= TRUST_ALIGNER_MS;
            if trusted || sure < RETRY_BELOW {
                // A last word can land behind an instrumental break, on the start of the next
                // phrase. From there on the recognizer's times stay.
                let stray = (1..words.len()).find(|&k| {
                    words[k].start_ms > words[k - 1].start_ms + STRAY_WORD_MS
                        && (times[a + k].start_ms + VOICE_START_SHIFT_MS as u64)
                            .abs_diff(words[k].start_ms)
                            > TRUST_ALIGNER_MS
                });
                let keep = stray.unwrap_or(words.len());
                for (t, w) in times[a..b].iter_mut().zip(words).take(keep) {
                    t.start_ms = w.start_ms.saturating_sub(shift);
                    t.end_ms = w.end_ms.saturating_sub(shift);
                }
                taken[a..b].fill(true);
            }
        }
        a = b;
    }
    taken
}

/// How much later than the voice the forced aligner hears a syllable.
const ALIGNER_LATE_MS: i64 = 30;
/// Words of one line further apart than this may have a break between them.
const STRAY_WORD_MS: u64 = 3_000;
/// Up to this distance from the recognizer the aligner is trusted.
const TRUST_ALIGNER_MS: u64 = 1_000;

/// Move each line's first word to the syllable onset heard near it, and its last word's end to
/// where the voice stops. Works on times before [`VOICE_START_SHIFT_MS`] is added.
fn place_lines(
    times: &mut [WordTime],
    starts_line: &[bool],
    from_aligner: &[bool],
    voice: &VoiceLevel,
    duration: u64,
) {
    const SHIFT: u64 = VOICE_START_SHIFT_MS as u64;
    let n = times.len();
    for i in (0..n).filter(|&i| starts_line[i]) {
        // Stay between the start of the word before and the start of the word after.
        let from = i
            .checked_sub(1)
            .map_or(0, |p| times[p].start_ms + align::MIN_WORD_MS);
        let to = times
            .get(i + 1)
            .map_or(duration, |t| t.start_ms)
            .saturating_sub(align::MIN_WORD_MS);
        if from >= to {
            continue;
        }
        let expected = times[i].start_ms + SHIFT;
        let prior = if from_aligner[i] {
            Prior::ALIGNED
        } else {
            Prior::RECOGNIZED
        };
        let Some(onset) = voice.onset_near(expected, from + SHIFT, to + SHIFT, prior) else {
            continue;
        };
        let start = onset.saturating_sub(SHIFT);
        times[i].start_ms = start;
        times[i].end_ms = times[i].end_ms.max(start + align::MIN_WORD_MS);
        if i > 0 {
            times[i - 1].end_ms = times[i - 1].end_ms.min(start);
        }
    }
    for i in (0..n).filter(|&i| i + 1 == n || starts_line[i + 1]) {
        let next = times.get(i + 1).map_or(duration, |t| t.start_ms);
        if let Some(end) = voice.end_after(times[i].start_ms + SHIFT, next + SHIFT) {
            let least = (times[i].start_ms + align::MIN_WORD_MS).min(next);
            times[i].end_ms = end.saturating_sub(SHIFT).clamp(least, next.max(least));
        }
    }
}

/// On an isolated vocal stem, a voice onset (silence → voice) shortly before or at a line's
/// first word is a more precise start than the recognizer's, which tends to be late. Only
/// onsets preceded by real silence count, so this never fires inside continuous singing.
fn snap_line_starts(times: &mut [WordTime], starts_line: &[bool], vad: &Vad) {
    for i in 0..times.len() {
        if !starts_line[i] {
            continue;
        }
        let t = times[i];
        let from = t.start_ms.saturating_sub(SNAP_BACK_MS);
        let floor = if i > 0 { times[i - 1].start_ms } else { 0 };
        let Some(onset) = vad.last_onset(from.max(floor + 1), t.start_ms + SNAP_FWD_MS) else {
            continue;
        };
        if onset >= t.end_ms || onset == t.start_ms {
            continue;
        }
        times[i].start_ms = onset;
        if i > 0 && times[i - 1].end_ms > onset {
            times[i - 1].end_ms = onset;
        }
    }
}

/// How far before a line's first word to look for a voice onset.
const SNAP_BACK_MS: u64 = 1_000;
/// How far after it.
const SNAP_FWD_MS: u64 = 200;

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

/// Split a word span over its syllables, weighted by normalized character count.
fn split_syllables(word: &str, start: u64, end: u64) -> Vec<Syllable> {
    let syl = text::syllables(word);
    if syl.len() <= 1 {
        return Vec::new();
    }
    let weights: Vec<u64> = syl.iter().map(|s| text::weight(s) as u64).collect();
    let total: u64 = weights.iter().sum::<u64>().max(1);
    let span = end.saturating_sub(start);
    let mut acc = 0u64;
    syl.into_iter()
        .zip(weights)
        .map(|(text, w)| {
            let s = start + span * acc / total;
            acc += w;
            let e = start + span * acc / total;
            Syllable {
                text,
                start_ms: s,
                end_ms: e,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{parse, LyricsFormat, ParseOptions};

    fn tok(text: &str, s: u64, e: u64) -> RecToken {
        RecToken {
            text: text.into(),
            start_ms: s,
            end_ms: e,
            prob: 0.9,
        }
    }

    fn engine(level: Level) -> EngineInfo {
        EngineInfo {
            backend: "test".into(),
            model: None,
            separation: false,
            level,
            lyricq: VERSION.into(),
        }
    }

    fn audio() -> AudioInfo {
        AudioInfo {
            file: "a.wav".into(),
            duration_ms: 20_000,
        }
    }

    #[test]
    fn builds_lines_words_and_syllables() {
        let lyrics = parse(
            "너를 처음\n만난 날\n",
            LyricsFormat::Txt,
            ParseOptions::default(),
        );
        let toks = [
            tok("너를", 1000, 1500),
            tok(" 처음", 1600, 2200),
            tok(" 만난", 5000, 5500),
            tok(" 날", 5600, 6000),
        ];
        let opts = AlignOptions {
            level: Level::Syllable,
            ..Default::default()
        };
        let vad = Vad::all_voiced(20_000);
        let tl = build_timeline(
            &lyrics,
            &toks,
            &vad,
            audio(),
            engine(Level::Syllable),
            Some("ko".into()),
            &opts,
        )
        .unwrap();
        assert_eq!(tl.lines.len(), 2);
        // Token times plus VOICE_START_SHIFT_MS (and the 300 ms tail for the line end).
        assert_eq!(tl.lines[0].start_ms, 1170);
        assert_eq!(tl.lines[0].end_ms, 2670);
        assert_eq!(tl.lines[1].start_ms, 5170);
        assert_eq!(tl.lines[0].words[0].syllables.len(), 2);
        assert_eq!(tl.lines[0].words[0].syllables[0].start_ms, 1170);
        assert!(tl.lines[0].confidence > 0.8);
        assert_eq!(tl.level(), Level::Syllable);
    }

    #[test]
    fn line_level_drops_words_and_applies_offset() {
        let lyrics = parse("hello world\n", LyricsFormat::Txt, ParseOptions::default());
        let toks = [tok(" hello", 1000, 1400), tok(" world", 1500, 2000)];
        let opts = AlignOptions {
            offset_ms: -VOICE_START_SHIFT_MS,
            ..Default::default()
        };
        let tl = build_timeline(
            &lyrics,
            &toks,
            &Vad::all_voiced(20_000),
            audio(),
            engine(Level::Line),
            None,
            &opts,
        )
        .unwrap();
        assert!(tl.lines[0].words.is_empty());
        assert_eq!(tl.lines[0].start_ms, 1000); // the shift and the offset cancel out
    }

    #[test]
    fn short_pauses_between_lines_are_closed() {
        let lyrics = parse("hello\nworld\n", LyricsFormat::Txt, ParseOptions::default());
        let line_end = |second: u64| {
            let toks = [
                tok(" hello", 1000, 1400),
                tok(" world", second, second + 400),
            ];
            let tl = build_timeline(
                &lyrics,
                &toks,
                &Vad::all_voiced(20_000),
                audio(),
                engine(Level::Line),
                None,
                &AlignOptions::default(),
            )
            .unwrap();
            (tl.lines[0].end_ms, tl.lines[1].start_ms)
        };
        let (end, next) = line_end(3000);
        assert_eq!(end, next);
        let (end, next) = line_end(9000);
        assert!(end < next, "{end} {next}");
    }

    #[test]
    fn lines_are_placed_on_the_voice() {
        // Voice at 1.0-2.0 s and 4.0-5.0 s; the recognizer is 150 ms late on both lines and ends
        // the last word of each one early.
        let samples: Vec<f32> = (0..8000)
            .map(|i| match i {
                1000..=1999 | 4000..=4999 => 0.5,
                _ => 0.0,
            })
            .collect();
        let voice = VoiceLevel::new(&samples, 1000);
        let shift = VOICE_START_SHIFT_MS as u64;
        let word = |s: u64, e: u64| WordTime {
            start_ms: s - shift,
            end_ms: e - shift,
            confidence: 1.0,
        };
        let mut times = [word(1150, 1400), word(1500, 1700), word(4150, 4400)];
        place_lines(&mut times, &[true, false, true], &[false; 3], &voice, 8000);
        let near = |got: u64, want: u64| (got + shift).abs_diff(want) <= 50;
        assert!(near(times[0].start_ms, 1000), "{times:?}");
        assert_eq!(times[1].start_ms, 1500 - shift); // only line starts move
        assert!(near(times[1].end_ms, 2000), "{times:?}");
        assert!(near(times[2].start_ms, 4000), "{times:?}");
        assert!(near(times[2].end_ms, 5000), "{times:?}");
    }

    #[test]
    fn aligner_times_are_used_where_they_can_be_trusted() {
        let at = |s: u64, confidence: f32| WordTime {
            start_ms: s,
            end_ms: s + 300,
            confidence,
        };
        let late = (VOICE_START_SHIFT_MS + ALIGNER_LATE_MS) as u64;
        // Near the recognizer; far from a sure one; far from an unsure one; doubtful; incomplete.
        let heard = [
            at(1_000, 0.9),
            at(5_000, 0.9),
            at(9_000, 0.1),
            at(20_000, 0.9),
            at(30_000, 0.9),
            at(31_000, 0.9),
        ];
        let aligned = [
            Some(at(700, 1.0)),
            Some(at(8_000, 1.0)),
            Some(at(12_000, 1.0)),
            Some(at(20_100, 0.0)),
            Some(at(30_100, 1.0)),
            None,
        ];
        let mut times = heard;
        let taken = take_aligned(&mut times, &aligned, &[0, 1, 2, 3, 4, 4]);
        assert_eq!(taken, [true, false, true, false, false, false]);
        assert_eq!(times[0].start_ms, 700 - late);
        assert_eq!(times[2].start_ms, 12_000 - late);
        assert_eq!(times[0].confidence, 0.9);
        assert_eq!((times[1], times[3]), (heard[1], heard[3]));
        // The last word landed behind a break: only the words before it are taken.
        let mut times = [at(1_000, 0.9), at(1_500, 0.9)];
        let aligned = [Some(at(900, 1.0)), Some(at(24_000, 1.0))];
        assert_eq!(take_aligned(&mut times, &aligned, &[0, 0]), [true, true]);
        assert_eq!((times[0].start_ms, times[1].start_ms), (900 - late, 1_500));
        // A held word that the recognizer also heard late stays.
        let mut times = [at(1_000, 0.9), at(5_000, 0.9)];
        let aligned = [Some(at(900, 1.0)), Some(at(5_100, 1.0))];
        take_aligned(&mut times, &aligned, &[0, 0]);
        assert_eq!(times[1].start_ms, 5_100 - late);
        // No aligner.
        let mut times = heard;
        assert_eq!(
            take_aligned(&mut times, &[], &[0, 1, 2, 3, 4, 4]),
            [false; 6]
        );
        assert_eq!(times, heard);
    }

    #[test]
    fn nothing_matched_is_an_error() {
        let lyrics = parse("hello world\n", LyricsFormat::Txt, ParseOptions::default());
        let toks = [tok("zzz", 0, 100)];
        let r = build_timeline(
            &lyrics,
            &toks,
            &Vad::all_voiced(1000),
            audio(),
            engine(Level::Line),
            None,
            &AlignOptions::default(),
        );
        assert!(r.is_err());
    }

    #[test]
    fn interior_token_gaps() {
        let toks = vec![tok("a", 0, 500), tok("b", 600, 900), tok("c", 6_000, 6_500)];
        assert_eq!(token_gaps(&toks, 4_000), vec![(900, 6_000)]);
        assert!(token_gaps(&toks[..2], 4_000).is_empty());
    }

    #[test]
    fn language_and_prompt() {
        let lyrics = parse(
            "너를 처음 만난 날\n",
            LyricsFormat::Txt,
            ParseOptions::default(),
        );
        assert_eq!(
            resolve_language(&AlignOptions::default(), &lyrics).as_deref(),
            Some("ko")
        );
        let en = AlignOptions {
            language: Some("EN".into()),
            ..Default::default()
        };
        assert_eq!(resolve_language(&en, &lyrics).as_deref(), Some("en"));
        assert_eq!(prompt_text(&lyrics), "너를 처음 만난 날");
    }
}

//! Whisper (whisper.cpp via `whisper-rs`) recognizer with DTW token timestamps.
use super::{ProgressFn, RecToken, Recognizer};
use crate::error::{Error, Result};
use std::path::Path;
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters,
};

pub struct WhisperRecognizer {
    ctx: WhisperContext,
    model_name: String,
    threads: i32,
    /// Token onset source: DTW timestamps (default) or whisper's own `t0`.
    pub onset: Onset,
    /// Added to DTW onsets. DTW timestamps lag the sung onset; see [`DTW_ONSET_BIAS_MS`].
    pub dtw_bias_ms: i64,
    /// Do not condition each 30 s window on the previous window's text. Prevents repetition
    /// loops where whisper keeps "hearing" an earlier chorus for the rest of the song.
    pub no_context: bool,
}

/// Correction applied to DTW onsets. Measured in M0 (docs/HISTORY.md): DTW onsets were a
/// consistent ~0.45 s late on sung lines; -400 ms is a deliberately conservative correction.
pub const DTW_ONSET_BIAS_MS: i64 = -400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Onset {
    #[default]
    Dtw,
    T0,
}

/// DTW alignment-head preset for a model name from the registry.
fn dtw_preset(model_name: &str) -> Option<DtwModelPreset> {
    let base = model_name.trim_end_matches("-f16");
    Some(match base {
        "tiny" => DtwModelPreset::Tiny,
        "base" => DtwModelPreset::Base,
        "small" => DtwModelPreset::Small,
        "medium" => DtwModelPreset::Medium,
        "large-v3-turbo" => DtwModelPreset::LargeV3Turbo,
        _ => return None,
    })
}

impl WhisperRecognizer {
    /// Load a ggml model. `model_name` selects the DTW preset (unknown names disable DTW and fall
    /// back to whisper's own token timestamps). `use_gpu` only has an effect in GPU builds
    /// (`metal` feature); otherwise the CPU is used.
    pub fn load(path: &Path, model_name: &str, use_gpu: bool) -> Result<Self> {
        whisper_rs::install_logging_hooks();
        let dtw_parameters = match dtw_preset(model_name) {
            Some(preset) => DtwParameters {
                mode: DtwMode::ModelPreset {
                    model_preset: preset,
                },
                ..Default::default()
            },
            None => DtwParameters::default(),
        };
        let params = WhisperContextParameters {
            use_gpu,
            dtw_parameters,
            ..Default::default()
        };
        let ctx = WhisperContext::new_with_params(path, params)
            .map_err(|e| Error::Model(format!("cannot load {}: {e}", path.display())))?;
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(8) as i32)
            .unwrap_or(4);
        Ok(Self {
            ctx,
            model_name: model_name.to_string(),
            threads,
            onset: Onset::default(),
            dtw_bias_ms: DTW_ONSET_BIAS_MS,
            no_context: true,
        })
    }
}

/// A raw token: bytes may be part of a multi-byte UTF-8 character.
struct RawToken {
    bytes: Vec<u8>,
    onset_cs: i64,
    t1_cs: i64,
    prob: f32,
}

impl Recognizer for WhisperRecognizer {
    fn backend(&self) -> &str {
        "whisper"
    }

    fn model(&self) -> Option<String> {
        Some(self.model_name.clone())
    }

    fn recognize(
        &mut self,
        samples: &[f32],
        language: Option<&str>,
        prompt: &str,
        progress: ProgressFn,
    ) -> Result<Vec<RecToken>> {
        let mut state = self
            .ctx
            .create_state()
            .map_err(|e| Error::Align(format!("whisper state: {e}")))?;
        let mut fp = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        fp.set_n_threads(self.threads);
        fp.set_language(Some(language.unwrap_or("auto")));
        fp.set_token_timestamps(true);
        fp.set_print_progress(false);
        fp.set_print_realtime(false);
        fp.set_print_special(false);
        fp.set_print_timestamps(false);
        fp.set_suppress_blank(true);
        fp.set_suppress_nst(true);
        // A window of at most 30 s is decoded as one segment. Otherwise whisper.cpp can emit a
        // segment shorter than its DTW median filter (7 frames) and abort the whole process
        // (`filter_width < a->ne[2]` in `median_filter`); seen on short prompted retries.
        // Callers split longer retry windows (see `pipeline`).
        if samples.len() <= SINGLE_SEGMENT_MAX_SAMPLES {
            fp.set_single_segment(true);
        }
        fp.set_temperature(0.0);
        fp.set_no_context(self.no_context);
        if !prompt.is_empty() {
            fp.set_initial_prompt(prompt);
        }
        let cb = progress.clone();
        fp.set_progress_callback_safe(move |p: i32| cb(p as f32));

        progress(0.0);
        state
            .full(fp, samples)
            .map_err(|e| Error::Align(format!("whisper: {e}")))?;
        progress(100.0);

        let eot = self.ctx.token_eot();
        let mut raw: Vec<RawToken> = Vec::new();
        let raw_debug = std::env::var_os("LYRICQ_DEBUG_RAW").is_some();
        for seg in state.as_iter() {
            if raw_debug {
                eprintln!("SEG {} {}", seg.start_timestamp(), seg.end_timestamp());
            }
            for k in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(k) else {
                    continue;
                };
                if tok.token_id() >= eot {
                    continue; // special / timestamp tokens
                }
                let data = tok.token_data();
                let bytes = tok.to_bytes().map(|b| b.to_vec()).unwrap_or_default();
                if bytes.is_empty() {
                    continue;
                }
                if raw_debug {
                    eprintln!(
                        "TOK {} {} {} {:.2} {:?}",
                        data.t0,
                        data.t1,
                        data.t_dtw,
                        data.p,
                        String::from_utf8_lossy(&bytes)
                    );
                }
                // Timestamps are in centiseconds.
                let onset = if self.onset == Onset::Dtw && data.t_dtw >= 0 {
                    (data.t_dtw + self.dtw_bias_ms / 10).max(0)
                } else {
                    data.t0
                };
                raw.push(RawToken {
                    bytes,
                    onset_cs: onset,
                    t1_cs: data.t1,
                    prob: data.p,
                });
            }
        }
        Ok(merge_tokens(raw))
    }
}

/// Windows up to whisper's 30 s chunk are decoded as a single segment.
const SINGLE_SEGMENT_MAX_SAMPLES: usize = 30 * 16_000;

/// Longest time a single token may last; bounds the gap before the next token.
const MAX_TOKEN_MS: u64 = 2_000;

/// Turn byte tokens into text tokens (joining split UTF-8 sequences) and compute end times.
fn merge_tokens(raw: Vec<RawToken>) -> Vec<RecToken> {
    // Join tokens until the accumulated bytes form valid UTF-8.
    let mut merged: Vec<(String, u64, u64, f32)> = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut p_onset = 0u64;
    let mut p_t1: u64;
    let mut p_prob = 1.0f32;
    for t in raw {
        if pending.is_empty() {
            p_onset = (t.onset_cs.max(0) as u64) * 10;
            p_prob = t.prob;
        } else {
            p_prob = p_prob.min(t.prob);
        }
        p_t1 = (t.t1_cs.max(0) as u64) * 10;
        pending.extend_from_slice(&t.bytes);
        if let Ok(s) = std::str::from_utf8(&pending) {
            merged.push((s.to_string(), p_onset, p_t1, p_prob));
            pending.clear();
        } else if pending.len() > 16 {
            // Give up on a broken sequence.
            let s = String::from_utf8_lossy(&pending).into_owned();
            merged.push((s, p_onset, p_t1, p_prob));
            pending.clear();
        }
    }
    let n = merged.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (ref text, onset, t1, prob) = merged[i];
        let next = merged.get(i + 1).map(|m| m.1);
        let mut end = t1.max(onset + 50).min(onset + MAX_TOKEN_MS);
        if let Some(nx) = next {
            if nx >= onset {
                end = end.min(nx.max(onset));
            }
        }
        out.push(RecToken {
            text: text.clone(),
            start_ms: onset,
            end_ms: end,
            prob: prob.clamp(0.0, 1.0),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_split_utf8_and_bounds_ends() {
        let ga = "가".as_bytes(); // 3 bytes
        let raw = vec![
            RawToken {
                bytes: ga[..2].to_vec(),
                onset_cs: 100,
                t1_cs: 110,
                prob: 0.9,
            },
            RawToken {
                bytes: ga[2..].to_vec(),
                onset_cs: 105,
                t1_cs: 120,
                prob: 0.8,
            },
            RawToken {
                bytes: b" hi".to_vec(),
                onset_cs: 900,
                t1_cs: 950,
                prob: 1.0,
            },
        ];
        let t = merge_tokens(raw);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].text, "가");
        assert_eq!(t[0].start_ms, 1000);
        assert_eq!(t[0].end_ms, 1200);
        assert!((t[0].prob - 0.8).abs() < 1e-6);
        assert_eq!(t[1].start_ms, 9000);
        assert_eq!(t[1].end_ms, 9500);
    }

    #[test]
    fn presets() {
        assert!(dtw_preset("small").is_some());
        assert!(dtw_preset("large-v3-turbo-f16").is_some());
        assert!(dtw_preset("custom").is_none());
    }
}

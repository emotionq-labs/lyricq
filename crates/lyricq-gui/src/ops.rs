//! GUI operations without Tauri types, so they can be tested directly.
use lyricq_core::align::ctc::CtcAligner;
use lyricq_core::align::whisper::WhisperRecognizer;
use lyricq_core::align::ForcedAligner;
use lyricq_core::formats::{self, Format, WriteOptions};
use lyricq_core::lyrics::{self, ParseOptions};
use lyricq_core::models::{self, ModelInfo, Preset};
use lyricq_core::pipeline::{self, AlignOptions, Stage, StageProgress};
use lyricq_core::{audio, Level, Timeline};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub const AUDIO_EXTS: [&str; 9] = [
    "wav", "flac", "mp3", "m4a", "aac", "ogg", "opus", "aif", "aiff",
];
pub const LYRICS_EXTS: [&str; 4] = ["txt", "md", "markdown", "lrc"];

/// True when this build can run recognition on the GPU (`--features metal`).
pub const GPU_BUILD: bool = cfg!(feature = "metal");

#[derive(Serialize)]
pub struct PresetInfo {
    pub name: &'static str,
    pub model: &'static str,
    pub separate: bool,
    /// Every model the preset needs is installed.
    pub installed: bool,
    /// Megabytes still to download before the first run.
    pub download_mb: u64,
}

#[derive(Serialize)]
pub struct Capabilities {
    pub version: &'static str,
    pub gpu_build: bool,
    pub presets: Vec<PresetInfo>,
    pub formats: Vec<&'static str>,
    pub audio_exts: Vec<&'static str>,
    pub lyrics_exts: Vec<&'static str>,
}

fn preset_models(p: Preset) -> Vec<&'static ModelInfo> {
    vec![
        models::find(p.model_name()).expect("preset model is registered"),
        models::find(models::SEPARATION_MODEL).expect("separation model is registered"),
        models::find(models::ALIGNMENT_MODEL).expect("alignment model is registered"),
    ]
}

pub fn capabilities() -> Capabilities {
    let presets = [Preset::Fast, Preset::Accurate]
        .into_iter()
        .map(|p| {
            let need = preset_models(p);
            let missing: u64 = need
                .iter()
                .filter(|m| !m.is_installed())
                .map(|m| m.size)
                .sum();
            PresetInfo {
                name: preset_name(p),
                model: p.model_name(),
                separate: !p.recognize_mix(),
                installed: missing == 0,
                download_mb: missing.div_ceil(1_000_000),
            }
        })
        .collect();
    Capabilities {
        version: lyricq_core::VERSION,
        gpu_build: GPU_BUILD,
        presets,
        formats: Format::ALL.iter().map(|f| f.name()).collect(),
        audio_exts: AUDIO_EXTS.to_vec(),
        lyrics_exts: LYRICS_EXTS.to_vec(),
    }
}

fn preset_name(p: Preset) -> &'static str {
    match p {
        Preset::Fast => "fast",
        Preset::Accurate => "accurate",
    }
}

fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn is_audio(p: &Path) -> bool {
    has_ext(p, &AUDIO_EXTS)
}

pub fn is_lyrics(p: &Path) -> bool {
    has_ext(p, &LYRICS_EXTS)
}

/// A lyrics file next to `audio` with the same stem (.txt first, then .md, .markdown, .lrc).
pub fn sibling_lyrics(audio: &Path) -> Option<PathBuf> {
    let stem = audio.file_stem()?;
    LYRICS_EXTS.iter().find_map(|ext| {
        let p = audio.with_file_name(stem).with_extension(ext);
        p.is_file().then_some(p)
    })
}

/// Default output folder: `lyrics/` next to the audio, like the CLI.
pub fn default_out_dir(audio: &Path) -> PathBuf {
    audio.parent().unwrap_or(Path::new(".")).join("lyrics")
}

pub fn stem_of(audio: &Path) -> String {
    audio
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lyrics".into())
}

/// Min/max envelope of the audio for drawing a waveform.
#[derive(Serialize)]
pub struct Peaks {
    pub duration_ms: u64,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

pub fn peaks(path: &Path, buckets: usize) -> Result<Peaks> {
    let mono = audio::read_mono(path).map_err(err)?;
    Ok(envelope(
        &mono.samples,
        mono.sample_rate,
        buckets.clamp(1, 200_000),
    ))
}

/// The decoded song for playback: `u32` sample rate, `u32` frames, then the left and right channels as
/// `i16`, all little endian. Same decoder as the waveform and the aligner, so the times agree.
pub fn pcm(path: &Path) -> Result<Vec<u8>> {
    let audio = audio::read_audio(path).map_err(err)?.to_stereo();
    let frames = u32::try_from(audio.frames()).map_err(err)?;
    let mut out = Vec::with_capacity(8 + audio.frames() * 4);
    out.extend(audio.sample_rate.to_le_bytes());
    out.extend(frames.to_le_bytes());
    for &s in audio.channels.iter().flatten() {
        out.extend(((s * 32768.0) as i16).to_le_bytes()); // `as` saturates
    }
    Ok(out)
}

fn envelope(samples: &[f32], sample_rate: u32, buckets: usize) -> Peaks {
    let duration_ms = samples.len() as u64 * 1000 / sample_rate.max(1) as u64;
    let mut min = vec![0.0f32; buckets];
    let mut max = vec![0.0f32; buckets];
    if !samples.is_empty() {
        for (b, (lo, hi)) in min.iter_mut().zip(max.iter_mut()).enumerate() {
            let a = b * samples.len() / buckets;
            let z = ((b + 1) * samples.len() / buckets)
                .max(a + 1)
                .min(samples.len());
            for &s in &samples[a..z] {
                *lo = lo.min(s);
                *hi = hi.max(s);
            }
        }
    }
    Peaks {
        duration_ms,
        min,
        max,
    }
}

/// Progress reported to the frontend.
#[derive(Serialize, Clone)]
pub struct Progress {
    /// download, decode, separate, recognize, align
    pub stage: &'static str,
    pub pct: f32,
    pub detail: String,
}

#[derive(Deserialize)]
pub struct AlignRequest {
    pub audio: PathBuf,
    pub lyrics: PathBuf,
    pub preset: String,
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub parts: bool,
    #[serde(default = "default_level")]
    pub level: String,
    #[serde(default)]
    pub language: Option<String>,
}

fn default_level() -> String {
    "syllable".into()
}

/// Progress sink; the Tauri layer emits each value as an event.
pub type Report = Arc<dyn Fn(Progress) + Send + Sync>;

/// Loaded models, kept between runs so a second alignment does not reload them.
#[derive(Default)]
pub struct Engine {
    recognizer: Option<(String, bool, WhisperRecognizer)>,
    separator: Option<lyricq_core::separate::Separator>,
    aligner: Option<CtcAligner>,
}

fn ensure_model(info: &ModelInfo, report: &dyn Fn(Progress)) -> Result<PathBuf> {
    match models::installed_path(info) {
        Ok(p) => Ok(p),
        Err(lyricq_core::Error::ModelMissing(_)) => {
            let label = format!("{} ({} MB)", info.name, info.size.div_ceil(1_000_000));
            models::download(info, &mut |done, total| {
                let total = if total > 0 { total } else { info.size };
                report(Progress {
                    stage: "download",
                    pct: done as f32 * 100.0 / total.max(1) as f32,
                    detail: label.clone(),
                });
            })
            .map_err(err)
        }
        Err(e) => Err(err(e)),
    }
}

impl Engine {
    pub fn align(&mut self, req: &AlignRequest, report: Report) -> Result<Timeline> {
        let preset =
            Preset::parse(&req.preset).ok_or_else(|| format!("unknown preset `{}`", req.preset))?;
        let level =
            Level::parse(&req.level).ok_or_else(|| format!("unknown level `{}`", req.level))?;
        let lyrics = lyrics::read(&req.lyrics, ParseOptions { parts: req.parts }).map_err(err)?;
        if !lyrics.skipped.is_empty() {
            report(Progress {
                stage: "skipped",
                pct: 0.0,
                detail: lyrics.skipped.join(" "),
            });
        }
        let gpu = req.gpu && GPU_BUILD;

        let info = models::find_or_err(preset.model_name()).map_err(err)?;
        let model_path = ensure_model(info, &*report)?;
        if self.separator.is_none() {
            let sinfo = models::find_or_err(models::SEPARATION_MODEL).map_err(err)?;
            let spath = ensure_model(sinfo, &*report)?;
            self.separator = Some(lyricq_core::separate::Separator::load(&spath).map_err(err)?);
        }
        if self.aligner.is_none() {
            let ainfo = models::find_or_err(models::ALIGNMENT_MODEL).map_err(err)?;
            let apath = ensure_model(ainfo, &*report)?;
            self.aligner = Some(CtcAligner::load(&apath).map_err(err)?);
        }
        let reload = !matches!(&self.recognizer, Some((n, g, _)) if n == info.name && *g == gpu);
        if reload {
            report(Progress {
                stage: "decode",
                pct: 0.0,
                detail: format!("loading {}", info.name),
            });
            self.recognizer = None;
            let rec = WhisperRecognizer::load(&model_path, info.name, gpu).map_err(err)?;
            self.recognizer = Some((info.name.to_string(), gpu, rec));
        }
        let (_, _, rec) = self.recognizer.as_mut().expect("loaded above");
        let separator = self
            .separator
            .as_ref()
            .map(|s| s as &dyn pipeline::VocalSeparator);
        let aligner = self.aligner.as_ref().map(|a| a as &dyn ForcedAligner);
        let opts = AlignOptions {
            language: req.language.clone().or_else(|| Some("auto".into())),
            level,
            recognize_mix: preset.recognize_mix(),
            ..Default::default()
        };
        let r = report.clone();
        let progress: StageProgress = Arc::new(move |stage: Stage, pct: f32| {
            r(Progress {
                stage: match stage {
                    Stage::Decode => "decode",
                    Stage::Separate => "separate",
                    Stage::Recognize => "recognize",
                    Stage::Align => "align",
                },
                pct,
                detail: String::new(),
            })
        });
        pipeline::align_file(
            &req.audio, &lyrics, rec, separator, aligner, &opts, progress,
        )
        .map_err(err)
    }
}

pub fn load_timeline(path: &Path) -> Result<Timeline> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    formats::from_json(&src).map_err(err)
}

pub fn save_timeline(path: &Path, tl: &Timeline) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let body = formats::to_json(tl).map_err(err)?;
    std::fs::write(path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[derive(Deserialize)]
pub struct ExportRequest {
    pub timeline: Timeline,
    pub dir: PathBuf,
    pub stem: String,
    pub formats: Vec<String>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub parts: bool,
    #[serde(default)]
    pub frames: bool,
    #[serde(default = "default_fps")]
    pub fps: f64,
    #[serde(default)]
    pub overwrite: bool,
}

fn default_fps() -> f64 {
    30.0
}

/// Write the timeline in every requested format. Refuses to overwrite unless asked, and checks
/// every path before writing any.
pub fn export(req: ExportRequest) -> Result<Vec<PathBuf>> {
    if req.formats.is_empty() {
        return Err("choose at least one format".into());
    }
    if !(req.fps > 0.0 && req.fps <= 1000.0) {
        return Err("fps must be between 0 and 1000".into());
    }
    let formats: Vec<Format> = req
        .formats
        .iter()
        .map(|f| Format::parse(f).ok_or_else(|| format!("unknown format `{f}`")))
        .collect::<Result<_>>()?;
    let mut tl = req.timeline;
    if let Some(l) = &req.level {
        tl.truncate_to(Level::parse(l).ok_or_else(|| format!("unknown level `{l}`"))?);
    }
    let paths: Vec<PathBuf> = formats
        .iter()
        .map(|f| f.output_path(&req.dir, &req.stem))
        .collect();
    if !req.overwrite {
        if let Some(p) = paths.iter().find(|p| p.exists()) {
            return Err(format!("{} exists", p.display()));
        }
    }
    std::fs::create_dir_all(&req.dir)
        .map_err(|e| format!("cannot create {}: {e}", req.dir.display()))?;
    let opts = WriteOptions {
        parts: req.parts,
        frames: req.frames,
        fps: req.fps,
    };
    for (f, p) in formats.iter().zip(&paths) {
        let body = formats::render(&tl, *f, &opts).map_err(err)?;
        std::fs::write(p, body).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lyricq-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn envelope_tracks_min_and_max() {
        let s: Vec<f32> = (0..1000)
            .map(|i| if i < 500 { 0.5 } else { -0.25 })
            .collect();
        let p = envelope(&s, 1000, 2);
        assert_eq!(p.duration_ms, 1000);
        assert_eq!(p.max, vec![0.5, 0.0]);
        assert_eq!(p.min, vec![0.0, -0.25]);
        let p = envelope(&[], 16_000, 4);
        assert_eq!(p.max.len(), 4);
    }

    #[test]
    fn pcm_is_planar_stereo() {
        // A mono 16-bit WAV with three samples.
        let samples = [0i16, 16384, -32768];
        let mut wav = b"RIFF\x2a\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data\x06\0\0\0");
        wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        let p = tmp().join("pcm.wav");
        std::fs::write(&p, wav).unwrap();
        let out = pcm(&p).unwrap();
        assert_eq!(out[..4], 8000u32.to_le_bytes());
        assert_eq!(out[4..8], 3u32.to_le_bytes());
        let got: Vec<i16> = out[8..]
            .chunks(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(got, [samples, samples].concat());
    }

    #[test]
    fn sibling_lyrics_prefers_txt() {
        let d = tmp().join("sib");
        std::fs::create_dir_all(&d).unwrap();
        let audio = d.join("song.wav");
        std::fs::write(&audio, b"").unwrap();
        assert_eq!(sibling_lyrics(&audio), None);
        std::fs::write(d.join("song.md"), "x").unwrap();
        std::fs::write(d.join("song.txt"), "x").unwrap();
        assert_eq!(sibling_lyrics(&audio), Some(d.join("song.txt")));
        assert_eq!(default_out_dir(&audio), d.join("lyrics"));
        assert_eq!(stem_of(&audio), "song");
    }

    fn timeline() -> Timeline {
        formats::from_json(
            r#"{"version":1,"audio":{"file":"song.wav","duration_ms":10000},
                "engine":{"backend":"whisper","separation":false,"level":"line","lyricq":"0.1.0"},
                "lines":[{"text":"hello","start_ms":1000,"end_ms":2000,"confidence":0.9}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn export_refuses_to_overwrite_and_round_trips() {
        let d = tmp().join("exp");
        let _ = std::fs::remove_dir_all(&d);
        let req = || ExportRequest {
            timeline: timeline(),
            dir: d.clone(),
            stem: "song".into(),
            formats: vec!["lrc".into(), "csv".into()],
            level: None,
            parts: false,
            frames: true,
            fps: 30.0,
            overwrite: false,
        };
        let paths = export(req()).unwrap();
        assert_eq!(paths.len(), 2);
        let csv = std::fs::read_to_string(&paths[1]).unwrap();
        assert!(csv.contains("00:01.00,00:02.00,hello"), "{csv}");
        assert!(export(req()).unwrap_err().contains("exists"));
        assert!(export(ExportRequest {
            overwrite: true,
            ..req()
        })
        .is_ok());

        let json = d.join("song.json");
        save_timeline(&json, &timeline()).unwrap();
        assert_eq!(load_timeline(&json).unwrap(), timeline());
    }

    #[test]
    fn capabilities_list_both_presets() {
        let c = capabilities();
        assert_eq!(c.presets.len(), 2);
        assert!(c.formats.contains(&"csv"));
    }
}

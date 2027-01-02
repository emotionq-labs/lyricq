//! M0 measurement helper: run one recognizer configuration and write the timeline JSON.
//!
//! cargo run --release -p lyricq-core --features metal --example m0 -- \
//!     <audio> <lyrics> <out.json> [--model small] [--gpu] [--t0] [--no-prompt] [--level word]
//!     [--separate] [--no-snap] [--vocals-wav out.wav]
use lyricq_core::align::whisper::{Onset, WhisperRecognizer};
use lyricq_core::{formats, lyrics, models, pipeline, Level};
use std::path::PathBuf;

struct StderrLog;
impl log::Log for StderrLog {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        eprintln!("[{}] {}", r.level(), r.args());
    }
    fn flush(&self) {}
}

fn main() -> lyricq_core::Result<()> {
    if std::env::var_os("LYRICQ_WHISPER_LOG").is_some() {
        let _ = log::set_logger(&StderrLog);
        log::set_max_level(log::LevelFilter::Warn);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pos: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let opt = |f: &str| {
        args.iter()
            .position(|a| a == f)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let (audio, lyr, out) = (
        PathBuf::from(pos[0]),
        PathBuf::from(pos[1]),
        PathBuf::from(pos[2]),
    );
    let model = opt("--model").unwrap_or_else(|| "small".into());
    let info = models::find_or_err(&model)?;
    let mut rec =
        WhisperRecognizer::load(&models::installed_path(info)?, info.name, flag("--gpu"))?;
    if flag("--context") {
        rec.no_context = false;
    }
    if flag("--t0") {
        rec.onset = Onset::T0;
    }
    let lyrics = lyrics::read(&lyr, Default::default())?;
    let opts = pipeline::AlignOptions {
        prompt: !flag("--no-prompt"),
        vocals_only: flag("--separate") && !flag("--no-snap"),
        level: opt("--level")
            .and_then(|l| Level::parse(&l))
            .unwrap_or(Level::Word),
        ..Default::default()
    };
    let t = std::time::Instant::now();
    let sep = if flag("--separate") {
        let info = models::find_or_err(models::SEPARATION_MODEL)?;
        Some(lyricq_core::separate::Separator::load(
            &models::installed_path(info)?,
        )?)
    } else {
        None
    };
    let sep_ref = sep.as_ref().map(|s| s as &dyn pipeline::VocalSeparator);
    let mono = pipeline::load_audio(&audio, sep_ref, pipeline::no_progress())?;
    eprintln!("audio ready {:.1}s", t.elapsed().as_secs_f64());
    if let Some(wav) = opt("--vocals-wav") {
        write_wav(&PathBuf::from(wav), &mono)?;
    }
    let file = audio.file_name().unwrap().to_string_lossy().into_owned();
    let mut tl = pipeline::align_audio(
        &mono,
        None,
        &file,
        &lyrics,
        &mut rec,
        None,
        &opts,
        pipeline::no_progress(),
    )?;
    tl.engine.separation = sep.is_some();
    eprintln!("elapsed {:.1}s", t.elapsed().as_secs_f64());
    std::fs::write(&out, formats::to_json(&tl)?)?;
    Ok(())
}

/// 16-bit PCM mono WAV, for listening to what the recognizer hears.
fn write_wav(path: &std::path::Path, a: &lyricq_core::audio::Mono) -> lyricq_core::Result<()> {
    let data: Vec<u8> = a
        .samples
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
        .collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&a.sample_rate.to_le_bytes());
    out.extend_from_slice(&(a.sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    std::fs::write(path, out)?;
    Ok(())
}

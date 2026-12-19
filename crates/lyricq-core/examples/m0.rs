//! M0 measurement helper: run one recognizer configuration and write the timeline JSON.
//!
//! cargo run --release -p lyricq-core --features metal --example m0 -- \
//!     <audio> <lyrics> <out.json> [--model small] [--gpu] [--t0] [--no-prompt] [--level word]
use lyricq_core::align::whisper::{Onset, WhisperRecognizer};
use lyricq_core::{formats, lyrics, models, pipeline, Level};
use std::path::PathBuf;

fn main() -> lyricq_core::Result<()> {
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
        level: opt("--level")
            .and_then(|l| Level::parse(&l))
            .unwrap_or(Level::Word),
        ..Default::default()
    };
    let t = std::time::Instant::now();
    let tl = pipeline::align_file(&audio, &lyrics, &mut rec, &opts, pipeline::no_progress())?;
    eprintln!("elapsed {:.1}s", t.elapsed().as_secs_f64());
    std::fs::write(&out, formats::to_json(&tl)?)?;
    Ok(())
}

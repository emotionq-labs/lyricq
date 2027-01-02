//! `lyricq` — extract a timed lyrics timeline from audio plus lyrics text.
// Without a recognition backend only `convert` and `models` work; the alignment helpers are unused.
#![cfg_attr(not(feature = "whisper"), allow(unused))]
use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use lyricq_core::align::ForcedAligner;
use lyricq_core::formats::{self, Format, WriteOptions};
use lyricq_core::lyrics::{self, ParseOptions};
use lyricq_core::models::{self, Preset};
use lyricq_core::pipeline::{self, AlignOptions, Stage, StageProgress};
use lyricq_core::{Level, Timeline};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

/// Exit codes (documented in the README).
mod exit {
    pub const ERROR: u8 = 1;
    pub const MODEL_MISSING: u8 = 3;
    pub const PARTIAL_FAILURE: u8 = 4;
    pub const LOW_CONFIDENCE: u8 = 5;
}

const LYRICS_EXTS: [&str; 4] = ["txt", "md", "markdown", "lrc"];
const AUDIO_EXTS: [&str; 9] = [
    "wav", "flac", "mp3", "m4a", "aac", "ogg", "opus", "aif", "aiff",
];

#[derive(Parser)]
#[command(
    name = "lyricq",
    version,
    about = "Extract a timed lyrics timeline (LRC, SRT, VTT, JSON, CSV) from audio plus lyrics text",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Align one audio file with its lyrics.
    Align {
        /// Audio file (WAV, FLAC, MP3, M4A, OGG...).
        audio: PathBuf,
        /// Lyrics file (.txt, .md or .lrc).
        #[arg(short, long)]
        lyrics: PathBuf,
        #[command(flatten)]
        common: AlignArgs,
    },
    /// Align every audio file in a folder with the lyrics file of the same name.
    Batch {
        /// Folder containing pairs like `01-intro.wav` + `01-intro.txt`.
        dir: PathBuf,
        #[command(flatten)]
        common: AlignArgs,
    },
    /// Convert a saved JSON timeline into other formats.
    Convert {
        /// Timeline JSON written by `lyricq align -f json`.
        json: PathBuf,
        /// Output formats, comma-separated: lrc,elrc,srt,vtt,json,csv.
        #[arg(short, long, default_value = "lrc")]
        format: String,
        /// Output folder [default: the JSON file's folder].
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Reduce detail to this level: line, word or syllable.
        #[arg(long)]
        level: Option<String>,
        #[command(flatten)]
        write: WriteArgs,
        /// Shift every timestamp by this many milliseconds (negative = earlier).
        #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
        offset: i64,
        /// Overwrite existing output files.
        #[arg(long)]
        overwrite: bool,
    },
    /// List, download or remove recognition models.
    Models {
        #[command(subcommand)]
        action: ModelsAction,
    },
}

#[derive(Subcommand)]
enum ModelsAction {
    /// Show available models, their size, license and install state.
    List,
    /// Download models (verifies SHA-256).
    Download {
        /// Model names, e.g. `small`, `large-v3-turbo`.
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Delete downloaded models.
    Remove {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Print the model directory (override with LYRICQ_MODEL_DIR).
    Path,
}

#[derive(Args, Clone)]
struct WriteArgs {
    /// Include singer labels ([F], [M], Name:) and backing vocals in the output.
    #[arg(long)]
    parts: bool,
    /// Add start_frame,end_frame columns (MM:SS.FF) to CSV output.
    #[arg(long)]
    frames: bool,
    /// Frame rate for --frames.
    #[arg(long, default_value_t = 30.0)]
    fps: f64,
}

#[derive(Args, Clone)]
struct AlignArgs {
    /// Lyrics language (ko, en, ja, ...); `auto` guesses from the lyrics.
    #[arg(long, default_value = "auto")]
    lang: String,
    /// Timing detail: line, word or syllable.
    #[arg(long, default_value = "line")]
    level: String,
    /// Output formats, comma-separated: lrc,elrc,srt,vtt,json,csv.
    #[arg(short, long, default_value = "lrc")]
    format: String,
    /// Output folder [default: `lyrics/` next to the audio].
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// Quality preset: fast (small model) or accurate (large-v3-turbo).
    #[arg(long, default_value = "fast")]
    preset: String,
    /// Recognition model; overrides --preset (see `lyricq models list`).
    #[arg(long)]
    model: Option<String>,
    /// Download the model if it is not installed yet.
    #[arg(long)]
    download: bool,
    #[command(flatten)]
    write: WriteArgs,
    /// Shift every timestamp by this many milliseconds (negative = earlier).
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    offset: i64,
    /// Exit with code 5 when the mean confidence is below this value (0-1).
    #[arg(long)]
    fail_under: Option<f32>,
    /// Lines below this confidence are reported as needing review.
    #[arg(long, default_value_t = 0.6)]
    review_below: f32,
    /// Do not pass the lyrics to the recognizer as a prompt.
    #[arg(long)]
    no_prompt: bool,
    /// Recognize the separated vocals [default with `--preset accurate`; `fast` recognizes the full mix
    /// and uses the vocals only for precise times].
    #[arg(long, conflicts_with = "no_separate")]
    separate: bool,
    /// Never separate the vocals: faster, but line times are less precise.
    #[arg(long)]
    no_separate: bool,
    /// Use the GPU (Metal on macOS) if this build supports it. The default is the CPU.
    #[arg(long)]
    gpu: bool,
    /// Overwrite existing output files.
    #[arg(long)]
    overwrite: bool,
    /// Print a machine-readable JSON summary on stdout.
    #[arg(long)]
    json: bool,
    /// Only print errors.
    #[arg(short, long)]
    quiet: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            let missing = e
                .chain()
                .any(|c| matches!(c.downcast_ref(), Some(lyricq_core::Error::ModelMissing(_))));
            ExitCode::from(if missing {
                exit::MODEL_MISSING
            } else {
                exit::ERROR
            })
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Align {
            audio,
            lyrics,
            common,
        } => cmd_align(&[(audio, lyrics)], &common, false),
        Command::Batch { dir, common } => {
            let pairs = find_pairs(&dir)?;
            if pairs.is_empty() {
                bail!(
                    "no audio + lyrics pairs found in {} (expected e.g. song.wav + song.txt)",
                    dir.display()
                );
            }
            cmd_align(&pairs, &common, true)
        }
        Command::Convert {
            json,
            format,
            out,
            level,
            write,
            offset,
            overwrite,
        } => cmd_convert(&json, &format, out, level, &write, offset, overwrite),
        Command::Models { action } => cmd_models(action),
    }
}

// ---------------------------------------------------------------- shared helpers

fn write_options(w: &WriteArgs) -> Result<WriteOptions> {
    if !(w.fps > 0.0 && w.fps <= 1000.0) {
        bail!("--fps must be between 0 and 1000");
    }
    Ok(WriteOptions {
        parts: w.parts,
        frames: w.frames,
        fps: w.fps,
    })
}

fn parse_level(s: &str) -> Result<Level> {
    Level::parse(s).ok_or_else(|| anyhow!("unknown level `{s}` (line, word, syllable)"))
}

fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Pair audio files with lyrics files of the same stem (.txt preferred, then .md, then .lrc).
fn find_pairs(dir: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("cannot read {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    entries.sort();
    let mut pairs = Vec::new();
    for audio in entries.iter().filter(|p| has_ext(p, &AUDIO_EXTS)) {
        let Some(stem) = audio.file_stem() else {
            continue;
        };
        let lyrics = LYRICS_EXTS.iter().find_map(|ext| {
            entries
                .iter()
                .find(|p| p.file_stem() == Some(stem) && has_ext(p, &[ext]))
                .cloned()
        });
        match lyrics {
            Some(l) => pairs.push((audio.clone(), l)),
            None => eprintln!("skip: no lyrics file for {}", audio.display()),
        }
    }
    Ok(pairs)
}

fn write_outputs(
    tl: &Timeline,
    formats: &[Format],
    dir: &Path,
    stem: &str,
    opts: &WriteOptions,
    overwrite: bool,
) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut written = Vec::new();
    for &f in formats {
        let path = f.output_path(dir, stem);
        if path.exists() && !overwrite {
            bail!("{} exists (use --overwrite)", path.display());
        }
        let body = formats::render(tl, f, opts)?;
        std::fs::write(&path, body).with_context(|| format!("cannot write {}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

/// Progress on stderr: a single updating line on a terminal, nothing otherwise.
fn progress_printer(enabled: bool, label: String) -> StageProgress {
    let tty = enabled && std::io::stderr().is_terminal();
    Arc::new(move |stage, pct| {
        if !tty {
            return;
        }
        let name = match stage {
            Stage::Decode => "decoding",
            Stage::Separate => "separating vocals",
            Stage::Recognize => "recognizing",
            Stage::Align => "aligning",
        };
        let mut err = std::io::stderr();
        let _ = write!(err, "\r\x1b[2K{label} {name} {pct:>3.0}%");
        let _ = err.flush();
    })
}

fn clear_progress(enabled: bool) {
    if enabled && std::io::stderr().is_terminal() {
        let _ = write!(std::io::stderr(), "\r\x1b[2K");
    }
}

fn download_with_progress(info: &models::ModelInfo, quiet: bool) -> Result<PathBuf> {
    let tty = !quiet && std::io::stderr().is_terminal();
    if !quiet {
        eprintln!(
            "downloading {} ({:.0} MB, {}) → {}",
            info.name,
            info.size as f64 / 1e6,
            info.license,
            info.path().display()
        );
    }
    let mut last = 0u64;
    let path = models::download(info, &mut |done, total| {
        let pct = done * 100 / total.max(1);
        if tty && pct != last {
            last = pct;
            let _ = write!(std::io::stderr(), "\r\x1b[2K{} {pct:>3}%", info.name);
        }
    })?;
    if tty {
        let _ = writeln!(std::io::stderr(), "\r\x1b[2K{} downloaded", info.name);
    }
    Ok(path)
}

// ---------------------------------------------------------------- align / batch

#[cfg(feature = "whisper")]
fn load_recognizer(args: &AlignArgs) -> Result<lyricq_core::align::whisper::WhisperRecognizer> {
    let name = match &args.model {
        Some(m) => m.clone(),
        None => preset(args)?.model_name().to_string(),
    };
    let info = models::find_or_err(&name)?;
    if info.kind != models::ModelKind::Whisper {
        bail!("`{}` is not a recognition model", info.name);
    }
    let path = model_path(info, args)?;
    Ok(lyricq_core::align::whisper::WhisperRecognizer::load(
        &path,
        info.name,
        use_gpu(args.gpu, args.quiet),
    )?)
}

fn preset(args: &AlignArgs) -> Result<Preset> {
    Preset::parse(&args.preset)
        .ok_or_else(|| anyhow!("unknown preset `{}` (fast, accurate)", args.preset))
}

/// Installed path of `info`, downloading it first when `--download` is given.
fn model_path(info: &models::ModelInfo, args: &AlignArgs) -> Result<PathBuf> {
    match models::installed_path(info) {
        Ok(p) => Ok(p),
        Err(lyricq_core::Error::ModelMissing(_)) if args.download => {
            download_with_progress(info, args.quiet)
        }
        Err(e) => Err(e.into()),
    }
}

/// The vocal separator, unless `--no-separate` is given or this build has no separation.
#[cfg(feature = "separate")]
fn load_separator(args: &AlignArgs) -> Result<Option<Box<dyn pipeline::VocalSeparator>>> {
    if args.no_separate {
        return Ok(None);
    }
    let info = models::find_or_err(models::SEPARATION_MODEL)?;
    let path = match model_path(info, args) {
        Ok(p) => p,
        // `fast` only refines its times with the vocals, so it still works without the model.
        Err(_) if recognize_mix(args)? && !args.download => {
            if !args.quiet {
                eprintln!(
                    "note: line times are less precise without the model `{}` (add --download to get it)",
                    info.name
                );
            }
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let sep = lyricq_core::separate::Separator::load(&path)?;
    Ok(Some(Box::new(sep)))
}

#[cfg(not(feature = "separate"))]
fn load_separator(args: &AlignArgs) -> Result<Option<Box<dyn pipeline::VocalSeparator>>> {
    if !args.no_separate && !recognize_mix(args)? && !args.quiet {
        eprintln!(
            "warning: this build has no vocal separation (feature `separate`); using the full mix"
        );
    }
    Ok(None)
}

/// The forced aligner. It listens to the separated vocals, so it is only loaded with a separator.
#[cfg(feature = "separate")]
fn load_aligner(args: &AlignArgs) -> Result<Option<Box<dyn ForcedAligner>>> {
    let info = models::find_or_err(models::ALIGNMENT_MODEL)?;
    let path = match model_path(info, args) {
        Ok(p) => p,
        // Only refines the times, so everything works without the model.
        Err(_) if !args.download => {
            if !args.quiet {
                eprintln!(
                    "note: times are less precise without the model `{}` (add --download to get it, {} MB)",
                    info.name,
                    info.size.div_ceil(1_000_000)
                );
            }
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let aligner = lyricq_core::align::ctc::CtcAligner::load(&path)?;
    Ok(Some(Box::new(aligner)))
}

#[cfg(not(feature = "separate"))]
fn load_aligner(_: &AlignArgs) -> Result<Option<Box<dyn ForcedAligner>>> {
    Ok(None)
}

/// Whether the vocals, when separated, only refine the times (`fast` without `--separate`).
fn recognize_mix(args: &AlignArgs) -> Result<bool> {
    Ok(!args.separate && preset(args)?.recognize_mix())
}

/// True when this binary was built with GPU support (`--features metal`).
const GPU_BUILD: bool = cfg!(feature = "metal");

/// Whether to run on the GPU: only when asked for and compiled in. Warns when it is not available.
fn use_gpu(requested: bool, quiet: bool) -> bool {
    if requested && !GPU_BUILD && !quiet {
        eprintln!(
            "warning: this build has no GPU support (build with --features metal); using the CPU"
        );
    }
    requested && GPU_BUILD
}

#[cfg(not(feature = "whisper"))]
fn cmd_align(_: &[(PathBuf, PathBuf)], _: &AlignArgs, _: bool) -> Result<ExitCode> {
    bail!("this build has no recognition backend (rebuild with the `whisper` feature)")
}

#[cfg(feature = "whisper")]
fn cmd_align(pairs: &[(PathBuf, PathBuf)], args: &AlignArgs, batch: bool) -> Result<ExitCode> {
    let formats = Format::parse_list(&args.format)?;
    let level = parse_level(&args.level)?;
    let wopts = write_options(&args.write)?;
    let popts = ParseOptions {
        parts: args.write.parts,
    };
    let aopts = AlignOptions {
        language: Some(args.lang.clone()),
        level,
        prompt: !args.no_prompt,
        offset_ms: args.offset,
        vocals_only: false,
        recognize_mix: recognize_mix(args)?,
    };
    let out_dir = |audio: &Path| {
        args.out
            .clone()
            .unwrap_or_else(|| audio.parent().unwrap_or(Path::new(".")).join("lyrics"))
    };
    let stem = |audio: &Path| {
        audio
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "lyrics".into())
    };
    // Fail before the slow part when outputs already exist.
    if !args.overwrite {
        for (audio, _) in pairs {
            for f in &formats {
                let p = f.output_path(&out_dir(audio), &stem(audio));
                if p.exists() {
                    bail!("{} exists (use --overwrite)", p.display());
                }
            }
        }
    }

    let separator = load_separator(args)?;
    let aligner = match separator {
        Some(_) => load_aligner(args)?,
        None => None,
    };
    let mut rec = load_recognizer(args)?;
    let mut summaries = Vec::new();
    let mut failures = 0usize;
    let mut low = false;
    for (i, (audio, lyrics_path)) in pairs.iter().enumerate() {
        let label = if batch {
            format!("[{}/{}] {}", i + 1, pairs.len(), stem(audio))
        } else {
            stem(audio)
        };
        let started = Instant::now();
        let result = (|| -> Result<(Timeline, Vec<PathBuf>, Vec<String>)> {
            let lyrics = lyrics::read(lyrics_path, popts)?;
            let tl = pipeline::align_file(
                audio,
                &lyrics,
                &mut rec,
                separator.as_deref(),
                aligner.as_deref(),
                &aopts,
                progress_printer(!args.quiet, label.clone()),
            )?;
            let written = write_outputs(
                &tl,
                &formats,
                &out_dir(audio),
                &stem(audio),
                &wopts,
                args.overwrite,
            )?;
            Ok((tl, written, lyrics.skipped))
        })();
        clear_progress(!args.quiet);
        match result {
            Ok((tl, written, skipped)) => {
                let mean = tl.mean_confidence();
                if args.fail_under.is_some_and(|t| mean < t) {
                    low = true;
                }
                let review: Vec<_> = tl.low_confidence(args.review_below).collect();
                if !args.quiet && !args.json {
                    for p in &written {
                        println!("wrote {}", p.display());
                    }
                    println!(
                        "{label}: {} lines, mean confidence {:.2}, {:.1}s",
                        tl.lines.len(),
                        mean,
                        started.elapsed().as_secs_f64()
                    );
                    if !skipped.is_empty() {
                        println!("  not aligned (performance notes): {}", skipped.join(" "));
                    }
                    if !review.is_empty() {
                        println!("  review {} line(s):", review.len());
                        for (idx, l) in &review {
                            println!(
                                "    {:>3}  [{}] ({:.2}) {}",
                                idx + 1,
                                formats::fmt_lrc(l.start_ms),
                                l.confidence,
                                l.text
                            );
                        }
                    }
                }
                summaries.push(serde_json::json!({
                    "audio": audio,
                    "lyrics": lyrics_path,
                    "outputs": written,
                    "lines": tl.lines.len(),
                    "mean_confidence": (f64::from(mean) * 100.0).round() / 100.0,
                    "review_lines": review.iter().map(|(i, _)| i + 1).collect::<Vec<_>>(),
                    "skipped_notes": skipped,
                    "language": tl.language,
                    "model": tl.engine.model,
                    "separation": tl.engine.separation,
                    "elapsed_s": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
                }));
            }
            Err(e) => {
                if !batch {
                    return Err(e);
                }
                failures += 1;
                eprintln!("error: {}: {e:#}", audio.display());
                summaries.push(serde_json::json!({
                    "audio": audio,
                    "lyrics": lyrics_path,
                    "error": format!("{e:#}"),
                }));
            }
        }
    }
    if args.json {
        let v = if batch {
            serde_json::Value::Array(summaries)
        } else {
            summaries.pop().unwrap_or_default()
        };
        println!("{}", serde_json::to_string_pretty(&v)?);
    }
    Ok(if failures > 0 {
        ExitCode::from(exit::PARTIAL_FAILURE)
    } else if low {
        ExitCode::from(exit::LOW_CONFIDENCE)
    } else {
        ExitCode::SUCCESS
    })
}

// ---------------------------------------------------------------- convert

fn cmd_convert(
    json: &Path,
    format: &str,
    out: Option<PathBuf>,
    level: Option<String>,
    write: &WriteArgs,
    offset: i64,
    overwrite: bool,
) -> Result<ExitCode> {
    let formats = Format::parse_list(format)?;
    let wopts = write_options(write)?;
    let src =
        std::fs::read_to_string(json).with_context(|| format!("cannot read {}", json.display()))?;
    let mut tl = formats::from_json(&src)?;
    if let Some(l) = level {
        tl.truncate_to(parse_level(&l)?);
    }
    tl.apply_offset(offset);
    let dir = out.unwrap_or_else(|| json.parent().unwrap_or(Path::new(".")).to_path_buf());
    let stem = json
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lyrics".into());
    for p in write_outputs(&tl, &formats, &dir, &stem, &wopts, overwrite)? {
        println!("wrote {}", p.display());
    }
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------- models

fn cmd_models(action: ModelsAction) -> Result<ExitCode> {
    match action {
        ModelsAction::List => {
            println!("model directory: {}", models::model_dir().display());
            println!(
                "{:<20} {:>8}  {:<8} {:<10} description",
                "name", "size", "license", "installed"
            );
            for m in models::MODELS {
                println!(
                    "{:<20} {:>6.0}MB  {:<8} {:<10} {}",
                    m.name,
                    m.size as f64 / 1e6,
                    m.license,
                    if m.is_installed() { "yes" } else { "-" },
                    m.description
                );
            }
        }
        ModelsAction::Download { names } => {
            let infos = names
                .iter()
                .map(|n| models::find_or_err(n))
                .collect::<lyricq_core::Result<Vec<_>>>()?;
            for info in infos {
                if info.is_installed() {
                    println!("{} is already installed", info.name);
                    continue;
                }
                let p = download_with_progress(info, false)?;
                println!("installed {}", p.display());
            }
        }
        ModelsAction::Remove { names } => {
            for n in names {
                let info = models::find_or_err(&n)?;
                if models::remove(info)? {
                    println!("removed {}", info.name);
                } else {
                    println!("{} is not installed", info.name);
                }
            }
        }
        ModelsAction::Path => println!("{}", models::model_dir().display()),
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn pairs_by_stem_prefer_txt() {
        let d = tempfile_dir();
        for f in [
            "01-a.wav",
            "01-a.txt",
            "01-a.lrc",
            "02-b.flac",
            "02-b.md",
            "03-c.mp3",
        ] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let pairs = find_pairs(&d).unwrap();
        let names: Vec<_> = pairs
            .iter()
            .map(|(a, l)| {
                (
                    a.file_name().unwrap().to_string_lossy().into_owned(),
                    l.file_name().unwrap().to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("01-a.wav".to_string(), "01-a.txt".to_string()),
                ("02-b.flac".to_string(), "02-b.md".to_string())
            ]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tempfile_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lyricq-cli-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}

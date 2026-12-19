//! Output formats derived from the JSON timeline: LRC, Enhanced LRC, SRT, WebVTT, CSV.
use crate::error::{Error, Result};
use crate::timeline::{Level, Line, Timeline};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Json,
    Lrc,
    Elrc,
    Srt,
    Vtt,
    Csv,
}

impl Format {
    pub const ALL: [Format; 6] = [
        Format::Json,
        Format::Lrc,
        Format::Elrc,
        Format::Srt,
        Format::Vtt,
        Format::Csv,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "lrc" => Some(Self::Lrc),
            "elrc" | "enhanced-lrc" => Some(Self::Elrc),
            "srt" => Some(Self::Srt),
            "vtt" | "webvtt" => Some(Self::Vtt),
            "csv" => Some(Self::Csv),
            _ => None,
        }
    }

    /// Parse a comma-separated list, keeping order and dropping duplicates.
    pub fn parse_list(s: &str) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        for part in s.split(',').filter(|p| !p.trim().is_empty()) {
            let f = Self::parse(part)
                .ok_or_else(|| Error::Format(format!("unknown format `{}`", part.trim())))?;
            if !out.contains(&f) {
                out.push(f);
            }
        }
        if out.is_empty() {
            return Err(Error::Format("no output format given".into()));
        }
        Ok(out)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Lrc => "lrc",
            Self::Elrc => "elrc",
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Csv => "csv",
        }
    }

    /// File-name suffix. Enhanced LRC gets `.enhanced.lrc` so it never collides with plain LRC.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Json => ".json",
            Self::Lrc => ".lrc",
            Self::Elrc => ".enhanced.lrc",
            Self::Srt => ".srt",
            Self::Vtt => ".vtt",
            Self::Csv => ".csv",
        }
    }

    /// `<dir>/<stem><suffix>`.
    pub fn output_path(self, dir: &Path, stem: &str) -> PathBuf {
        dir.join(format!("{stem}{}", self.suffix()))
    }
}

/// Options that change how a timeline is rendered.
#[derive(Clone, Copy, Debug)]
pub struct WriteOptions {
    /// Show singer labels and backing vocals (`--parts`).
    pub parts: bool,
    /// Add `start_frame,end_frame` columns to CSV (`--frames`).
    pub frames: bool,
    /// Frame rate for CSV frame columns (`--fps`).
    pub fps: f64,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            parts: false,
            frames: false,
            fps: 30.0,
        }
    }
}

pub fn render(tl: &Timeline, format: Format, opts: &WriteOptions) -> Result<String> {
    Ok(match format {
        Format::Json => to_json(tl)?,
        Format::Lrc => to_lrc(tl, opts, false),
        Format::Elrc => to_lrc(tl, opts, true),
        Format::Srt => to_srt(tl, opts),
        Format::Vtt => to_vtt(tl, opts),
        Format::Csv => to_csv(tl, opts),
    })
}

pub fn to_json(tl: &Timeline) -> Result<String> {
    let mut s = serde_json::to_string_pretty(tl).map_err(|e| Error::Format(e.to_string()))?;
    s.push('\n');
    Ok(s)
}

pub fn from_json(s: &str) -> Result<Timeline> {
    let tl: Timeline = serde_json::from_str(s)
        .map_err(|e| Error::Format(format!("invalid timeline JSON: {e}")))?;
    if tl.version > crate::timeline::SCHEMA_VERSION {
        return Err(Error::Format(format!(
            "timeline version {} is newer than this lyricq supports ({})",
            tl.version,
            crate::timeline::SCHEMA_VERSION
        )));
    }
    Ok(tl)
}

// ---------------------------------------------------------------- time formatting

/// `mm:ss.xx` (LRC). Minutes may exceed 59.
pub fn fmt_lrc(ms: u64) -> String {
    let cs = (ms + 5) / 10;
    format!("{:02}:{:02}.{:02}", cs / 6000, (cs / 100) % 60, cs % 100)
}

/// `HH:MM:SS<sep>mmm` (SRT uses `,`, VTT and CSV use `.`).
pub fn fmt_clock(ms: u64, sep: char) -> String {
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
}

/// Frame index of `ms` at `fps`: `floor(seconds × fps)`, frame 0 = 0 s.
pub fn frame_of(ms: u64, fps: f64) -> u64 {
    // Small epsilon so exact frame boundaries are not lost to float rounding.
    ((ms as f64 / 1000.0) * fps + 1e-9).floor() as u64
}

/// Frame timecode `MM:SS.FF` of `ms` at `fps`: minutes and seconds of the clock time, then the
/// frame inside that second (`floor(ms_in_second × fps / 1000)`). Minutes grow past 99 when needed;
/// frames are zero-padded to the width of the largest frame number (2 digits up to 100 fps).
pub fn fmt_frame_clock(ms: u64, fps: f64) -> String {
    let width = ((fps.ceil() as u64).saturating_sub(1))
        .to_string()
        .len()
        .max(2);
    format!(
        "{:02}:{:02}.{:0width$}",
        ms / 60_000,
        (ms / 1000) % 60,
        frame_of(ms % 1000, fps)
    )
}

fn line_text(line: &Line, opts: &WriteOptions) -> String {
    let mut s = String::new();
    if opts.parts {
        if let Some(singer) = &line.singer {
            let _ = write!(s, "{singer}: ");
        }
    }
    s.push_str(&line.text);
    if opts.parts {
        if let Some(bk) = &line.backing {
            let _ = write!(s, " ({bk})");
        }
    }
    s
}

// ---------------------------------------------------------------- LRC / Enhanced LRC

fn to_lrc(tl: &Timeline, opts: &WriteOptions, enhanced: bool) -> String {
    let mut s = String::new();
    if let Some(t) = &tl.meta.title {
        let _ = writeln!(s, "[ti:{t}]");
    }
    if let Some(a) = &tl.meta.artist {
        let _ = writeln!(s, "[ar:{a}]");
    }
    if let Some(a) = &tl.meta.album {
        let _ = writeln!(s, "[al:{a}]");
    }
    let secs = tl.audio.duration_ms / 1000;
    let _ = writeln!(s, "[length:{:02}:{:02}]", secs / 60, secs % 60);
    let _ = writeln!(s, "[re:lyricq {}]", tl.engine.lyricq);
    for line in &tl.lines {
        let _ = write!(s, "[{}]", fmt_lrc(line.start_ms));
        if enhanced && !line.words.is_empty() {
            if opts.parts {
                if let Some(singer) = &line.singer {
                    let _ = write!(s, "{singer}: ");
                }
            }
            let mut first = true;
            for w in &line.words {
                if !first {
                    s.push(' ');
                }
                first = false;
                if w.syllables.is_empty() {
                    let _ = write!(s, "<{}>{}", fmt_lrc(w.start_ms), w.text);
                } else {
                    for syl in &w.syllables {
                        let _ = write!(s, "<{}>{}", fmt_lrc(syl.start_ms), syl.text);
                    }
                }
            }
            let end = line.words.last().map_or(line.end_ms, |w| w.end_ms);
            let _ = write!(s, " <{}>", fmt_lrc(end));
            if opts.parts {
                if let Some(bk) = &line.backing {
                    let _ = write!(s, " ({bk})");
                }
            }
        } else {
            s.push_str(&line_text(line, opts));
        }
        s.push('\n');
    }
    s
}

// ---------------------------------------------------------------- SRT

fn to_srt(tl: &Timeline, opts: &WriteOptions) -> String {
    let mut s = String::new();
    for (i, line) in tl.lines.iter().enumerate() {
        let _ = writeln!(
            s,
            "{}\n{} --> {}\n{}\n",
            i + 1,
            fmt_clock(line.start_ms, ','),
            fmt_clock(line.end_ms, ','),
            line_text(line, opts)
        );
    }
    s
}

// ---------------------------------------------------------------- WebVTT

fn vtt_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn to_vtt(tl: &Timeline, opts: &WriteOptions) -> String {
    let mut s = String::from("WEBVTT\n\n");
    for line in &tl.lines {
        let _ = writeln!(
            s,
            "{} --> {}",
            fmt_clock(line.start_ms, '.'),
            fmt_clock(line.end_ms, '.')
        );
        if opts.parts {
            if let Some(singer) = &line.singer {
                let _ = write!(s, "<v {}>", vtt_escape(singer));
            }
        }
        if line.words.is_empty() {
            s.push_str(&vtt_escape(&line.text));
        } else {
            for (i, w) in line.words.iter().enumerate() {
                if i > 0 {
                    let _ = write!(s, " <{}>", fmt_clock(w.start_ms, '.'));
                }
                s.push_str(&vtt_escape(&w.text));
            }
        }
        if opts.parts {
            if let Some(bk) = &line.backing {
                let _ = write!(s, " ({})", vtt_escape(bk));
            }
        }
        s.push_str("\n\n");
    }
    s
}

// ---------------------------------------------------------------- CSV

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// CSV with `start_time,end_time,lyrics` (+ `start_frame,end_frame` as `MM:SS.FF` with `frames`,
/// + `singer` with `parts`). One row per unit of the timeline's level. UTF-8 with BOM so Excel reads Korean correctly.
fn to_csv(tl: &Timeline, opts: &WriteOptions) -> String {
    let mut s = String::from("\u{FEFF}start_time,end_time,");
    if opts.frames {
        s.push_str("start_frame,end_frame,");
    }
    s.push_str("lyrics");
    if opts.parts {
        s.push_str(",singer");
    }
    s.push_str("\r\n");

    let mut row = |start: u64, end: u64, text: &str, singer: Option<&str>| {
        let _ = write!(s, "{},{},", fmt_clock(start, '.'), fmt_clock(end, '.'));
        if opts.frames {
            let _ = write!(
                s,
                "{},{},",
                fmt_frame_clock(start, opts.fps),
                fmt_frame_clock(end, opts.fps)
            );
        }
        s.push_str(&csv_field(text));
        if opts.parts {
            s.push(',');
            s.push_str(&csv_field(singer.unwrap_or("")));
        }
        s.push_str("\r\n");
    };

    let level = tl.level();
    for line in &tl.lines {
        let singer = line.singer.as_deref();
        // A line without word timing falls back to one row for the whole line.
        let level = if line.words.is_empty() {
            Level::Line
        } else {
            level
        };
        match level {
            Level::Line => {
                let text = match (&line.backing, opts.parts) {
                    (Some(bk), true) => format!("{} ({bk})", line.text),
                    _ => line.text.clone(),
                };
                row(line.start_ms, line.end_ms, &text, singer)
            }
            Level::Word => {
                for w in &line.words {
                    row(w.start_ms, w.end_ms, &w.text, singer);
                }
            }
            Level::Syllable => {
                for w in &line.words {
                    if w.syllables.is_empty() {
                        row(w.start_ms, w.end_ms, &w.text, singer);
                    } else {
                        for syl in &w.syllables {
                            row(syl.start_ms, syl.end_ms, &syl.text, singer);
                        }
                    }
                }
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::LyricsMeta;
    use crate::timeline::{AudioInfo, EngineInfo, Syllable, Word};

    fn sample() -> Timeline {
        Timeline {
            version: 1,
            audio: AudioInfo {
                file: "song.wav".into(),
                duration_ms: 213_400,
            },
            language: Some("ko".into()),
            engine: EngineInfo {
                backend: "whisper".into(),
                model: Some("small".into()),
                separation: false,
                level: Level::Syllable,
                lyricq: "0.1.0".into(),
            },
            meta: LyricsMeta {
                title: Some("Song".into()),
                ..Default::default()
            },
            lines: vec![
                Line {
                    text: "너를 처음".into(),
                    start_ms: 12_340,
                    end_ms: 15_020,
                    confidence: 0.9,
                    singer: Some("F".into()),
                    backing: Some("ooh".into()),
                    stanza: 0,
                    words: vec![
                        Word {
                            text: "너를".into(),
                            start_ms: 12_340,
                            end_ms: 12_880,
                            confidence: 0.9,
                            syllables: vec![
                                Syllable {
                                    text: "너".into(),
                                    start_ms: 12_340,
                                    end_ms: 12_600,
                                },
                                Syllable {
                                    text: "를".into(),
                                    start_ms: 12_600,
                                    end_ms: 12_880,
                                },
                            ],
                        },
                        Word {
                            text: "처음".into(),
                            start_ms: 13_000,
                            end_ms: 15_020,
                            confidence: 0.9,
                            syllables: vec![],
                        },
                    ],
                },
                Line {
                    text: "hello, \"world\"".into(),
                    start_ms: 16_000,
                    end_ms: 18_000,
                    confidence: 0.4,
                    singer: None,
                    backing: None,
                    stanza: 1,
                    words: vec![],
                },
            ],
        }
    }

    fn line_level() -> Timeline {
        let mut t = sample();
        t.truncate_to(Level::Line);
        t
    }

    #[test]
    fn time_formats() {
        assert_eq!(fmt_lrc(12_340), "00:12.34");
        assert_eq!(fmt_lrc(3_725_996), "62:06.00");
        assert_eq!(fmt_clock(3_725_007, ','), "01:02:05,007");
        assert_eq!(frame_of(12_340, 30.0), 370);
        assert_eq!(frame_of(15_020, 30.0), 450);
        assert_eq!(frame_of(1_000, 30.0), 30);
        assert_eq!(frame_of(999, 30.0), 29);
        assert_eq!(frame_of(1_000, 24.0), 24);
    }

    #[test]
    fn frame_clock() {
        assert_eq!(fmt_frame_clock(12_340, 30.0), "00:12.10");
        assert_eq!(fmt_frame_clock(0, 30.0), "00:00.00");
        assert_eq!(fmt_frame_clock(59_999, 30.0), "00:59.29");
        assert_eq!(fmt_frame_clock(125_500, 24.0), "02:05.12");
        assert_eq!(fmt_frame_clock(6_000_000, 30.0), "100:00.00");
        assert_eq!(fmt_frame_clock(1_500, 120.0), "00:01.060");
        assert_eq!(fmt_frame_clock(1_999, 29.97), "00:01.29");
    }

    #[test]
    fn csv_default_columns() {
        let csv = render(&line_level(), Format::Csv, &WriteOptions::default()).unwrap();
        let mut lines = csv.lines();
        assert_eq!(lines.next(), Some("\u{FEFF}start_time,end_time,lyrics"));
        assert_eq!(lines.next(), Some("00:00:12.340,00:00:15.020,너를 처음"));
        assert_eq!(
            lines.next(),
            Some("00:00:16.000,00:00:18.000,\"hello, \"\"world\"\"\"")
        );
    }

    #[test]
    fn csv_frames_and_parts() {
        let opts = WriteOptions {
            parts: true,
            frames: true,
            fps: 30.0,
        };
        let csv = render(&line_level(), Format::Csv, &opts).unwrap();
        let rows: Vec<_> = csv.lines().collect();
        assert_eq!(
            rows[0],
            "\u{FEFF}start_time,end_time,start_frame,end_frame,lyrics,singer"
        );
        assert_eq!(
            rows[1],
            "00:00:12.340,00:00:15.020,00:12.10,00:15.00,너를 처음 (ooh),F"
        );
    }

    #[test]
    fn csv_rows_follow_level() {
        let mut t = sample();
        t.truncate_to(Level::Word);
        let csv = render(&t, Format::Csv, &WriteOptions::default()).unwrap();
        assert_eq!(csv.lines().count(), 1 + 2 + 1);
        let csv = render(&sample(), Format::Csv, &WriteOptions::default()).unwrap();
        assert!(csv.contains("00:00:12.340,00:00:12.600,너\r\n"));
    }

    #[test]
    fn lrc_and_enhanced() {
        let lrc = render(&sample(), Format::Lrc, &WriteOptions::default()).unwrap();
        assert!(lrc.starts_with("[ti:Song]\n[length:03:33]\n"));
        assert!(lrc.contains("[00:12.34]너를 처음\n"));
        let elrc = render(&sample(), Format::Elrc, &WriteOptions::default()).unwrap();
        assert!(elrc.contains("[00:12.34]<00:12.34>너<00:12.60>를 <00:13.00>처음 <00:15.02>\n"));
        let parts = WriteOptions {
            parts: true,
            ..Default::default()
        };
        let lrc = render(&sample(), Format::Lrc, &parts).unwrap();
        assert!(lrc.contains("[00:12.34]F: 너를 처음 (ooh)\n"));
    }

    #[test]
    fn srt_and_vtt() {
        let srt = render(&line_level(), Format::Srt, &WriteOptions::default()).unwrap();
        assert!(srt.starts_with("1\n00:00:12,340 --> 00:00:15,020\n너를 처음\n\n2\n"));
        let parts = WriteOptions {
            parts: true,
            ..Default::default()
        };
        let mut t = sample();
        t.truncate_to(Level::Word);
        let vtt = render(&t, Format::Vtt, &parts).unwrap();
        assert!(vtt.starts_with(
            "WEBVTT\n\n00:00:12.340 --> 00:00:15.020\n<v F>너를 <00:00:13.000>처음 (ooh)\n"
        ));
    }

    #[test]
    fn json_roundtrip() {
        let t = sample();
        let s = render(&t, Format::Json, &WriteOptions::default()).unwrap();
        assert_eq!(from_json(&s).unwrap(), t);
    }

    #[test]
    fn format_list() {
        assert_eq!(
            Format::parse_list("lrc, srt,lrc").unwrap(),
            [Format::Lrc, Format::Srt]
        );
        assert!(Format::parse_list("lrc,xyz").is_err());
    }
}

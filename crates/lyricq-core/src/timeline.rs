//! The canonical timeline (serialized as JSON); every other output format is derived from it.
use crate::lyrics::LyricsMeta;
use serde::{Deserialize, Serialize};

/// JSON schema version. Bump on incompatible changes.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Line,
    Word,
    Syllable,
}

impl Level {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "line" => Some(Self::Line),
            "word" => Some(Self::Word),
            "syllable" => Some(Self::Syllable),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Word => "word",
            Self::Syllable => "syllable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub version: u32,
    pub audio: AudioInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub engine: EngineInfo,
    #[serde(default, skip_serializing_if = "LyricsMeta::is_empty")]
    pub meta: LyricsMeta,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioInfo {
    pub file: String,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineInfo {
    pub backend: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub separation: bool,
    pub level: Level,
    pub lyricq: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub confidence: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backing: Option<String>,
    #[serde(default)]
    pub stanza: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub confidence: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub syllables: Vec<Syllable>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Syllable {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Timeline {
    /// The finest level actually present in the data.
    pub fn level(&self) -> Level {
        let has_words = self.lines.iter().any(|l| !l.words.is_empty());
        let has_syl = self
            .lines
            .iter()
            .flat_map(|l| &l.words)
            .any(|w| !w.syllables.is_empty());
        match (has_words, has_syl) {
            (_, true) => Level::Syllable,
            (true, false) => Level::Word,
            _ => Level::Line,
        }
    }

    /// Drop detail finer than `level`.
    pub fn truncate_to(&mut self, level: Level) {
        for line in &mut self.lines {
            match level {
                Level::Line => line.words.clear(),
                Level::Word => line.words.iter_mut().for_each(|w| w.syllables.clear()),
                Level::Syllable => {}
            }
        }
        self.engine.level = level.min(self.engine.level);
    }

    /// Shift every timestamp by `offset_ms` (negative moves earlier), clamped to the audio.
    pub fn apply_offset(&mut self, offset_ms: i64) {
        if offset_ms == 0 {
            return;
        }
        let duration = self.audio.duration_ms;
        // Never clamp to an unknown (0) duration or pull back a time already past the end.
        let shift = |t: &mut u64| {
            let moved = (*t as i64 + offset_ms).max(0) as u64;
            *t = if duration > 0 {
                moved.min(duration.max(*t))
            } else {
                moved
            };
        };
        for line in &mut self.lines {
            shift(&mut line.start_ms);
            shift(&mut line.end_ms);
            for w in &mut line.words {
                shift(&mut w.start_ms);
                shift(&mut w.end_ms);
                for s in &mut w.syllables {
                    shift(&mut s.start_ms);
                    shift(&mut s.end_ms);
                }
            }
        }
    }

    /// Lines whose confidence is below `threshold`.
    pub fn low_confidence(&self, threshold: f32) -> impl Iterator<Item = (usize, &Line)> {
        self.lines
            .iter()
            .enumerate()
            .filter(move |(_, l)| l.confidence < threshold)
    }

    /// Character-weighted mean line confidence.
    pub fn mean_confidence(&self) -> f32 {
        let (mut sum, mut n) = (0.0f32, 0usize);
        for l in &self.lines {
            let w = l.text.chars().count().max(1);
            sum += l.confidence * w as f32;
            n += w;
        }
        if n == 0 {
            0.0
        } else {
            sum / n as f32
        }
    }
}

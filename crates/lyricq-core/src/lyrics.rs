//! Lyrics input: plain text, LRC (re-sync) and Markdown.
//!
//! Every format is reduced to the same [`Lyrics`] structure: ordered lines of sung text plus
//! optional metadata. Section headers (`[Chorus]`, Markdown headings), repeat markers (`(x2)`)
//! and timestamps are never part of the sung text; neither are lines that are only a performance
//! note in parentheses (`(Duet)`, `(soft piano)`).
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Song metadata carried into LRC tags and JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LyricsMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
}

impl LyricsMeta {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.artist.is_none() && self.album.is_none()
    }
}

/// One lyric line to align.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    /// Sung text that is aligned (without singer label, and without backing vocals in parts mode).
    pub text: String,
    /// Singer label (`F`, `M`, `D`, a name). Only filled in parts mode.
    pub singer: Option<String>,
    /// Backing vocals in parentheses. Only filled in parts mode.
    pub backing: Option<String>,
    /// Stanza index (blank lines and section headers start a new stanza).
    pub stanza: usize,
    /// Most recent section header, e.g. `Chorus`.
    pub section: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub meta: LyricsMeta,
    pub lines: Vec<LyricLine>,
    /// Parenthesized lines left out as performance notes, e.g. `(Duet)`; shown to the user, since
    /// telling a note from a sung line is a guess.
    pub skipped: Vec<String>,
}

impl Lyrics {
    /// All sung text, one line per lyric line.
    pub fn plain_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricsFormat {
    Txt,
    Lrc,
    Md,
}

impl LyricsFormat {
    pub fn from_path(path: &Path) -> Self {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("lrc") => Self::Lrc,
            Some("md") | Some("markdown") => Self::Md,
            _ => Self::Txt,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ParseOptions {
    /// Keep singer labels and backing vocals as separate fields (`--parts`).
    pub parts: bool,
}

/// Read a lyrics file, detecting the format from its extension and the encoding from its BOM.
pub fn read(path: &Path, opts: ParseOptions) -> Result<Lyrics> {
    let bytes = std::fs::read(path)?;
    let text = decode_text(&bytes)
        .ok_or_else(|| Error::Lyrics(format!("{}: not UTF-8 or UTF-16 text", path.display())))?;
    let lyrics = parse(&text, LyricsFormat::from_path(path), opts);
    if lyrics.lines.is_empty() {
        return Err(Error::Lyrics(format!(
            "{}: no lyric lines found",
            path.display()
        )));
    }
    Ok(lyrics)
}

/// Decode UTF-8 (with or without BOM) or UTF-16 (BOM required).
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    let utf16 = |b: &[u8], le: bool| {
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| {
                if le {
                    u16::from_le_bytes(c)
                } else {
                    u16::from_be_bytes(c)
                }
            })
            .collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

/// Parse lyrics text in the given format.
pub fn parse(text: &str, format: LyricsFormat, opts: ParseOptions) -> Lyrics {
    let mut b = Builder::new(opts);
    match format {
        LyricsFormat::Txt => {
            for line in text.lines() {
                b.push_line(line);
            }
        }
        LyricsFormat::Lrc => parse_lrc(text, &mut b),
        LyricsFormat::Md => parse_md(text, &mut b),
    }
    b.finish()
}

struct Builder {
    opts: ParseOptions,
    out: Lyrics,
    stanza: usize,
    section: Option<String>,
    /// True when the next lyric line starts a new stanza.
    pending_break: bool,
}

impl Builder {
    fn new(opts: ParseOptions) -> Self {
        Self {
            opts,
            out: Lyrics::default(),
            stanza: 0,
            section: None,
            pending_break: false,
        }
    }

    fn stanza_break(&mut self) {
        if !self.out.lines.is_empty() {
            self.pending_break = true;
        }
    }

    fn set_section(&mut self, name: &str) {
        self.section = Some(name.trim().to_string()).filter(|s| !s.is_empty());
        self.stanza_break();
    }

    /// Add one raw lyric line (already stripped of format-specific markup).
    fn push_line(&mut self, raw: &str) {
        let line = raw.trim();
        if line.is_empty() {
            self.stanza_break();
            return;
        }
        if let Some(name) = whole_bracket(line) {
            if !is_singer_tag(name) {
                self.set_section(name);
                return;
            }
        }
        // `[Chorus] (Duet)`: a header with a remark, whatever the remark says.
        if let Some((tag, rest)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            if !is_singer_tag(tag) && whole_paren(rest.trim()).is_some() {
                self.set_section(tag);
                return;
            }
        }
        if whole_paren(line).is_some_and(is_performance_note) {
            self.out.skipped.push(line.to_string());
            return;
        }
        let line = strip_repeat_marker(line);
        let (singer, rest) = split_singer(line, self.opts.parts);
        let (text, backing) = if self.opts.parts {
            split_backing(rest)
        } else {
            (collapse_ws(rest), None)
        };
        if text.is_empty() {
            match backing {
                // A backing-only line belongs to the previous lyric line.
                Some(bk) if !self.out.lines.is_empty() => {
                    let prev = self.out.lines.last_mut().expect("checked non-empty");
                    prev.backing = Some(match prev.backing.take() {
                        Some(p) => format!("{p} {bk}"),
                        None => bk,
                    });
                }
                Some(bk) => self.add(bk, singer, None),
                None => {}
            }
            return;
        }
        self.add(text, singer, backing);
    }

    fn add(&mut self, text: String, singer: Option<String>, backing: Option<String>) {
        if self.pending_break {
            self.stanza += 1;
            self.pending_break = false;
        }
        self.out.lines.push(LyricLine {
            text,
            singer,
            backing,
            stanza: self.stanza,
            section: self.section.clone(),
        });
    }

    fn finish(self) -> Lyrics {
        self.out
    }
}

/// `[Chorus]` → `Chorus` when the whole line is one bracketed tag.
fn whole_bracket(line: &str) -> Option<&str> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    (!inner.contains(['[', ']'])).then_some(inner)
}

/// `(Duet)` → `Duet` when the whole line is one parenthesized group.
fn whole_paren(line: &str) -> Option<&str> {
    let inner = line
        .strip_prefix(['(', '（'])?
        .strip_suffix([')', '）'])?
        .trim();
    (!inner.contains(['(', ')', '（', '）'])).then_some(inner)
}

/// Section and singer names that make a parenthesized line a note when they open it.
const NOTE_LABELS: &[&str] = &[
    "intro",
    "outro",
    "verse",
    "chorus",
    "pre-chorus",
    "prechorus",
    "post-chorus",
    "refrain",
    "bridge",
    "interlude",
    "instrumental",
    "male",
    "female",
    "duet",
    "ad-lib",
    "ad-libs",
    "adlib",
    "adlibs",
    "spoken",
    "narration",
    "간주",
    "전주",
    "후주",
    "후렴",
    "남",
    "여",
    "남자",
    "여자",
    "듀엣",
    "혼성",
    "합창",
    "내레이션",
    "나레이션",
    "애드리브",
    "애드립",
];

/// Words that may follow a label without punctuation: `(Instrumental only)`, `(Outro Rap)`.
const NOTE_FOLLOWERS: &[&str] = &[
    "only", "break", "solo", "rap", "fade", "part", "vocal", "vocals",
];

/// Production terms that hardly ever occur in sung parentheses. Words that do (`beat`, `bass`,
/// `voice`, `drop`) are left out on purpose: dropping a sung line is worse than keeping a note.
const NOTE_TERMS_EN: &[&str] = &[
    "instrumental",
    "piano",
    "guitar",
    "saxophone",
    "synth",
    "synths",
    "lo-fi",
    "lofi",
    "autotune",
    "auto-tune",
    "arpeggio",
    "bpm",
];
const NOTE_TERMS_CJK: &[&str] = &[
    "피아노",
    "신스",
    "브라스",
    "색소폰",
    "오케스트라",
    "스트링",
    "현악기",
    "관악기",
    "타악기",
    "아르페지오",
    "리스폰스",
    "사운드",
    "재즈 기타",
    "어쿠스틱 기타",
    "일렉 기타",
];

/// Whether a parenthesized line describes the performance instead of being sung.
fn is_performance_note(inner: &str) -> bool {
    let lower = inner.to_lowercase();
    if NOTE_TERMS_CJK.iter().any(|t| lower.contains(t)) {
        return true;
    }
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric() && c != '-')
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .map(str::to_string)
            .collect()
    };
    if words(&lower)
        .iter()
        .any(|w| NOTE_TERMS_EN.contains(&w.as_str()))
    {
        return true;
    }
    // A label counts only when nothing sung-looking follows: `(Verse 1 - rap)`, not
    // `(bridge over the river)`.
    NOTE_LABELS.iter().any(|label| {
        let Some(rest) = lower.strip_prefix(label) else {
            return false;
        };
        let after = rest.trim_start();
        match after.chars().next() {
            None => true,
            Some(c) if c.is_alphanumeric() => {
                rest.len() != after.len()
                    && (c.is_ascii_digit()
                        || words(after).first().is_some_and(|w| {
                            NOTE_FOLLOWERS.contains(&w.as_str())
                                || NOTE_LABELS.contains(&w.as_str())
                        }))
            }
            Some(c) => "-–—:/,+&|.".contains(c),
        }
    })
}

fn is_singer_tag(tag: &str) -> bool {
    matches!(tag.trim().to_ascii_uppercase().as_str(), "F" | "M" | "D")
}

/// Remove trailing repeat markers such as `(x2)`, `x2`, `×3`, `(2x)`.
fn strip_repeat_marker(line: &str) -> &str {
    let t = line.trim_end();
    let is_marker = |s: &str| {
        let s = s.trim();
        let s = s
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(s);
        let lower = s.to_lowercase();
        let digits = lower
            .trim_start_matches(['x', '×'])
            .trim_end_matches(['x', '×']);
        digits != lower && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    };
    if let Some(pos) = t.rfind([' ', '\t']) {
        if is_marker(&t[pos..]) {
            return t[..pos].trim_end();
        }
    }
    t
}

/// Split a leading singer label. Bracket labels (`[F]`) are always removed from the text;
/// they are kept as `singer` only in parts mode. `Name:` prefixes are recognized only in parts mode.
fn split_singer(line: &str, parts: bool) -> (Option<String>, &str) {
    if let Some(rest) = line.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let tag = rest[..end].trim();
            let after = rest[end + 1..].trim_start();
            let short = !tag.is_empty() && tag.chars().count() <= 24;
            if short && !after.is_empty() {
                return (parts.then(|| tag.to_string()), after);
            }
        }
    }
    if parts {
        if let Some(pos) = line.find([':', '：']) {
            let name = line[..pos].trim();
            let after = line[pos..].trim_start_matches([':', '：']).trim_start();
            let words = name.split_whitespace().count();
            if !name.is_empty() && name.chars().count() <= 24 && words <= 3 && !after.is_empty() {
                return (Some(name.to_string()), after);
            }
        }
    }
    (None, line)
}

/// Move `( … )` groups into a separate backing-vocal string.
fn split_backing(line: &str) -> (String, Option<String>) {
    let mut main = String::new();
    let mut backing: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut cur = String::new();
    for c in line.chars() {
        match c {
            '(' | '（' => {
                if depth == 0 {
                    cur.clear();
                } else {
                    cur.push(c);
                }
                depth += 1;
            }
            ')' | '）' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let t = collapse_ws(&cur);
                    if !t.is_empty() {
                        backing.push(t);
                    }
                    main.push(' ');
                } else {
                    cur.push(c);
                }
            }
            _ if depth > 0 => cur.push(c),
            _ => main.push(c),
        }
    }
    if depth > 0 {
        // Unbalanced parenthesis: keep the text as sung lyrics.
        main.push_str(&cur);
    }
    let backing = (!backing.is_empty()).then(|| backing.join(" "));
    (collapse_ws(&main), backing)
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- LRC

fn parse_lrc(text: &str, b: &mut Builder) {
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut had_time = false;
        // Leading tags: [mm:ss.xx] timestamps or [key:value] metadata.
        while let Some(inner) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let (tag, after) = inner;
            if is_lrc_time(tag) {
                had_time = true;
                rest = after.trim_start();
            } else if let Some((k, v)) = tag.split_once(':') {
                if had_time || k.trim().is_empty() || k.contains(' ') {
                    break;
                }
                let v = v.trim().to_string();
                match k.trim().to_ascii_lowercase().as_str() {
                    "ti" => b.out.meta.title = Some(v).filter(|s| !s.is_empty()),
                    "ar" => b.out.meta.artist = Some(v).filter(|s| !s.is_empty()),
                    "al" => b.out.meta.album = Some(v).filter(|s| !s.is_empty()),
                    _ => {}
                }
                rest = "";
                break;
            } else {
                break;
            }
        }
        let body = strip_word_tags(rest);
        b.push_line(&body);
    }
}

fn is_lrc_time(tag: &str) -> bool {
    let Some((m, s)) = tag.split_once(':') else {
        return false;
    };
    !m.is_empty()
        && m.chars().all(|c| c.is_ascii_digit())
        && !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ':')
}

/// Remove Enhanced LRC `<mm:ss.xx>` word tags.
fn strip_word_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        match rest[start + 1..].find('>') {
            Some(end) if is_lrc_time(&rest[start + 1..start + 1 + end]) => {
                rest = &rest[start + end + 2..];
            }
            _ => {
                out.push('<');
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------- Markdown

fn parse_md(text: &str, b: &mut Builder) {
    let mut lines = text.lines().peekable();
    // YAML front matter.
    if lines.peek().map(|l| l.trim()) == Some("---") {
        let mut fm = Vec::new();
        lines.next();
        let mut closed = false;
        for l in lines.by_ref() {
            if matches!(l.trim(), "---" | "...") {
                closed = true;
                break;
            }
            fm.push(l);
        }
        if closed {
            for l in fm {
                if let Some((k, v)) = l.split_once(':') {
                    let v = v.trim().trim_matches(['"', '\'']).to_string();
                    let v = Some(v).filter(|s| !s.is_empty());
                    match k.trim().to_ascii_lowercase().as_str() {
                        "title" => b.out.meta.title = v,
                        "artist" => b.out.meta.artist = v,
                        "album" => b.out.meta.album = v,
                        _ => {}
                    }
                }
            }
        } else {
            // Not front matter after all: re-parse everything as body.
            return parse_md_body(text.lines(), b);
        }
    }
    parse_md_body(lines, b);
}

fn parse_md_body<'a>(lines: impl Iterator<Item = &'a str>, b: &mut Builder) {
    let mut fence: Option<&str> = None;
    for raw in lines {
        let t = raw.trim();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(&t[..3]);
            continue;
        }
        if t.is_empty() {
            b.stanza_break();
            continue;
        }
        if let Some(h) = heading(t) {
            b.set_section(&md_inline(h));
            continue;
        }
        let is_rule = t.len() >= 3 && t.chars().filter(|c| !c.is_whitespace()).all(|c| c == '-')
            || t.chars().filter(|c| !c.is_whitespace()).all(|c| c == '*')
                && t.chars().filter(|c| *c == '*').count() >= 3
            || t.chars().filter(|c| !c.is_whitespace()).all(|c| c == '_')
                && t.chars().filter(|c| *c == '_').count() >= 3;
        if is_rule || t.starts_with('|') || (t.starts_with('<') && t.ends_with('>')) {
            continue;
        }
        if t.starts_with("![") {
            continue;
        }
        let mut s = t.trim_start_matches('>').trim_start();
        s = strip_list_marker(s);
        b.push_line(&md_inline(s));
    }
}

fn heading(t: &str) -> Option<&str> {
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) {
        let rest = &t[hashes..];
        if rest.is_empty() || rest.starts_with(' ') {
            return Some(rest.trim().trim_end_matches('#').trim());
        }
    }
    None
}

fn strip_list_marker(s: &str) -> &str {
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = s.strip_prefix(m) {
            let r = r.trim_start();
            // Task-list checkbox.
            return r
                .strip_prefix("[ ] ")
                .or_else(|| r.strip_prefix("[x] "))
                .unwrap_or(r);
        }
    }
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let r = &s[digits..];
        if let Some(r) = r.strip_prefix(". ").or_else(|| r.strip_prefix(") ")) {
            return r.trim_start();
        }
    }
    s
}

/// Inline Markdown → plain text: links keep their label, emphasis/code marks and HTML tags go.
fn md_inline(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' if i + 1 < chars.len() => {
                out.push(chars[i + 1]);
                i += 2;
            }
            '[' => {
                // [label](url) → label
                if let Some(close) = chars[i + 1..].iter().position(|&x| x == ']') {
                    let close = i + 1 + close;
                    if chars.get(close + 1) == Some(&'(') {
                        if let Some(end) = chars[close + 2..].iter().position(|&x| x == ')') {
                            out.extend(&chars[i + 1..close]);
                            i = close + 2 + end + 1;
                            continue;
                        }
                    }
                }
                out.push(c);
                i += 1;
            }
            '<' => {
                if let Some(end) = chars[i + 1..].iter().position(|&x| x == '>') {
                    let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                    let tagish = inner
                        .trim_start_matches('/')
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic());
                    if tagish {
                        i += end + 2;
                        continue;
                    }
                }
                out.push(c);
                i += 1;
            }
            '*' | '`' | '~' => i += 1,
            '_' => {
                // Only treat underscores at word boundaries as emphasis.
                let prev = i.checked_sub(1).map(|p| chars[p]);
                let next = chars.get(i + 1).copied();
                let inner_word = prev.is_some_and(|p| p.is_alphanumeric())
                    && next.is_some_and(|n| n.is_alphanumeric());
                if inner_word {
                    out.push(c);
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    collapse_ws(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(l: &Lyrics) -> Vec<&str> {
        l.lines.iter().map(|x| x.text.as_str()).collect()
    }

    #[test]
    fn txt_sections_stanzas_and_repeats() {
        let l = parse(
            "[Verse]\n너를 처음 만난 날\n하늘이 맑았지 (x2)\n\n[Chorus]\nla la la ×3\n",
            LyricsFormat::Txt,
            ParseOptions::default(),
        );
        assert_eq!(
            texts(&l),
            ["너를 처음 만난 날", "하늘이 맑았지", "la la la"]
        );
        assert_eq!(l.lines[0].stanza, 0);
        assert_eq!(l.lines[2].stanza, 1);
        assert_eq!(l.lines[2].section.as_deref(), Some("Chorus"));
    }

    #[test]
    fn performance_notes_are_skipped_but_sung_parentheses_stay() {
        let notes = [
            "(Male)",
            "(Duet – Soft Harmony)",
            "(Ad-lib)",
            "(Ad-libs)",
            "(Instrumental only)",
            "(Acoustic Guitar)",
            "(Verse 1 - 랩 시작, 낮은 톤)",
            "(Outro Rap / Spoken Word)",
            "(Pre-Chorus - 멜로디 고조)",
            "(혼성 spoken)",
            "(Only piano, very soft)",
            "(Lo-fi beat, tape wobble)",
            "(피아노 최소 편성)",
            "(콜 앤 리스폰스)",
            "（간주）",
        ];
        let sung = [
            "(야옹~ 야옹~)",
            "(hey, wait!)",
            "(oh shine on, shine on, my boy)",
            "(no thoughts)",
            "(feel the beat)",
            "(your voice)",
            "(bridge over the river)",
            "(여기까지 왔어)",
            "(남아 있는 마음)",
            "(ooh) piano man (ooh)",
        ];
        let src = [&notes[..], &sung[..]].concat().join("\n");
        let l = parse(&src, LyricsFormat::Txt, ParseOptions::default());
        assert_eq!(l.skipped, notes);
        assert_eq!(texts(&l), sung);
        let h = parse(
            "[Chorus] (Duet)\nhello\n[F] (ooh)\n",
            LyricsFormat::Txt,
            ParseOptions::default(),
        );
        assert_eq!(texts(&h), ["hello", "(ooh)"]);
        assert_eq!(h.lines[0].section.as_deref(), Some("Chorus"));
        // In parts mode a note must not become the previous line's backing vocal either.
        let p = parse(
            "hello\n(Duet)\n(yeah)\n",
            LyricsFormat::Txt,
            ParseOptions { parts: true },
        );
        assert_eq!(p.lines[0].backing.as_deref(), Some("yeah"));
    }

    #[test]
    fn singer_labels_default_vs_parts() {
        let src = "[F] hello there (ooh)\nJohn: sing it\n(yeah yeah)\n";
        let d = parse(src, LyricsFormat::Txt, ParseOptions::default());
        assert_eq!(
            texts(&d),
            ["hello there (ooh)", "John: sing it", "(yeah yeah)"]
        );
        assert!(d.lines.iter().all(|l| l.singer.is_none()));

        let p = parse(src, LyricsFormat::Txt, ParseOptions { parts: true });
        assert_eq!(texts(&p), ["hello there", "sing it"]);
        assert_eq!(p.lines[0].singer.as_deref(), Some("F"));
        assert_eq!(p.lines[0].backing.as_deref(), Some("ooh"));
        assert_eq!(p.lines[1].singer.as_deref(), Some("John"));
        // Backing-only line attaches to the previous line.
        assert_eq!(p.lines[1].backing.as_deref(), Some("yeah yeah"));
    }

    #[test]
    fn lrc_resync_strips_times_and_reads_meta() {
        let src = "[ti:Song]\n[ar:Artist]\n[00:12.34]first line\n[00:15.00][01:20.00]<00:15.00>second <00:15.50>line\n";
        let l = parse(src, LyricsFormat::Lrc, ParseOptions::default());
        assert_eq!(texts(&l), ["first line", "second line"]);
        assert_eq!(l.meta.title.as_deref(), Some("Song"));
        assert_eq!(l.meta.artist.as_deref(), Some("Artist"));
    }

    #[test]
    fn markdown_front_matter_headings_and_inline() {
        let src = "---\ntitle: \"My Song\"\nartist: Me\n---\n# My Song\n\n## Verse 1\n- **너를** 처음 _만난_ 날\n- [하늘](https://x.y)이 맑았지\n\n```\nnot lyrics\n```\n| a | b |\n<!-- note -->\n## Chorus\n1. snake_case stays\n";
        let l = parse(src, LyricsFormat::Md, ParseOptions::default());
        assert_eq!(
            texts(&l),
            ["너를 처음 만난 날", "하늘이 맑았지", "snake_case stays"]
        );
        assert_eq!(l.meta.title.as_deref(), Some("My Song"));
        assert_eq!(l.meta.artist.as_deref(), Some("Me"));
        assert_eq!(l.lines[0].section.as_deref(), Some("Verse 1"));
        assert_eq!(l.lines[2].section.as_deref(), Some("Chorus"));
        assert_eq!(l.lines[2].stanza, 1);
    }

    #[test]
    fn decodes_bom_and_utf16() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFabc").as_deref(), Some("abc"));
        let mut le = vec![0xFF, 0xFE];
        for u in "가a".encode_utf16() {
            le.extend(u.to_le_bytes());
        }
        assert_eq!(decode_text(&le).as_deref(), Some("가a"));
    }
}

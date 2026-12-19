//! Text normalization and tokenization shared by every alignment backend.
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Hangul,
    Kana,
    Han,
    Other,
}

pub fn script_of(c: char) -> Script {
    match c as u32 {
        0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F => Script::Hangul,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Script::Kana,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF => Script::Han,
        _ => Script::Other,
    }
}

/// Characters written without spaces between words (Japanese, Chinese).
fn is_unspaced(c: char) -> bool {
    matches!(script_of(c), Script::Kana | Script::Han)
}

/// Split a lyric line into words.
///
/// Words are whitespace-separated. Japanese and Chinese have no spaces, so until a
/// morphological analyzer is added every kana/han character is its own word, with
/// small kana and the long-vowel mark kept on the preceding character.
pub fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in line.split_whitespace() {
        if !token.chars().any(is_unspaced) {
            out.push(token.to_string());
            continue;
        }
        let mut cur = String::new();
        for c in token.chars() {
            if is_unspaced(c) && !is_mora_continuation(c) {
                // Start a new word at each unspaced character, unless `cur` holds
                // only leading punctuation (e.g. an opening quote).
                if cur.chars().any(|x| x.is_alphanumeric()) {
                    out.push(std::mem::take(&mut cur));
                }
                cur.push(c);
            } else if !is_unspaced(c)
                && c.is_alphanumeric()
                && cur
                    .chars()
                    .rev()
                    .find(|x| x.is_alphanumeric())
                    .is_some_and(is_unspaced)
            {
                // Latin text glued to CJK: start a new word.
                out.push(std::mem::take(&mut cur));
                cur.push(c);
            } else {
                cur.push(c);
            }
        }
        if !cur.is_empty() {
            if !cur.chars().any(|x| x.is_alphanumeric()) && !out.is_empty() {
                // Trailing punctuation sticks to the previous word.
                let last: &mut String = out.last_mut().expect("non-empty");
                last.push_str(&cur);
            } else {
                out.push(cur);
            }
        }
    }
    out
}

/// Small kana and marks that extend the previous mora.
fn is_mora_continuation(c: char) -> bool {
    matches!(
        c,
        'ゃ' | 'ゅ'
            | 'ょ'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'ゎ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ヮ'
            | 'ー'
    )
}

/// Split a word into syllables: Hangul syllable blocks, Japanese morae.
/// Other scripts return the word itself.
pub fn syllables(word: &str) -> Vec<String> {
    let has_split = word
        .chars()
        .any(|c| matches!(script_of(c), Script::Hangul | Script::Kana));
    if !has_split {
        return vec![word.to_string()];
    }
    let mut out: Vec<String> = Vec::new();
    for c in word.chars() {
        let starts_unit = c.is_alphanumeric() && !is_mora_continuation(c);
        let prev_has_letter = out
            .last()
            .is_some_and(|s| s.chars().any(|x| x.is_alphanumeric()));
        if starts_unit && prev_has_letter || out.is_empty() {
            out.push(c.to_string());
        } else {
            out.last_mut().expect("non-empty").push(c);
        }
    }
    out
}

/// Normalized characters used for matching recognized text against lyrics.
///
/// NFKC, lowercase, punctuation and spaces removed, Hangul decomposed into jamo
/// (so a misrecognized final consonant still matches most of the syllable) and
/// katakana folded to hiragana.
pub fn norm_chars(s: &str) -> Vec<char> {
    let mut out = Vec::new();
    for c in s.nfkc().flat_map(char::to_lowercase) {
        if !c.is_alphanumeric() {
            continue;
        }
        match script_of(c) {
            Script::Hangul => {
                // NFD splits precomposed syllables into conjoining jamo.
                out.extend(std::iter::once(c).nfd());
            }
            Script::Kana if ('\u{30A1}'..='\u{30F6}').contains(&c) => {
                out.push(char::from_u32(c as u32 - 0x60).unwrap_or(c));
            }
            _ => out.push(c),
        }
    }
    out
}

/// Number of matchable characters in `s` (at least 1, used as a duration weight).
pub fn weight(s: &str) -> usize {
    norm_chars(s).len().max(1)
}

/// Rough language guess from the script of the lyrics: `ko`, `ja`, `zh` or `None`.
pub fn guess_language(s: &str) -> Option<&'static str> {
    let (mut hangul, mut kana, mut han, mut latin) = (0usize, 0usize, 0usize, 0usize);
    for c in s.chars() {
        match script_of(c) {
            Script::Hangul => hangul += 1,
            Script::Kana => kana += 1,
            Script::Han => han += 1,
            Script::Other if c.is_alphabetic() => latin += 1,
            Script::Other => {}
        }
    }
    let total = hangul + kana + han + latin;
    if total == 0 {
        return None;
    }
    if hangul * 5 >= total {
        Some("ko")
    } else if kana * 10 >= total {
        Some("ja")
    } else if han * 2 >= total {
        Some("zh")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_split_spaces_and_cjk() {
        assert_eq!(words("너를 처음 만난 날,"), ["너를", "처음", "만난", "날,"]);
        assert_eq!(words("hello, world!"), ["hello,", "world!"]);
        assert_eq!(
            words("東京へ行きましょう"),
            ["東", "京", "へ", "行", "き", "ま", "しょ", "う"]
        );
        assert_eq!(words("「愛」love"), ["「愛」", "love"]);
    }

    #[test]
    fn syllables_hangul_and_kana() {
        assert_eq!(syllables("너를,"), ["너", "를,"]);
        assert_eq!(syllables("きょう"), ["きょ", "う"]);
        assert_eq!(syllables("hello"), ["hello"]);
    }

    #[test]
    fn normalization() {
        assert_eq!(
            norm_chars("Hello, World!"),
            "helloworld".chars().collect::<Vec<_>>()
        );
        // 가 → ᄀ + ᅡ
        assert_eq!(norm_chars("가").len(), 2);
        assert_eq!(norm_chars("カタ"), norm_chars("かた"));
        assert_eq!(norm_chars("ＡＢＣ"), norm_chars("abc"));
    }

    #[test]
    fn language_guess() {
        assert_eq!(guess_language("너를 처음 만난 날 baby"), Some("ko"));
        assert_eq!(guess_language("東京へ行きましょう"), Some("ja"));
        assert_eq!(guess_language("我爱你"), Some("zh"));
        assert_eq!(guess_language("hello world"), None);
    }
}

use crate::models::OcrSettings;
use crate::validation::sanitize_phrase;

/// Normalizes noisy OCR output from game chat overlays.
///
/// Removes common `[12:34]` timestamps, collapses blank lines, drops isolated
/// noise fragments, and ensures at least `min_chars` remain.
pub fn clean_ocr_text(raw: &str, settings: &OcrSettings) -> Option<String> {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut s = sanitize_phrase(line);
        if settings.strip_timestamps {
            s = strip_leading_timestamp(&s);
        }
        // OCR on Chinese game fonts often inserts spaces between adjacent CJK glyphs.
        s = collapse_cjk_spaces(&s);
        if !s.is_empty() {
            lines.push(s);
        }
    }

    let joined = lines.join(" / ");
    let trimmed = joined.trim();
    if trimmed.chars().count() < settings.min_chars.max(1) {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn strip_leading_timestamp(s: &str) -> String {
    let bytes = s.as_bytes();
    // Matches `[12:34] `, `[01:02:03] `, `(12:34) `
    if bytes.len() >= 7 && (bytes[0] == b'[' || bytes[0] == b'(') {
        let close = if bytes[0] == b'[' { b']' } else { b')' };
        if let Some(end) = bytes.iter().position(|&b| b == close) {
            if end <= 10
                && bytes[1..end]
                    .iter()
                    .all(|b| b.is_ascii_digit() || *b == b':' || *b == b'.')
                && bytes[1..end].contains(&b':')
            {
                return s[end + 1..].trim_start().to_string();
            }
        }
    }
    s.to_string()
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3000}'..='\u{303F}' | '\u{FF00}'..='\u{FFEF}')
}

fn collapse_cjk_spaces(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for i in 0..chars.len() {
        let c = chars[i];
        if c == ' ' && i > 0 && i + 1 < chars.len() && is_cjk(chars[i - 1]) && is_cjk(chars[i + 1])
        {
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_game_chat_timestamps_and_cjk_spacing() {
        let settings = OcrSettings::default();
        let raw = "[12:34] 你 好 啊\n(01:02:03) 快 点 推 塔";
        assert_eq!(
            clean_ocr_text(raw, &settings).as_deref(),
            Some("你好啊 / 快点推塔")
        );
    }

    #[test]
    fn drops_too_short_noise() {
        let settings = OcrSettings {
            min_chars: 2,
            ..Default::default()
        };
        assert_eq!(clean_ocr_text(" [12:34] a \n", &settings), None);
    }

    #[test]
    fn keeps_ascii_word_spacing() {
        let settings = OcrSettings::default();
        assert_eq!(
            clean_ocr_text("mid diff ff 15", &settings).as_deref(),
            Some("mid diff ff 15")
        );
    }
}

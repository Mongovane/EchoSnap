use crate::error::{CoreError, Result};
use crate::models::MAX_WORD_CHARS;

/// Sanitizes raw text coming from legacy JSON, clipboard paste, or OCR.
///
/// Fixes the original C# bug (`value.Replace('\r', char.MinValue)`) which
/// silently embedded NUL bytes (`\0`) inside phrases and truncated chat input.
pub fn sanitize_phrase(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .filter(|c| !matches!(c, '\0' | '\r' | '\u{FEFF}') && (!c.is_control() || *c == ' ' || *c == '\t'))
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Validates a phrase for interactive creation or editing.
pub fn validate_phrase(input: &str) -> Result<String> {
    let cleaned = sanitize_phrase(input);
    if cleaned.is_empty() {
        return Err(CoreError::Validation("词条内容不能为空".to_string()));
    }
    let count = cleaned.chars().count();
    if count > MAX_WORD_CHARS {
        return Err(CoreError::Validation(format!(
            "词条内容不能超过 {MAX_WORD_CHARS} 字（当前 {count} 字）"
        )));
    }
    Ok(cleaned)
}

/// Validates a category name.
pub fn validate_category_name(input: &str) -> Result<String> {
    let cleaned = sanitize_phrase(input);
    if cleaned.is_empty() {
        return Err(CoreError::Validation("分类名称不能为空".to_string()));
    }
    if cleaned.chars().count() > 32 {
        return Err(CoreError::Validation("分类名称不能超过 32 字".to_string()));
    }
    Ok(cleaned)
}

/// Validates and normalizes an OpenAI-compatible API base URL.
/// Rejects insecure `http://` for non-localhost hosts to prevent leaking API keys.
pub fn validate_api_base_url(input: &str) -> Result<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(CoreError::Validation("API 地址不能为空".to_string()));
    }
    let is_https = trimmed.starts_with("https://");
    let is_local_http = trimmed.starts_with("http://localhost")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://[::1]");
    if !is_https && !is_local_http {
        return Err(CoreError::Validation(
            "为保护 API Key，远程地址必须使用 https://（仅本机 localhost 允许 http://）".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Splits multi-line clipboard text into trimmed candidate lines.
pub fn split_batch_lines(raw: &str) -> Vec<&str> {
    raw.split(['\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Strips trailing/surrounding quotes and caps reply length for game chat.
pub fn clean_ai_reply(raw: &str, max_chars: usize) -> String {
    let mut s = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    s = sanitize_phrase(&s);
    let pairs = [('"', '"'), ('\'', '\''), ('“', '”'), ('「', '」')];
    for (open, close) in pairs {
        if s.starts_with(open) && s.ends_with(close) && s.chars().count() >= 2 {
            s = s[open.len_utf8()..s.len() - close.len_utf8()]
                .trim()
                .to_string();
        }
    }
    if s.chars().count() > max_chars {
        s = s.chars().take(max_chars).collect();
    }
    s
}

/// Validates a GitHub `owner/repo` slug.
pub fn is_valid_github_repo(repo: &str) -> bool {
    let parts: Vec<&str> = repo.trim().split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_nul_and_control_bytes_from_legacy_bug() {
        let dirty = "hello\0\r\n  world\u{0007}\u{FEFF}!";
        assert_eq!(sanitize_phrase(dirty), "hello world!");
    }

    #[test]
    fn validate_phrase_checks_bounds_by_char_not_byte() {
        let zh = "好".repeat(200);
        assert!(validate_phrase(&zh).is_ok());
        let too_long = "好".repeat(201);
        assert!(validate_phrase(&too_long).is_err());
        assert!(validate_phrase("   \0\r\n  ").is_err());
    }

    #[test]
    fn validate_api_url_enforces_https_except_localhost() {
        assert_eq!(
            validate_api_base_url("https://api.x.ai/v1/").unwrap(),
            "https://api.x.ai/v1"
        );
        assert!(validate_api_base_url("http://127.0.0.1:11434/v1").is_ok());
        assert!(validate_api_base_url("http://example.com/v1").is_err());
    }

    #[test]
    fn clean_ai_reply_strips_quotes_and_caps_chars() {
        assert_eq!(clean_ai_reply("“先补好兵再说话”\n多余解释", 20), "先补好兵再说话");
        assert_eq!(clean_ai_reply("一二三四五六", 4), "一二三四");
    }

    #[test]
    fn github_repo_slug_validation() {
        assert!(is_valid_github_repo("Mongovane/ZuAnBot"));
        assert!(!is_valid_github_repo("https://github.com/Mongovane/ZuAnBot"));
        assert!(!is_valid_github_repo("onlyone"));
    }
}

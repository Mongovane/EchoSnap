use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::models::{AiSettings, MAX_SEND_CHARS};
use crate::validation::{clean_ai_reply, validate_api_base_url};

#[derive(Debug, Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    max_tokens: u32,
    temperature: f32,
    stream: bool,
}

#[derive(Debug, Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct ChatChoiceMessage {
    content: String,
}

#[derive(Debug, Deserialize)]
struct ApiErrorEnvelope {
    error: Option<ApiErrorBody>,
}

#[derive(Debug, Deserialize)]
struct ApiErrorBody {
    message: Option<String>,
}

/// Calls xAI (`grok-3-fast`) or any OpenAI-compatible `/chat/completions` endpoint.
pub async fn generate_reply(
    settings: &AiSettings,
    api_key: &str,
    ocr_text: &str,
) -> Result<String> {
    let mut items = generate_candidates(settings, api_key, ocr_text, 1).await?;
    items
        .pop()
        .ok_or_else(|| CoreError::Ai("模型返回了空内容".to_string()))
}

/// Generates 1..=3 distinct short replies so preview mode lets users pick fast with hotkeys.
pub async fn generate_candidates(
    settings: &AiSettings,
    api_key: &str,
    ocr_text: &str,
    count: u8,
) -> Result<Vec<String>> {
    if !settings.enabled {
        return Err(CoreError::Ai("AI 回复功能已在设置中关闭".to_string()));
    }
    let key = api_key.trim();
    if key.is_empty() {
        return Err(CoreError::Ai(
            "尚未配置 API Key，请在「AI 与 OCR」设置中保存密钥".to_string(),
        ));
    }
    let base = validate_api_base_url(&settings.base_url)?;
    let url = format!("{base}/chat/completions");
    let timeout = Duration::from_secs(settings.timeout_secs.clamp(3, 60));
    let temperature = (settings.temperature_percent.min(150) as f32) / 100.0;
    let wanted = count.clamp(1, 3);

    let system_prompt = if wanted > 1 {
        format!(
            "{}\n请给出 {wanted} 条不同风格的候选回复，每行一条，不要编号、引号或多余解释。",
            settings.system_prompt.trim()
        )
    } else {
        settings.system_prompt.trim().to_string()
    };

    let body = ChatCompletionRequest {
        model: settings.model.trim(),
        messages: vec![
            ChatMessage {
                role: "system",
                content: &system_prompt,
            },
            ChatMessage {
                role: "user",
                content: ocr_text.trim(),
            },
        ],
        max_tokens: settings.max_tokens.clamp(16, 512),
        temperature,
        stream: false,
    };

    let client = reqwest::Client::builder().timeout(timeout).build()?;
    let resp = client
        .post(&url)
        .bearer_auth(key)
        .json(&body)
        .send()
        .await?;

    let status = resp.status();
    let text = resp.text().await?;
    if !status.is_success() {
        let detail = serde_json::from_str::<ApiErrorEnvelope>(&text)
            .ok()
            .and_then(|e| e.error)
            .and_then(|e| e.message)
            .unwrap_or_else(|| text.chars().take(200).collect());
        return Err(CoreError::Ai(format!("HTTP {}: {}", status.as_u16(), detail)));
    }

    let parsed: ChatCompletionResponse = serde_json::from_str(&text)
        .map_err(|e| CoreError::Ai(format!("响应解析失败：{e}")))?;
    let raw_reply = parsed
        .choices
        .into_iter()
        .next()
        .map(|c| c.message.content)
        .unwrap_or_default();

    let mut out = Vec::new();
    for line in raw_reply.lines() {
        let stripped = line
            .trim()
            .trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '、' | ')' | '-' | ' '));
        let cleaned = clean_ai_reply(stripped, MAX_SEND_CHARS);
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
            if out.len() >= wanted as usize {
                break;
            }
        }
    }
    if out.is_empty() {
        let fallback = clean_ai_reply(&raw_reply, MAX_SEND_CHARS);
        if !fallback.is_empty() {
            out.push(fallback);
        }
    }
    if out.is_empty() {
        return Err(CoreError::Ai("模型返回了空内容".to_string()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn empty_api_key_fails_fast() {
        let err = generate_reply(&AiSettings::default(), "   ", "test")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("API Key"));
    }
}

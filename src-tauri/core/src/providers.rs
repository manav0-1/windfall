use crate::action::{Action, ActionError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Openai,
    Anthropic,
    Gemini,
    Openrouter,
    Ollama,
}

impl ProviderKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai" => Some(Self::Openai),
            "anthropic" => Some(Self::Anthropic),
            "gemini" => Some(Self::Gemini),
            "openrouter" => Some(Self::Openrouter),
            "ollama" => Some(Self::Ollama),
            _ => None,
        }
    }

    pub fn env_key(self) -> Option<&'static str> {
        match self {
            Self::Openai => Some("OPENAI_API_KEY"),
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
            Self::Gemini => Some("GEMINI_API_KEY"),
            Self::Openrouter => Some("OPENROUTER_API_KEY"),
            Self::Ollama => None,
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Openai => "gpt-4.1-mini",
            Self::Anthropic => "claude-sonnet-4-5",
            Self::Gemini => "gemini-2.5-flash",
            Self::Openrouter => "openai/gpt-4.1-mini",
            Self::Ollama => "llama3.2-vision",
        }
    }

    pub fn needs_key(self) -> bool {
        !matches!(self, Self::Ollama)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRequest {
    pub provider: ProviderKind,
    pub model: String,
    pub api_key: Option<String>,
    pub system: String,
    pub user: String,
    pub image_base64: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

fn trim_base(base: Option<&str>, fallback: &str) -> String {
    base.unwrap_or(fallback).trim_end_matches('/').to_string()
}

pub fn build_http_request(req: &ModelRequest) -> Result<HttpRequest, String> {
    let model = req.model.trim();
    if model.is_empty() {
        return Err("model name is empty".into());
    }
    let key = req
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    if req.provider.needs_key() && key.is_none() {
        return Err(format!(
            "{} needs an API key ({})",
            req.provider.env_key().unwrap_or("key"),
            req.provider.env_key().unwrap_or("")
        ));
    }
    let mut headers = BTreeMap::new();
    headers.insert("Content-Type".into(), "application/json".into());
    match req.provider {
        ProviderKind::Openai | ProviderKind::Openrouter | ProviderKind::Ollama => {
            let default_base = match req.provider {
                ProviderKind::Openai => "https://api.openai.com/v1",
                ProviderKind::Openrouter => "https://openrouter.ai/api/v1",
                _ => "http://localhost:11434/v1",
            };
            let base = trim_base(req.base_url.as_deref(), default_base);
            if let Some(key) = key {
                headers.insert("Authorization".into(), format!("Bearer {key}"));
            }
            let mut content = vec![serde_json::json!({"type": "text", "text": req.user})];
            if let Some(image) = &req.image_base64 {
                let url = if image.starts_with("data:") {
                    image.clone()
                } else {
                    format!("data:image/png;base64,{image}")
                };
                content.push(serde_json::json!({"type": "image_url", "image_url": {"url": url}}));
            }
            let body = serde_json::json!({
                "model": model,
                "temperature": 0,
                "messages": [
                    {"role": "system", "content": req.system},
                    {"role": "user", "content": content}
                ]
            });
            Ok(HttpRequest {
                url: format!("{base}/chat/completions"),
                headers,
                body: body.to_string(),
            })
        }
        ProviderKind::Anthropic => {
            let base = trim_base(req.base_url.as_deref(), "https://api.anthropic.com/v1");
            headers.insert("x-api-key".into(), key.unwrap_or("").into());
            headers.insert("anthropic-version".into(), "2023-06-01".into());
            let mut content = vec![serde_json::json!({"type": "text", "text": req.user})];
            if let Some(image) = &req.image_base64 {
                let data = image
                    .split_once("base64,")
                    .map(|(_, rest)| rest)
                    .unwrap_or(image);
                content.push(serde_json::json!({
                    "type": "image",
                    "source": {"type": "base64", "media_type": "image/png", "data": data}
                }));
            }
            let body = serde_json::json!({
                "model": model,
                "max_tokens": 512,
                "system": req.system,
                "messages": [{"role": "user", "content": content}]
            });
            Ok(HttpRequest {
                url: format!("{base}/messages"),
                headers,
                body: body.to_string(),
            })
        }
        ProviderKind::Gemini => {
            let base = trim_base(
                req.base_url.as_deref(),
                "https://generativelanguage.googleapis.com/v1beta",
            );
            headers.insert("x-goog-api-key".into(), key.unwrap_or("").into());
            let mut parts = vec![serde_json::json!({"text": req.user})];
            if let Some(image) = &req.image_base64 {
                let data = image
                    .split_once("base64,")
                    .map(|(_, rest)| rest)
                    .unwrap_or(image);
                parts.push(serde_json::json!({
                    "inline_data": {"mime_type": "image/png", "data": data}
                }));
            }
            let body = serde_json::json!({
                "system_instruction": {"parts": [{"text": req.system}]},
                "contents": [{"role": "user", "parts": parts}],
                "generationConfig": {"temperature": 0}
            });
            Ok(HttpRequest {
                url: format!("{base}/models/{model}:generateContent"),
                headers,
                body: body.to_string(),
            })
        }
    }
}

pub fn extract_reply_text(provider: ProviderKind, body: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "provider reply was not JSON".to_string())?;
    if let Some(message) = value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
    {
        return Err(format!("provider error: {message}"));
    }
    let text = match provider {
        ProviderKind::Openai | ProviderKind::Openrouter | ProviderKind::Ollama => value
            .pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .map(str::to_string),
        ProviderKind::Anthropic => value
            .pointer("/content/0/text")
            .and_then(|c| c.as_str())
            .map(str::to_string),
        ProviderKind::Gemini => value
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|c| c.as_str())
            .map(str::to_string),
    };
    text.ok_or_else(|| "provider reply had no text".to_string())
}

pub fn parse_model_action(
    provider: ProviderKind,
    body: &str,
    screen_width: i32,
    screen_height: i32,
) -> Result<Action, String> {
    let text = extract_reply_text(provider, body)?;
    Action::parse(&text, screen_width, screen_height).map_err(|e: ActionError| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(provider: ProviderKind, key: Option<&str>) -> ModelRequest {
        ModelRequest {
            provider,
            model: provider.default_model().into(),
            api_key: key.map(str::to_string),
            system: "sys".into(),
            user: "look".into(),
            image_base64: None,
            base_url: None,
        }
    }

    #[test]
    fn builds_requests_for_all_five_providers() {
        let openai = build_http_request(&base(ProviderKind::Openai, Some("sk-test"))).unwrap();
        assert_eq!(openai.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(openai.headers["Authorization"], "Bearer sk-test");
        let anthropic = build_http_request(&base(ProviderKind::Anthropic, Some("k"))).unwrap();
        assert_eq!(anthropic.url, "https://api.anthropic.com/v1/messages");
        assert_eq!(anthropic.headers["x-api-key"], "k");
        let gemini = build_http_request(&base(ProviderKind::Gemini, Some("g"))).unwrap();
        assert!(gemini
            .url
            .ends_with("/models/gemini-2.5-flash:generateContent"));
        let openrouter = build_http_request(&base(ProviderKind::Openrouter, Some("o"))).unwrap();
        assert_eq!(
            openrouter.url,
            "https://openrouter.ai/api/v1/chat/completions"
        );
        let ollama = build_http_request(&base(ProviderKind::Ollama, None)).unwrap();
        assert_eq!(ollama.url, "http://localhost:11434/v1/chat/completions");
        assert!(!ollama.headers.contains_key("Authorization"));
    }

    #[test]
    fn rejects_missing_key_and_attaches_images() {
        let err = build_http_request(&base(ProviderKind::Openai, None)).unwrap_err();
        assert!(err.contains("OPENAI_API_KEY"));
        let mut req = base(ProviderKind::Gemini, Some("g"));
        req.image_base64 = Some("iVBORw0KGgo=".into());
        let http = build_http_request(&req).unwrap();
        let body: serde_json::Value = serde_json::from_str(&http.body).unwrap();
        assert_eq!(
            body["contents"][0]["parts"][1]["inline_data"]["data"],
            "iVBORw0KGgo="
        );
    }

    #[test]
    fn parses_replies_from_each_provider() {
        let openai =
            r#"{"choices":[{"message":{"content":"{\"action\":\"done\",\"summary\":\"ok\"}"}}]}"#;
        let anthropic =
            r#"{"content":[{"type":"text","text":"{\"action\":\"done\",\"summary\":\"ok\"}"}]}"#;
        let gemini = r#"{"candidates":[{"content":{"parts":[{"text":"{\"action\":\"done\",\"summary\":\"ok\"}"}]}}]}"#;
        for (provider, body) in [
            (ProviderKind::Openai, openai),
            (ProviderKind::Openrouter, openai),
            (ProviderKind::Ollama, openai),
            (ProviderKind::Anthropic, anthropic),
            (ProviderKind::Gemini, gemini),
        ] {
            let action = parse_model_action(provider, body, 100, 100).unwrap();
            assert_eq!(
                action,
                Action::Done {
                    summary: "ok".into()
                }
            );
        }
        let error = r#"{"error":{"message":"bad key"}}"#;
        assert!(extract_reply_text(ProviderKind::Openai, error)
            .unwrap_err()
            .contains("bad key"));
    }
}

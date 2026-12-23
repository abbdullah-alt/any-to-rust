use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LlmProvider {
    Ollama,
    Gemini,
    OpenAi,
    Anthropic,
}

impl LlmProvider {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "ollama" | "local" => Some(Self::Ollama),
            "gemini" | "google" => Some(Self::Gemini),
            "openai" | "gpt" => Some(Self::OpenAi),
            "anthropic" | "claude" => Some(Self::Anthropic),
            _ => None,
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Ollama => "qwen2.5-coder:7b",
            Self::Gemini => "gemini-2.5-flash",
            Self::OpenAi => "gpt-4o-mini",
            Self::Anthropic => "claude-3-5-sonnet-latest",
        }
    }

    pub fn env_var(self) -> Option<&'static str> {
        match self {
            Self::Ollama => None,
            Self::Gemini => Some("GEMINI_API_KEY"),
            Self::OpenAi => Some("OPENAI_API_KEY"),
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub provider: LlmProvider,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

impl LlmConfig {
    pub fn resolved_model(&self) -> String {
        self.model
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.provider.default_model().to_string())
    }

    pub fn resolved_api_key(&self) -> Option<String> {
        if let Some(k) = &self.api_key {
            if !k.trim().is_empty() {
                return Some(k.trim().to_string());
            }
        }
        self.provider
            .env_var()
            .and_then(|var| std::env::var(var).ok())
            .filter(|s| !s.trim().is_empty())
    }
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("Missing API key for provider '{0}'. Set {1} or pass api_key.")]
    MissingApiKey(String, String),
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Provider returned error status {0}: {1}")]
    ApiError(u16, String),
    #[error("Unexpected response format from provider: {0}")]
    ParseError(String),
}

const SYSTEM_PROMPT: &str = "You are Oxidize, an expert compiler engineer specializing in translating any programming language into clean, idiomatic, self-contained Rust (Edition 2021) that compiles with rustc using only the Rust standard library unless crates are unavoidable. Return ONLY raw Rust source code with no markdown fences and no prose explanations.";

/// Translates arbitrary source code into Rust using the configured LLM provider.
pub async fn translate_to_rust(
    source: &str,
    source_lang: &str,
    config: &LlmConfig,
) -> Result<String, LlmError> {
    let user_prompt = format!(
        "Translate the following {} source code into idiomatic, compiling Rust (Edition 2021).\n\
         Preserve logic, function names, and behavior. Return ONLY Rust code.\n\n{}",
        source_lang, source
    );
    let raw = complete(SYSTEM_PROMPT, &user_prompt, config).await?;
    Ok(strip_code_fences(&raw))
}

/// Refines deterministic Rust output (optionally fixing real `rustc` compiler errors).
pub async fn refine_rust(
    original_source: &str,
    source_lang: &str,
    draft_rust: &str,
    compiler_errors: Option<&str>,
    config: &LlmConfig,
) -> Result<String, LlmError> {
    let error_section = match compiler_errors {
        Some(errs) if !errs.trim().is_empty() => format!(
            "\n\nThe current Rust draft failed `rustc` with these diagnostics:\n{}\n\nFix all compiler and borrow-checker errors.",
            errs
        ),
        _ => "\n\nImprove ergonomics, ownership, and idiomatic Rust style while keeping the code compiling cleanly.".to_string(),
    };

    let user_prompt = format!(
        "Original {} source:\n{}\n\nDeterministic Rust draft:\n{}{}\n\nReturn ONLY the final Rust source code.",
        source_lang, original_source, draft_rust, error_section
    );
    let raw = complete(SYSTEM_PROMPT, &user_prompt, config).await?;
    Ok(strip_code_fences(&raw))
}

async fn complete(system: &str, user: &str, config: &LlmConfig) -> Result<String, LlmError> {
    let client = reqwest::Client::new();
    let model = config.resolved_model();

    match config.provider {
        LlmProvider::Ollama => {
            let base = config
                .base_url
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "http://127.0.0.1:11434".to_string());
            let url = format!("{}/api/chat", base.trim_end_matches('/'));
            let resp = client
                .post(&url)
                .json(&json!({
                    "model": model,
                    "stream": false,
                    "messages": [
                        { "role": "system", "content": system },
                        { "role": "user", "content": user }
                    ]
                }))
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(LlmError::ApiError(status.as_u16(), text));
            }
            let v: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| LlmError::ParseError(e.to_string()))?;
            v.pointer("/message/content")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| LlmError::ParseError(text))
        }
        LlmProvider::Gemini => {
            let key = config.resolved_api_key().ok_or_else(|| {
                LlmError::MissingApiKey("gemini".to_string(), "GEMINI_API_KEY".to_string())
            })?;
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model, key
            );
            let resp = client
                .post(&url)
                .json(&json!({
                    "systemInstruction": { "parts": [{ "text": system }] },
                    "contents": [{ "role": "user", "parts": [{ "text": user }] }]
                }))
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(LlmError::ApiError(status.as_u16(), text));
            }
            let v: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| LlmError::ParseError(e.to_string()))?;
            v.pointer("/candidates/0/content/parts/0/text")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| LlmError::ParseError(text))
        }
        LlmProvider::OpenAi => {
            let key = config.resolved_api_key().ok_or_else(|| {
                LlmError::MissingApiKey("openai".to_string(), "OPENAI_API_KEY".to_string())
            })?;
            let base = config
                .base_url
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
            let url = format!("{}/chat/completions", base.trim_end_matches('/'));
            let resp = client
                .post(&url)
                .bearer_auth(key)
                .json(&json!({
                    "model": model,
                    "messages": [
                        { "role": "system", "content": system },
                        { "role": "user", "content": user }
                    ]
                }))
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(LlmError::ApiError(status.as_u16(), text));
            }
            let v: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| LlmError::ParseError(e.to_string()))?;
            v.pointer("/choices/0/message/content")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| LlmError::ParseError(text))
        }
        LlmProvider::Anthropic => {
            let key = config.resolved_api_key().ok_or_else(|| {
                LlmError::MissingApiKey("anthropic".to_string(), "ANTHROPIC_API_KEY".to_string())
            })?;
            let url = "https://api.anthropic.com/v1/messages";
            let resp = client
                .post(url)
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": model,
                    "max_tokens": 4096,
                    "system": system,
                    "messages": [
                        { "role": "user", "content": user }
                    ]
                }))
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(LlmError::ApiError(status.as_u16(), text));
            }
            let v: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| LlmError::ParseError(e.to_string()))?;
            v.pointer("/content/0/text")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| LlmError::ParseError(text))
        }
    }
}

pub fn strip_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest
            .split_once('\n')
            .map(|(_, body)| body)
            .unwrap_or(rest);
        after_lang
            .trim_end()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim()
            .to_string()
    } else {
        trimmed.to_string()
    }
}

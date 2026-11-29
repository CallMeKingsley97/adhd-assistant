//! OpenAI 兼容端点（通义 / 豆包 / 智谱 / DeepSeek 国内站 / 本地 Ollama 均可）。

use async_trait::async_trait;

use crate::llm::provider::{
    CompletionRequest, CompletionResponse, LlmProvider, ProviderConfig, ProviderError, TokenUsage,
};

/// 一个可配置的 OpenAI 兼容 provider。
pub struct OpenAiCompatProvider {
    cfg: ProviderConfig,
    client: reqwest::Client,
}

impl OpenAiCompatProvider {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        cfg.validate()?;
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(cfg.timeout_total_ms))
            .build()
            .map_err(|_| ProviderError::Config("HTTP 客户端创建失败".into()))?;
        Ok(Self { cfg, client })
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.cfg.base_url.trim_end_matches('/'))
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    fn name(&self) -> &'static str {
        "openai_compat"
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = serde_json::json!({
            "model": self.cfg.model,
            "messages": [
                {"role": "system", "content": req.system},
                {"role": "user", "content": req.user}
            ],
            "temperature": (req.temperature_percent as f64) / 100.0,
            "max_tokens": req.max_tokens,
            "response_format": if req.json_mode {
                serde_json::json!({"type": "json_object"})
            } else {
                serde_json::Value::Null
            },
            "stream": false
        });

        let resp = self
            .client
            .post(self.endpoint())
            .bearer_auth(&self.cfg.api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(ProviderError::RateLimited);
        }
        if status.is_server_error() {
            return Err(ProviderError::Server(format!("HTTP {}", status.as_u16())));
        }
        if !status.is_success() {
            // 不读取响应体里的细节，避免把可能回显的提示词带进日志
            return Err(ProviderError::Server(format!("HTTP {}", status.as_u16())));
        }

        let raw: serde_json::Value = resp.json().await.map_err(|_| ProviderError::Malformed)?;

        let text = raw
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .ok_or(ProviderError::Malformed)?
            .to_string();

        let usage = TokenUsage {
            prompt_tokens: raw
                .pointer("/usage/prompt_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            completion_tokens: raw
                .pointer("/usage/completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
        };

        Ok(CompletionResponse { text, usage })
    }
}

fn map_reqwest_error(e: reqwest::Error) -> ProviderError {
    if e.is_timeout() {
        ProviderError::Timeout
    } else if e.is_connect() || e.is_request() {
        ProviderError::Network
    } else {
        ProviderError::Malformed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(base: &str) -> ProviderConfig {
        ProviderConfig {
            base_url: base.into(),
            model: "m".into(),
            api_key: "k".into(),
            timeout_total_ms: 2000,
            timeout_first_token_ms: 500,
        }
    }

    #[test]
    fn constructs_with_valid_config() {
        let p = OpenAiCompatProvider::new(cfg("https://api.example.cn/v1"));
        assert!(p.is_ok());
    }

    #[test]
    fn rejects_invalid_config_at_construction() {
        let p = OpenAiCompatProvider::new(cfg("http://evil.example.com/v1"));
        assert!(p.is_err(), "远程 http 应在构造期被拒");
    }

    #[test]
    fn endpoint_trim_trailing_slash() {
        let p = OpenAiCompatProvider::new(cfg("https://api.example.cn/v1/")).unwrap();
        assert_eq!(p.endpoint(), "https://api.example.cn/v1/chat/completions");
    }
}

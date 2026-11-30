//! Provider 抽象。所有具体实现只关心「发一次请求、拿回文本或流」，不做校验与兜底。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// 单次调用的 token 用量。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
}

impl TokenUsage {
    pub fn total(self) -> u32 {
        self.prompt_tokens + self.completion_tokens
    }
}

/// Provider 配置。密钥不落盘明文，由调用方从 OS Keychain 取出后传入。
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    /// 例如 `https://example.cn/v1`，**不得硬编码**在代码中
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    /// 单次请求超时（总时长）
    pub timeout_total_ms: u64,
    /// 首 token 超时
    pub timeout_first_token_ms: u64,
}

/// `Debug` 必须打码：这份配置会被 `tracing` 的 `{:?}`、断言失败信息和崩溃报告
/// 顺手打印出来，密钥一旦进了日志就等于落盘明文。
impl std::fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"<redacted>")
            .field("timeout_total_ms", &self.timeout_total_ms)
            .field("timeout_first_token_ms", &self.timeout_first_token_ms)
            .finish()
    }
}

impl ProviderConfig {
    pub const DEFAULT_TOTAL_TIMEOUT_MS: u64 = 8_000;
    pub const DEFAULT_FIRST_TOKEN_TIMEOUT_MS: u64 = 3_000;

    /// 做最小校验：不打印密钥，只校验非空与 URL 形态。
    ///
    /// URL 白名单与 `adhd_domain::llm::base_url_is_allowed` 同源：前缀匹配会被
    /// `127.0.0.1.evil.com`、`localhost@evil.com` 这类构造域名绕过。
    pub fn validate(&self) -> Result<(), ProviderError> {
        if self.base_url.trim().is_empty() {
            return Err(ProviderError::Config("base_url 未配置".into()));
        }
        if !adhd_domain::llm::base_url_is_allowed(&self.base_url) {
            return Err(ProviderError::Config(
                "base_url 必须是 https，或指向本机 http".into(),
            ));
        }
        if self.model.trim().is_empty() {
            return Err(ProviderError::Config("model 未配置".into()));
        }
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::Config("api_key 未配置".into()));
        }
        Ok(())
    }
}

/// Provider 错误。不携带任何提示词或用户原文。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("provider 配置无效: {0}")]
    Config(String),
    #[error("网络不可达")]
    Network,
    #[error("请求超时")]
    Timeout,
    #[error("被服务端限流")]
    RateLimited,
    #[error("服务端错误: {0}")]
    Server(String),
    #[error("响应解析失败")]
    Malformed,
}

/// 一次请求的输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRequest {
    pub system: String,
    pub user: String,
    /// 要求返回 JSON 对象
    pub json_mode: bool,
    pub temperature_percent: u8,
    pub max_tokens: u32,
}impl CompletionRequest {
    /// 重试时降温 0.2（以百分比表达，避免浮点）。
    pub fn cooled_down(&self) -> Self {
        Self {
            temperature_percent: self.temperature_percent.saturating_sub(20),
            ..self.clone()
        }
    }
}

/// 一次请求的输出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionResponse {
    pub text: String,
    pub usage: TokenUsage,
}

/// 流式回调：每收到一段增量文本调用一次。
pub type StreamSink<'a> = &'a mut (dyn FnMut(&str) + Send);

/// HTTP 状态码 → `ProviderError` 的统一映射（两个真实 Provider 共用）。
///
/// 错误文本只含状态码，**不读响应体**：响应体可能回显用户提示词，
/// 读出来就会进 tracing。
pub fn status_to_error(status: u16) -> ProviderError {
    match status {
        // Anthropic 过载用 529；OpenAI 侧限流用 429。
        429 | 529 => ProviderError::RateLimited,
        400 | 401 | 403 | 404 => ProviderError::Config(format!("HTTP {status}")),
        500..=599 => ProviderError::Server(format!("HTTP {status}")),
        _ => ProviderError::Server(format!("HTTP {status}")),
    }
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &'static str;

    /// 非流式调用。
    async fn complete(
        &self,
        req: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError>;

    /// 多轮调用：`history` 为「当前 user 之前」的消息，顺序从旧到新。
    ///
    /// 默认实现把历史按「用户：/助手：」折叠进 user，仅作为测试替身兜底；
    /// 真实 Provider 必须覆写，把 role 语义传给服务端。
    async fn complete_chat(
        &self,
        req: &CompletionRequest,
        history: &[adhd_domain::plan_chat::ChatTurn],
    ) -> Result<CompletionResponse, ProviderError> {
        let mut folded = String::new();
        for turn in history {
            let prefix = match turn.role {
                adhd_domain::plan_chat::ChatRole::User => "用户：",
                adhd_domain::plan_chat::ChatRole::Assistant => "助手：",
            };
            folded.push_str(prefix);
            folded.push_str(turn.text.trim());
            folded.push('\n');
        }
        folded.push_str(&req.user);
        self.complete(&CompletionRequest {
            system: req.system.clone(),
            user: folded,
            json_mode: req.json_mode,
            temperature_percent: req.temperature_percent,
            max_tokens: req.max_tokens,
        })
        .await
    }

    /// 流式调用。默认实现退化为一次性返回（便于 mock 与测试）。
    async fn complete_streaming(
        &self,
        req: &CompletionRequest,
        sink: StreamSink<'_>,
    ) -> Result<CompletionResponse, ProviderError> {
        let resp = self.complete(req).await?;
        sink(&resp.text);
        Ok(resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> ProviderConfig {
        ProviderConfig {
            base_url: "https://api.example.cn/v1".into(),
            model: "test-model".into(),
            api_key: "sk-test".into(),
            timeout_total_ms: 8000,
            timeout_first_token_ms: 3000,
        }
    }

    #[test]
    fn debug_never_prints_the_api_key() {
        // `{:?}` 会出现在 tracing、assert 失败和崩溃报告里；密钥进去就等于
        // 落了明文日志。这条测试守住「打码」这个不变量。
        let rendered = format!("{:?}", cfg());
        assert!(
            !rendered.contains("sk-test"),
            "Debug 输出不得包含密钥: {rendered}"
        );
        assert!(rendered.contains("<redacted>"));
        assert!(rendered.contains("api.example.cn"), "其余字段照常可见");
    }

    #[test]
    fn rejects_empty_key_without_leaking_it() {
        let mut c = cfg();
        c.api_key = String::new();
        let err = c.validate().unwrap_err();
        let msg = err.to_string();
        assert!(!msg.contains("sk-test"), "错误信息不得回显密钥");
        assert!(msg.contains("api_key"));
    }

    #[test]
    fn rejects_plain_http_remote() {
        let mut c = cfg();
        c.base_url = "http://api.example.cn/v1".into();
        assert!(c.validate().is_err(), "远程明文 http 必须拒绝");
    }

    #[test]
    fn allows_localhost_http_for_dev() {
        for url in [
            "http://127.0.0.1:8080/v1",
            "http://localhost:11434/v1",
            "http://[::1]:11434/v1",
        ] {
            let mut c = cfg();
            c.base_url = url.into();
            assert!(c.validate().is_ok(), "{url} 应允许用于本地模型");
        }
    }

    #[test]
    fn rejects_host_prefix_and_userinfo_bypasses() {
        // 前缀匹配放行过的两种构造：host 实际是 evil.com。
        for url in [
            "http://127.0.0.1.evil.com/v1",
            "http://localhost.evil.com/v1",
            "http://localhost@evil.com/v1",
        ] {
            let mut c = cfg();
            c.base_url = url.into();
            assert!(
                c.validate().is_err(),
                "{url} 会把 Key 明文发往远程主机，必须拒绝"
            );
        }
    }

    #[test]
    fn cooldown_reduces_temperature_by_twenty() {
        let r = CompletionRequest {
            system: "s".into(),
            user: "u".into(),
            json_mode: true,
            temperature_percent: 70,
            max_tokens: 512,
        };
        assert_eq!(r.cooled_down().temperature_percent, 50);
        // 不会下溢
        let cold = CompletionRequest {
            temperature_percent: 10,
            ..r
        };
        assert_eq!(cold.cooled_down().temperature_percent, 0);
    }

    #[test]
    fn token_usage_total() {
        let u = TokenUsage {
            prompt_tokens: 600,
            completion_tokens: 450,
        };
        assert_eq!(u.total(), 1050);
    }

    #[test]
    fn status_mapping_matches_contract() {
        // 技术方案 §3.3.3：429/529 → 限流；400/401/403/404 → 配置；5xx → 服务端。
        for status in [429u16, 529] {
            assert_eq!(status_to_error(status), ProviderError::RateLimited);
        }
        for status in [400u16, 401, 403, 404] {
            assert!(matches!(status_to_error(status), ProviderError::Config(_)));
        }
        for status in [500u16, 502, 503, 599] {
            assert!(matches!(status_to_error(status), ProviderError::Server(_)));
        }
        assert!(matches!(status_to_error(418), ProviderError::Server(_)));
        // 错误文本只含状态码
        assert!(!status_to_error(401).to_string().contains("key"));
    }

    struct EchoProvider;

    #[async_trait]
    impl LlmProvider for EchoProvider {
        fn name(&self) -> &'static str {
            "echo"
        }
        async fn complete(
            &self,
            req: &CompletionRequest,
        ) -> Result<CompletionResponse, ProviderError> {
            Ok(CompletionResponse {
                text: req.user.clone(),
                usage: TokenUsage::default(),
            })
        }
    }

    #[tokio::test]
    async fn default_complete_chat_folds_history_into_user() {
        use adhd_domain::plan_chat::{ChatRole, ChatTurn};
        let provider = EchoProvider;
        let req = CompletionRequest {
            system: "sys".into(),
            user: "最新一句".into(),
            json_mode: false,
            temperature_percent: 40,
            max_tokens: 100,
        };
        let history = vec![
            ChatTurn {
                role: ChatRole::User,
                text: "第一句".into(),
            },
            ChatTurn {
                role: ChatRole::Assistant,
                text: "回一句".into(),
            },
        ];
        let out = provider.complete_chat(&req, &history).await.unwrap();
        assert!(out.text.contains("用户：第一句"));
        assert!(out.text.contains("助手：回一句"));
        assert!(out.text.ends_with("最新一句"), "当前 user 必须排在末尾");
    }
}

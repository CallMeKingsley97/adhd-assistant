//! 用户自带 LLM 的配置契约（技术方案 §3.3.1）。
//!
//! 密钥约束：
//! - `LlmProfile::api_key` 只允许存在于加密 KV 与进程内存；
//! - `Debug` 手写打码，任何 `{:?}`、tracing、崩溃报告都不会带出明文；
//! - 校验错误只描述字段名与长度，**绝不回显字段值**。

use serde::{Deserialize, Serialize};

use crate::error::{AppError, ErrorCode};

/// 最多保存的模型配置数量。
pub const MAX_LLM_PROFILES: usize = 8;

/// 协议类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProtocol {
    /// OpenAI 兼容端点（`{base_url}/chat/completions`）。
    #[serde(rename = "openai_compat")]
    OpenAiCompat,
    /// Anthropic Messages 原生端点（`{base_url}/messages`）。
    #[serde(rename = "anthropic_messages")]
    AnthropicMessages,
}

impl LlmProtocol {
    /// wire 名称（与设置表单、api-docs 一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            LlmProtocol::OpenAiCompat => "openai_compat",
            LlmProtocol::AnthropicMessages => "anthropic_messages",
        }
    }
}

/// 一套模型连接配置。
///
/// `Debug` 手写：`ProviderConfig` 的既有约束是密钥永不出现在日志里，
/// 这份配置同样会被断言失败信息与 tracing 顺手打印。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProfile {
    /// UUIDv7 字符串。
    pub id: String,
    /// trim 后 1..=40 字符。
    pub name: String,
    pub protocol: LlmProtocol,
    /// 1..=200；`https://` 或本机 `http://127.0.0.1` / `http://localhost`。
    pub base_url: String,
    /// 1..=80 字符。
    pub model: String,
    /// 1..=200 字符；仅存在于加密 KV 与内存。
    pub api_key: String,
}

impl std::fmt::Debug for LlmProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmProfile")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

impl LlmProfile {
    /// 字段校验。错误统一 `E001`，detail 只允许出现字段名与长度。
    pub fn validate(&self) -> Result<(), AppError> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(invalid("name 必须为 1..=40 字符"));
        }
        let model = self.model.trim();
        if model.is_empty() || model.chars().count() > 80 {
            return Err(invalid("model 必须为 1..=80 字符"));
        }
        let base = self.base_url.trim().trim_end_matches('/');
        if base.is_empty() || base.chars().count() > 200 {
            return Err(invalid("base_url 必须为 1..=200 字符"));
        }
        if !base_url_is_allowed(base) {
            return Err(invalid("base_url 必须是 https，或指向本机 http"));
        }
        if self.api_key.is_empty() || self.api_key.chars().count() > 200 {
            return Err(invalid("api_key 必须为 1..=200 字符"));
        }
        Ok(())
    }

    /// 生成对外摘要。`has_api_key` 是布尔，**不回显 Key 的任何片段**。
    pub fn summary(&self, active: bool) -> LlmProfileSummary {
        LlmProfileSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            protocol: self.protocol,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            has_api_key: !self.api_key.is_empty(),
            active,
        }
    }
}

/// 设置页列表使用的摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProfileSummary {
    pub id: String,
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    /// 永远不回显 Key 的任何片段。
    pub has_api_key: bool,
    pub active: bool,
}

/// 保存配置的输入。`id = None` 表示新建。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProfileInput {
    pub id: Option<String>,
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    /// `None` = 更新时保留旧 Key；新建时必须给出。
    pub api_key: Option<String>,
}

/// `Debug` 手写：入参同样携带 Key 原文，不能让它进 `{:?}`、断言失败信息或日志。
impl std::fmt::Debug for LlmProfileInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key = match &self.api_key {
            Some(_) => "Some(\"<redacted>\")",
            None => "None",
        };
        f.debug_struct("LlmProfileInput")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &format_args!("{key}"))
            .finish()
    }
}

/// 测试连接结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model: String,
    pub protocol: LlmProtocol,
}

fn invalid(detail: &'static str) -> AppError {
    AppError::new(ErrorCode::E001).with_detail(detail)
}

/// base_url 白名单校验：`https` 任意主机，`http` 只允许指向本机。
///
/// **不能**用字符串前缀判断：`http://127.0.0.1.evil.com`、`http://localhost@evil.com`
/// 都能通过 `starts_with`，实际却把 Key 明文发给了远程主机。这里先按 URL 规则
/// 拆出 scheme / host / userinfo，再要求：
/// - userinfo（`user@host`）一律拒绝；
/// - `https` 允许任意 host；
/// - `http` 的 host 必须严格等于 `127.0.0.1`、`::1`、`localhost`。
///
/// 不引入 `url` crate（domain 无此依赖）：这里只需拆 host，手写解析足够，
/// 且 host 严格相等比较不会再被构造域名绕过。
pub fn base_url_is_allowed(base_url: &str) -> bool {
    let trimmed = base_url.trim().trim_end_matches('/');
    let (scheme, rest) = match trimmed.split_once("://") {
        Some(parts) => parts,
        None => return false,
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return false;
    }

    // authority = [userinfo@]host[:port]，路径之前的部分。
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() {
        return false;
    }
    // `user@host`：host 是 @ 之后的部分，但 userinfo 本身就不该出现在配置里。
    if authority.contains('@') {
        return false;
    }
    // IPv6 字面量是 `[::1]:port`；其余情况第一段冒号后是端口。
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        match stripped.split_once(']') {
            Some((inner, tail)) if tail.is_empty() || tail.starts_with(':') => inner,
            _ => return false,
        }
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }

    if scheme == "https" {
        return true;
    }
    matches!(host.as_str(), "127.0.0.1" | "::1" | "localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(base_url: &str) -> LlmProfile {
        LlmProfile {
            id: "018f0f9e-0000-7000-8000-000000000001".into(),
            name: "本地 Ollama".into(),
            protocol: LlmProtocol::OpenAiCompat,
            base_url: base_url.into(),
            model: "qwen2.5".into(),
            api_key: "sk-test-secret".into(),
        }
    }

    #[test]
    fn wire_names_are_frozen() {
        let openai = serde_json::to_string(&LlmProtocol::OpenAiCompat).unwrap();
        let anthropic = serde_json::to_string(&LlmProtocol::AnthropicMessages).unwrap();
        assert_eq!(openai, "\"openai_compat\"");
        assert_eq!(anthropic, "\"anthropic_messages\"");
    }

    #[test]
    fn debug_redacts_api_key() {
        let rendered = format!("{:?}", profile("https://api.example.com/v1"));
        assert!(!rendered.contains("sk-test-secret"), "Debug 不得回显 Key");
        assert!(rendered.contains("<redacted>"));
        assert!(rendered.contains("api.example.com"), "其余字段照常可见");
    }

    #[test]
    fn url_rules_match_provider_contract() {
        for url in [
            "https://api.example.com/v1",
            "http://127.0.0.1:11434/v1",
            "http://localhost:8080/v1",
            "http://[::1]:11434/v1",
        ] {
            assert!(profile(url).validate().is_ok(), "{url} 应允许");
        }
        for url in [
            "http://api.example.com/v1",
            "ftp://api.example.com/v1",
            "file:///tmp/model",
            "",
        ] {
            assert!(profile(url).validate().is_err(), "{url} 必须拒绝");
        }
    }

    #[test]
    fn url_rules_reject_host_prefix_and_userinfo_bypasses() {
        // 前缀匹配的经典绕过：host 是 127.0.0.1.evil.com / evil.com，不是本机。
        for url in [
            "http://127.0.0.1.evil.com/v1",
            "http://localhost.evil.com/v1",
            "http://localhost@evil.com/v1",
            "http://user:pass@127.0.0.1:8080/v1",
        ] {
            assert!(
                profile(url).validate().is_err(),
                "{url} 会绕过「仅本机 http」白名单，必须拒绝"
            );
            assert!(!base_url_is_allowed(url), "base_url_is_allowed 也必须拒绝 {url}");
        }
        // 合法本机地址（含端口与路径）仍必须放行。
        for url in [
            "http://127.0.0.1:11434/v1",
            "http://localhost:8080/v1",
            "http://127.0.0.1",
            "http://[::1]:1234/v1",
        ] {
            assert!(base_url_is_allowed(url), "{url} 应放行");
        }
        // https 任意 host 放行（这里只验协议，不校验主机存在）。
        assert!(base_url_is_allowed("https://api.example.com/v1"));
        assert!(!base_url_is_allowed("https://user@api.example.com/v1"), "userinfo 一律拒绝");
    }

    #[test]
    fn base_url_whitelist_handles_case_ipv6_and_empty_authority() {
        // scheme/host 大小写不敏感：用户粘贴的地址经常带大写协议。
        for url in [
            "HTTP://LOCALHOST:8080/v1",
            "HTTPS://API.EXAMPLE.COM/v1",
            "http://[::1]",
            "http://127.0.0.1:11434///",
        ] {
            assert!(base_url_is_allowed(url), "{url} 应放行");
        }
        // 空 authority、缺 scheme、IPv6 字面量后接垃圾域名都必须拒绝。
        for url in [
            "https://",
            "http://",
            "http:///v1",
            "//api.example.com/v1",
            "http://[::1]x.evil.com/v1",
            "http://localhost..evil.com/v1",
        ] {
            assert!(!base_url_is_allowed(url), "{url} 必须拒绝");
        }
        assert!(profile("HTTP://LOCALHOST:8080/v1").validate().is_ok());
        assert!(profile("http://[::1]").validate().is_ok());
    }

    #[test]
    fn whitespace_only_fields_are_rejected() {
        let mut p = profile("https://api.example.com/v1");
        p.name = "   ".into();
        assert_eq!(p.validate().unwrap_err().code, ErrorCode::E001);

        p.name = "ok".into();
        p.model = "  ".into();
        assert_eq!(p.validate().unwrap_err().code, ErrorCode::E001);

        p.model = "m".into();
        p.base_url = "   ".into();
        assert_eq!(p.validate().unwrap_err().code, ErrorCode::E001);
    }

    #[test]
    fn debug_redacts_profile_input_key() {
        let input = LlmProfileInput {
            id: None,
            name: "主模型".into(),
            protocol: LlmProtocol::OpenAiCompat,
            base_url: "https://api.example.com/v1".into(),
            model: "m1".into(),
            api_key: Some("sk-input-secret".into()),
        };
        let rendered = format!("{input:?}");
        assert!(!rendered.contains("sk-input-secret"), "Debug 不得回显入参 Key");
        assert!(rendered.contains("<redacted>"));
        assert!(rendered.contains("api.example.com"), "其余字段照常可见");

        let none = LlmProfileInput {
            api_key: None,
            ..input
        };
        assert!(format!("{none:?}").contains("None"));
    }

    #[test]
    fn length_boundaries_are_enforced() {
        let mut p = profile("https://api.example.com/v1");

        p.name = "名".repeat(40);
        assert!(p.validate().is_ok(), "40 字边界应允许");
        p.name = "名".repeat(41);
        assert_eq!(p.validate().unwrap_err().code, ErrorCode::E001);

        p.name = "ok".into();
        p.model = "m".repeat(80);
        assert!(p.validate().is_ok());
        p.model = "m".repeat(81);
        assert!(p.validate().is_err());

        p.model = "m".into();
        p.api_key = "k".repeat(200);
        assert!(p.validate().is_ok());
        p.api_key = "k".repeat(201);
        assert!(p.validate().is_err());

        p.api_key = String::new();
        let err = p.validate().unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        assert!(!err.detail.unwrap_or_default().contains("sk-"), "错误不得回显 Key");
    }

    #[test]
    fn summary_never_contains_key_fragment() {
        let p = profile("https://api.example.com/v1");
        let summary = p.summary(true);
        let json = serde_json::to_string(&summary).unwrap();
        assert!(!json.contains("sk-test"), "摘要不得出现 Key 片段");
        assert!(!json.contains("secret"));
        assert!(summary.has_api_key);
        assert!(summary.active);
        assert!(json.contains("\"hasApiKey\":true"), "字段必须是 camelCase");
    }
}

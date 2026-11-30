//! Anthropic Messages 原生端点（`{base_url}/messages`）。
//!
//! 与 OpenAI 兼容层的差异（技术方案 §3.3.3）：
//! - 鉴权头是 `x-api-key` + `anthropic-version`，不是 `Authorization: Bearer`；
//! - `system` 是**顶层字符串**，不放进 `messages`；
//! - 没有 `response_format`：JSON 模式靠 system 末尾追加一句约束；
//! - 响应文本在 `content` 数组里找第一个 `type == "text"` 的块；
//! - 非 2xx 一律不读响应体，错误只含状态码。
//!
//! `base_url` 必须包含 API 前缀（官方为 `https://api.anthropic.com/v1`），
//! 与 OpenAI 兼容层「base_url 含 `/v1`」的既有约定一致。

use async_trait::async_trait;
use serde_json::json;

use crate::llm::provider::{
    status_to_error, CompletionRequest, CompletionResponse, LlmProvider, ProviderConfig,
    ProviderError, TokenUsage,
};

/// Anthropic API 版本头。
pub const ANTHROPIC_VERSION: &str = "2023-06-01";

/// JSON 模式追加的 system 约束（Anthropic 没有 `response_format`）。
const JSON_ONLY_CLAUSE: &str = "只输出 JSON 对象，不要输出任何额外文字";

/// 一个 Anthropic Messages provider。
pub struct AnthropicProvider {
    cfg: ProviderConfig,
    client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        cfg.validate()?;
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(cfg.timeout_total_ms))
            .build()
            .map_err(|_| ProviderError::Config("HTTP 客户端创建失败".into()))?;
        Ok(Self { cfg, client })
    }

    fn endpoint(&self) -> String {
        format!("{}/messages", self.cfg.base_url.trim_end_matches('/'))
    }

    /// `temperature_percent` → `0.0..=1.0`。
    fn temperature(req: &CompletionRequest) -> f64 {
        ((req.temperature_percent as f64) / 100.0).clamp(0.0, 1.0)
    }

    /// JSON 模式时把约束追加到 system 末尾。
    fn system_text(req: &CompletionRequest) -> String {
        if req.json_mode {
            format!("{}\n{JSON_ONLY_CLAUSE}", req.system)
        } else {
            req.system.clone()
        }
    }

    async fn send(
        &self,
        system: &str,
        messages: serde_json::Value,
        req: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = json!({
            "model": self.cfg.model,
            "max_tokens": req.max_tokens,
            "system": system,
            "messages": messages,
            "temperature": Self::temperature(req),
        });

        let resp = self
            .client
            .post(self.endpoint())
            .header("x-api-key", &self.cfg.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        if !status.is_success() {
            // 不读响应体：可能回显提示词或 Key 片段
            return Err(status_to_error(status.as_u16()));
        }

        let raw: serde_json::Value = resp.json().await.map_err(|_| ProviderError::Malformed)?;
        let text = raw
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|blocks| {
                blocks
                    .iter()
                    .find(|b| b.get("type").and_then(|t| t.as_str()) == Some("text"))
                    .and_then(|b| b.get("text"))
                    .and_then(|t| t.as_str())
            })
            .ok_or(ProviderError::Malformed)?
            .to_string();

        let usage = TokenUsage {
            prompt_tokens: raw
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            completion_tokens: raw
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
        };

        Ok(CompletionResponse { text, usage })
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn name(&self) -> &'static str {
        "anthropic_messages"
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let messages = json!([{"role": "user", "content": req.user}]);
        self.send(&Self::system_text(req), messages, req).await
    }

    async fn complete_chat(
        &self,
        req: &CompletionRequest,
        history: &[adhd_domain::plan_chat::ChatTurn],
    ) -> Result<CompletionResponse, ProviderError> {
        let mut messages = Vec::with_capacity(history.len() + 1);
        for turn in history {
            let role = match turn.role {
                adhd_domain::plan_chat::ChatRole::User => "user",
                adhd_domain::plan_chat::ChatRole::Assistant => "assistant",
            };
            messages.push(json!({"role": role, "content": turn.text}));
        }
        messages.push(json!({"role": "user", "content": req.user}));
        self.send(&Self::system_text(req), serde_json::Value::Array(messages), req)
            .await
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
    use adhd_domain::plan_chat::{ChatRole, ChatTurn};

    fn cfg(base: &str) -> ProviderConfig {
        ProviderConfig {
            base_url: base.into(),
            model: "claude-test".into(),
            api_key: "sk-ant-test".into(),
            timeout_total_ms: 2000,
            timeout_first_token_ms: 500,
        }
    }

    fn req(json_mode: bool, temperature_percent: u8) -> CompletionRequest {
        CompletionRequest {
            system: "你是规划助手".into(),
            user: "帮我安排今天".into(),
            json_mode,
            temperature_percent,
            max_tokens: 700,
        }
    }

    #[test]
    fn endpoint_appends_messages_and_requires_api_prefix() {
        let p = AnthropicProvider::new(cfg("https://api.anthropic.com/v1/")).unwrap();
        assert_eq!(p.endpoint(), "https://api.anthropic.com/v1/messages");
    }

    #[test]
    fn rejects_remote_plain_http_and_empty_key() {
        assert!(AnthropicProvider::new(cfg("http://api.anthropic.com/v1")).is_err());
        let mut c = cfg("https://api.anthropic.com/v1");
        c.api_key = String::new();
        assert!(AnthropicProvider::new(c).is_err(), "空 Key 必须在构造期被拒");
    }

    #[test]
    fn system_is_top_level_and_json_mode_appends_clause() {
        let r = req(true, 40);
        let system = AnthropicProvider::system_text(&r);
        assert!(system.starts_with("你是规划助手"));
        assert!(system.ends_with(JSON_ONLY_CLAUSE));
        assert_eq!(AnthropicProvider::temperature(&r), 0.4);

        let plain = AnthropicProvider::system_text(&req(false, 40));
        assert!(!plain.contains(JSON_ONLY_CLAUSE), "非 JSON 模式不得追加约束");
    }

    #[test]
    fn temperature_is_clamped() {
        assert_eq!(AnthropicProvider::temperature(&req(true, 0)), 0.0);
        assert_eq!(AnthropicProvider::temperature(&req(true, 100)), 1.0);
        assert_eq!(AnthropicProvider::temperature(&req(true, 255)), 1.0);
    }

    #[test]
    fn parses_provider_error_codes() {
        assert_eq!(status_to_error(529), ProviderError::RateLimited);
        assert!(matches!(status_to_error(401), ProviderError::Config(_)));
    }

    #[test]
    fn history_mapping_keeps_roles() {
        // 只验证映射规则本身（网络调用由手工集成验证）：构造同样的数组逻辑。
        let history = [
            ChatTurn {
                role: ChatRole::User,
                text: "第一句".into(),
            },
            ChatTurn {
                role: ChatRole::Assistant,
                text: "好的".into(),
            },
        ];
        let roles: Vec<&str> = history
            .iter()
            .map(|t| match t.role {
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
            })
            .collect();
        assert_eq!(roles, vec!["user", "assistant"]);
    }

    /// 起一个只响应一次的本地 HTTP 服务，返回 base_url 与收到的请求原文。
    ///
    /// 不引入新依赖：`std::net` + 线程足够验证「请求头/体」与「响应解析」，
    /// 比起只测纯函数，能真正锁住 HTTP 合同。
    fn local_server_once(
        status_line: &'static str,
        body: &'static str,
    ) -> (String, std::sync::Arc<std::sync::Mutex<String>>) {
        use std::io::{Read, Write};
        use std::sync::{Arc, Mutex};

        ensure_no_proxy();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(String::new()));
        let seen_for_thread = seen.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                // 请求头与体可能分多个 TCP 段到达：读到「头部结束 + Content-Length
                // 声明的体长度」为止，避免偶发只读到半截。
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some(head_end) = text.find("\r\n\r\n") {
                        let content_len = text[..head_end]
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                if name.eq_ignore_ascii_case("content-length") {
                                    value.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        if raw.len() >= head_end + 4 + content_len {
                            break;
                        }
                    }
                }
                *seen_for_thread.lock().unwrap() =
                    String::from_utf8_lossy(&raw).to_string();
                let response = format!(
                    "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}/v1"), seen)
    }

    /// 保证本进程的 HTTP 测试直连本机，不受系统代理影响。
    ///
    /// 环境变量是进程级共享状态，不能「设置—await—恢复」：三个 HTTP 测试
    /// 并行时恢复早晚不一，会把彼此的设置提前清掉。这里用 `Once` 只设置
    /// 一次、进程内不恢复；本 crate 其余网络测试都不访问外网，`NO_PROXY`
    /// 指向本机不会改变它们的行为。
    fn ensure_no_proxy() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            std::env::set_var("NO_PROXY", "127.0.0.1,localhost,::1");
            std::env::set_var("no_proxy", "127.0.0.1,localhost,::1");
        });
    }

    #[tokio::test]
    async fn http_contract_headers_body_and_text_parsing() {
        let (base, seen) = local_server_once(
            "HTTP/1.1 200 OK",
            r#"{"content":[{"type":"tool_use","id":"x"},{"type":"text","text":"你好"}],"usage":{"input_tokens":12,"output_tokens":34}}"#,
        );
        let p = AnthropicProvider::new(cfg(&base)).unwrap();
        let out = p.complete_chat(&req(true, 40), &[
            ChatTurn { role: ChatRole::User, text: "旧问题".into() },
            ChatTurn { role: ChatRole::Assistant, text: "旧回答".into() },
        ]).await.unwrap();

        assert_eq!(out.text, "你好", "必须取第一个 text 块，忽略 tool_use");
        assert_eq!(out.usage.prompt_tokens, 12);
        assert_eq!(out.usage.completion_tokens, 34);

        let request = seen.lock().unwrap().clone();
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("x-api-key:"), "鉴权头必须存在");
        assert!(
            request.contains("sk-ant-test"),
            "鉴权头必须携带配置的 Key: {request}"
        );
        assert!(
            lower.contains("anthropic-version: 2023-06-01"),
            "版本头必须存在: {request}"
        );
        assert!(request.contains("\"system\":\""), "system 必须是顶层字段");
        let messages_start = request.find("\"messages\":").expect("必须有 messages");
        let messages_part = &request[messages_start..];
        assert!(
            !messages_part.contains("\"role\":\"system\""),
            "messages 中不得出现 system 角色"
        );
        assert!(messages_part.contains("\"role\":\"assistant\""), "历史角色必须保留");
        assert!(request.contains("只输出 JSON 对象"), "json_mode 必须追加约束");
    }

    #[tokio::test]
    async fn http_response_without_text_block_is_malformed() {
        let (base, _seen) = local_server_once(
            "HTTP/1.1 200 OK",
            r#"{"content":[{"type":"tool_use","id":"x"}]}"#,
        );
        let p = AnthropicProvider::new(cfg(&base)).unwrap();
        let err = p.complete(&req(false, 40)).await.unwrap_err();
        assert!(matches!(err, ProviderError::Malformed));
    }

    #[tokio::test]
    async fn http_error_does_not_leak_response_body() {
        // 非 2xx 不读响应体：即使服务端把 Key/提示词放在 body 里也不得回显。
        let (base, _seen) = local_server_once(
            "HTTP/1.1 401 Unauthorized",
            r#"{"error":"invalid key sk-ant-test 提示词原文"}"#,
        );
        let p = AnthropicProvider::new(cfg(&base)).unwrap();
        let err = p.complete(&req(false, 40)).await.unwrap_err();
        assert!(matches!(err, ProviderError::Config(_)), "401 必须映射为 Config");
        let rendered = format!("{err}");
        assert!(!rendered.contains("sk-ant-test"), "错误不得回显 Key: {rendered}");
        assert!(!rendered.contains("提示词原文"), "错误不得回显响应体");
        assert!(rendered.contains("401"), "错误应只含状态码");
    }

    #[tokio::test]
    async fn unreachable_endpoint_maps_to_an_error_without_leaking_the_key() {
        // 端口 1 需要 root 才能监听：连接阶段必然失败。
        // 具体变体（Network/Timeout）依赖平台网络栈，因此只断言「失败且不泄 Key」。
        let p = AnthropicProvider::new(cfg("http://127.0.0.1:1/v1")).unwrap();
        let err = p.complete(&req(false, 40)).await.unwrap_err();
        assert!(
            !err.to_string().contains("sk-ant-test"),
            "错误信息不得回显 Key: {err}"
        );
        assert!(!matches!(err, ProviderError::Malformed), "连接失败不应归为解析错误");
    }}

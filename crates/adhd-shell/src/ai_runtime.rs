//! AI 增强运行时：规则结果先返回，AI 在后台把它变细。
//!
//! 设计约束（技术方案 3.5）：
//! - **规则永远先返回**，AI 只是事后增强；AI 的任何失败都不影响已交付的结果；
//! - AI 不可用（没有 Provider、没有同意、开关关着、超预算）时静默跳过，不报错；
//! - 增强结果只通过 `breakdown://*` 事件回填，绝不阻塞命令的返回值。
//!
//! 本模块只定义「运行时会做什么」，具体 Provider 由 `src-tauri` 注入，
//! 因此 `adhd-shell` 不依赖任何网络实现，测试里也能用假实现。

use std::sync::Arc;

use adhd_domain::breakdown::{DraftStep, ParsedTask};
use adhd_domain::error::AppError;
use adhd_domain::ids::TaskId;
use adhd_domain::task::Granularity;
use adhd_intelligence::llm::provider::LlmProvider;
use async_trait::async_trait;

use crate::events::{topic, EventBus};

/// 一次增强的输入。
#[derive(Debug, Clone)]
pub struct EnhanceRequest {
    pub request_id: String,
    pub task_id: TaskId,
    pub title: String,
    pub granularity: Granularity,
    /// 用户是否允许本次使用云端（仍受全局开关与同意约束）
    pub allow_cloud: bool,
    /// 用户选择的语气；AI 改写必须跟随设置，不能固定一种。
    pub tone: adhd_domain::settings::ToneStyle,
    /// 用户在「重新生成」里补充的提示（例如「更细一点」「别让我打电话」）。
    ///
    /// 拼进标题只会污染规则结果；它本来就该进提示词。
    pub hint: Option<String>,
}

/// 增强结果。
///
/// `steps` 必须一起带出：只交 `parsed` 的话，AI 生成的 4–12 步会在
/// API 边界被砍成 1 步，用户点「就用这组」得到的反而比规则结果更少。
#[derive(Debug, Clone)]
pub struct EnhanceOutcome {
    pub parsed: ParsedTask,
    pub steps: Vec<DraftStep>,
}

/// 用量落库回调。
///
/// AI 运行时故意不持有数据库：`adhd-shell` 只定义「要记一次调用」，
/// 具体写 `ai_usage` 由 `src-tauri` 注入。重启后配额由持久化数据恢复，
/// 否则每天重启一次就能把 Free 档的额度刷回 40 次。
pub trait UsageSink: Send + Sync {
    fn record(&self, day: &str);
}

/// AI 增强能力。实现者负责调用 Provider、校验输出、按预算限流。
#[async_trait]
pub trait AiRuntime: Send + Sync {
    /// 当前是否可用（未配置 Provider 时返回 `false`）。
    fn available(&self) -> bool;

    /// 执行一次增强。失败返回 `AppError`，调用方据此发 `breakdown://failed`。
    async fn enhance(&self, req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError>;

    /// 跨日重置每日配额。调度器每分钟调用一次，实现自己判断日期是否变化。
    ///
    /// 默认空实现：不按配额限流的运行时（例如测试替身）不必关心。
    fn reset_daily_budget(&self, _today: &str) {}

    /// 全库清空后恢复额度。默认空实现。
    fn reset_usage(&self) {}
}

/// 在后台推进一次增强，并通过事件回填结果。
///
/// 调用点在「规则结果已经返回给前端之后」。无论成功失败，规则结果都已经在
/// 前端展示，所以这里不需要也不应该把错误抛给用户。
pub fn spawn_enhancement(ctx: &crate::AppContext, req: EnhanceRequest) {
    let Some(runtime) = ctx.ai.clone() else {
        return;
    };
    if !runtime.available() {
        return;
    }

    let bus = ctx.bus.clone();
    tokio::spawn(async move {
        match runtime.enhance(&req).await {
            Ok(outcome) => {
                // chunk 携带**完整的**校验后步骤：前端拿到就能整体替换规则结果，
                // 不必等到 `done`。只带 nextStep 会把 4–6 步缩成 1 步。
                bus.emit_topic(
                    topic::BREAKDOWN_CHUNK,
                    serde_json::json!({
                        "requestId": req.request_id,
                        "partial": {
                            "taskId": req.task_id.to_string(),
                            "title": outcome.parsed.title,
                            "nextStep": outcome.parsed.next_step,
                            "stepsSoFar": outcome.steps,
                        },
                    }),
                );
                bus.emit_topic(
                    topic::BREAKDOWN_DONE,
                    serde_json::json!({
                        "requestId": req.request_id,
                        "taskId": req.task_id.to_string(),
                        "parsed": outcome.parsed,
                        "steps": outcome.steps,
                        "inference": "ai",
                        "mode": "ai",
                    }),
                );
            }
            Err(err) => {
                bus.emit_topic(
                    topic::BREAKDOWN_FAILED,
                    serde_json::json!({
                        "requestId": req.request_id,
                        "code": err.code.as_str(),
                        // 前端据此提示「先用简化模式」，永远有兜底
                        "fallback": true,
                    }),
                );
            }
        }
    });
}

/// 基于 [`LlmProvider`] 的通用实现：负责 prompt、预算、输出校验与重试。
pub struct ProviderRuntime {
    provider: Arc<dyn LlmProvider>,
    /// 日配额与并发闸门。没有它，一次循环重拆就能把当日额度烧穿。
    budget: adhd_intelligence::llm::budget::Budget,
    /// 重试与超时参数（按粒度可放宽总时长）。
    policy: adhd_intelligence::llm::budget::BudgetPolicy,
    /// 用量落库（可选；测试替身可以没有）。
    usage: Option<Arc<dyn UsageSink>>,
}

impl ProviderRuntime {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        use adhd_intelligence::llm::budget::{Budget, BudgetPolicy, Plan};
        Self {
            provider,
            // MVP 只有 Free 档；付费档位接入后由设置驱动。
            budget: Budget::new(Plan::Free),
            policy: BudgetPolicy::default(),
            usage: None,
        }
    }

    /// 用持久化的「今日已用次数 + 日期」构造：重启后额度不会复活。
    pub fn with_usage(provider: Arc<dyn LlmProvider>, used_today: u32, today: &str) -> Self {
        use adhd_intelligence::llm::budget::{Budget, BudgetPolicy, Plan};
        Self {
            provider,
            budget: Budget::with_day(Plan::Free, used_today, today),
            policy: BudgetPolicy::default(),
            usage: None,
        }
    }

    /// 注入用量落库回调。
    pub fn with_usage_sink(mut self, sink: Arc<dyn UsageSink>) -> Self {
        self.usage = Some(sink);
        self
    }

    /// 当日剩余额度（用于诊断与设置页展示）。
    pub fn remaining_quota(&self) -> u32 {
        self.budget
            .quota()
            .saturating_sub(self.budget.used_today())
    }
}

#[async_trait]
impl AiRuntime for ProviderRuntime {
    fn available(&self) -> bool {
        true
    }

    fn reset_daily_budget(&self, today: &str) {
        // 按本地自然日比较，同一天重复调用无副作用。
        self.budget.reset_if_new_day(today);
    }

    fn reset_usage(&self) {
        // `delete_all` 已清空 `ai_usage`；内存镜像也要一起归零，
        // 否则用户刚删完数据仍被「今天的 40 次」限制。
        self.budget.clear_used();
    }

    async fn enhance(&self, req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError> {
        use adhd_intelligence::llm::provider::CompletionRequest;
        use adhd_intelligence::llm::{prompt, sanitize, validate};

        // 先抢额度再发请求：超配额要在联网之前就返回 E009，
        // 否则「限额」只是事后统计，挡不住任何一次调用。
        // 并发超限时这里会排队，而不是直接失败。
        let guard = self.budget.acquire().await?;
        // 额度已经用掉，立刻落库：崩溃或重启后不能白送这一天的额度。
        if let Some(sink) = &self.usage {
            sink.record(&self.budget.day_key());
        }

        // 同意文案承诺「已隐藏链接与号码」——就必须真的在发送前替换掉。
        // 遮蔽片段留给回显检查：模型如果把原号码吐回来，结果整条作废。
        let title = sanitize::sanitize(&req.title);
        let hint = req
            .hint
            .as_deref()
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(sanitize::sanitize);
        let mut redacted = title.redacted_fragments.clone();
        if let Some(hint) = &hint {
            redacted.extend(hint.redacted_fragments.iter().cloned());
        }

        let bundle = prompt::breakdown_prompt(
            &title.text,
            req.granularity,
            req.tone,
            None,
            &[],
            hint.as_ref().map(|h| h.text.as_str()),
        );
        let mut completion_req = CompletionRequest {
            system: bundle.system,
            user: bundle.user,
            json_mode: true,
            // 0.4 以百分比表达，避免浮点
            temperature_percent: 40,
            max_tokens: 800,
        };
        let policy = self.policy.for_granularity(req.granularity);

        // 失败重试一次并降温 0.2；两次都失败才算失败，交给调用方回退规则。
        let mut last_err: Option<AppError> = None;
        for attempt in 0..=policy.max_retries.min(1) {
            if attempt > 0 {
                tokio::time::sleep(policy.backoff(attempt - 1)).await;
                completion_req = completion_req.cooled_down();
            }
            match self.provider.complete(&completion_req).await {
                Ok(completion) => {
                    match validate::validate_breakdown(&completion.text, req.task_id, &redacted) {
                        Ok(validated) => {
                            // Guard 在函数结束时 drop，归还并发位；额度已计入。
                            drop(guard);
                            let outcome = match validated {
                                validate::ValidatedOutcome::Accepted(v) => v,
                                // `Sanitized` 仍然可用：安全过滤器替换了措辞，结构合法。
                                validate::ValidatedOutcome::Sanitized { value, .. } => value,
                            };
                            return Ok(EnhanceOutcome {
                                parsed: outcome.parsed,
                                steps: outcome.steps,
                            });
                        }
                        Err(err) => {
                            last_err = Some(
                                AppError::new(adhd_domain::error::ErrorCode::E008)
                                    .with_detail(err.to_string()),
                            );
                        }
                    }
                }
                Err(err) => {
                    let code = match err {
                        adhd_intelligence::llm::provider::ProviderError::Timeout => {
                            adhd_domain::error::ErrorCode::E007
                        }
                        adhd_intelligence::llm::provider::ProviderError::RateLimited => {
                            adhd_domain::error::ErrorCode::E014
                        }
                        adhd_intelligence::llm::provider::ProviderError::Network => {
                            adhd_domain::error::ErrorCode::E006
                        }
                        _ => adhd_domain::error::ErrorCode::E007,
                    };
                    last_err = Some(AppError::new(code).with_detail(err.to_string()));
                }
            }
        }
        drop(guard);
        Err(last_err.unwrap_or_else(|| {
            AppError::new(adhd_domain::error::ErrorCode::E007).with_detail("AI 增强未完成")
        }))
    }
}

/// 事件总线的引用（便于测试断言）。
pub fn publish_failure(bus: &EventBus, request_id: &str, code: &str) {
    bus.emit_topic(
        topic::BREAKDOWN_FAILED,
        serde_json::json!({ "requestId": request_id, "code": code, "fallback": true }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use adhd_domain::error::ErrorCode;

    struct NeverRuntime;

    #[async_trait]
    impl AiRuntime for NeverRuntime {
        fn available(&self) -> bool {
            false
        }
        async fn enhance(&self, _req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError> {
            Err(AppError::new(ErrorCode::E015))
        }
    }

    struct FailingRuntime;

    #[async_trait]
    impl AiRuntime for FailingRuntime {
        fn available(&self) -> bool {
            true
        }
        async fn enhance(&self, _req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError> {
            Err(AppError::new(ErrorCode::E007))
        }
    }

    fn req() -> EnhanceRequest {
        EnhanceRequest {
            request_id: "bd_x".into(),
            task_id: TaskId::new(),
            title: "写周报".into(),
            granularity: Granularity::L2,
            allow_cloud: true,
            tone: adhd_domain::settings::ToneStyle::Gentle,
            hint: None,
        }
    }

    struct FixedRuntime;

    #[async_trait]
    impl AiRuntime for FixedRuntime {
        fn available(&self) -> bool {
            true
        }
        async fn enhance(&self, req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError> {
            let rule = adhd_intelligence::rules::breaker::breakdown_rule(
                &req.title,
                req.granularity,
                req.task_id,
            );
            Ok(EnhanceOutcome {
                parsed: rule.parsed,
                steps: rule.steps,
            })
        }
    }

    #[tokio::test]
    async fn success_emits_chunk_then_done() {
        // 前端订阅了 `breakdown://chunk`；只发 done 会让这条事件永远哑火。
        let f = crate::test_support::fixture();
        let ctx = f
            .ctx
            .clone()
            .with_ai(Arc::new(FixedRuntime) as Arc<dyn AiRuntime>);
        let mut rx = ctx.bus.subscribe();
        spawn_enhancement(&ctx, req());

        let first = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("必须收到 chunk")
            .unwrap();
        assert_eq!(first.topic, topic::BREAKDOWN_CHUNK);
        assert_eq!(first.payload["requestId"], "bd_x");
        assert!(
            first.payload["partial"]["nextStep"]["action"].is_string(),
            "chunk 必须带上可渲染的下一步"
        );
        let steps = first.payload["partial"]["stepsSoFar"]
            .as_array()
            .expect("chunk 必须带全量步骤");
        assert!(
            steps.len() > 1,
            "chunk 只带 1 步会把 AI 的 4–6 步缩成 1 步，实际 {}",
            steps.len()
        );

        let second = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("必须收到 done")
            .unwrap();
        assert_eq!(second.topic, topic::BREAKDOWN_DONE);
        assert_eq!(second.payload["inference"], "ai");
        assert_eq!(
            second.payload["steps"].as_array().map(Vec::len),
            Some(steps.len()),
            "done 也必须携带同一份全量步骤"
        );
    }

    #[tokio::test]
    async fn title_and_hint_are_sanitized_before_leaving_the_device() {
        // 同意文案承诺「已隐藏链接与号码」；这里证明原文确实没有被发出去。
        use adhd_intelligence::llm::provider::{
            CompletionRequest, CompletionResponse, LlmProvider, ProviderError, TokenUsage,
        };
        use std::sync::Mutex;

        struct RecordingProvider {
            seen: Arc<Mutex<Vec<String>>>,
        }

        #[async_trait]
        impl LlmProvider for RecordingProvider {
            fn name(&self) -> &'static str {
                "recording"
            }
            async fn complete(
                &self,
                req: &CompletionRequest,
            ) -> Result<CompletionResponse, ProviderError> {
                self.seen
                    .lock()
                    .expect("锁不应中毒")
                    .push(format!("{}\n{}", req.system, req.user));
                Ok(CompletionResponse {
                    text: serde_json::json!({
                        "granularity": "L2",
                        "confidence": 0.9,
                        "next_step": {"action": "打开文档", "est_min": 5, "done_when": "打开了"},
                        "steps": [
                            {"action": "打开文档", "est_min": 5, "done_when": "打开了"},
                            {"action": "写下标题", "est_min": 2, "done_when": "写完了"}
                        ]
                    })
                    .to_string(),
                    usage: TokenUsage::default(),
                })
            }
        }

        let seen = Arc::new(Mutex::new(Vec::new()));
        let runtime = ProviderRuntime::new(Arc::new(RecordingProvider { seen: seen.clone() }));
        let mut request = req();
        request.title = "打给 13812345678 确认 https://example.com/a".into();
        request.hint = Some("别发到 zhang.san@example.com".into());

        let outcome = runtime.enhance(&request).await.unwrap();
        assert_eq!(outcome.steps.len(), 2, "校验后的全量步骤必须保留");

        let body = seen.lock().unwrap().join("\n");
        assert!(!body.contains("13812345678"), "手机号原文不得外发");
        assert!(!body.contains("example.com"), "链接原文不得外发");
        assert!(!body.contains("zhang.san@example.com"), "邮箱原文不得外发");
        assert!(body.contains("[号码]"), "手机号应被替换为占位符");
        assert!(body.contains("[链接]"), "链接应被替换为占位符");
    }

    #[tokio::test]
    async fn unavailable_runtime_emits_nothing() {
        let f = crate::test_support::fixture();
        let ctx = f
            .ctx
            .clone()
            .with_ai(Arc::new(NeverRuntime) as Arc<dyn AiRuntime>);
        let mut rx = ctx.bus.subscribe();
        spawn_enhancement(&ctx, req());
        // 规则结果已交付，不可用就是什么都不做
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(rx.try_recv().is_err(), "不可用时不应发任何事件");
    }

    #[tokio::test]
    async fn failure_emits_fallback_event() {
        let f = crate::test_support::fixture();
        let ctx = f
            .ctx
            .clone()
            .with_ai(Arc::new(FailingRuntime) as Arc<dyn AiRuntime>);
        let mut rx = ctx.bus.subscribe();
        spawn_enhancement(&ctx, req());

        let event = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("必须在超时前收到事件")
            .unwrap();
        assert_eq!(event.topic, topic::BREAKDOWN_FAILED);
        assert_eq!(event.payload["fallback"], true, "失败必须提供规则兜底");
        assert_eq!(event.payload["requestId"], "bd_x");
    }
}

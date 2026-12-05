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
    pub authorization_epoch: u64,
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

/// 一次规划对话的输入（技术方案 §3.3.4）。
#[derive(Debug, Clone)]
pub struct PlanChatRunRequest {
    pub system: String,
    pub user: String,
    pub history: Vec<adhd_domain::plan_chat::ChatTurn>,
    /// 服务端重算出的候选 taskId（草稿唯一放行依据）。
    pub allowed_task_ids: Vec<TaskId>,
    /// 发送前被遮蔽的敏感片段（PII 回显检查用，禁止写日志）。
    pub redacted_fragments: Vec<String>,
    /// 最多尝试次数（固定 2：首次 + 降温重试 1 次）。
    pub max_attempts: u32,
    pub authorization_epoch: u64,
}

/// 规划对话的输出。
#[derive(Debug, Clone)]
pub struct PlanChatOutcome {
    pub reply: String,
    pub draft: Option<adhd_domain::plan_chat::PlanDraft>,
    pub draft_error_key: Option<String>,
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

    /// 规划对话。默认返回 E015，测试替身无需实现。
    async fn plan_chat(&self, _req: &PlanChatRunRequest) -> Result<PlanChatOutcome, AppError> {
        Err(AppError::new(adhd_domain::error::ErrorCode::E015)
            .with_detail("plan chat not supported"))
    }
}

/// 在后台推进一次增强，并通过事件回填结果。
///
/// 调用点在「规则结果已经返回给前端之后」。无论成功失败，规则结果都已经在
/// 前端展示，所以这里不需要也不应该把错误抛给用户。
pub fn spawn_enhancement(ctx: &crate::AppContext, req: EnhanceRequest) {
    let authorization = ctx.ai_authorization();
    let authorization_epoch = authorization.current();
    if !crate::routes::breakdown::enhancement_allowed(ctx, req.allow_cloud) {
        return;
    }
    let Some(runtime) = ctx.ai_now() else {
        return;
    };
    if !runtime.available() {
        return;
    }
    let mut req = req;
    req.authorization_epoch = authorization_epoch;

    let bus = ctx.bus.clone();
    tokio::spawn(async move {
        let result = if authorization.is_current(authorization_epoch) {
            runtime.enhance(&req).await
        } else {
            Err(AppError::new(adhd_domain::error::ErrorCode::E010))
        };
        let result = if authorization.is_current(authorization_epoch) {
            result
        } else {
            Err(AppError::new(adhd_domain::error::ErrorCode::E010))
        };
        match result {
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
    /// 规划对话专用预算：无日配额、并发 1（与 capture 的 2 并发隔离）。
    chat_budget: adhd_intelligence::llm::budget::Budget,
    /// 重试与超时参数（按粒度可放宽总时长）。
    policy: adhd_intelligence::llm::budget::BudgetPolicy,
    /// 用量落库（可选；测试替身可以没有）。
    usage: Option<Arc<dyn UsageSink>>,
    authorization: crate::app_context::AiAuthorization,
}

impl ProviderRuntime {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        use adhd_intelligence::llm::budget::{Budget, BudgetPolicy, Plan};
        Self {
            provider,
            // MVP 只有 Free 档；付费档位接入后由设置驱动。
            budget: Budget::new(Plan::Free),
            chat_budget: Budget::unmetered(),
            policy: BudgetPolicy::default(),
            usage: None,
            authorization: crate::app_context::AiAuthorization::default(),
        }
    }

    /// 用持久化的「今日已用次数 + 日期」构造：重启后额度不会复活。
    pub fn with_usage(provider: Arc<dyn LlmProvider>, used_today: u32, today: &str) -> Self {
        use adhd_intelligence::llm::budget::{Budget, BudgetPolicy, Plan};
        Self {
            provider,
            budget: Budget::with_day(Plan::Free, used_today, today),
            chat_budget: Budget::unmetered(),
            policy: BudgetPolicy::default(),
            usage: None,
            authorization: crate::app_context::AiAuthorization::default(),
        }
    }

    /// 注入用量落库回调。
    pub fn with_usage_sink(mut self, sink: Arc<dyn UsageSink>) -> Self {
        self.usage = Some(sink);
        self
    }

    pub fn with_authorization(
        mut self,
        authorization: crate::app_context::AiAuthorization,
    ) -> Self {
        self.authorization = authorization;
        self
    }

    /// 当日剩余额度（用于诊断与设置页展示）。
    pub fn remaining_quota(&self) -> u32 {
        self.budget
            .quota()
            .saturating_sub(self.budget.used_today())
    }
}

/// Provider 错误 → 统一错误码（技术方案 §3.3.3 映射表）。
fn provider_error_to_app(err: &adhd_intelligence::llm::provider::ProviderError) -> AppError {
    use adhd_domain::error::ErrorCode;
    use adhd_intelligence::llm::provider::ProviderError;
    match err {
        ProviderError::Config(_) => {
            AppError::new(ErrorCode::E001).with_key("error.llm_config_invalid")
        }
        ProviderError::RateLimited => AppError::new(ErrorCode::E014),
        ProviderError::Network => AppError::new(ErrorCode::E006),
        ProviderError::Timeout => AppError::new(ErrorCode::E007),
        ProviderError::Malformed => AppError::new(ErrorCode::E008),
        ProviderError::Server(_) => AppError::new(ErrorCode::E007),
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
        if !self.authorization.is_current(req.authorization_epoch) {
            guard.refund();
            return Err(AppError::new(adhd_domain::error::ErrorCode::E010));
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
        let mut sent = false;
        for attempt in 0..=policy.max_retries.min(1) {
            if attempt > 0 {
                tokio::time::sleep(policy.backoff(attempt - 1)).await;
                completion_req = completion_req.cooled_down();
            }
            if !self.authorization.is_current(req.authorization_epoch) {
                if sent {
                    drop(guard);
                } else {
                    guard.refund();
                }
                return Err(AppError::new(adhd_domain::error::ErrorCode::E010));
            }
            // 业务总超时：HTTP 客户端超时放宽到 25s，但「增强 8s / L3 12s」的
            // 既有承诺必须由这里兜住，否则弱网下增强会拖到 25 秒。
            let attempt_result = tokio::time::timeout(
                policy.total_timeout,
                self.authorization.poll_authorized(
                    req.authorization_epoch,
                    self.provider.complete(&completion_req),
                    &mut sent,
                    || {
                        if let Some(sink) = &self.usage {
                            sink.record(&self.budget.day_key());
                        }
                    },
                ),
            )
            .await;
            let attempt_result = match attempt_result {
                Ok(Ok(result)) => Ok(result),
                Ok(Err(err)) => {
                    if sent {
                        drop(guard);
                    } else {
                        guard.refund();
                    }
                    return Err(err);
                }
                Err(elapsed) => Err(elapsed),
            };
            if !self.authorization.is_current(req.authorization_epoch) {
                drop(guard);
                return Err(AppError::new(adhd_domain::error::ErrorCode::E010));
            }
            match attempt_result {
                Ok(Ok(completion)) => {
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
                Ok(Err(err)) => {
                    let app = provider_error_to_app(&err);
                    // 配置错误重试没有意义（Key/地址不会自己变对）。
                    last_err = Some(app);
                    if matches!(
                        err,
                        adhd_intelligence::llm::provider::ProviderError::Config(_)
                    ) {
                        break;
                    }
                }
                Err(_elapsed) => {
                    last_err = Some(AppError::new(adhd_domain::error::ErrorCode::E007)
                        .with_detail("增强请求超时"));
                }
            }
        }
        drop(guard);
        Err(last_err.unwrap_or_else(|| {
            AppError::new(adhd_domain::error::ErrorCode::E007).with_detail("AI 增强未完成")
        }))
    }

    async fn plan_chat(&self, req: &PlanChatRunRequest) -> Result<PlanChatOutcome, AppError> {
        use adhd_domain::error::ErrorCode;
        use adhd_intelligence::llm::provider::CompletionRequest;
        use adhd_intelligence::llm::{validate, PlanChatValidationCtx};

        // 不抢 capture 的 40/日 配额，也不写 `ai_usage`：
        // `chat_budget` 只做并发闸门（1），保证两个窗口同时聊天时排队。
        let guard = self.chat_budget.acquire_unmetered().await?;
        if !self.authorization.is_current(req.authorization_epoch) {
            drop(guard);
            return Err(AppError::new(adhd_domain::error::ErrorCode::E010));
        }

        let mut completion_req = CompletionRequest {
            system: req.system.clone(),
            user: req.user.clone(),
            json_mode: true,
            temperature_percent: 50,
            max_tokens: 900,
        };
        let policy = self.chat_budget.policy();
        let attempts = req.max_attempts.max(1);
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &req.allowed_task_ids,
            redacted: &req.redacted_fragments,
        };

        let mut last_err: Option<AppError> = None;
        let mut admitted = false;
        for attempt in 0..attempts {
            if attempt > 0 {
                tokio::time::sleep(policy.backoff(attempt - 1)).await;
                completion_req = completion_req.cooled_down();
            }
            if !self.authorization.is_current(req.authorization_epoch) {
                drop(guard);
                return Err(AppError::new(adhd_domain::error::ErrorCode::E010));
            }
            let result = tokio::time::timeout(
                policy.total_timeout,
                self.authorization.poll_authorized(
                    req.authorization_epoch,
                    self.provider.complete_chat(&completion_req, &req.history),
                    &mut admitted,
                    || {},
                ),
            )
            .await;
            let result = match result {
                Ok(Ok(result)) => Ok(result),
                Ok(Err(err)) => {
                    drop(guard);
                    return Err(err);
                }
                Err(elapsed) => Err(elapsed),
            };
            if !self.authorization.is_current(req.authorization_epoch) {
                drop(guard);
                return Err(AppError::new(adhd_domain::error::ErrorCode::E010));
            }
            match result {
                Ok(Ok(completion)) => match validate::validate_plan_chat(&completion.text, &ctx) {
                    Ok(validated) => {
                        drop(guard);
                        // 草稿语义非法也视为本次调用成功：回复可用，
                        // 只把草稿置空并带上 error key（不因草稿丢弃回复）。
                        return Ok(PlanChatOutcome {
                            reply: validated.reply,
                            draft: validated.draft,
                            draft_error_key: validated.draft_error_key,
                        });
                    }
                    Err(err) => {
                        last_err = Some(
                            AppError::new(ErrorCode::E008).with_detail(err.to_string()),
                        );
                    }
                },
                Ok(Err(err)) => {
                    let app = provider_error_to_app(&err);
                    last_err = Some(app);
                    if matches!(
                        err,
                        adhd_intelligence::llm::provider::ProviderError::Config(_)
                    ) {
                        break;
                    }
                }
                Err(_elapsed) => {
                    last_err = Some(
                        AppError::new(ErrorCode::E007).with_detail("规划对话请求超时"),
                    );
                }
            }
        }
        drop(guard);
        Err(last_err.unwrap_or_else(|| {
            AppError::new(ErrorCode::E007).with_detail("规划对话未完成")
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
            authorization_epoch: 0,
        }
    }

    // ── ProviderRuntime::plan_chat ─────────────────────────────────────────
    //
    // 规划对话是本次需求新增的最关键路径：重试、降温、错误码映射、不写用量。
    // 这些契约不在 `routes::plan_chat` 的测试里（那里用的是假运行时）。

    fn chat_req(allowed: Vec<TaskId>) -> PlanChatRunRequest {
        PlanChatRunRequest {
            system: "系统提示".into(),
            user: "帮我安排今天".into(),
            history: vec![],
            allowed_task_ids: allowed,
            redacted_fragments: vec![],
            max_attempts: 2,
            authorization_epoch: 0,
        }
    }

    /// 按脚本依次返回结果的 Provider，记录每次请求的温度。
    struct ScriptedProvider {
        replies: std::sync::Mutex<std::collections::VecDeque<Result<String, ProviderError>>>,
        temperatures: std::sync::Mutex<Vec<u8>>,
        chat_calls: std::sync::atomic::AtomicUsize,
    }

    impl ScriptedProvider {
        fn new(replies: Vec<Result<String, ProviderError>>) -> Self {
            Self {
                replies: std::sync::Mutex::new(replies.into()),
                temperatures: std::sync::Mutex::new(Vec::new()),
                chat_calls: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl LlmProvider for ScriptedProvider {
        fn name(&self) -> &'static str {
            "scripted"
        }
        async fn complete(
            &self,
            _req: &CompletionRequest,
        ) -> Result<CompletionResponse, ProviderError> {
            Err(ProviderError::Malformed)
        }
        async fn complete_chat(
            &self,
            req: &CompletionRequest,
            _history: &[adhd_domain::plan_chat::ChatTurn],
        ) -> Result<CompletionResponse, ProviderError> {
            self.chat_calls.fetch_add(1, Ordering::SeqCst);
            self.temperatures.lock().unwrap().push(req.temperature_percent);
            let next = self.replies.lock().unwrap().pop_front();
            match next {
                Some(Ok(text)) => Ok(CompletionResponse {
                    text,
                    usage: TokenUsage::default(),
                }),
                Some(Err(err)) => Err(err),
                None => Err(ProviderError::Malformed),
            }
        }
    }

    use adhd_intelligence::llm::provider::{CompletionRequest, CompletionResponse, ProviderError, TokenUsage};
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn plan_chat_returns_validated_reply_and_draft() {
        let allowed = vec![TaskId::new(), TaskId::new()];
        let raw = serde_json::json!({
            "reply": "可以先做二十五分钟。很多人也会这样。要不要先开个头？",
            "draft": {"items": [
                {"task_id": allowed[0].to_string(), "bucket": "must", "planned_min": 25}
            ]}
        })
        .to_string();
        let provider = std::sync::Arc::new(ScriptedProvider::new(vec![Ok(raw)]));
        let runtime = ProviderRuntime::new(provider.clone());

        let out = runtime.plan_chat(&chat_req(allowed.clone())).await.unwrap();
        assert!(out.draft.is_some(), "合法草稿必须返回");
        assert!(out.draft_error_key.is_none());
        assert_eq!(provider.chat_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn plan_chat_invalid_draft_keeps_reply_without_retry() {
        // 草稿语义非法是「调用成功」：不重试、不丢弃回复，只带 error key。
        let allowed = vec![TaskId::new()];
        let raw = serde_json::json!({
            "reply": "先挑一件开始。",
            "draft": {"items": [
                {"task_id": TaskId::new().to_string(), "bucket": "must", "planned_min": 25}
            ]}
        })
        .to_string();
        let provider = std::sync::Arc::new(ScriptedProvider::new(vec![Ok(raw)]));
        let runtime = ProviderRuntime::new(provider.clone());

        let out = runtime.plan_chat(&chat_req(allowed)).await.unwrap();
        assert!(out.draft.is_none());
        assert_eq!(
            out.draft_error_key.as_deref(),
            Some("error.plan_draft_invalid")
        );
        assert_eq!(out.reply, "先挑一件开始。", "回复必须保留");
        assert_eq!(
            provider.chat_calls.load(Ordering::SeqCst),
            1,
            "草稿非法不应触发重试"
        );
    }

    #[tokio::test]
    async fn plan_chat_retries_invalid_json_with_cooler_temperature() {
        // 外层非法（非 JSON）→ E008，重试一次并降温 20。
        let allowed = vec![TaskId::new()];
        let good = serde_json::json!({"reply": "先做五分钟。", "draft": null}).to_string();
        let provider = std::sync::Arc::new(ScriptedProvider::new(vec![
            Ok("这不是 JSON".into()),
            Ok(good),
        ]));
        let runtime = ProviderRuntime::new(provider.clone());

        let out = runtime.plan_chat(&chat_req(allowed)).await.unwrap();
        assert_eq!(out.reply, "先做五分钟。");
        assert_eq!(provider.chat_calls.load(Ordering::SeqCst), 2, "必须重试一次");
        let temps = provider.temperatures.lock().unwrap().clone();
        assert_eq!(temps, vec![50, 30], "重试必须降温");
    }

    #[tokio::test]
    async fn plan_chat_exhausted_retries_returns_e008() {
        let provider = std::sync::Arc::new(ScriptedProvider::new(vec![
            Ok("坏".into()),
            Ok("还是坏".into()),
        ]));
        let runtime = ProviderRuntime::new(provider.clone());
        let err = runtime.plan_chat(&chat_req(vec![])).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E008);
        assert_eq!(provider.chat_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn plan_chat_config_error_is_not_retried() {
        // 401/403（Config）重试没有意义：必须只调用一次并映射为 E001。
        let provider = std::sync::Arc::new(ScriptedProvider::new(vec![Err(
            ProviderError::Config("HTTP 401".into()),
        )]));
        let runtime = ProviderRuntime::new(provider.clone());
        let err = runtime.plan_chat(&chat_req(vec![])).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(err.message_key, "error.llm_config_invalid");
        assert_eq!(
            provider.chat_calls.load(Ordering::SeqCst),
            1,
            "配置错误不得重试"
        );
    }

    #[tokio::test]
    async fn plan_chat_maps_rate_limit_and_network_errors() {
        for (provider_err, expected) in [
            (ProviderError::RateLimited, ErrorCode::E014),
            (ProviderError::Network, ErrorCode::E006),
            (ProviderError::Timeout, ErrorCode::E007),
            (ProviderError::Server("HTTP 500".into()), ErrorCode::E007),
        ] {
            let provider = std::sync::Arc::new(ScriptedProvider::new(vec![
                Err(provider_err.clone()),
                Err(provider_err.clone()),
            ]));
            let runtime = ProviderRuntime::new(provider);
            let err = runtime.plan_chat(&chat_req(vec![])).await.unwrap_err();
            assert_eq!(err.code, expected, "{provider_err:?} 的错误码映射不符");
        }
    }

    #[tokio::test]
    async fn plan_chat_never_consumes_capture_quota_or_usage_sink() {
        // 规划对话不写 ai_usage：UsageSink 一次都不能被调用，
        // 且 capture 预算的 40/日 不受影响。
        struct CountingSink(std::sync::atomic::AtomicUsize);
        impl UsageSink for CountingSink {
            fn record(&self, _day: &str) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let sink = std::sync::Arc::new(CountingSink(std::sync::atomic::AtomicUsize::new(0)));
        let good = serde_json::json!({"reply": "好的。", "draft": null}).to_string();
        let provider = std::sync::Arc::new(ScriptedProvider::new(vec![Ok(good.clone()), Ok(good)]));
        let runtime = ProviderRuntime::new(provider).with_usage_sink(sink.clone());

        runtime.plan_chat(&chat_req(vec![])).await.unwrap();
        assert_eq!(
            sink.0.load(Ordering::SeqCst),
            0,
            "规划对话不得写 ai_usage"
        );
        assert_eq!(runtime.remaining_quota(), 40, "capture 配额不得被消耗");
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

    fn grant_cloud(ctx: &crate::AppContext) {
        let now = ctx.clock.now();
        ctx.db.write_tx(move |tx| {
            adhd_store::repo::consents::set_in_tx(
                tx,
                adhd_domain::settings::ConsentId::CloudLlm,
                crate::consent_gate::CONSENT_COPY_VERSION,
                true,
                now,
            )
        }).unwrap();
    }

    #[tokio::test]
    async fn success_emits_chunk_then_done() {
        // 前端订阅了 `breakdown://chunk`；只发 done 会让这条事件永远哑火。
        let f = crate::test_support::fixture();
        let ctx = f
            .ctx
            .clone()
            .with_ai(Arc::new(FixedRuntime) as Arc<dyn AiRuntime>);
        grant_cloud(&ctx);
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
        grant_cloud(&ctx);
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

    struct CountingProvider {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl LlmProvider for CountingProvider {
        fn name(&self) -> &'static str { "counting" }
        async fn complete(&self, _req: &CompletionRequest) -> Result<CompletionResponse, ProviderError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(ProviderError::Network)
        }
    }

    struct CountingUsage(std::sync::atomic::AtomicUsize);

    impl UsageSink for CountingUsage {
        fn record(&self, _day: &str) { self.0.fetch_add(1, Ordering::SeqCst); }
    }

    #[tokio::test]
    async fn revoked_enhancement_waiting_for_permit_refunds_without_sending() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = Arc::new(CountingProvider { calls: 0.into() });
        let usage = Arc::new(CountingUsage(0.into()));
        let runtime = Arc::new(ProviderRuntime::new(provider.clone())
            .with_authorization(authorization.clone()).with_usage_sink(usage.clone()));
        let first = runtime.budget.acquire().await.unwrap();
        let second = runtime.budget.acquire().await.unwrap();
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.enhance(&req()).await }
        });
        tokio::task::yield_now().await;
        assert!(!pending.is_finished());
        assert_eq!(runtime.remaining_quota(), 37);
        authorization.invalidate();
        drop(first);
        drop(second);
        let err = pending.await.unwrap().unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
        assert_eq!(usage.0.load(Ordering::SeqCst), 0);
        assert_eq!(runtime.remaining_quota(), 38, "未发出的排队请求必须退款");
    }

    #[tokio::test]
    async fn revoked_chat_waiting_for_permit_does_not_send() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = Arc::new(ScriptedProvider::new(vec![]));
        let runtime = Arc::new(ProviderRuntime::new(provider.clone())
            .with_authorization(authorization.clone()));
        let permit = runtime.chat_budget.acquire_unmetered().await.unwrap();
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.plan_chat(&chat_req(vec![])).await }
        });
        tokio::task::yield_now().await;
        assert!(!pending.is_finished());
        authorization.invalidate();
        drop(permit);
        assert_eq!(pending.await.unwrap().unwrap_err().code, ErrorCode::E010);
        assert_eq!(provider.chat_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn revoked_enhancement_during_backoff_does_not_retry_or_refund_sent_call() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = Arc::new(CountingProvider { calls: 0.into() });
        let runtime = Arc::new(ProviderRuntime::new(provider.clone())
            .with_authorization(authorization.clone()));
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.enhance(&req()).await }
        });
        tokio::task::yield_now().await;
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        authorization.invalidate();
        assert_eq!(pending.await.unwrap().unwrap_err().code, ErrorCode::E010);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        assert_eq!(runtime.remaining_quota(), 39, "已发出的调用不能退款");
    }

    #[tokio::test]
    async fn revoked_chat_during_backoff_does_not_retry() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = Arc::new(ScriptedProvider::new(vec![Err(ProviderError::Network)]));
        let runtime = Arc::new(ProviderRuntime::new(provider.clone())
            .with_authorization(authorization.clone()));
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.plan_chat(&chat_req(vec![])).await }
        });
        tokio::task::yield_now().await;
        assert_eq!(provider.chat_calls.load(Ordering::SeqCst), 1);
        authorization.invalidate();
        assert_eq!(pending.await.unwrap().unwrap_err().code, ErrorCode::E010);
        assert_eq!(provider.chat_calls.load(Ordering::SeqCst), 1);
    }

    struct HeldProvider {
        entered: tokio::sync::Notify,
        release: tokio::sync::Semaphore,
    }

    #[async_trait]
    impl LlmProvider for HeldProvider {
        fn name(&self) -> &'static str { "held" }
        async fn complete(&self, _req: &CompletionRequest) -> Result<CompletionResponse, ProviderError> {
            self.entered.notify_one();
            self.release.acquire().await.unwrap().forget();
            Ok(CompletionResponse {
                text: serde_json::json!({"reply": "先做五分钟。", "draft": null}).to_string(),
                usage: TokenUsage::default(),
            })
        }
    }

    #[tokio::test]
    async fn revoked_sent_chat_result_is_rejected() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = Arc::new(HeldProvider {
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Semaphore::new(0),
        });
        let runtime = Arc::new(ProviderRuntime::new(provider.clone())
            .with_authorization(authorization.clone()));
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.plan_chat(&chat_req(vec![])).await }
        });
        provider.entered.notified().await;
        authorization.invalidate();
        provider.release.add_permits(1);
        assert_eq!(pending.await.unwrap().unwrap_err().code, ErrorCode::E010);
    }

    struct HeldRuntime {
        entered: tokio::sync::Notify,
        release: tokio::sync::Semaphore,
    }

    #[async_trait]
    impl AiRuntime for HeldRuntime {
        fn available(&self) -> bool { true }
        async fn enhance(&self, req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError> {
            self.entered.notify_one();
            self.release.acquire().await.unwrap().forget();
            FixedRuntime.enhance(req).await
        }
    }

    #[tokio::test]
    async fn revoked_sent_enhancement_does_not_publish_success() {
        let f = crate::test_support::fixture();
        let runtime = Arc::new(HeldRuntime {
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Semaphore::new(0),
        });
        let ctx = f.ctx.clone().with_ai(runtime.clone());
        grant_cloud(&ctx);
        let mut rx = ctx.bus.subscribe();
        spawn_enhancement(&ctx, req());
        runtime.entered.notified().await;
        ctx.invalidate_ai_requests();
        runtime.release.add_permits(1);
        let event = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv()).await.unwrap().unwrap();
        assert_eq!(event.topic, topic::BREAKDOWN_FAILED);
        assert_eq!(event.payload["code"], "E010");
        assert!(rx.try_recv().is_err(), "失效结果不能发布 chunk/done");
    }

    #[tokio::test]
    async fn future_created_before_withdrawal_cannot_be_admitted() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = CountingProvider { calls: 0.into() };
        let completion = CompletionRequest {
            system: String::new(), user: String::new(), json_mode: true,
            temperature_percent: 40, max_tokens: 100,
        };
        let future = provider.complete(&completion);
        authorization.invalidate();
        let mut admitted = false;
        let mut usage = 0;
        let err = authorization.poll_authorized(0, future, &mut admitted, || usage += 1)
            .await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
        assert!(!admitted);
        assert_eq!(usage, 0);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn withdrawal_prevents_provider_subsequent_polls() {
        use std::future::Future;
        use std::task::{Context, Poll, Waker};

        let authorization = crate::app_context::AiAuthorization::default();
        let polls = std::sync::atomic::AtomicUsize::new(0);
        let provider = std::future::poll_fn(|_cx| {
            polls.fetch_add(1, Ordering::SeqCst);
            Poll::<()>::Pending
        });
        let mut admitted = false;
        let mut usage = 0;
        let mut future = std::pin::pin!(authorization.poll_authorized(
            0, provider, &mut admitted, || usage += 1,
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(future.as_mut().poll(&mut cx).is_pending());
        assert_eq!(polls.load(Ordering::SeqCst), 1);
        authorization.invalidate();
        let Poll::Ready(Err(err)) = future.as_mut().poll(&mut cx) else {
            panic!("撤回后不能继续轮询 provider");
        };
        assert_eq!(err.code, ErrorCode::E010);
        assert_eq!(polls.load(Ordering::SeqCst), 1);
    }

    struct BlockingUsage {
        entered: std::sync::mpsc::Sender<()>,
        release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        calls: std::sync::atomic::AtomicUsize,
    }

    impl UsageSink for BlockingUsage {
        fn record(&self, _day: &str) {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.entered.send(()).unwrap();
            self.release.lock().unwrap()
                .recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn withdrawal_completes_while_admitted_usage_record_is_blocked() {
        let authorization = crate::app_context::AiAuthorization::default();
        let provider = Arc::new(HeldProvider {
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Semaphore::new(0),
        });
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let usage = Arc::new(BlockingUsage {
            entered: entered_tx, release: std::sync::Mutex::new(release_rx), calls: 0.into(),
        });
        let runtime = Arc::new(ProviderRuntime::new(provider.clone())
            .with_authorization(authorization.clone()).with_usage_sink(usage.clone()));
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.enhance(&req()).await }
        });
        tokio::task::spawn_blocking(move || entered_rx.recv_timeout(std::time::Duration::from_secs(2)))
            .await.unwrap().unwrap();
        // sink 只有真正 first poll 之后才调用，provider 已准入且当前等待。
        provider.entered.notified().await;
        let withdraw = tokio::task::spawn_blocking(move || authorization.invalidate());
        let result = tokio::time::timeout(std::time::Duration::from_secs(1), withdraw).await;
        release_tx.send(()).unwrap();
        provider.release.add_permits(1);
        assert_eq!(result.expect("同步落库不得持准入锁阻塞撤回").unwrap(), 1);
        assert_eq!(pending.await.unwrap().unwrap_err().code, ErrorCode::E010);
        assert_eq!(usage.calls.load(Ordering::SeqCst), 1);
        assert_eq!(runtime.remaining_quota(), 39, "合法首poll已准入不退款");
    }
}

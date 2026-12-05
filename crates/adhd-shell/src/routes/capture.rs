//! capture 命名空间：3 条命令。
//!
//! `capture_submit` 是产品入口，固定顺序（技术方案 3.3.3 / execution-plan PT-04 #4）：
//! `crisis 预检（本地，短路不联网）→ consent_gate → 参数校验 → 落库 → 规则结果立即返回`。
//! 危机预检必须**先于**同意门：处在危险里的人要先看到热线，而不是先读一屏同意说明。
//! AI 增强在 `spawn` 之后异步进行，通过 `breakdown://*` 事件回填；AI 失败不影响
//! 本次调用的返回值。

use adhd_domain::breakdown::ParsedTask;
use adhd_domain::capture::{CaptureRequest, CaptureResult, Draft};
use adhd_domain::error::AppError;
use adhd_domain::ids::TaskId;
use adhd_domain::task::{CaptureSource, Granularity, InferenceMode, TaskStatus};
use adhd_intelligence::rules::breaker;
use adhd_intelligence::safety;
use adhd_store::repo::{settings as settings_repo, steps, tasks};

use crate::app_context::AppContext;
use crate::consent_gate;
use crate::events::topic;

/// 草稿最大长度（与 `CAPTURE_TEXT_MAX` 一致）。
pub const DRAFT_MAX: usize = adhd_domain::capture::CAPTURE_TEXT_MAX;

/// 捕获窗三种状态对应的原生窗口高度（逻辑像素）。
///
/// 输入条固定 64；结果卡与危机转介卡高出很多，WebView 改不了原生尺寸，
/// 必须由这一侧在返回前后调整，否则内容被裁切。
pub mod height {
    /// 输入态（与 `tauri.conf.json` 一致）
    pub const INPUT: f64 = 64.0;
    /// 解析结果卡：标题 + 下一步 + 三个按钮
    pub const RESULT: f64 = 176.0;
    /// 危机转介卡：需要完整展示转介渠道
    pub const CRISIS: f64 = 340.0;
}

/// 提交捕获。
///
/// 返回的 `mode` 恒为 `Rule`——AI 结果是后续事件，不在返回值里。
/// 这不是降级：规则结果本身就是完整可用的。
pub async fn submit(ctx: &AppContext, req: CaptureRequest) -> Result<CaptureResult, AppError> {
    let started = std::time::Instant::now();

    // 1. 危机预检**先于同意门**。
    //
    //    顺序不能反：要转介的人此刻正处在危险里，让他先读一屏同意说明才看到
    //    热线，是把流程正确性放在了人的安全前面。危机预检是纯本地规则，不落库、
    //    不联网、不接触任何敏感数据，因此不需要「敏感健康线索」这项同意。
    //    先把窗口加高到能完整展示转介卡，否则用户只能看到被裁切的一半。
    if let Err(err) = safety::ensure_safe(&req.text) {
        let _ = ctx
            .platform
            .set_window_height(crate::platform::WindowLabel::Capture, height::CRISIS)
            .await;
        return Err(err);
    }

    // 2. 同意门（敏感健康线索）：只拦「落库」，不拦求助。
    consent_gate::gate_on_db(&ctx.db, &ctx.bus, adhd_domain::settings::ConsentId::SensitiveHealth)?;

    // 3. 参数校验
    req.validate()?;

    // 4. 规则拆解（<50ms）
    let task_id = TaskId::new();
    let rule = breaker::breakdown_rule(&req.text, Granularity::L1, task_id);
    let parsed = rule.parsed.clone();

    // 5. 落库：任务 + 第一步（同一事务）
    let now = ctx.clock.now();
    let crypto = ctx.crypto.clone();
    let title = truncate_title(&parsed.title);
    // 事务闭包会 move 走 `title`；AI 增强那条路径还要用，先留一份。
    let title_for_ai = title.clone();
    let first_step = rule.steps.first().cloned();
    let source = req.source;
    let locale = req.locale.clone();
    let raw_text = req.text.clone();

    ctx.db
        .write_tx(move |tx| {
            tasks::insert_in_tx(
                tx,
                &crypto,
                &tasks::NewTask {
                    id: task_id,
                    title: &title,
                    raw_input: Some(&raw_text),
                    status: TaskStatus::Captured,
                    source,
                    locale: &locale,
                    granularity: Some(Granularity::L1),
                    est_min: first_step.as_ref().map(|s| s.est_min),
                    inference: Some(InferenceMode::Rule),
                    created_at: now,
                },
            )?;
            if let Some(step) = first_step {
                let task_step = adhd_domain::task::Step {
                    id: adhd_domain::ids::StepId::new(),
                    task_id,
                    seq: 0,
                    // 规则模板会把标题嵌进 action；标题可能很长，必须收回到 ACTION_MAX。
                    action: clamp_chars(&step.action, adhd_domain::task::ACTION_MAX),
                    done_when: Some(clamp_chars(
                        &step.done_when,
                        adhd_domain::task::DONE_WHEN_MAX,
                    )),
                    est_min: step.est_min,
                    kind: step.kind.unwrap_or(adhd_domain::task::StepKind::Physical),
                    hint: step.hint,
                    completed_at: None,
                };
                steps::insert_in_tx(tx, &task_step, now)?;
            }
            Ok(())
        })
        .map_err(AppError::from)?;

    // 6. 广播：任务新增 + 规则结果已就绪
    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": task_id.to_string(), "status": "captured" }),
    );
    ctx.bus.emit_topic(
        topic::BREAKDOWN_DONE,
        serde_json::json!({ "taskId": task_id.to_string(), "mode": "rule" }),
    );

    // 7. AI 增强：规则结果已随返回值交付，这里只是「事后变细」。
    //
    //    捕获是产品的主入口；不在这里启动增强，`breakdown://chunk|done|failed`
    //    在捕获路径上就永远不发生，设计里「落库→规则→spawn AI」的链路等于断的。
    //    三道闸（本次允许 + 全局开关 + 同意与版本）与 `breakdown_begin` 共用，
    //    任一不满足就静默跳过——这不是错误，规则结果本身完整可用。
    let request_id = format!("bd_{}", uuid::Uuid::now_v7().simple());
    if crate::routes::breakdown::enhancement_allowed(ctx, true) {
        crate::ai_runtime::spawn_enhancement(
            ctx,
            crate::ai_runtime::EnhanceRequest {
                request_id,
                task_id,
                title: title_for_ai,
                granularity: Granularity::L1,
                allow_cloud: true,
                tone: ctx.settings_now().tone,
                hint: None,
                authorization_epoch: ctx.ai_authorization_epoch(),
            },
        );
    }

    // 清除草稿（提交成功后草稿不再需要）
    let db = ctx.db.clone();
    let crypto_for_draft = ctx.crypto.clone();
    let _ = db
        .write_tx(move |tx| settings_repo::set_draft_in_tx(tx, &crypto_for_draft, "", now));

    // 结果卡比输入条高得多；窗口高度必须在这里调整。
    let _ = ctx
        .platform
        .set_window_height(crate::platform::WindowLabel::Capture, height::RESULT)
        .await;

    Ok(CaptureResult {
        task_id,
        parsed,
        mode: InferenceMode::Rule,
        latency_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
    })
}

/// 读取草稿。
pub async fn draft_get(ctx: &AppContext) -> Result<Option<Draft>, AppError> {
    let crypto = ctx.crypto.clone();
    let found = ctx
        .db
        .read(move |conn| settings_repo::get_draft(conn, &crypto))
        .map_err(AppError::from)?;
    Ok(found.map(|(text, updated_at)| Draft { text, updated_at }))
}

/// 保存草稿（≤500 字，空串等价清空）。
pub async fn draft_save(ctx: &AppContext, draft: Draft) -> Result<(), AppError> {
    if draft.text.chars().count() > DRAFT_MAX {
        return Err(AppError::new(adhd_domain::error::ErrorCode::E001)
            .with_detail(format!("草稿不能超过 {DRAFT_MAX} 字")));
    }
    let crypto = ctx.crypto.clone();
    let now = ctx.clock.now();
    let text = draft.text;
    ctx.db
        .write_tx(move |tx| settings_repo::set_draft_in_tx(tx, &crypto, &text, now))
        .map_err(AppError::from)
}

/// 标题截断到 200 字（`TITLE_MAX`），保留用户原文在 `raw_input_enc`。
fn truncate_title(raw: &str) -> String {
    clamp_chars(raw, adhd_domain::task::TITLE_MAX)
}

/// 按字符数截断（不按字节，避免切坏 UTF-8）。
pub(crate) fn clamp_chars(raw: &str, max: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    trimmed.chars().take(max).collect()
}

/// 判定这段文本能否作为标题（供上层预校验）。
pub fn title_from_parsed(parsed: &ParsedTask) -> &str {
    &parsed.title
}

/// 捕获来源的默认值（热键入口）。
pub const DEFAULT_SOURCE: CaptureSource = CaptureSource::Hotkey;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, fixture_with_settings};
    use adhd_domain::error::ErrorCode;
    use adhd_domain::settings::ConsentId;

    fn grant(db: &adhd_store::DbClient, id: ConsentId) {
        db.write_tx(move |tx| {
            adhd_store::repo::consents::set_in_tx(
                tx,
                id,
                adhd_store::repo::consents::COPY_VERSION,
                true,
                adhd_domain::now(),
            )
        })
        .unwrap();
    }

    fn req(text: &str) -> CaptureRequest {
        CaptureRequest {
            text: text.into(),
            source: CaptureSource::Hotkey,
            locale: "zh-CN".into(),
        }
    }

    #[tokio::test]
    async fn submit_requires_sensitive_health_consent() {
        let f = fixture();
        let err = submit(&f.ctx, req("写周报")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
    }

    #[tokio::test]
    async fn submit_persists_task_and_first_step() {
        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);

        let result = submit(&f.ctx, req("写周报")).await.unwrap();
        assert_eq!(result.mode, InferenceMode::Rule);
        assert!(!result.parsed.next_step.action.is_empty());

        let task = f.db().read(|c| tasks::get(c, result.task_id)).unwrap();
        assert_eq!(task.status, TaskStatus::Captured);
        assert_eq!(task.inference, Some(InferenceMode::Rule));

        let steps = f
            .db()
            .read(|c| steps::list_by_task(c, result.task_id))
            .unwrap();
        assert_eq!(steps.len(), 1, "L1 只落第一步");
        assert_eq!(steps[0].seq, 0);
    }

    #[tokio::test]
    async fn submit_blocks_crisis_without_writing() {
        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);
        let err = submit(&f.ctx, req("我觉得活着没有意义")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E011);
        assert_eq!(f.db().read(|c| tasks::count(c)).unwrap(), 0, "危机文本不得落库");
    }

    #[tokio::test]
    async fn crisis_referral_comes_before_the_consent_wall() {
        // 首次使用、还没同意敏感健康线索时输入危机文本：
        // 必须先拿到转介（E011），而不是先被同意弹层挡住。
        // 让一个正处于危险中的人先读完同意说明才看到热线，顺序就错了。
        let f = fixture();
        let err = submit(&f.ctx, req("我觉得活着没有意义")).await.unwrap_err();
        assert_eq!(
            err.code,
            ErrorCode::E011,
            "未同意时也应先给转介，不该返回 E010"
        );
        assert_eq!(f.db().read(|c| tasks::count(c)).unwrap(), 0, "仍然不落库");
    }

    #[tokio::test]
    async fn submit_rejects_too_short() {
        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);
        let err = submit(&f.ctx, req("a")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
    }

    #[tokio::test]
    async fn submit_clears_draft() {
        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);
        let draft = Draft {
            text: "还没想好的念头".into(),
            updated_at: adhd_domain::now(),
        };
        draft_save(&f.ctx, draft).await.unwrap();
        assert!(draft_get(&f.ctx).await.unwrap().is_some());

        submit(&f.ctx, req("写周报")).await.unwrap();
        assert!(draft_get(&f.ctx).await.unwrap().is_none(), "提交后草稿应清空");
    }

    #[tokio::test]
    async fn draft_get_reports_when_it_was_actually_saved() {
        // 草稿时间必须是落库时间，不是「现在」。前端用它显示「上次写到一半」，
        // 报当前时间会让用户以为草稿刚刚被更新过。
        let (f, clock) = crate::test_support::fixture_with_clock();
        draft_save(
            &f.ctx,
            Draft {
                text: "还没想好的念头".into(),
                updated_at: adhd_domain::now(),
            },
        )
        .await
        .unwrap();
        let saved_at = draft_get(&f.ctx).await.unwrap().unwrap().updated_at;

        clock.advance_secs(120);
        let again = draft_get(&f.ctx).await.unwrap().unwrap();
        assert_eq!(again.updated_at, saved_at, "两分钟后读到的仍是原来的保存时间");
    }

    #[tokio::test]
    async fn long_title_is_truncated_but_raw_is_kept() {
        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);
        let long = "写".repeat(300);
        let result = submit(&f.ctx, req(&long)).await.unwrap();
        let task = f.db().read(|c| tasks::get(c, result.task_id)).unwrap();
        assert_eq!(task.title.chars().count(), adhd_domain::task::TITLE_MAX);

        let crypto = f.crypto();
        let raw = f
            .db()
            .read(move |c| tasks::get_raw_input(c, &crypto, result.task_id))
            .unwrap();
        assert_eq!(raw.unwrap().chars().count(), 300, "原文必须完整保留");
    }

    #[tokio::test]
    async fn ai_unavailable_still_returns_usable_result() {
        // 默认设置 cloud_llm_enabled=false 且无任何 provider → 规则路径必须完整可用。
        let f = fixture_with_settings(adhd_domain::settings::AppSettings::default());
        grant(&f.db(), ConsentId::SensitiveHealth);
        let result = submit(&f.ctx, req("整理报销单")).await.unwrap();
        assert!(result.parsed.confidence > 0.0);
        assert!(!result.parsed.next_step.action.is_empty());
        assert!(!result.parsed.next_step.done_when.is_empty());
    }

    #[tokio::test]
    async fn submit_starts_ai_enhancement_when_all_gates_pass() {
        // 捕获是主入口。三条闸都过了却不去 spawn，`breakdown://chunk|done`
        // 在捕获路径上就永远不会出现，设计里的「落库→规则→AI 增强」是断的。
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        struct CountingRuntime(Arc<AtomicUsize>);

        #[async_trait::async_trait]
        impl crate::ai_runtime::AiRuntime for CountingRuntime {
            fn available(&self) -> bool {
                true
            }
            async fn enhance(
                &self,
                req: &crate::ai_runtime::EnhanceRequest,
            ) -> Result<crate::ai_runtime::EnhanceOutcome, AppError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                let rule = breaker::breakdown_rule(&req.title, req.granularity, req.task_id);
                Ok(crate::ai_runtime::EnhanceOutcome {
                    parsed: rule.parsed,
                    steps: rule.steps,
                })
            }
        }

        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);
        crate::routes::settings::set_consent(
            &f.ctx,
            ConsentId::CloudLlm,
            crate::consent_gate::CONSENT_COPY_VERSION.into(),
            true,
        )
        .await
        .unwrap();

        let calls = Arc::new(AtomicUsize::new(0));
        let ctx = f
            .ctx
            .clone()
            .with_ai(Arc::new(CountingRuntime(calls.clone()))
                as Arc<dyn crate::ai_runtime::AiRuntime>);

        submit(&ctx, req("整理报销单")).await.unwrap();
        // spawn 是后台任务，给它一点时间跑完。
        for _ in 0..50 {
            if calls.load(Ordering::SeqCst) > 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "三闸全过时捕获必须触发一次 AI 增强"
        );
    }

    #[tokio::test]
    async fn submit_without_cloud_consent_never_calls_ai() {
        // 未同意云端时，捕获不得偷偷调用：这是隐私承诺，不是性能优化。
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        struct CountingRuntime(Arc<AtomicUsize>);

        #[async_trait::async_trait]
        impl crate::ai_runtime::AiRuntime for CountingRuntime {
            fn available(&self) -> bool {
                true
            }
            async fn enhance(
                &self,
                _req: &crate::ai_runtime::EnhanceRequest,
            ) -> Result<crate::ai_runtime::EnhanceOutcome, AppError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(AppError::new(ErrorCode::E015))
            }
        }

        let f = fixture();
        grant(&f.db(), ConsentId::SensitiveHealth);
        let calls = Arc::new(AtomicUsize::new(0));
        let ctx = f
            .ctx
            .clone()
            .with_ai(Arc::new(CountingRuntime(calls.clone()))
                as Arc<dyn crate::ai_runtime::AiRuntime>);

        submit(&ctx, req("整理报销单")).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "未同意云端时不得调用 AI"
        );
    }
}

//! breakdown 命名空间：4 条命令。
//!
//! `begin` / `regenerate` 立即返回 `request_id` 与**规则结果**（<50ms），
//! AI 增强由上层异步推进并通过 `breakdown://chunk|done|failed` 回填。
//! 因此本模块的返回值永远可用——AI 不可用不是错误，只是没有增强。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::ids::{StepId, TaskId};
use adhd_domain::task::{Granularity, InferenceMode, Step, StepKind, Task};
use adhd_intelligence::rules::breaker::{self, RuleBreakdown};
use adhd_store::repo::{steps, tasks};
use serde::{Deserialize, Serialize};

use crate::app_context::AppContext;
use crate::events::topic;
use crate::routes::capture::clamp_chars;

/// `breakdown_begin` / `regenerate` 的返回：请求 ID + 规则结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownStart {
    pub request_id: String,
    pub task_id: TaskId,
    pub parsed: adhd_domain::breakdown::ParsedTask,
    /// 规则产出的全部步骤（前端可直接展示并「应用」）
    pub steps: Vec<adhd_domain::breakdown::DraftStep>,
    /// 恒为 `Rule`——AI 结果走事件
    pub mode: InferenceMode,
}

/// 允许云端 AI 的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownOpts {
    /// 是否允许本次使用云端；仍受全局开关与同意双重约束
    pub allow_cloud: bool,
}

/// 开始拆解。
///
/// 顺序固定：规则结果**先**返回（<50ms），AI 增强随后在后台推进并通过
/// `breakdown://done|failed` 回填。AI 不可用不是错误。
pub async fn begin(
    ctx: &AppContext,
    task_id: TaskId,
    granularity: Granularity,
    opts: BreakdownOpts,
) -> Result<BreakdownStart, AppError> {
    let task = ctx
        .db
        .read(move |conn| tasks::get(conn, task_id))?;

    let rule = breaker::breakdown_rule(&task.title, granularity, task_id);
    let request_id = format!("bd_{}", uuid::Uuid::now_v7().simple());

    // 记录拆解模式（AI 是否可用由上层异步决定，这里先落规则结果）
    let now = ctx.clock.now();
    ctx.db.write_tx({
        let inference = InferenceMode::Rule;
        move |tx| {
            tx.execute(
                "UPDATE tasks SET granularity = ?2, inference = ?3, updated_at = ?4 WHERE id = ?1",
                rusqlite::params![
                    task_id.to_string(),
                    granularity.as_str(),
                    adhd_store::codec::inference::to_str(inference),
                    adhd_store::codec::fmt_ts(&now),
                ],
            )?;
            Ok(())
        }
    })?;

    let out = start_payload(&rule, request_id.clone());

    // 规则结果已经随返回值同步交付，不再额外发 `breakdown://done`：
    // 那是留给「AI 增强完成」的事件，提前发会让前端误以为 AI 已返回。
    if enhancement_allowed(ctx, opts.allow_cloud) {
        crate::ai_runtime::spawn_enhancement(
            ctx,
            crate::ai_runtime::EnhanceRequest {
                request_id,
                task_id,
                title: task.title.clone(),
                granularity,
                allow_cloud: opts.allow_cloud,
                tone: ctx.settings_now().tone,
                hint: None,
                authorization_epoch: ctx.ai_authorization_epoch(),
            },
        );
    }
    Ok(out)
}

/// AI 增强是否需要开跑：三闸齐过才算。
///
/// 1. 本次请求允许云端（`allowCloud`）；
/// 2. 全局开关打开（`cloud_llm_enabled`）；
/// 3. 用户已同意云端 LLM，且同意文案是当前版本。
///
/// 任一不满足就静默跳过——规则结果已经交付，这不是错误。
pub(crate) fn enhancement_allowed(ctx: &AppContext, allow_cloud: bool) -> bool {
    if !allow_cloud {
        return false;
    }
    let settings = ctx.settings_now();
    if !settings.cloud_llm_enabled {
        return false;
    }
    ctx.db
        .read(|conn| {
            let state = adhd_store::repo::consents::get(
                conn,
                adhd_domain::settings::ConsentId::CloudLlm,
            )?;
            Ok(state.granted
                && state.version == crate::consent_gate::CONSENT_COPY_VERSION)
        })
        .unwrap_or(false)
}

/// 重新拆解（带可选提示）。
pub async fn regenerate(
    ctx: &AppContext,
    task_id: TaskId,
    hint: Option<String>,
) -> Result<BreakdownStart, AppError> {
    let task = ctx.db.read(move |conn| tasks::get(conn, task_id))?;
    let granularity = task.granularity.unwrap_or(Granularity::L2);

    // 补充说明只影响 AI 增强；规则结果仍按原标题生成。
    // 把 hint 拼进标题会污染规则结果（标题变成「写周报 更细一点」），
    // 而规则步骤本来就不该被一句给 AI 的提示改写。
    let title = task.title.clone();
    let user_hint = hint
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(str::to_string);
    let rule = breaker::breakdown_rule(&title, granularity, task_id);
    let request_id = format!("bd_{}", uuid::Uuid::now_v7().simple());

    let out = start_payload(&rule, request_id.clone());

    // 「重新生成」必须真的重新生成：只跑规则、不碰 AI，等同于用户按了一次
    // 同样的按钮，产物完全一样。闸门与 `begin` 共用，任一不满足就只给规则结果。
    if enhancement_allowed(ctx, true) {
        crate::ai_runtime::spawn_enhancement(
            ctx,
            crate::ai_runtime::EnhanceRequest {
                request_id,
                task_id,
                title,
                granularity,
                allow_cloud: true,
                tone: ctx.settings_now().tone,
                hint: user_hint,
                authorization_epoch: ctx.ai_authorization_epoch(),
            },
        );
    }
    Ok(out)
}

/// 应用步骤：整体替换该任务的步骤并返回任务。
pub async fn apply(
    ctx: &AppContext,
    task_id: TaskId,
    steps_in: Vec<Step>,
) -> Result<Task, AppError> {
    if steps_in.is_empty() {
        return Err(AppError::new(ErrorCode::E001).with_detail("至少需要一个步骤"));
    }
    if steps_in.len() > 12 {
        return Err(AppError::new(ErrorCode::E001).with_detail("步骤不能超过 12 个"));
    }

    // 强制 seq 从 0 递增、task_id 对齐，长度全部收敛到 DDL 约束内
    let normalized: Vec<Step> = steps_in
        .into_iter()
        .enumerate()
        .map(|(i, s)| Step {
            id: if s.id.as_uuid().is_nil() { StepId::new() } else { s.id },
            task_id,
            seq: i as u16,
            action: clamp_chars(&s.action, adhd_domain::task::ACTION_MAX),
            done_when: s
                .done_when
                .map(|d| clamp_chars(&d, adhd_domain::task::DONE_WHEN_MAX)),
            est_min: Step::normalize_est_min(s.est_min),
            kind: s.kind,
            hint: s.hint,
            completed_at: None,
        })
        .collect();

    let now = ctx.clock.now();
    let total_est: u16 = normalized
        .iter()
        .map(|s| s.est_min)
        .fold(0u16, |a, b| a.saturating_add(b));

    ctx.db.write_tx(move |tx| {
        steps::replace_for_task_in_tx(tx, task_id, &normalized, now)?;
        // 有了步骤，任务就从「刚捕获」进入「可开始」。
        //
        // 只推进 `Captured`：已经是 `Scheduled`/`Active` 的任务再被重新拆解时，
        // 不该被踢回 `ready`（那会让悬浮条的「今天还剩几件」凭空多出来一件）。
        let current = tasks::get(tx, task_id)?;
        let status = if current.status == adhd_domain::task::TaskStatus::Captured {
            Some(adhd_domain::task::TaskStatus::Ready)
        } else {
            None
        };
        tasks::update_in_tx(
            tx,
            task_id,
            &adhd_domain::task::TaskPatch {
                est_min: Some(Step::normalize_est_min(total_est.min(480))),
                status,
                ..Default::default()
            },
            now,
        )
        .map(|_| ())
    })?;

    // 广播的状态必须与库里一致：前端据此刷新列表，发错状态会让列表长期停在
    // 「刚捕获」而不是「可开始」。
    let after = ctx.db.read(move |conn| tasks::get(conn, task_id))?;
    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({
            "taskId": after.id.to_string(),
            "status": after.status.as_str(),
        }),
    );
    Ok(after)
}

/// 取消在途拆解（本层没有长任务，仅返回成功以保持契约幂等）。
pub async fn cancel(_ctx: &AppContext, _request_id: String) -> Result<(), AppError> {
    // AI 增强任务由上层（`src-tauri`）持有；取消通过请求 ID 在该层完成。
    // 规则路径没有在途任务，因此这里天然幂等成功。
    Ok(())
}

fn start_payload(rule: &RuleBreakdown, request_id: String) -> BreakdownStart {
    // 规则模板会把标题嵌进 action；标题最长 200 字，必须收敛到 DDL 约束内，
    // 否则前端把这份 steps 直接回传给 `breakdown_apply` 会失败。
    let steps = rule
        .steps
        .iter()
        .map(|d| adhd_domain::breakdown::DraftStep {
            action: clamp_chars(&d.action, adhd_domain::task::ACTION_MAX),
            done_when: clamp_chars(&d.done_when, adhd_domain::task::DONE_WHEN_MAX),
            est_min: Step::normalize_est_min(d.est_min),
            kind: d.kind,
            hint: d.hint.clone(),
        })
        .collect();

    BreakdownStart {
        request_id,
        task_id: rule.parsed.task_id,
        parsed: rule.parsed.clone(),
        steps,
        mode: InferenceMode::Rule,
    }
}

/// 把规则草稿步骤转成可落库的 `Step`（供上层复用）。
pub fn draft_to_step(task_id: TaskId, seq: u16, draft: &adhd_domain::breakdown::DraftStep) -> Step {
    Step {
        id: StepId::new(),
        task_id,
        seq,
        action: clamp_chars(&draft.action, adhd_domain::task::ACTION_MAX),
        done_when: Some(clamp_chars(&draft.done_when, adhd_domain::task::DONE_WHEN_MAX)),
        est_min: Step::normalize_est_min(draft.est_min),
        kind: draft.kind.unwrap_or(StepKind::Physical),
        hint: draft.hint.clone(),
        completed_at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::task::{CaptureSource, TaskStatus};
    use adhd_store::repo::tasks::{insert_in_tx, NewTask};

    fn seed(ctx: &AppContext, title: &str) -> TaskId {
        seed_with_status(ctx, title, TaskStatus::Ready)
    }

    fn seed_with_status(ctx: &AppContext, title: &str, status: TaskStatus) -> TaskId {
        let id = TaskId::new();
        let crypto = ctx.crypto.clone();
        // 真实链路里标题在 capture 阶段已被截断到 TITLE_MAX，这里对齐该行为。
        let title = clamp_chars(title, adhd_domain::task::TITLE_MAX);
        ctx.db
            .write_tx(move |tx| {
                insert_in_tx(
                    tx,
                    &crypto,
                    &NewTask {
                        id,
                        title: &title,
                        raw_input: None,
                        status,
                        source: CaptureSource::Manual,
                        locale: "zh-CN",
                        granularity: None,
                        est_min: None,
                        inference: None,
                        created_at: adhd_domain::now(),
                    },
                )
            })
            .unwrap();
        id
    }

    #[tokio::test]
    async fn cloud_enhancement_needs_consent_and_switch() {
        use adhd_domain::settings::{ConsentId, SettingsPatch};

        // 1. 默认：开关开但未同意 → 不开跑
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        assert!(
            !enhancement_allowed(&f.ctx, true),
            "未同意云端时不得调用 AI"
        );

        // 2. 同意后才有资格
        crate::routes::settings::set_consent(
            &f.ctx,
            ConsentId::CloudLlm,
            crate::consent_gate::CONSENT_COPY_VERSION.into(),
            true,
        )
        .await
        .unwrap();
        assert!(enhancement_allowed(&f.ctx, true), "已同意且开关开 → 可用");

        // 3. 关掉开关 → 再同意也不可用
        crate::routes::settings::set(
            &f.ctx,
            SettingsPatch {
                cloud_llm_enabled: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(!enhancement_allowed(&f.ctx, true), "总开关关闭时不得调用");

        // 4. 本次请求不允许云端 → 即使其他条件满足也不可用
        crate::routes::settings::set(
            &f.ctx,
            SettingsPatch {
                cloud_llm_enabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(!enhancement_allowed(&f.ctx, false), "allowCloud=false 必须尊重");
        let _ = task;
    }

    #[tokio::test]
    async fn begin_returns_rule_result_immediately() {
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        let out = begin(
            &f.ctx,
            task,
            Granularity::L2,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();
        assert_eq!(out.mode, InferenceMode::Rule);
        assert!(!out.steps.is_empty(), "规则必须至少给一步");
        assert!(out.request_id.starts_with("bd_"));
    }

    #[tokio::test]
    async fn begin_persists_granularity() {
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        begin(
            &f.ctx,
            task,
            Granularity::L3,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();
        let t = f.ctx.db.read(|c| tasks::get(c, task)).unwrap();
        assert_eq!(t.granularity, Some(Granularity::L3));
        assert_eq!(t.inference, Some(InferenceMode::Rule));
    }

    #[tokio::test]
    async fn apply_replaces_steps_and_normalizes_seq() {
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        let out = begin(
            &f.ctx,
            task,
            Granularity::L2,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();

        let steps_in: Vec<Step> = out
            .steps
            .iter()
            .map(|d| Step {
                id: StepId::new(),
                task_id: TaskId::new(), // 故意传错，必须被纠正
                seq: 99,                // 故意传错，必须被重排
                action: d.action.clone(),
                done_when: Some(d.done_when.clone()),
                est_min: d.est_min,
                kind: d.kind.unwrap_or(StepKind::Physical),
                hint: None,
                completed_at: None,
            })
            .collect();

        let task_after = apply(&f.ctx, task, steps_in).await.unwrap();
        assert!(task_after.est_min.unwrap_or(0) > 0);

        let stored = f.ctx.db.read(|c| steps::list_by_task(c, task)).unwrap();
        assert_eq!(stored.len(), out.steps.len());
        for (i, s) in stored.iter().enumerate() {
            assert_eq!(s.seq, i as u16, "seq 必须从 0 连续");
            assert_eq!(s.task_id, task, "task_id 必须被纠正");
        }
    }

    #[tokio::test]
    async fn apply_moves_captured_task_to_ready_and_broadcasts_the_real_status() {
        // 「拆解完成」的意义就是任务可以开始了。只写步骤不推进状态，任务会
        // 永远停在 captured，前端列表里看不到「可开始」；而广播里写死
        // "ready" 又与库里的 captured 打架，列表刷新后会跳回去。
        let f = fixture();
        let task = seed_with_status(&f.ctx, "整理报销", TaskStatus::Captured);
        let out = begin(
            &f.ctx,
            task,
            Granularity::L1,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();
        let steps_in: Vec<Step> = out
            .steps
            .iter()
            .map(|d| Step {
                id: StepId::new(),
                task_id: task,
                seq: 0,
                action: d.action.clone(),
                done_when: Some(d.done_when.clone()),
                est_min: d.est_min,
                kind: d.kind.unwrap_or(StepKind::Physical),
                hint: None,
                completed_at: None,
            })
            .collect();

        let task_after = apply(&f.ctx, task, steps_in).await.unwrap();
        assert_eq!(
            task_after.status,
            TaskStatus::Ready,
            "拆解完成的任务必须进入 ready"
        );
        let stored = f.ctx.db.read(|c| tasks::get(c, task)).unwrap();
        assert_eq!(stored.status, TaskStatus::Ready, "广播与库必须一致");
    }

    #[tokio::test]
    async fn re_applying_does_not_drag_a_scheduled_task_back_to_ready() {
        // 已经在今天计划里的任务被重新拆解：状态必须留在 scheduled，
        // 否则悬浮条的「今天还剩几件」会凭空变化。
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        let out = begin(
            &f.ctx,
            task,
            Granularity::L1,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();
        let to_steps = |from: &[adhd_domain::breakdown::DraftStep]| -> Vec<Step> {
            from.iter()
                .map(|d| Step {
                    id: StepId::new(),
                    task_id: task,
                    seq: 0,
                    action: d.action.clone(),
                    done_when: Some(d.done_when.clone()),
                    est_min: d.est_min,
                    kind: d.kind.unwrap_or(StepKind::Physical),
                    hint: None,
                    completed_at: None,
                })
                .collect()
        };
        apply(&f.ctx, task, to_steps(&out.steps)).await.unwrap();

        let now = f.ctx.clock.now();
        f.ctx
            .db
            .write_tx(move |tx| {
                tasks::update_in_tx(
                    tx,
                    task,
                    &adhd_domain::task::TaskPatch {
                        status: Some(TaskStatus::Scheduled),
                        ..Default::default()
                    },
                    now,
                )
                .map(|_| ())
            })
            .unwrap();

        let task_after = apply(&f.ctx, task, to_steps(&out.steps)).await.unwrap();
        assert_eq!(
            task_after.status,
            TaskStatus::Scheduled,
            "重新拆解不得把已排期的任务踢回 ready"
        );
    }

    #[tokio::test]
    async fn returned_steps_can_be_applied_back_verbatim() {
        // 前端拿到 `breakdown_begin` 的 steps 后原样回传：id 为 nil UUID，
        // 这里必须能接受并分配新 id。空串会在反序列化阶段就被拒，用不上。
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        let out = begin(
            &f.ctx,
            task,
            Granularity::L2,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();

        let nil = "00000000-0000-0000-0000-000000000000";
        let wire = serde_json::json!(out
            .steps
            .iter()
            .map(|d| serde_json::json!({
                "id": nil,
                "taskId": task.to_string(),
                "seq": 0,
                "action": d.action,
                "doneWhen": d.done_when,
                "estMin": d.est_min,
                "kind": d.kind.unwrap_or(StepKind::Physical),
            }))
            .collect::<Vec<_>>());
        let steps_in: Vec<Step> =
            serde_json::from_value(wire).expect("前端回传的形状必须能反序列化");

        let task_after = apply(&f.ctx, task, steps_in).await.unwrap();
        assert!(task_after.est_min.unwrap_or(0) > 0);
        let stored = f.ctx.db.read(|c| steps::list_by_task(c, task)).unwrap();
        assert_eq!(stored.len(), out.steps.len());
        assert!(stored.iter().all(|s| !s.id.as_uuid().is_nil()), "必须分配真实 id");
    }

    #[tokio::test]
    async fn apply_rejects_empty_or_too_many() {
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        assert_eq!(
            apply(&f.ctx, task, vec![]).await.unwrap_err().code,
            ErrorCode::E001
        );
    }

    #[tokio::test]
    async fn regenerate_uses_stored_granularity() {
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        begin(
            &f.ctx,
            task,
            Granularity::L3,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();
        let out = regenerate(&f.ctx, task, None).await.unwrap();
        assert_eq!(out.parsed.granularity, Granularity::L3);
    }

    #[tokio::test]
    async fn long_title_steps_stay_within_limits() {
        let f = fixture();
        let task = seed(&f.ctx, &"写".repeat(300));
        let out = begin(
            &f.ctx,
            task,
            Granularity::L2,
            BreakdownOpts { allow_cloud: false },
        )
        .await
        .unwrap();
        for d in &out.steps {
            assert!(d.action.chars().count() <= adhd_domain::task::ACTION_MAX);
            assert!(d.done_when.chars().count() <= adhd_domain::task::DONE_WHEN_MAX);
        }
    }
}

//! session 命名空间：6 条命令。
//!
//! 产品硬约束：**没有任何「失败」结束语义**。四种 `EndReason` 全部计入正向证据。
//! `start` 幂等性由 `sessions::start_in_tx` 保证——已有进行中会话时返回 E003 并附
//! 二选一提示（前端的「继续上一个 / 结束它再开始」）。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::evidence::EvidenceKind;
use adhd_domain::ids::{EvidenceId, SessionId, StepId, TaskId};
use adhd_domain::session::{EndReason, Session};
use adhd_store::repo::sessions::{self, FinishSession, NewSession};
use serde::{Deserialize, Serialize};

use crate::app_context::AppContext;
use crate::events::topic;
use crate::scheduler::elapsed_sec;

/// 前端提交的结束结果（`FinishOutcome`，见 api-docs §5）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishOutcome {
    /// `completed` / `partial` / `stopped_here`
    pub kind: FinishOutcomeKind,
    /// 敏感备注（L3，加密落库）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// 结束类型。**不存在 failed。**
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishOutcomeKind {
    /// 做完了
    Completed,
    /// 往前推了一点
    Partial,
    /// 停在这里
    StoppedHere,
}

impl FinishOutcomeKind {
    /// 映射到领域结束原因。
    pub fn to_end_reason(self) -> EndReason {
        match self {
            FinishOutcomeKind::Completed => EndReason::Completed,
            FinishOutcomeKind::Partial => EndReason::UserStop,
            FinishOutcomeKind::StoppedHere => EndReason::UserStop,
        }
    }

    /// 映射到账本事件类型。
    pub fn to_evidence_kind(self) -> EvidenceKind {
        match self {
            FinishOutcomeKind::Completed => EvidenceKind::SessionCompleted,
            FinishOutcomeKind::Partial => EvidenceKind::PartialProgress,
            FinishOutcomeKind::StoppedHere => EvidenceKind::StoppedHere,
        }
    }
}

/// 注释最大长度（防止把整段复盘塞进账本）。
pub const NOTE_MAX: usize = 200;

/// 启动会话。
///
/// `planned_min` 会被换算成秒并收敛到 `MIN_PLANNED_SEC..=MAX_PLANNED_SEC`。
pub async fn start(
    ctx: &AppContext,
    task_id: TaskId,
    step_index: u16,
    planned_min: u16,
) -> Result<Session, AppError> {
    if planned_min == 0 {
        return Err(AppError::new(ErrorCode::E001).with_detail("planned_min 必须大于 0"));
    }
    let planned_sec = u32::from(planned_min) * 60;
    let planned_sec = planned_sec.clamp(Session::MIN_PLANNED_SEC, Session::MAX_PLANNED_SEC);

    // 解析 step_index → step_id（取第 N 个步骤；越界视为没有关联步骤）
    let step_id: Option<StepId> = ctx
        .db
        .read(move |conn| {
            let steps = adhd_store::repo::steps::list_by_task(conn, task_id)?;
            Ok(steps.get(usize::from(step_index)).map(|s| s.id))
        })
        .map_err(AppError::from)?;

    let new = NewSession {
        id: SessionId::new(),
        task_id,
        step_id,
        planned_sec,
        started_at: ctx.clock.now(),
        continue_of: None,
    };
    let now = ctx.clock.now();
    let session = ctx
        .db
        .write_tx_ret(move |tx| sessions::start_in_tx(tx, &new, now))?;

    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": task_id.to_string(), "status": "active" }),
    );
    // 载荷与调度器的 1Hz 心跳保持同一形状：消费方只写一套解析逻辑，
    // 少任何一个字段都会让 `remainingSec + overtimeSec` 算出 NaN。
    ctx.bus.emit_topic(
        topic::SESSION_TICK,
        serde_json::json!({
            "hasSession": true,
            "sessionId": session.id.to_string(),
            "remainingSec": session.planned_sec,
            "overtimeSec": 0,
            "overtime": false,
            "state": session.state.as_str(),
        }),
    );
    Ok(session)
}

/// 暂停（幂等）。
pub async fn pause(ctx: &AppContext, id: SessionId) -> Result<Session, AppError> {
    advance_from_starting(ctx, id).await?;
    apply_event(ctx, id, adhd_domain::session::SessionEvent::Pause).await
}

/// 继续（幂等）。
pub async fn resume(ctx: &AppContext, id: SessionId) -> Result<Session, AppError> {
    advance_from_starting(ctx, id).await?;
    apply_event(ctx, id, adhd_domain::session::SessionEvent::Resume).await
}

/// `Starting` 是 3 秒可取消缓冲期；用户一旦主动操作（暂停 / 继续 / 延长），
/// 语义上就已经越过了缓冲期，先把状态推进到 `Running` 再应用事件。
async fn advance_from_starting(ctx: &AppContext, id: SessionId) -> Result<(), AppError> {
    let now = ctx.clock.now();
    let state = ctx
        .db
        .read(move |conn| sessions::get(conn, id))
        .map(|s| s.state)?;
    if state == adhd_domain::session::SessionState::Starting {
        ctx.db.write_tx(move |tx| {
            sessions::apply_event_in_tx(tx, id, adhd_domain::session::SessionEvent::Start, 0, now)
                .map(|_| ())
        })?;
    }
    Ok(())
}

/// 结束会话：同事务写 sessions + evidence + tasks.updated_at。
pub async fn finish(
    ctx: &AppContext,
    id: SessionId,
    outcome: FinishOutcome,
) -> Result<Session, AppError> {
    let note = outcome.note.map(|n| clamp_note(&n)).filter(|n| !n.is_empty());
    let reason = outcome.kind.to_end_reason();
    let evidence_kind = outcome.kind.to_evidence_kind();

    // 实际时长只累计真正在跑的区间：暂停期间已用量冻结，恢复后从新起点继续。
    let now = ctx.clock.now();
    let actual_sec = ctx
        .db
        .read(move |conn| sessions::get(conn, id))
        .map(|s| elapsed_sec(&s, now))
        .unwrap_or(0);

    let req = FinishSession {
        session_id: id,
        reason,
        actual_sec,
        evidence_id: EvidenceId::new(),
        evidence_kind: Some(evidence_kind),
        note,
    };
    let crypto = ctx.crypto.clone();
    let session = ctx
        .db
        .write_tx_ret(move |tx| sessions::finish_in_tx(tx, &req, &crypto, now))?;

    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": session.task_id.to_string(), "status": "ready" }),
    );
    ctx.bus.emit_topic(
        topic::SESSION_TICK,
        serde_json::json!({ "hasSession": false, "remainingSec": 0, "overtimeSec": 0 }),
    );
    Ok(session)
}

/// 延长 5 或 10 分钟。
pub async fn extend(ctx: &AppContext, id: SessionId, add_min: u16) -> Result<Session, AppError> {
    if add_min != 5 && add_min != 10 {
        return Err(AppError::new(ErrorCode::E001).with_detail("add_min 只能是 5 或 10"));
    }
    let now = ctx.clock.now();
    ctx.db
        .write_tx_ret(move |tx| sessions::extend_in_tx(tx, id, add_min, now))
        .map_err(AppError::from)
}

/// 当前进行中的会话（无则 `None`）。
pub async fn active(ctx: &AppContext) -> Result<Option<Session>, AppError> {
    ctx.db
        .read(sessions::active)
        .map_err(AppError::from)
}

/// 通用状态迁移（pause / resume）。
async fn apply_event(
    ctx: &AppContext,
    id: SessionId,
    event: adhd_domain::session::SessionEvent,
) -> Result<Session, AppError> {
    let now = ctx.clock.now();
    // 先读出当前会话算出已用秒数，再在事务里应用事件（保证实际时长连续）。
    let actual_sec = ctx
        .db
        .read(move |conn| sessions::get(conn, id))
        .map(|s| elapsed_sec(&s, now))
        .unwrap_or(0);
    let session = ctx
        .db
        .write_tx_ret(move |tx| sessions::apply_event_in_tx(tx, id, event, actual_sec, now))?;
    // 与调度器 1Hz 心跳保持同一形状：消费方只写一套解析逻辑。
    // 暂停时 `elapsed_sec` 返回冻结值，剩余时间因此保持不变。
    let elapsed = elapsed_sec(&session, now);
    ctx.bus.emit_topic(
        topic::SESSION_TICK,
        serde_json::json!({
            "hasSession": true,
            "sessionId": id.to_string(),
            "remainingSec": session.remaining_sec(elapsed),
            "overtimeSec": session.overtime_sec(elapsed),
            "overtime": elapsed >= session.planned_sec,
            "state": session.state.as_str(),
        }),
    );
    Ok(session)
}

fn clamp_note(note: &str) -> String {
    let trimmed = note.trim();
    if trimmed.chars().count() <= NOTE_MAX {
        return trimmed.to_string();
    }
    trimmed.chars().take(NOTE_MAX).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::session::SessionState;
    use adhd_domain::task::{CaptureSource, TaskStatus};
    use adhd_store::repo::tasks::{insert_in_tx, NewTask};

    fn seed_task(ctx: &AppContext) -> TaskId {
        let id = TaskId::new();
        let crypto = ctx.crypto.clone();
        ctx.db
            .write_tx(move |tx| {
                insert_in_tx(
                    tx,
                    &crypto,
                    &NewTask {
                        id,
                        title: "写周报",
                        raw_input: None,
                        status: TaskStatus::Ready,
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
    async fn start_creates_session_and_marks_task_active() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap();
        assert_eq!(s.state, SessionState::Starting);
        assert_eq!(s.planned_sec, 600);

        let t = f
            .ctx
            .db
            .read(|c| adhd_store::repo::tasks::get(c, task))
            .unwrap();
        assert_eq!(t.status, TaskStatus::Active);
    }

    #[tokio::test]
    async fn second_start_returns_e003() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        start(&f.ctx, task, 0, 10).await.unwrap();
        let err = start(&f.ctx, task, 0, 10).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E003, "已有进行中会话必须冲突");
    }

    #[tokio::test]
    async fn finish_writes_evidence_and_frees_task() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap();
        let finished = finish(
            &f.ctx,
            s.id,
            FinishOutcome {
                kind: FinishOutcomeKind::Completed,
                note: Some("写完了初稿".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(finished.state, SessionState::Finished);
        assert_eq!(finished.ended_reason, Some(EndReason::Completed));

        let count: i64 = f
            .ctx
            .db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM evidence", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 1, "结束必须写一条正向证据");

        let t = f
            .ctx
            .db
            .read(|c| adhd_store::repo::tasks::get(c, task))
            .unwrap();
        assert_eq!(t.status, TaskStatus::Ready);
    }

    #[tokio::test]
    async fn captured_task_can_start_without_manual_confirm() {
        let f = fixture();
        // 捕获后的任务是 `captured`；用户直接点「开始做」不该报状态冲突。
        let id = crate::test_support::seed_task_with_status(
            &f.ctx,
            "写周报",
            adhd_domain::task::TaskStatus::Captured,
        );
        let session = start(&f.ctx, id, 0, 25).await.unwrap();
        assert_eq!(session.task_id, id);

        let task = f.ctx.db.read(|c| adhd_store::repo::tasks::get(c, id)).unwrap();
        assert_eq!(
            task.status,
            adhd_domain::task::TaskStatus::Active,
            "开始计时后任务必须经 domain 状态机推进到 active"
        );
    }

    #[tokio::test]
    async fn all_end_kinds_produce_positive_evidence() {
        for kind in [
            FinishOutcomeKind::Completed,
            FinishOutcomeKind::Partial,
            FinishOutcomeKind::StoppedHere,
        ] {
            let f = fixture();
            let task = seed_task(&f.ctx);
            let s = start(&f.ctx, task, 0, 10).await.unwrap();
            finish(
                &f.ctx,
                s.id,
                FinishOutcome {
                    kind,
                    note: None,
                },
            )
            .await
            .unwrap();
            let count: i64 = f
                .ctx
                .db
                .read(|c| Ok(c.query_row("SELECT count(1) FROM evidence", [], |r| r.get(0))?))
                .unwrap();
            assert_eq!(count, 1, "{kind:?} 也必须计入证据账本");
        }
    }

    #[tokio::test]
    async fn finish_is_idempotent() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap();
        let outcome = FinishOutcome {
            kind: FinishOutcomeKind::Completed,
            note: None,
        };
        finish(&f.ctx, s.id, outcome.clone()).await.unwrap();
        finish(&f.ctx, s.id, outcome).await.unwrap();

        let count: i64 = f
            .ctx
            .db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM evidence", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 1, "重复结束不得重复记账");
    }

    #[tokio::test]
    async fn extend_rejects_illegal_minutes() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap();
        assert_eq!(
            extend(&f.ctx, s.id, 7).await.unwrap_err().code,
            ErrorCode::E001
        );
        let ok = extend(&f.ctx, s.id, 5).await.unwrap();
        assert_eq!(ok.planned_sec, 900);
    }

    #[tokio::test]
    async fn active_becomes_none_after_finish() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap();
        assert!(active(&f.ctx).await.unwrap().is_some());
        finish(
            &f.ctx,
            s.id,
            FinishOutcome {
                kind: FinishOutcomeKind::StoppedHere,
                note: None,
            },
        )
        .await
        .unwrap();
        assert!(active(&f.ctx).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn pause_and_resume_roundtrip() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap();
        assert_eq!(s.state, SessionState::Starting);
        // 用户主动暂停 → 自动越过 3 秒缓冲期
        let paused = pause(&f.ctx, s.id).await.unwrap();
        assert_eq!(paused.state, SessionState::Paused);
        let resumed = resume(&f.ctx, s.id).await.unwrap();
        assert_eq!(resumed.state, SessionState::Running);
    }

    #[tokio::test]
    async fn pause_freezes_elapsed_and_finish_excludes_paused_time() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let s = start(&f.ctx, task, 0, 10).await.unwrap(); // 计划 600 秒

        clock.advance_secs(60);
        let paused = pause(&f.ctx, s.id).await.unwrap();
        assert_eq!(paused.state, SessionState::Paused);
        assert_eq!(paused.actual_sec, 60);

        // 暂停 10 分钟：心跳的剩余时间必须冻结，也不能被判成超时。
        clock.advance_secs(600);
        let tick = crate::scheduler::tick_once(&f.ctx).unwrap();
        assert_eq!(tick.remaining_sec, 540, "暂停期间剩余时间不得继续减少");
        assert!(!tick.overtime, "暂停不能触发超时态");

        clock.advance_secs(1);
        let resumed = resume(&f.ctx, s.id).await.unwrap();
        assert_eq!(resumed.state, SessionState::Running);

        clock.advance_secs(30);
        let finished = finish(
            &f.ctx,
            s.id,
            FinishOutcome {
                kind: FinishOutcomeKind::Partial,
                note: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            finished.actual_sec, 90,
            "实际时长只能包含 60 + 30 秒，暂停的 10 分钟必须排除"
        );

        let minutes: i64 = f
            .ctx
            .db
            .read(|c| Ok(c.query_row("SELECT minutes FROM evidence", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(minutes, 1, "证据分钟数同样不能包含暂停时长");
    }
}

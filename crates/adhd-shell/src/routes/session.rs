//! session 命名空间：6 条命令。
//!
//! 产品硬约束：**没有任何「失败」结束语义**。正常结束计入正向证据，Starting 停止则取消不入账。
//! `start` 幂等性由 `sessions::start_in_tx` 保证——已有进行中会话时返回 E003 并附
//! 二选一提示（前端的「继续上一个 / 结束它再开始」）。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::evidence::EvidenceKind;
use adhd_domain::ids::{EvidenceId, SessionId, TaskId};
use adhd_domain::session::{EndReason, Session, SessionEvent, SessionState};
use adhd_store::repo::sessions::{self, FinishSession, NewSession};
use serde::{Deserialize, Serialize};

use crate::app_context::AppContext;
use crate::events::topic;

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
    start_with_expected(ctx, task_id, step_index, planned_min, None).await
}

/// 卡点入口可提供点击时的活动 ID；结束旧段和启动新段在同一写事务内完成。
pub async fn start_with_expected(
    ctx: &AppContext,
    task_id: TaskId,
    step_index: u16,
    planned_min: u16,
    expected_active_id: Option<SessionId>,
) -> Result<Session, AppError> {
    if planned_min == 0 {
        return Err(AppError::new(ErrorCode::E001).with_detail("planned_min 必须大于 0"));
    }
    let planned_sec = u32::from(planned_min) * 60;
    let planned_sec = planned_sec.clamp(Session::MIN_PLANNED_SEC, Session::MAX_PLANNED_SEC);

    let mut timing = ctx.session_ops.lock()?;
    let now = ctx.clock.now();
    let mono_now = ctx.clock.elapsed_ms();
    let sample = timing.clone();
    let crypto = ctx.crypto.clone();
    let result = ctx.db.write_tx_ret(move |tx| {
        // 解析步骤与启动在同一事务，越界视为没有关联步骤。
        let steps = adhd_store::repo::steps::list_by_task(tx, task_id)?;
        let new = NewSession {
            id: SessionId::new(), task_id,
            step_id: if expected_active_id.is_some() {
                steps.iter().find(|step| step.completed_at.is_none()).map(|step| step.id)
            } else {
                steps.get(usize::from(step_index)).map(|step| step.id)
            },
            planned_sec, started_at: now, continue_of: None,
        };
        let actual = sessions::active(tx)?.as_ref()
            .map(|old| sample.elapsed_sec(old, mono_now)).unwrap_or(0);
        let (session, old_task_id) = sessions::start_with_expected_in_tx(
            tx, &new, expected_active_id, actual, &crypto, now,
        )?;
        let mut task_ids = vec![task_id];
        if let Some(old) = old_task_id.filter(|old| *old != task_id) {
            task_ids.insert(0, old);
        }
        let mut tasks = Vec::new();
        let mut plans = Vec::new();
        for id in task_ids {
            tasks.push(adhd_store::repo::tasks::get(tx, id)?);
            for plan in adhd_store::repo::plans::list_by_task(tx, id)? {
                if !plans.iter().any(|known: &adhd_domain::plan::DayPlan| known.date == plan.date) {
                    plans.push(plan);
                }
            }
        }
        Ok((session, tasks, plans))
    });
    let (session, tasks, plans) = timing.committed(result)?;
    timing.register(&session, mono_now);

    for task in tasks {
        ctx.bus.emit_topic(topic::TASK_CHANGED,
            serde_json::json!({ "taskId": task.id.to_string(), "status": task.status.as_str() }));
    }
    for plan in plans {
        ctx.bus.emit_topic(topic::PLAN_CHANGED, &plan);
    }
    publish_current(ctx, Some(&session), 0);
    Ok(session)
}

/// 暂停（幂等）。
pub async fn pause(ctx: &AppContext, id: SessionId) -> Result<Session, AppError> {
    apply_event(ctx, id, SessionEvent::Pause).await
}

/// 继续（幂等）。
pub async fn resume(ctx: &AppContext, id: SessionId) -> Result<Session, AppError> {
    apply_event(ctx, id, SessionEvent::Resume).await
}

/// 结束会话：事务内重读 Starting 取消资格，再广播实际任务状态与引用它的完整计划。
pub async fn finish(
    ctx: &AppContext,
    id: SessionId,
    outcome: FinishOutcome,
) -> Result<Session, AppError> {
    let note = outcome.note.map(|n| clamp_note(&n)).filter(|n| !n.is_empty());
    let reason = outcome.kind.to_end_reason();
    let evidence_kind = outcome.kind.to_evidence_kind();

    let mut timing = ctx.session_ops.lock()?;
    let now = ctx.clock.now();
    let mono_now = ctx.clock.elapsed_ms();
    let sample = timing.clone();
    let crypto = ctx.crypto.clone();
    let result = ctx
        .db
        .write_tx_ret(move |tx| {
            let current = sessions::get(tx, id)?;
            let req = FinishSession {
                session_id: id, reason, actual_sec: sample.elapsed_sec(&current, mono_now),
                evidence_id: EvidenceId::new(), evidence_kind: Some(evidence_kind), note,
            };
            let session = sessions::finish_in_tx(tx, &req, &crypto, now)?;
            let task_status = adhd_store::repo::tasks::get(tx, session.task_id)?.status;
            let plans = adhd_store::repo::plans::list_by_task(tx, session.task_id)?;
            let active = sessions::active(tx)?;
            Ok((session, task_status, plans, active))
        });
    let (session, task_status, plans, active) = timing.committed(result)?;
    timing.clear(id);

    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": session.task_id.to_string(), "status": task_status.as_str() }),
    );
    for plan in plans {
        ctx.bus.emit_topic(topic::PLAN_CHANGED, &plan);
    }
    let elapsed = active.as_ref().map(|active| timing.elapsed_sec(active, mono_now)).unwrap_or(0);
    publish_current(ctx, active.as_ref(), elapsed);
    Ok(session)
}

/// 延长 5 或 10 分钟。
pub async fn extend(ctx: &AppContext, id: SessionId, add_min: u16) -> Result<Session, AppError> {
    if add_min != 5 && add_min != 10 {
        return Err(AppError::new(ErrorCode::E001).with_detail("add_min 只能是 5 或 10"));
    }
    let mut timing = ctx.session_ops.lock()?;
    let now = ctx.clock.now();
    let mono_now = ctx.clock.elapsed_ms();
    let sample = timing.clone();
    let result = ctx.db.write_tx_ret(move |tx| {
        let current = sessions::get(tx, id)?;
        if current.state == SessionState::Starting {
            sessions::apply_event_in_tx(tx, id, SessionEvent::Start, sample.elapsed_sec(&current, mono_now), now)?;
        }
        sessions::extend_in_tx(tx, id, add_min, now)
    });
    let session = timing.committed(result)?;
    let elapsed = timing.elapsed_sec(&session, mono_now);
    publish_current(ctx, Some(&session), elapsed);
    Ok(session)
}

/// 当前进行中的会话（无则 `None`）。
pub async fn active(ctx: &AppContext) -> Result<Option<Session>, AppError> {
    let _timing = ctx.session_ops.lock()?;
    ctx.db
        .read(sessions::active)
        .map_err(AppError::from)
}

/// 通用状态迁移（pause / resume）。
async fn apply_event(
    ctx: &AppContext,
    id: SessionId,
    event: SessionEvent,
) -> Result<Session, AppError> {
    let mut timing = ctx.session_ops.lock()?;
    let now = ctx.clock.now();
    let mono_now = ctx.clock.elapsed_ms();
    let sample = timing.clone();
    let result = ctx.db.write_tx_ret(move |tx| {
        let current = sessions::get(tx, id)?;
        let actual_sec = sample.elapsed_sec(&current, mono_now);
        // 主动操作越过缓冲期与后续事件合并事务，后续失败则一起回滚。
        if current.state == SessionState::Starting {
            sessions::apply_event_in_tx(tx, id, SessionEvent::Start, actual_sec, now)?;
        }
        let session = sessions::apply_event_in_tx(tx, id, event, actual_sec, now)?;
        let resuming = current.state == SessionState::Paused && session.state == SessionState::Running;
        Ok((session, resuming))
    });
    let (session, resuming) = timing.committed(result)?;
    if resuming {
        timing.register(&session, mono_now);
    } else if session.state == SessionState::Paused {
        timing.clear(id);
    }
    let elapsed = timing.elapsed_sec(&session, mono_now);
    publish_current(ctx, Some(&session), elapsed);
    Ok(session)
}

/// 事务已提交后立即同步各窗口；平台发布失败不改变已成功的写操作结果。
fn publish_current(ctx: &AppContext, session: Option<&Session>, elapsed: u32) {
    let Some(session) = session else {
        ctx.bus.emit_topic(topic::SESSION_TICK,
            serde_json::json!({ "hasSession": false, "remainingSec": 0, "overtimeSec": 0,
                "plannedSec": 0, "actualSec": 0 }));
        if let Err(error) = crate::scheduler::publish_bar_state(ctx, None) {
            tracing::warn!(code = error.code.as_str(), "idle bar publication failed");
        }
        return;
    };
    ctx.bus.emit_topic(
        topic::SESSION_TICK,
        serde_json::json!({
            "hasSession": true,
            "sessionId": session.id.to_string(),
            "plannedSec": session.planned_sec,
            "actualSec": elapsed,
            "remainingSec": session.remaining_sec(elapsed),
            "overtimeSec": session.overtime_sec(elapsed),
            "overtime": elapsed >= session.planned_sec,
            "state": session.state.as_str(),
        }),
    );
    if let Err(error) = crate::scheduler::publish_bar_state(ctx, Some((session, elapsed))) {
        tracing::warn!(code = error.code.as_str(), "session bar publication failed");
    }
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
    use adhd_domain::ids::StepId;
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

    fn seed_steps(ctx: &AppContext, task: TaskId, count: u16) {
        let now = ctx.clock.now();
        ctx.db.write_tx(move |tx| {
            for seq in 0..count {
                adhd_store::repo::steps::insert_in_tx(tx, &adhd_domain::task::Step {
                    id: StepId::new(),
                    task_id: task,
                    seq,
                    action: "写一段".into(),
                    done_when: None,
                    est_min: 5,
                    kind: adhd_domain::task::StepKind::Physical,
                    hint: None,
                    completed_at: None,
                }, now)?;
            }
            Ok(())
        }).unwrap();
    }

    fn seed_plan(ctx: &AppContext, day: u32, tasks: &[TaskId]) -> adhd_domain::Date {
        let date = adhd_domain::Date::from_ymd_opt(2026, 12, day).unwrap();
        let now = ctx.clock.now();
        let items: Vec<_> = tasks.iter().map(|task_id| adhd_domain::plan::PlanItemInput {
            task_id: *task_id,
            bucket: adhd_domain::plan::Bucket::Must,
            planned_min: 10,
        }).collect();
        ctx.db.write_tx(move |tx| {
            adhd_store::repo::plans::set_energy_in_tx(tx, date, adhd_domain::plan::EnergyLevel::E2, now)?;
            adhd_store::repo::plans::set_items_in_tx(tx, date, &items, now)
        }).unwrap();
        date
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
    async fn blocker_switch_records_each_state_and_selects_first_incomplete_step() {
        for state in [SessionState::Starting, SessionState::Running, SessionState::Paused, SessionState::Overtime] {
            let (f, clock) = crate::test_support::fixture_with_clock();
            let task = seed_task(&f.ctx);
            seed_steps(&f.ctx, task, 3);
            let steps = f.ctx.db.read(|conn| adhd_store::repo::steps::list_by_task(conn, task)).unwrap();
            let first = steps[0].id;
            let now = f.ctx.clock.now();
            f.ctx.db.write_tx(move |tx| adhd_store::repo::steps::complete_in_tx(tx, first, now).map(|_| ())).unwrap();
            let old = start(&f.ctx, task, 2, 1).await.unwrap();
            let expected_sec = match state {
                SessionState::Starting => { clock.advance_secs(2); 0 }
                SessionState::Running => { clock.advance_secs(30); crate::scheduler::tick_once(&f.ctx).unwrap(); 30 }
                SessionState::Paused => {
                    clock.advance_secs(30); pause(&f.ctx, old.id).await.unwrap();
                    clock.advance_secs(300); 30
                }
                SessionState::Overtime => { clock.advance_secs(75); crate::scheduler::tick_once(&f.ctx).unwrap(); crate::scheduler::tick_once(&f.ctx).unwrap(); 75 }
                _ => unreachable!(),
            };
            assert_eq!(active(&f.ctx).await.unwrap().unwrap().state, state);
            let mut rx = f.ctx.bus.subscribe();
            let next = start_with_expected(&f.ctx, task, 0, 2, Some(old.id)).await.unwrap();
            assert_eq!(next.continue_of, Some(old.id));
            assert_eq!(next.planned_sec, 120);
            assert_eq!(next.step_id, Some(steps[1].id));
            let finished = f.ctx.db.read(move |conn| sessions::get(conn, old.id)).unwrap();
            assert_eq!(finished.actual_sec, expected_sec);
            assert_eq!(finished.ended_reason, Some(EndReason::Switch));
            assert_eq!(finished.state, SessionState::Finished);
            let evidence: i64 = f.ctx.db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
            assert_eq!(evidence, if state == SessionState::Starting { 0 } else { 1 });
            let task_event = rx.try_recv().unwrap();
            assert_eq!(task_event.topic, topic::TASK_CHANGED);
            assert_eq!(task_event.payload["status"], "active", "同任务不能播中间 Ready");
            let tick = rx.try_recv().unwrap();
            assert_eq!(tick.topic, topic::SESSION_TICK);
            assert_eq!(tick.payload["sessionId"], next.id.to_string());
            assert_eq!(tick.payload["plannedSec"], 120);
            assert_eq!(tick.payload["actualSec"], 0);
            let bar = rx.try_recv().unwrap();
            assert_eq!(bar.topic, topic::BAR_STATE);
            assert_eq!(bar.payload["sessionId"], next.id.to_string());
            assert!(rx.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn cross_task_switch_emits_final_tasks_and_complete_deduplicated_plans() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let old_task = seed_task(&f.ctx);
        let target = seed_task(&f.ctx);
        let dates = [seed_plan(&f.ctx, 4, &[old_task, target]), seed_plan(&f.ctx, 5, &[old_task])];
        let old = start(&f.ctx, old_task, 0, 5).await.unwrap();
        clock.advance_secs(10);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        let mut rx = f.ctx.bus.subscribe();
        let next = start_with_expected(&f.ctx, target, 0, 7, Some(old.id)).await.unwrap();
        assert_eq!(next.planned_sec, 420);
        let old_event = rx.try_recv().unwrap();
        assert_eq!(old_event.payload["taskId"], old_task.to_string());
        assert_eq!(old_event.payload["status"], "ready");
        let target_event = rx.try_recv().unwrap();
        assert_eq!(target_event.payload["taskId"], target.to_string());
        assert_eq!(target_event.payload["status"], "active");
        let mut actual_dates = Vec::new();
        for _ in 0..2 {
            let event = rx.try_recv().unwrap();
            assert_eq!(event.topic, topic::PLAN_CHANGED);
            let plan: adhd_domain::plan::DayPlan = serde_json::from_value(event.payload).unwrap();
            assert_eq!(Some(plan.clone()), f.ctx.db.read(|conn| adhd_store::repo::plans::get(conn, plan.date)).unwrap());
            actual_dates.push(plan.date);
        }
        actual_dates.sort();
        assert_eq!(actual_dates, dates);
        assert_eq!(rx.try_recv().unwrap().topic, topic::SESSION_TICK);
        assert_eq!(rx.try_recv().unwrap().topic, topic::BAR_STATE);
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn failed_switch_rolls_back_old_progress_evidence_tasks_and_anchor() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let old_task = seed_task(&f.ctx);
        let target = seed_task(&f.ctx);
        let old = start(&f.ctx, old_task, 0, 10).await.unwrap();
        clock.advance_secs(30);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        let before = active(&f.ctx).await.unwrap().unwrap();
        f.ctx.db.exec(|conn| {
            conn.execute_batch("CREATE TRIGGER reject_new_session BEFORE INSERT ON sessions
                BEGIN SELECT RAISE(ABORT, 'injected new session failure'); END;")?;
            Ok(())
        }).unwrap();
        let mut rx = f.ctx.bus.subscribe();
        assert_eq!(start_with_expected(&f.ctx, target, 0, 2, Some(old.id)).await.unwrap_err().code, ErrorCode::E004);
        assert_eq!(active(&f.ctx).await.unwrap().unwrap(), before);
        assert!(rx.try_recv().is_err(), "回滚不能发布成功事件");
        let (old_status, target_status, count): (_, _, i64) = f.ctx.db.read(|conn| Ok((
            adhd_store::repo::tasks::get(conn, old_task)?.status,
            adhd_store::repo::tasks::get(conn, target)?.status,
            conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?,
        ))).unwrap();
        assert_eq!(old_status, TaskStatus::Active);
        assert_eq!(target_status, TaskStatus::Ready);
        assert_eq!(count, 0);
        clock.advance_secs(15);
        assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap().remaining_sec, 555, "失败保留旧单调锚");
    }

    #[tokio::test]
    async fn expected_id_mismatch_and_idle_are_zero_write_conflicts() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let expected = SessionId::new();
        assert_eq!(start_with_expected(&f.ctx, task, 0, 2, Some(expected)).await.unwrap_err().code, ErrorCode::E003);
        assert!(active(&f.ctx).await.unwrap().is_none());
        let old = start(&f.ctx, task, 0, 10).await.unwrap();
        assert_eq!(start_with_expected(&f.ctx, task, 0, 2, Some(expected)).await.unwrap_err().code, ErrorCode::E003);
        assert_eq!(active(&f.ctx).await.unwrap().unwrap(), old);
    }

    #[test]
    fn concurrent_expected_switch_has_one_winner_and_preserves_new_anchor() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let old = runtime.block_on(start(&f.ctx, task, 0, 10)).unwrap();
        clock.advance_secs(30);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let workers: Vec<_> = (0..2).map(|_| {
            let ctx = f.ctx.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                barrier.wait();
                runtime.block_on(start_with_expected(&ctx, task, 0, 2, Some(old.id)))
            })
        }).collect();
        barrier.wait();
        let results: Vec<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|result| result.as_ref().is_err_and(|error| error.code == ErrorCode::E003)).count(), 1);
        let count: i64 = f.ctx.db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
        assert_eq!(count, 1);
        clock.advance_secs(15);
        assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap().remaining_sec, 105);
    }

    #[tokio::test]
    async fn old_finished_retry_publishes_current_tick_bar_and_keeps_new_anchor() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let old = start(&f.ctx, task, 0, 10).await.unwrap();
        let next = start_with_expected(&f.ctx, task, 0, 2, Some(old.id)).await.unwrap();
        clock.advance_secs(15);
        let mut rx = f.ctx.bus.subscribe();
        let finished = finish(&f.ctx, old.id, FinishOutcome { kind: FinishOutcomeKind::Completed, note: None }).await.unwrap();
        assert_eq!(finished.ended_reason, Some(EndReason::Switch));
        assert_eq!(rx.try_recv().unwrap().topic, topic::TASK_CHANGED);
        let tick = rx.try_recv().unwrap();
        assert_eq!(tick.payload["hasSession"], true);
        assert_eq!(tick.payload["sessionId"], next.id.to_string());
        assert_eq!(tick.payload["actualSec"], 15);
        assert_eq!(tick.payload["plannedSec"], 120);
        let bar = rx.try_recv().unwrap();
        assert_eq!(bar.payload["sessionId"], next.id.to_string());
        clock.advance_secs(5);
        assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap().remaining_sec, 100);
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
        assert_eq!(t.status, TaskStatus::Done, "无步骤的做完了必须完成任务");
    }

    #[tokio::test]
    async fn completed_steps_emit_actual_task_status_and_complete_referencing_plans() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        let other = seed_task(&f.ctx);
        seed_steps(&f.ctx, task, 2);
        let dates = [seed_plan(&f.ctx, 4, &[task, other]), seed_plan(&f.ctx, 5, &[task])];
        seed_plan(&f.ctx, 6, &[other]);

        for (index, expected) in [TaskStatus::Ready, TaskStatus::Done].into_iter().enumerate() {
            let session = start(&f.ctx, task, index as u16, 5).await.unwrap();
            let mut rx = f.ctx.bus.subscribe();
            finish(&f.ctx, session.id, FinishOutcome {
                kind: FinishOutcomeKind::Completed,
                note: None,
            }).await.unwrap();

            let task_event = rx.try_recv().unwrap();
            assert_eq!(task_event.topic, topic::TASK_CHANGED);
            assert_eq!(task_event.payload["status"], expected.as_str());
            assert_eq!(task_event.payload["taskId"], task.to_string());
            let mut plan_dates = Vec::new();
            for _ in 0..2 {
                let event = rx.try_recv().unwrap();
                assert_eq!(event.topic, topic::PLAN_CHANGED);
                let plan: adhd_domain::plan::DayPlan = serde_json::from_value(event.payload)
                    .expect("结束后的计划事件必须包含完整 DayPlan");
                let stored = f.ctx.db.read(|conn| adhd_store::repo::plans::get(conn, plan.date))
                    .unwrap().unwrap();
                assert_eq!(plan, stored);
                assert_eq!(plan.done_count, if expected == TaskStatus::Done { 1 } else { 0 });
                assert_eq!(plan.items.iter().find(|item| item.task_id == task).unwrap().done,
                    expected == TaskStatus::Done);
                plan_dates.push(plan.date);
            }
            plan_dates.sort();
            assert_eq!(plan_dates, dates, "只刷新所有引用该任务的计划");
            let tick = rx.try_recv().unwrap();
            assert_eq!(tick.topic, topic::SESSION_TICK);
            assert_eq!(tick.payload["hasSession"], false);
            assert_eq!(rx.try_recv().unwrap().topic, topic::BAR_STATE);
            assert!(rx.try_recv().is_err(), "无关计划不应触发刷新");
        }
    }

    #[tokio::test]
    async fn partial_finish_leaves_associated_step_open() {
        let f = fixture();
        let task = seed_task(&f.ctx);
        seed_steps(&f.ctx, task, 1);
        let session = start(&f.ctx, task, 0, 5).await.unwrap();
        let mut rx = f.ctx.bus.subscribe();
        finish(&f.ctx, session.id, FinishOutcome {
            kind: FinishOutcomeKind::Partial,
            note: None,
        }).await.unwrap();
        let steps = f.ctx.db.read(|conn| adhd_store::repo::steps::list_by_task(conn, task)).unwrap();
        assert!(steps[0].completed_at.is_none());
        assert_eq!(f.ctx.db.read(|conn| adhd_store::repo::tasks::get(conn, task)).unwrap().status, TaskStatus::Ready);
        assert_eq!(rx.try_recv().unwrap().payload["status"], "ready");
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
            let now = f.ctx.clock.now();
            f.ctx.db.write_tx(move |tx| sessions::apply_event_in_tx(
                tx, s.id, adhd_domain::session::SessionEvent::Start, 0, now,
            ).map(|_| ())).unwrap();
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
    async fn starting_cancel_at_zero_one_or_two_seconds_restores_task_and_uses_clock_now() {
        for seconds in 0..=2 {
            for scheduled in [false, true] {
                let (f, clock) = crate::test_support::fixture_with_clock();
                let task = seed_task(&f.ctx);
                seed_steps(&f.ctx, task, 1);
                if scheduled { seed_plan(&f.ctx, 4, &[task]); }
                let session = start(&f.ctx, task, 0, 10).await.unwrap();
                clock.advance_secs(seconds);
                let now = f.ctx.clock.now();
                let outcome = FinishOutcome { kind: FinishOutcomeKind::StoppedHere, note: Some("取消".into()) };
                let mut events = f.ctx.bus.subscribe();
                let cancelled = finish(&f.ctx, session.id, outcome.clone()).await.unwrap();
                assert_eq!(cancelled.state, SessionState::Finished);
                assert_eq!(cancelled.actual_sec, 0);
                assert_eq!(cancelled.ended_at, Some(now));
                let expected = if scheduled { TaskStatus::Scheduled } else { TaskStatus::Ready };
                assert_eq!(events.try_recv().unwrap().payload["status"], expected.as_str());
                let stored = f.ctx.db.read(move |conn| adhd_store::repo::tasks::get(conn, task)).unwrap();
                assert_eq!(stored.status, expected);
                let steps = f.ctx.db.read(move |conn| adhd_store::repo::steps::list_by_task(conn, task)).unwrap();
                assert!(steps[0].completed_at.is_none());
                assert!(active(&f.ctx).await.unwrap().is_none());
                clock.advance_secs(10);
                assert_eq!(finish(&f.ctx, session.id, outcome).await.unwrap(), cancelled);
                let count: i64 = f.ctx.db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
                assert_eq!(count, 0);
            }
        }
    }

    #[tokio::test]
    async fn running_stop_and_starting_completed_keep_positive_evidence_at_clock_now() {
        for completed in [false, true] {
            let (f, clock) = crate::test_support::fixture_with_clock();
            let task = seed_task(&f.ctx);
            seed_steps(&f.ctx, task, 1);
            let session = start(&f.ctx, task, 0, 10).await.unwrap();
            clock.advance_secs(if completed { 2 } else { 3 });
            let now = f.ctx.clock.now();
            if !completed {
                f.ctx.db.write_tx(move |tx| sessions::apply_event_in_tx(
                    tx, session.id, adhd_domain::session::SessionEvent::Start, 0, now,
                ).map(|_| ())).unwrap();
            }
            let finished = finish(&f.ctx, session.id, FinishOutcome {
                kind: if completed { FinishOutcomeKind::Completed } else { FinishOutcomeKind::StoppedHere },
                note: None,
            }).await.unwrap();
            assert_eq!(finished.actual_sec, if completed { 2 } else { 3 });
            assert_eq!(finished.ended_at, Some(now));
            let (count, at): (i64, String) = f.ctx.db.read(|conn| Ok(conn.query_row(
                "SELECT count(1), occurred_at FROM evidence", [], |row| Ok((row.get(0)?, row.get(1)?)),
            )?)).unwrap();
            assert_eq!(count, 1);
            assert_eq!(at, adhd_store::codec::fmt_ts(&now));
            let stored = f.ctx.db.read(move |conn| adhd_store::repo::tasks::get(conn, task)).unwrap();
            assert_eq!(stored.status, if completed { TaskStatus::Done } else { TaskStatus::Ready });
        }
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

    #[tokio::test]
    async fn monotonic_lifecycle_and_time_totals_ignore_wall_clock_jumps() {
        for wall_jump in [-3600, 3600] {
            let (f, clock) = crate::test_support::fixture_with_clock();
            let task = seed_task(&f.ctx);
            let session = start(&f.ctx, task, 0, 10).await.unwrap();
            clock.advance_wall_secs(wall_jump);
            clock.advance_monotonic_ms(2000);
            let tick = crate::scheduler::tick_once(&f.ctx).unwrap();
            assert_eq!(tick.state, Some(SessionState::Starting));
            assert_eq!(tick.remaining_sec, 598);
            clock.advance_monotonic_ms(1000);
            assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap().state, Some(SessionState::Running));
            clock.advance_monotonic_ms(57_000);
            assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap().remaining_sec, 540);
            let day = f.ctx.today_local();
            let totals = crate::routes::time::overview(&f.ctx, adhd_domain::evidence::DateRange {
                from: day, to: day,
            }).await.unwrap();
            assert_eq!(totals.total_actual_sec, 60, "时间页必须共享同一单调累计");
            assert_eq!(pause(&f.ctx, session.id).await.unwrap().actual_sec, 60);
            clock.advance_wall_secs(-2 * wall_jump);
            clock.advance_monotonic_ms(600_000);
            assert_eq!(pause(&f.ctx, session.id).await.unwrap().actual_sec, 60);
            extend(&f.ctx, session.id, 5).await.unwrap();
            resume(&f.ctx, session.id).await.unwrap();
            clock.advance_monotonic_ms(10_000);
            resume(&f.ctx.clone(), session.id).await.unwrap();
            extend(&f.ctx, session.id, 5).await.unwrap();
            clock.advance_wall_secs(wall_jump);
            clock.advance_monotonic_ms(20_000);
            assert_eq!(pause(&f.ctx, session.id).await.unwrap().actual_sec, 90,
                "幂等 resume、extend 不能重建锚或计入暂停时间");
            resume(&f.ctx, session.id).await.unwrap();
            clock.advance_monotonic_ms(30_000);
            let finished = finish(&f.ctx, session.id, FinishOutcome {
                kind: FinishOutcomeKind::Partial, note: None,
            }).await.unwrap();
            assert_eq!(finished.actual_sec, 120);
            let minutes: u32 = f.ctx.db.read(|conn| Ok(conn.query_row(
                "SELECT minutes FROM evidence", [], |row| row.get(0),
            )?)).unwrap();
            assert_eq!(minutes, 2);
        }
    }

    #[tokio::test]
    async fn failed_starting_pause_and_finish_roll_back_without_retiring_anchor() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let session = start(&f.ctx, task, 0, 10).await.unwrap();
        f.ctx.db.exec(|conn| {
            conn.execute_batch("CREATE TRIGGER reject_pause BEFORE UPDATE OF state ON sessions
                WHEN NEW.state = 'paused' BEGIN SELECT RAISE(ABORT, 'injected pause failure'); END;")?;
            Ok(())
        }).unwrap();
        clock.advance_monotonic_ms(2000);
        assert_eq!(pause(&f.ctx, session.id).await.unwrap_err().code, ErrorCode::E004);
        let stored = active(&f.ctx).await.unwrap().unwrap();
        assert_eq!(stored.state, SessionState::Starting, "合并的 Start 也须回滚");
        assert_eq!(stored.actual_sec, 0);
        assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap().remaining_sec, 598);
        f.ctx.db.exec(|conn| {
            conn.execute_batch("DROP TRIGGER reject_pause;
                CREATE TRIGGER reject_evidence BEFORE INSERT ON evidence
                BEGIN SELECT RAISE(ABORT, 'injected evidence failure'); END;")?;
            Ok(())
        }).unwrap();
        clock.advance_monotonic_ms(58_000);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        let outcome = FinishOutcome { kind: FinishOutcomeKind::Partial, note: None };
        assert_eq!(finish(&f.ctx, session.id, outcome.clone()).await.unwrap_err().code, ErrorCode::E004);
        assert_eq!(active(&f.ctx).await.unwrap().unwrap().state, SessionState::Running);
        f.ctx.db.exec(|conn| { conn.execute_batch("DROP TRIGGER reject_evidence;")?; Ok(()) }).unwrap();
        clock.advance_monotonic_ms(30_000);
        assert_eq!(finish(&f.ctx, session.id, outcome).await.unwrap().actual_sec, 90);
    }

    #[tokio::test]
    async fn missing_finish_does_not_swallow_read_error_or_clear_another_session_anchor() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let old = start(&f.ctx, task, 0, 10).await.unwrap();
        let outcome = FinishOutcome { kind: FinishOutcomeKind::Partial, note: None };
        finish(&f.ctx, old.id, outcome.clone()).await.unwrap();
        let current = start(&f.ctx, task, 0, 10).await.unwrap();
        clock.advance_monotonic_ms(60_000);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        assert_eq!(finish(&f.ctx, SessionId::new(), outcome.clone()).await.unwrap_err().code, ErrorCode::E002);
        finish(&f.ctx, old.id, outcome.clone()).await.unwrap();
        assert_eq!(finish(&f.ctx, current.id, outcome).await.unwrap().actual_sec, 60,
            "旧会话幂等 finish 不能清除新会话锚");
    }

    #[tokio::test]
    async fn reopened_context_cannot_recreate_running_anchor_from_read() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let session = start(&f.ctx, task, 0, 10).await.unwrap();
        clock.advance_secs(3);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        let ctx = AppContext::new(f.db(), f.ctx.settings_now(), f.ctx.platform.clone(), f.ctx.clock.clone(), f.crypto());
        clock.advance_secs(3600);
        assert_eq!(active(&ctx).await.unwrap().unwrap().id, session.id);
        let tick = crate::scheduler::tick_once(&ctx).unwrap();
        assert_eq!(tick.remaining_sec, 600, "无锚不能按旧 started_at 或读取时刻补建");
        assert_eq!(tick.state, Some(SessionState::Running));
        assert_eq!(pause(&ctx, session.id).await.unwrap().actual_sec, 0);
        resume(&ctx, session.id).await.unwrap();
        clock.advance_monotonic_ms(60_000);
        assert_eq!(pause(&ctx, session.id).await.unwrap().actual_sec, 60, "仅显式恢复建立新锚");
    }

    #[test]
    fn concurrent_start_commits_and_registers_one_shared_anchor() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = seed_task(&f.ctx);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let workers: Vec<_> = (0..2).map(|_| {
            let ctx = f.ctx.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                barrier.wait();
                runtime.block_on(start(&ctx, task, 0, 10))
            })
        }).collect();
        barrier.wait();
        let results: Vec<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|result| result.as_ref().is_err_and(|error| error.code == ErrorCode::E003)).count(), 1);
        clock.advance_wall_secs(-3600);
        clock.advance_monotonic_ms(60_000);
        let tick = crate::scheduler::tick_once(&f.ctx.clone()).unwrap();
        assert_eq!(tick.remaining_sec, 540, "失败的并发 start 不能覆盖赢家的锚");
        let active = f.ctx.db.read(sessions::active).unwrap().unwrap();
        assert_eq!(active.state, SessionState::Running);
    }
}

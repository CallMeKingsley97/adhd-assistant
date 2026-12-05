//! sessions 仓储 + `finish` 单事务。
//!
//! `finish` 是产品里最关键的写路径（技术方案 3.3.2、execution-plan PT-02 #6）：
//! 一次事务内写 `sessions`（状态置 finished + 结束原因 + 实际时长）、
//! 正常结束追加一条 `evidence`（正向事件）、同步步骤完成与任务状态；启动缓冲取消不入账。
//! 事务内**禁止**任何网络/AI 调用；超时预算 5s（由 `DbClient` 保证）。
//! 任一步失败必须整体回滚，不允许出现「会话已结束但账本没记」的半写状态。

use adhd_domain::ids::{EvidenceId, SessionId, StepId, TaskId};
use adhd_domain::session::{EndReason, Session, SessionEvent, SessionState};
use adhd_domain::task::TaskStatus;
use adhd_domain::evidence::EvidenceKind;
use adhd_domain::Timestamp;
use rusqlite::{params, Connection, OptionalExtension};

use super::OptionalStore;
use std::str::FromStr;

use super::{opt_text, opt_ts, u32_col};
use crate::codec;
use crate::error::StoreError;

const COLUMNS: &str = "id, task_id, step_id, planned_sec, started_at, ended_at, actual_sec, \
                       state, ended_reason, continue_of, created_at, updated_at";

/// 一条会话 + 当前任务标题（只读聚合用）。
pub struct SessionRow {
    pub session: Session,
    pub task_title: String,
    /// 独立暂停锚，仅供时间页聚合，不扩张 Session 的 IPC 契约。
    pub paused_at: Option<Timestamp>,
}

fn row_to_session(row: &rusqlite::Row<'_>) -> Result<Session, StoreError> {
    Ok(Session {
        id: SessionId::from_str(&row.get::<_, String>(0)?)
            .map_err(|e| StoreError::Corrupt(format!("bad session id: {e}")))?,
        task_id: TaskId::from_str(&row.get::<_, String>(1)?)
            .map_err(|e| StoreError::Corrupt(format!("bad task id: {e}")))?,
        step_id: opt_text(row, 2)?
            .map(|s| StepId::from_str(&s))
            .transpose()
            .map_err(|e| StoreError::Corrupt(format!("bad step id: {e}")))?,
        planned_sec: u32_col(row, 3)?,
        started_at: super::ts(row, 4)?,
        ended_at: opt_ts(row, 5)?,
        actual_sec: u32_col(row, 6)?,
        state: codec::session_state::from_str(&row.get::<_, String>(7)?)?,
        ended_reason: opt_text(row, 8)?
            .map(|s| codec::end_reason::from_str(&s))
            .transpose()?,
        continue_of: opt_text(row, 9)?
            .map(|s| SessionId::from_str(&s))
            .transpose()
            .map_err(|e| StoreError::Corrupt(format!("bad continue_of: {e}")))?,
        created_at: super::ts(row, 10)?,
        updated_at: super::ts(row, 11)?,
    })
}

/// 新建会话入参。
pub struct NewSession {
    pub id: SessionId,
    pub task_id: TaskId,
    pub step_id: Option<StepId>,
    pub planned_sec: u32,
    pub started_at: Timestamp,
    pub continue_of: Option<SessionId>,
}

impl NewSession {
    fn validate(&self) -> Result<(), StoreError> {
        if !(Session::MIN_PLANNED_SEC..=Session::MAX_PLANNED_SEC).contains(&self.planned_sec) {
            return Err(StoreError::Invalid(format!(
                "planned_sec must be {}..={}",
                Session::MIN_PLANNED_SEC,
                Session::MAX_PLANNED_SEC
            )));
        }
        Ok(())
    }
}

/// 读取单个会话。
pub fn get(conn: &Connection, id: SessionId) -> Result<Session, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM sessions WHERE id = ?1");
    conn.query_row_and_then(&sql, params![id.to_string()], row_to_session)
        .optional_row()?
        .ok_or_else(|| StoreError::NotFound(format!("session {id}")))
}

/// 当前进行中的会话（`state <> 'finished'`，走部分索引 `idx_sessions_state`）。
pub fn active(conn: &Connection) -> Result<Option<Session>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM sessions WHERE state <> 'finished' \
         ORDER BY started_at DESC LIMIT 1"
    );
    conn.query_row_and_then(&sql, [], row_to_session).optional_row()
}

/// 列出全部会话（**仅供数据导出**，按开始时间倒序）。
pub fn list_all(conn: &Connection) -> Result<Vec<Session>, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM sessions ORDER BY started_at DESC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then([], row_to_session)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 最近 N 条会话（按开始时间倒序，`limit <= 200`）。
pub fn recent(conn: &Connection, limit: u32) -> Result<Vec<Session>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM sessions ORDER BY started_at DESC LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(params![super::limit_value(Some(limit))], row_to_session)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 时间页窗口查询：finished 按 ended_at 落在 [from,to)；进行中无条件返回（全局至多 1 条）。
///
/// 返回至多 2001 条（`MAX_OVERVIEW_SESSIONS + 1`，上限常量定义在 adhd-domain::time）；
/// 调用方据长度判断是否超出上限，避免静默截断。store 不依赖 domain::time，故此处用字面量。
///
/// 索引说明：按 ended_at 过滤没有现成索引，走全表扫描——单用户千级行（<1ms）可接受；
/// 当 sessions > 1 万行或 p95 > 20ms 时，新增部分索引
/// `idx_sessions_ended ON sessions(ended_at) WHERE ended_at IS NOT NULL`
/// （sessions 索引 3 → 4，仍 ≤ 5，满足 sql-standard S2）。
pub fn list_for_time(
    conn: &Connection,
    from: Timestamp,
    to: Timestamp,
) -> Result<Vec<SessionRow>, StoreError> {
    // 显式字段列表（禁 SELECT *）；sessions 字段全部以 s. 限定，避免与 tasks 的 id/title 歧义。
    let sql = "SELECT s.id, s.task_id, s.step_id, s.planned_sec, s.started_at, s.ended_at, \
                      s.actual_sec, s.state, s.ended_reason, s.continue_of, s.created_at, s.updated_at, \
                      t.title, s.paused_at \
               FROM sessions s \
               JOIN tasks t ON t.id = s.task_id \
               WHERE s.state <> 'finished' \
                  OR (s.state = 'finished' AND s.ended_at >= ?1 AND s.ended_at < ?2) \
               ORDER BY s.started_at ASC, s.id ASC \
               LIMIT 2001";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_and_then(
        params![codec::fmt_ts(&from), codec::fmt_ts(&to)],
        |row| -> Result<SessionRow, StoreError> {
            Ok(SessionRow {
                session: row_to_session(row)?,
                task_title: row.get::<_, String>(12)?,
                paused_at: opt_ts(row, 13)?,
            })
        },
    )?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 启动会话：若已有进行中的会话返回 E003（附二选一提示），否则插入。
pub fn start_in_tx(tx: &rusqlite::Transaction<'_>, new: &NewSession, now: Timestamp) -> Result<Session, StoreError> {
    new.validate()?;

    let task_status: String = tx
        .query_row(
            "SELECT status FROM tasks WHERE id = ?1",
            params![new.task_id.to_string()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("task {}", new.task_id)))?;
    if task_status == TaskStatus::Archived.as_str() || task_status == TaskStatus::Done.as_str() {
        return Err(StoreError::Conflict(
            "task is already finished or archived".into(),
        ));
    }

    // 状态机只在 domain 实现：开始计时等价于 `Ready|Scheduled → Active`。
    // `Captured`（只说了一句、还没确认步骤）先推进到 `Ready`——用户点了
    // 「开始做」本身就是对「可以开始了」的确认，不该因为没先点确认而报错。
    let current = codec::task_status::from_str(&task_status)?;
    let mut status = current;
    if status == TaskStatus::Captured {
        status = status.transition_to(TaskStatus::Ready)?;
    }
    let status = status.transition_to(TaskStatus::Active)?;

    if let Some(existing) = active(tx)? {
        return Err(StoreError::Conflict(format!(
            "session {} is still active; resume or finish it first",
            existing.id
        )));
    }
    if let Some(step_id) = new.step_id {
        let belongs: i64 = tx.query_row(
            "SELECT count(1) FROM steps WHERE id = ?1 AND task_id = ?2",
            params![step_id.to_string(), new.task_id.to_string()],
            |r| r.get(0),
        )?;
        if belongs == 0 {
            return Err(StoreError::NotFound(format!("step {step_id} of task {}", new.task_id)));
        }
    }

    let created = codec::fmt_ts(&now);
    tx.execute(
        "INSERT INTO sessions (
            id, task_id, step_id, planned_sec, started_at, actual_sec, state,
            continue_of, created_at, updated_at, checkpoint_sec, checkpoint_at, checkpoint_started_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 0, 'starting', ?6, ?7, ?7, 0, ?5, ?5)",
        params![
            new.id.to_string(),
            new.task_id.to_string(),
            new.step_id.map(|s| s.to_string()),
            i64::from(new.planned_sec),
            codec::fmt_ts(&new.started_at),
            new.continue_of.map(|s| s.to_string()),
            created,
        ],
    )?;
    // Starting → Running 由调度器 3 秒后推进；这里只落 starting。
    tx.execute(
        "UPDATE tasks SET status = ?3, updated_at = ?2 WHERE id = ?1",
        params![new.task_id.to_string(), created, status.as_str()],
    )?;
    get(tx, new.id)
}

/// 卡点切段：预期 ID 必须匹配事务内活动段，旧段收尾与新段插入共同提交。
/// None 保留普通 start 的冲突语义；调用方只在提交成功后替换进程内计时锚。
pub fn start_with_expected_in_tx(
    tx: &rusqlite::Transaction<'_>,
    new: &NewSession,
    expected_active_id: Option<SessionId>,
    actual_sec: u32,
    crypto: &crate::crypto::Crypto,
    now: Timestamp,
) -> Result<(Session, Option<TaskId>), StoreError> {
    let Some(expected) = expected_active_id else {
        return start_in_tx(tx, new, now).map(|session| (session, None));
    };
    let old = active(tx)?.filter(|session| session.id == expected)
        .ok_or_else(|| StoreError::Conflict("active session changed; refresh before switching".into()))?;
    new.validate()?;
    let target = super::tasks::get(tx, new.task_id)?;
    if matches!(target.status, TaskStatus::Done | TaskStatus::Archived) {
        return Err(StoreError::Conflict("task is already finished or archived".into()));
    }
    finish_in_tx(tx, &FinishSession {
        session_id: old.id,
        reason: EndReason::Switch,
        actual_sec,
        evidence_id: EvidenceId::new(),
        evidence_kind: Some(EvidenceKind::PartialProgress),
        note: None,
    }, crypto, now)?;
    let next = NewSession {
        id: new.id, task_id: new.task_id, step_id: new.step_id,
        planned_sec: new.planned_sec, started_at: new.started_at,
        continue_of: Some(old.id),
    };
    start_in_tx(tx, &next, now).map(|session| (session, Some(old.task_id)))
}

/// 应用一次会话事件（pause / resume / time_up 等）。
///
/// 时长语义：
/// - `actual_sec` 只累计**真正在跑**的区间；
/// - 暂停时把已用量固化；
/// - 继续时把 `started_at` 重置为恢复时刻，整段暂停不计入；
/// - `Start` / `TimeUp` 只迁移状态，不覆盖累计值（否则会和墙钟差重复计数）。
pub fn apply_event_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: SessionId,
    event: SessionEvent,
    actual_sec: u32,
    now: Timestamp,
) -> Result<Session, StoreError> {
    let mut session = get(tx, id)?;
    let previous = session.state;
    if previous == SessionState::Paused && event == SessionEvent::Pause {
        return Ok(session);
    }
    session.apply(event)?;

    let resuming = previous == SessionState::Paused && session.state == SessionState::Running;
    let freezes_time = event == SessionEvent::Pause || resuming;
    if freezes_time {
        session.actual_sec = actual_sec;
    }

    let updated = codec::fmt_ts(&now);
    if resuming {
        tx.execute(
            "UPDATE sessions SET state = ?2, actual_sec = ?3, started_at = ?4, updated_at = ?4, paused_at = NULL, \
             checkpoint_sec = ?3, checkpoint_at = ?4, checkpoint_started_at = ?4 \
             WHERE id = ?1",
            params![
                id.to_string(),
                codec::session_state::to_str(session.state),
                i64::from(session.actual_sec),
                updated,
            ],
        )?;
    } else if event == SessionEvent::Pause {
        tx.execute(
            "UPDATE sessions SET state = ?2, actual_sec = ?3, updated_at = ?4, paused_at = ?4, \
             checkpoint_sec = ?3, checkpoint_at = ?4, checkpoint_started_at = started_at WHERE id = ?1",
            params![id.to_string(), codec::session_state::to_str(session.state), i64::from(session.actual_sec), updated],
        )?;
    } else {
        tx.execute(
            "UPDATE sessions SET state = ?2, actual_sec = ?3, updated_at = ?4, \
             checkpoint_sec = ?5, checkpoint_at = ?4, checkpoint_started_at = started_at WHERE id = ?1",
            params![
                id.to_string(),
                codec::session_state::to_str(session.state),
                i64::from(session.actual_sec),
                updated,
                i64::from(actual_sec.max(session.actual_sec)),
            ],
        )?;
    }
    get(tx, id)
}

/// 保存当前运行段的累计快照，不改变 actual_sec 基数或任何时间轴字段。
/// 重读段起点、基数和状态，拒绝 Pause/Resume/Finish 之前读取的迟到心跳。
pub fn checkpoint_in_tx(
    tx: &rusqlite::Transaction<'_>,
    expected: &Session,
    actual_sec: u32,
    now: Timestamp,
    min_interval_sec: u32,
) -> Result<bool, StoreError> {
    let current = get(tx, expected.id)?;
    if !matches!(current.state, SessionState::Running | SessionState::Overtime)
        || current.state != expected.state
        || current.started_at != expected.started_at
        || current.actual_sec != expected.actual_sec
        || current.ended_at.is_some()
    {
        return Ok(false);
    }
    let (saved_sec, saved_at, saved_owner) = tx.query_row_and_then(
        "SELECT checkpoint_sec, checkpoint_at, checkpoint_started_at FROM sessions WHERE id = ?1",
        params![current.id.to_string()],
        |row| checkpoint_columns(row, 0),
    )?;
    if actual_sec < current.actual_sec {
        return Ok(false);
    }
    let saved = trusted_checkpoint(&current, saved_sec, saved_at, saved_owner)
        .map(|(sec, _)| sec).unwrap_or(current.actual_sec);
    if actual_sec < saved || actual_sec.saturating_sub(saved) < min_interval_sec {
        return Ok(false);
    }
    tx.execute(
        "UPDATE sessions SET checkpoint_sec = ?2, checkpoint_at = ?3, checkpoint_started_at = started_at WHERE id = ?1",
        params![current.id.to_string(), i64::from(actual_sec), codec::fmt_ts(&now)],
    )?;
    Ok(true)
}

/// 新配对按 owner 判定段归属，墙钟回拨后 at 可以早于 started_at。
/// 旧 NULL owner 沿用保守校验，缺对或错段只信已完成区间的基数。
fn trusted_checkpoint(
    session: &Session,
    sec: Option<u32>,
    at: Option<Timestamp>,
    owner: Option<Timestamp>,
) -> Option<(u32, Timestamp)> {
    sec.zip(at).filter(|(sec, at)| {
        *sec >= session.actual_sec && match owner {
            Some(owner) => owner == session.started_at,
            None => *at >= session.started_at,
        }
    })
}

fn checkpoint_columns(row: &rusqlite::Row<'_>, offset: usize)
    -> Result<(Option<u32>, Option<Timestamp>, Option<Timestamp>), StoreError>
{
    let parsed = (|| Ok((super::opt_u32(row, offset)?, opt_ts(row, offset + 1)?, opt_ts(row, offset + 2)?)))();
    parsed.map_err(|error: StoreError| StoreError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
        offset, rusqlite::types::Type::Text, Box::new(error),
    )))
}

/// 新进程启动屏障：所有遗留运行段冻结到可信检查点，Starting 取消且不入账。
/// 无检查点或旧段快照仅保留已落盘 actual_sec；绝不按启动墙钟补算未知尾段。
/// 调用方须在返回上下文、启动调度器之前提交事务，失败时阻止启动。
pub fn freeze_unfinished_in_tx(
    tx: &rusqlite::Transaction<'_>,
    now: Timestamp,
) -> Result<usize, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS}, checkpoint_sec, checkpoint_at, checkpoint_started_at FROM sessions \
         WHERE state IN ('starting', 'running', 'overtime') ORDER BY started_at, id"
    );
    let rows = {
        let mut stmt = tx.prepare(&sql)?;
        let records = stmt.query_and_then([], |row| -> Result<_, StoreError> {
            let (sec, at, owner) = checkpoint_columns(row, 12)?;
            Ok((row_to_session(row)?, sec, at, owner))
        })?;
        records.collect::<Result<Vec<_>, _>>()?
    };
    for (session, checkpoint_sec, checkpoint_at, checkpoint_owner) in &rows {
        if session.state == SessionState::Starting {
            cancel_starting_in_tx(tx, session.id, EndReason::UserStop, now)?;
            continue;
        }
        let checkpoint = trusted_checkpoint(session, *checkpoint_sec, *checkpoint_at, *checkpoint_owner);
        let (actual, paused_at) = checkpoint.unwrap_or((session.actual_sec, session.started_at));
        tx.execute(
            "UPDATE sessions SET state = 'paused', actual_sec = ?2, paused_at = ?3, updated_at = ?4, \
             checkpoint_sec = ?2, checkpoint_at = ?3, checkpoint_started_at = started_at WHERE id = ?1",
            params![session.id.to_string(), i64::from(actual), codec::fmt_ts(&paused_at), codec::fmt_ts(&now)],
        )?;
    }
    Ok(rows.len())
}

/// 续期（+5/+10 分钟，仅允许 5 或 10）。
pub fn extend_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: SessionId,
    add_min: u16,
    now: Timestamp,
) -> Result<Session, StoreError> {
    if add_min != 5 && add_min != 10 {
        return Err(StoreError::Invalid("extend must be 5 or 10 minutes".into()));
    }
    let session = get(tx, id)?;
    if session.state == SessionState::Finished {
        return Err(StoreError::Conflict("session already finished".into()));
    }
    let planned = (session.planned_sec + u32::from(add_min) * 60).min(Session::MAX_PLANNED_SEC);
    tx.execute(
        "UPDATE sessions SET planned_sec = ?2, updated_at = ?3 WHERE id = ?1",
        params![id.to_string(), i64::from(planned), codec::fmt_ts(&now)],
    )?;
    get(tx, id)
}

/// `finish` 的入参。
pub struct FinishSession {
    pub session_id: SessionId,
    pub reason: EndReason,
    pub actual_sec: u32,
    /// 证据账本事件 ID（由调用方生成，保证可追溯）。
    pub evidence_id: EvidenceId,
    /// 账本事件类型；`None` 时按结束原因推导。
    pub evidence_kind: Option<EvidenceKind>,
    /// 敏感备注（L3，写入前加密）。
    pub note: Option<String>,
}

/// 结束原因 → 账本事件类型（产品规则：所有结束都计入正向事件）。
pub fn evidence_kind_for(reason: EndReason) -> EvidenceKind {
    match reason {
        EndReason::Completed => EvidenceKind::SessionCompleted,
        EndReason::UserStop | EndReason::Switch => EvidenceKind::PartialProgress,
        EndReason::TimeUp => EvidenceKind::StoppedHere,
    }
}

/// 取消仍在启动缓冲内的会话；无加密、证据或后台 IO，可供启动恢复流程复用。
/// 事务内重读状态，已经进入 Running 的会话不能通过此入口取消。
pub fn cancel_starting_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: SessionId,
    reason: EndReason,
    now: Timestamp,
) -> Result<Session, StoreError> {
    let session = get(tx, id)?;
    if session.state == SessionState::Finished {
        return Ok(session);
    }
    if !matches!(reason, EndReason::UserStop | EndReason::Switch) {
        return Err(StoreError::Invalid("starting cancellation requires a stop reason".into()));
    }
    if session.state != SessionState::Starting {
        return Err(StoreError::Conflict("session has already left the starting buffer".into()));
    }
    let at = codec::fmt_ts(&now);
    tx.execute(
        "UPDATE sessions SET state = 'finished', actual_sec = 0, ended_reason = ?2,
         ended_at = ?3, updated_at = ?3, paused_at = NULL, checkpoint_sec = 0, checkpoint_at = ?3, checkpoint_started_at = NULL WHERE id = ?1",
        params![id.to_string(), codec::end_reason::to_str(reason), at],
    )?;
    tx.execute(
        "UPDATE tasks SET status = CASE
            WHEN EXISTS (SELECT 1 FROM plan_items WHERE task_id = ?1) THEN 'scheduled'
            ELSE 'ready' END, updated_at = ?2
         WHERE id = ?1 AND status NOT IN ('done', 'archived')",
        params![session.task_id.to_string(), at],
    )?;
    get(tx, id)
}

/// 单事务收尾：sessions + evidence + 关联步骤完成与任务状态。
///
/// 幂等：对已 finished 的会话重复调用直接返回当前状态，不重复写账本。
pub fn finish_in_tx(
    tx: &rusqlite::Transaction<'_>,
    req: &FinishSession,
    crypto: &crate::crypto::Crypto,
    now: Timestamp,
) -> Result<Session, StoreError> {
    let mut session = get(tx, req.session_id)?;
    if session.state == SessionState::Finished {
        return Ok(session);
    }
    if session.state == SessionState::Starting && matches!(req.reason, EndReason::UserStop | EndReason::Switch) {
        return cancel_starting_in_tx(tx, req.session_id, req.reason, now);
    }

    session.actual_sec = req.actual_sec;
    session.ended_reason = Some(req.reason);
    session.apply(SessionEvent::Finish)?;
    session.ended_at = Some(now);
    let updated = codec::fmt_ts(&now);
    let ended = updated.clone();

    tx.execute(
        "UPDATE sessions SET state = 'finished', ended_reason = ?2, actual_sec = ?3, \
         ended_at = ?4, updated_at = ?5, checkpoint_sec = ?3, checkpoint_at = ?4, checkpoint_started_at = started_at WHERE id = ?1",
        params![
            req.session_id.to_string(),
            codec::end_reason::to_str(req.reason),
            i64::from(req.actual_sec),
            ended,
            updated,
        ],
    )?;

    let kind = req.evidence_kind.unwrap_or_else(|| evidence_kind_for(req.reason));
    let note_enc = match &req.note {
        Some(note) => Some(crypto.encrypt_str(
            note,
            &crate::crypto::aad("evidence", "note_enc", &req.evidence_id.to_string()),
        )?),
        None => None,
    };
    let minutes = (req.actual_sec / 60).min(1440) as i64;
    tx.execute(
        "INSERT INTO evidence (
            id, kind, task_id, session_id, minutes, note_enc, occurred_at, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?7)",
        params![
            req.evidence_id.to_string(),
            codec::evidence_kind::to_str(kind),
            session.task_id.to_string(),
            req.session_id.to_string(),
            minutes,
            note_enc,
            updated,
        ],
    )?;

    let task_status = if req.reason == EndReason::Completed {
        if let Some(step_id) = session.step_id {
            let step = super::steps::complete_in_tx(tx, step_id, now)?;
            if step.task_id != session.task_id {
                return Err(StoreError::Corrupt("session step belongs to another task".into()));
            }
            let remaining: i64 = tx.query_row(
                "SELECT count(1) FROM steps WHERE task_id = ?1 AND completed_at IS NULL",
                params![session.task_id.to_string()],
                |row| row.get(0),
            )?;
            if remaining == 0 {
                TaskStatus::Done
            } else {
                TaskStatus::Ready
            }
        } else {
            TaskStatus::Done
        }
    } else {
        TaskStatus::Ready
    };
    tx.execute(
        "UPDATE tasks SET status = ?3, updated_at = ?2 WHERE id = ?1",
        params![session.task_id.to_string(), updated, task_status.as_str()],
    )?;

    get(tx, req.session_id)
}

/// 仅用于测试：读取会话的原始行字段（验证落盘状态）。
pub fn raw_state(conn: &Connection, id: SessionId) -> Result<(String, Option<String>, i64), StoreError> {
    let row = conn.query_row(
        "SELECT state, ended_reason, actual_sec FROM sessions WHERE id = ?1",
        params![id.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(row)
}

/// 校验错误 → 错误码便捷断言用。
#[cfg(test)]
pub(crate) fn assert_code(err: &StoreError, expected: adhd_domain::error::ErrorCode) {
    assert_eq!(err.code(), expected, "unexpected error: {err}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use adhd_domain::error::ErrorCode;
    use crate::test_support::fixture;

    fn new_session(task: TaskId) -> NewSession {
        NewSession {
            id: SessionId::new(),
            task_id: task,
            step_id: None,
            planned_sec: 600,
            started_at: adhd_domain::now(),
            continue_of: None,
        }
    }

    fn seed_task(db: &crate::actor::DbClient) -> TaskId {
        let task = TaskId::new();
        db.write_tx(move |tx| {
            tx.execute(
                "INSERT INTO tasks (id,title,status,source,locale,created_at,updated_at)
                 VALUES (?1,'写周报','ready','manual','zh-CN','2026-11-29T00:00:00Z','2026-11-29T00:00:00Z')",
                params![task.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
        task
    }

    #[test]
    fn expected_switch_rolls_back_finish_when_new_insert_fails() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let old = new_session(task);
        let old_id = old.id;
        let now = old.started_at;
        db.write_tx(move |tx| {
            start_in_tx(tx, &old, now)?;
            apply_event_in_tx(tx, old_id, SessionEvent::Start, 0, now).map(|_| ())
        }).unwrap();
        // 重用主键，确保错误发生在旧段 finish/evidence 之后的新段 INSERT。
        let next = NewSession { id: old_id, ..new_session(task) };
        let crypto = f.crypto();
        assert!(db.write_tx_ret(move |tx| start_with_expected_in_tx(
            tx, &next, Some(old_id), 90, &crypto, now,
        )).is_err());
        db.read(|conn| {
            let old = get(conn, old_id)?;
            assert_eq!(old.state, SessionState::Running);
            assert_eq!(old.actual_sec, 0);
            assert!(old.ended_at.is_none());
            assert_eq!(super::super::tasks::get(conn, task)?.status, TaskStatus::Active);
            let count: i64 = conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?;
            assert_eq!(count, 0);
            Ok(())
        }).unwrap();
    }

    fn seed_steps(db: &crate::actor::DbClient, task: TaskId, count: u16) -> Vec<StepId> {
        let ids: Vec<_> = (0..count).map(|_| StepId::new()).collect();
        let inserted = ids.clone();
        db.write_tx(move |tx| {
            for (seq, id) in inserted.iter().enumerate() {
                tx.execute(
                    "INSERT INTO steps (id, task_id, seq, action, est_min, created_at, updated_at)
                     VALUES (?1, ?2, ?3, '写一段', 5, '2026-11-29T00:00:00Z', '2026-11-29T00:00:00Z')",
                    params![id.to_string(), task.to_string(), seq as i64],
                )?;
            }
            Ok(())
        })
        .unwrap();
        ids
    }

    fn finish_step(
        db: &crate::actor::DbClient,
        crypto: &crate::crypto::Crypto,
        task: TaskId,
        step_id: StepId,
        reason: EndReason,
        now: Timestamp,
    ) -> Session {
        let new = NewSession { step_id: Some(step_id), ..new_session(task) };
        let session_id = new.id;
        db.write_tx(move |tx| {
            start_in_tx(tx, &new, now)?;
            apply_event_in_tx(tx, session_id, SessionEvent::Start, 0, now).map(|_| ())
        })
            .unwrap();
        let crypto = crypto.clone();
        db.write_tx_ret(move |tx| {
            finish_in_tx(
                tx,
                &FinishSession {
                    session_id,
                    reason,
                    actual_sec: 300,
                    evidence_id: EvidenceId::new(),
                    evidence_kind: None,
                    note: None,
                },
                &crypto,
                now,
            )
        })
        .unwrap()
    }

    #[test]
    fn start_rejects_second_active_session_with_e003() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let first = new_session(task);
        db.write_tx(move |tx| start_in_tx(tx, &first, adhd_domain::now()).map(|_| ()))
            .unwrap();

        let second = new_session(task);
        let err = db
            .write_tx(move |tx| start_in_tx(tx, &second, adhd_domain::now()).map(|_| ()))
            .unwrap_err();
        assert_code(&err, ErrorCode::E003);
    }

    #[test]
    fn start_marks_task_active() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let s = new_session(task);
        db.write_tx(move |tx| start_in_tx(tx, &s, adhd_domain::now()).map(|_| ()))
            .unwrap();
        let status: String = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT status FROM tasks WHERE id = ?1",
                    params![task.to_string()],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(status, "active");
    }

    #[test]
    fn finish_writes_session_evidence_and_task_in_one_transaction() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let task = seed_task(&db);
        let s = new_session(task);
        let sid = s.id;
        db.write_tx(move |tx| start_in_tx(tx, &s, adhd_domain::now()).map(|_| ()))
            .unwrap();

        let req = FinishSession {
            session_id: sid,
            reason: EndReason::Completed,
            actual_sec: 540,
            evidence_id: EvidenceId::new(),
            evidence_kind: None,
            note: Some("写完了初稿".into()),
        };
        let finished = db
            .write_tx_ret({
                let crypto = crypto.clone();
                move |tx| finish_in_tx(tx, &req, &crypto, adhd_domain::now())
            })
            .unwrap();
        assert_eq!(finished.state, SessionState::Finished);
        assert_eq!(finished.ended_reason, Some(EndReason::Completed));
        assert!(finished.ended_at.is_some());

        let evidence_count: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM evidence", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(evidence_count, 1, "必须写入一条证据");

        let updated_at: String = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT updated_at FROM tasks WHERE id = ?1",
                    params![task.to_string()],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert!(!updated_at.is_empty(), "任务 updated_at 必须被刷新");
        let status = db.read(|conn| super::super::tasks::get(conn, task)).unwrap().status;
        assert_eq!(status, TaskStatus::Done, "无关联步骤的做完了必须完成任务");
    }

    #[test]
    fn completed_sessions_advance_two_steps_and_preserve_idempotency() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let task = seed_task(&db);
        let steps = seed_steps(&db, task, 2);
        let first_at = ts("2026-12-04T08:00:00Z");
        let first = finish_step(&db, &crypto, task, steps[0], EndReason::Completed, first_at);
        let stored = db.read(|conn| super::super::steps::list_by_task(conn, task)).unwrap();
        assert_eq!(stored[0].completed_at, Some(first_at));
        assert!(stored[1].completed_at.is_none(), "只能完成会话所关联的步骤");
        assert_eq!(db.read(|conn| super::super::tasks::get(conn, task)).unwrap().status, TaskStatus::Ready);

        let again = db.write_tx_ret({
            let crypto = crypto.clone();
            move |tx| {
                finish_in_tx(tx, &FinishSession {
                    session_id: first.id,
                    reason: EndReason::UserStop,
                    actual_sec: 600,
                    evidence_id: EvidenceId::new(),
                    evidence_kind: None,
                    note: None,
                }, &crypto, ts("2026-12-04T08:10:00Z"))
            }
        }).unwrap();
        assert_eq!(again, first, "重复结束必须保留首次会话结果");
        assert_eq!(db.read(|conn| super::super::steps::get(conn, steps[0])).unwrap().completed_at, Some(first_at));
        let count: i64 = db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
        assert_eq!(count, 1, "重复结束不得再写证据");

        let last_at = ts("2026-12-04T08:20:00Z");
        finish_step(&db, &crypto, task, steps[1], EndReason::Completed, last_at);
        assert_eq!(db.read(|conn| super::super::steps::get(conn, steps[1])).unwrap().completed_at, Some(last_at));
        assert_eq!(db.read(|conn| super::super::tasks::get(conn, task)).unwrap().status, TaskStatus::Done);
    }

    #[test]
    fn non_completed_endings_leave_steps_open_and_task_ready() {
        for reason in [EndReason::UserStop, EndReason::Switch, EndReason::TimeUp] {
            let f = fixture();
            let db = f.db();
            let crypto = f.crypto();
            let task = seed_task(&db);
            let steps = seed_steps(&db, task, 1);
            let finished = finish_step(&db, &crypto, task, steps[0], reason, adhd_domain::now());
            assert_eq!(finished.ended_reason, Some(reason));
            assert!(db.read(|conn| super::super::steps::get(conn, steps[0])).unwrap().completed_at.is_none());
            assert_eq!(db.read(|conn| super::super::tasks::get(conn, task)).unwrap().status, TaskStatus::Ready);
        }
    }

    #[test]
    fn finish_is_idempotent() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let task = seed_task(&db);
        let s = new_session(task);
        let sid = s.id;
        db.write_tx(move |tx| {
            start_in_tx(tx, &s, adhd_domain::now())?;
            apply_event_in_tx(tx, sid, SessionEvent::Start, 0, adhd_domain::now()).map(|_| ())
        })
            .unwrap();
        let req = FinishSession {
            session_id: sid,
            reason: EndReason::UserStop,
            actual_sec: 120,
            evidence_id: EvidenceId::new(),
            evidence_kind: None,
            note: None,
        };
        db.write_tx({
            let crypto = crypto.clone();
            let req = FinishSession { ..req };
            move |tx| finish_in_tx(tx, &req, &crypto, adhd_domain::now()).map(|_| ())
        })
        .unwrap();
        let again = FinishSession {
            session_id: sid,
            reason: EndReason::UserStop,
            actual_sec: 120,
            evidence_id: EvidenceId::new(),
            evidence_kind: None,
            note: None,
        };
        db.write_tx({
            let crypto = crypto.clone();
            move |tx| finish_in_tx(tx, &again, &crypto, adhd_domain::now()).map(|_| ())
        })
        .unwrap();
        let evidence_count: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM evidence", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(evidence_count, 1, "重复 finish 不得重复写账本");
    }

    #[test]
    fn finish_injected_failure_leaves_no_partial_writes() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let task = seed_task(&db);
        let step = seed_steps(&db, task, 1)[0];
        let s = NewSession { step_id: Some(step), ..new_session(task) };
        let sid = s.id;
        db.write_tx(move |tx| start_in_tx(tx, &s, adhd_domain::now()).map(|_| ()))
            .unwrap();

        // 注入：写会话与证据之后，在刷新 task 的语句上制造错误（不存在的列）。
        let res = db.write_tx({
            let crypto = crypto.clone();
            move |tx| {
                let req = FinishSession {
                    session_id: sid,
                    reason: EndReason::Completed,
                    actual_sec: 300,
                    evidence_id: EvidenceId::new(),
                    evidence_kind: None,
                    note: Some("备注".into()),
                };
                finish_in_tx(tx, &req, &crypto, adhd_domain::now())?;
                // 事务内制造失败：UPDATE 不存在的列。
                tx.execute("UPDATE tasks SET non_existent_column = 1 WHERE id = ?1", params![task.to_string()])?;
                Ok(())
            }
        });
        assert!(res.is_err(), "注入的失败必须向外传播");

        let state: (String, Option<String>) = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT state, ended_reason FROM sessions WHERE id = ?1",
                    params![sid.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap();
        assert_eq!(state.0, "starting", "会话状态必须回滚");
        assert!(state.1.is_none(), "结束原因必须回滚");

        let evidence_count: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM evidence", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(evidence_count, 0, "证据必须回滚，不能出现部分写入");
        assert!(db.read(|conn| super::super::steps::get(conn, step)).unwrap().completed_at.is_none(), "步骤完成必须回滚");
        assert_eq!(db.read(|conn| super::super::tasks::get(conn, task)).unwrap().status, TaskStatus::Active, "任务状态必须回滚");
    }

    #[test]
    fn extend_only_accepts_5_or_10() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let s = new_session(task);
        let sid = s.id;
        db.write_tx(move |tx| start_in_tx(tx, &s, adhd_domain::now()).map(|_| ()))
            .unwrap();
        let err = db
            .write_tx(move |tx| extend_in_tx(tx, sid, 7, adhd_domain::now()).map(|_| ()))
            .unwrap_err();
        assert_code(&err, ErrorCode::E001);

        let extended = db
            .write_tx_ret(move |tx| extend_in_tx(tx, sid, 5, adhd_domain::now()))
            .unwrap();
        assert_eq!(extended.planned_sec, 900);
    }

    fn ts(raw: &str) -> Timestamp {
        crate::codec::parse_ts(raw).expect("valid test timestamp")
    }

    fn pause_anchor(db: &crate::actor::DbClient, id: SessionId) -> Option<Timestamp> {
        db.read(move |conn| {
            let raw: Option<String> = conn.query_row(
                "SELECT paused_at FROM sessions WHERE id = ?1",
                params![id.to_string()], |row| row.get(0),
            )?;
            raw.map(|value| codec::parse_ts(&value)).transpose()
        }).unwrap()
    }

    #[test]
    fn pause_anchor_tracks_each_pause_and_ignores_repeated_pause_and_extend() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let began = ts("2026-12-04T08:00:00Z");
        let new = NewSession { started_at: began, ..new_session(task) };
        let id = new.id;
        db.write_tx(move |tx| {
            start_in_tx(tx, &new, began)?;
            apply_event_in_tx(tx, id, SessionEvent::Start, 0, began)?;
            Ok(())
        }).unwrap();
        assert!(pause_anchor(&db, id).is_none());
        let first_pause = began + chrono::Duration::minutes(10);
        db.write_tx(move |tx| apply_event_in_tx(tx, id, SessionEvent::Pause, 600, first_pause).map(|_| ())).unwrap();
        assert_eq!(pause_anchor(&db, id), Some(first_pause));
        let resumed = began + chrono::Duration::minutes(20);
        db.write_tx(move |tx| apply_event_in_tx(tx, id, SessionEvent::Resume, 600, resumed).map(|_| ())).unwrap();
        assert!(pause_anchor(&db, id).is_none(), "Resume必须清除旧暂停锚");
        let second_pause = resumed + chrono::Duration::minutes(5);
        let paused = db.write_tx_ret(move |tx| apply_event_in_tx(tx, id, SessionEvent::Pause, 900, second_pause)).unwrap();
        assert_eq!(paused.actual_sec, 900);
        assert_eq!(pause_anchor(&db, id), Some(second_pause));
        let later = second_pause + chrono::Duration::minutes(10);
        let repeated = db.write_tx_ret(move |tx| apply_event_in_tx(tx, id, SessionEvent::Pause, 999, later)).unwrap();
        assert_eq!(repeated, paused, "重复Pause不得改锚、实际秒或updated_at");
        db.write_tx(move |tx| extend_in_tx(tx, id, 5, later).map(|_| ())).unwrap();
        assert_eq!(pause_anchor(&db, id), Some(second_pause));
        let rows = db.read(move |conn| list_for_time(conn, began, later)).unwrap();
        assert_eq!(rows[0].paused_at, Some(second_pause), "时间页聚合必须带上落盘锚");
        assert_eq!(rows[0].session.state, SessionState::Paused);
        assert_eq!(rows[0].session.actual_sec, 900);
    }

    #[test]
    fn pause_anchor_rolls_back_with_session_state() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let new = new_session(task);
        let id = new.id;
        db.write_tx(move |tx| {
            start_in_tx(tx, &new, adhd_domain::now())?;
            apply_event_in_tx(tx, id, SessionEvent::Start, 0, adhd_domain::now()).map(|_| ())
        }).unwrap();
        let error = db.write_tx(move |tx| {
            apply_event_in_tx(tx, id, SessionEvent::Pause, 600, adhd_domain::now())?;
            tx.execute("UPDATE sessions SET missing_column = 1", [])?;
            Ok(())
        });
        assert!(error.is_err());
        let session = db.read(move |conn| get(conn, id)).unwrap();
        assert_eq!(session.state, SessionState::Running);
        assert_eq!(session.actual_sec, 0);
        assert!(pause_anchor(&db, id).is_none());
    }

    #[test]
    fn pause_anchor_survives_database_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pause-anchor.sqlite");
        let mut conn = Connection::open(&path).unwrap();
        crate::migrate::apply(&conn).unwrap();
        let task = TaskId::new();
        conn.execute(
            "INSERT INTO tasks (id, title, status, created_at, updated_at)
             VALUES (?1, '读论文', 'ready', '2026-12-04T08:00:00Z', '2026-12-04T08:00:00Z')",
            [task.to_string()],
        ).unwrap();
        let began = ts("2026-12-04T08:00:00Z");
        let new = NewSession { started_at: began, ..new_session(task) };
        let id = new.id;
        let paused_at = began + chrono::Duration::minutes(10);
        let tx = conn.transaction().unwrap();
        start_in_tx(&tx, &new, began).unwrap();
        apply_event_in_tx(&tx, id, SessionEvent::Start, 0, began).unwrap();
        apply_event_in_tx(&tx, id, SessionEvent::Pause, 600, paused_at).unwrap();
        extend_in_tx(&tx, id, 5, paused_at + chrono::Duration::minutes(10)).unwrap();
        tx.commit().unwrap();
        drop(conn);

        let reopened = Connection::open(&path).unwrap();
        crate::migrate::apply(&reopened).unwrap();
        let rows = list_for_time(&reopened, began, paused_at + chrono::Duration::days(1)).unwrap();
        assert_eq!(rows[0].paused_at, Some(paused_at));
        assert_eq!(rows[0].session.state, SessionState::Paused);
        assert_eq!(rows[0].session.actual_sec, 600);
        assert_eq!(rows[0].session.planned_sec, 900);
    }

    #[test]
    fn starting_stop_at_zero_one_or_two_seconds_cancels_without_evidence_or_step_completion() {
        for seconds in 0..=2 {
            for reason in [EndReason::UserStop, EndReason::Switch] {
                for scheduled in [false, true] {
                    let f = fixture();
                    let db = f.db();
                    let task = seed_task(&db);
                    let step = seed_steps(&db, task, 1)[0];
                    let began = ts("2026-12-04T08:00:00Z");
                    if scheduled {
                        db.write_tx(move |tx| {
                            let date = codec::parse_date("2026-12-04")?;
                            super::super::plans::set_energy_in_tx(tx, date, adhd_domain::plan::EnergyLevel::E2, began)?;
                            super::super::plans::set_items_in_tx(tx, date, &[adhd_domain::plan::PlanItemInput {
                                task_id: task, bucket: adhd_domain::plan::Bucket::Must, planned_min: 10,
                            }], began)
                        }).unwrap();
                    }
                    let new = NewSession { started_at: began, step_id: Some(step), ..new_session(task) };
                    let id = new.id;
                    db.write_tx(move |tx| start_in_tx(tx, &new, began).map(|_| ())).unwrap();
                    let now = began + chrono::Duration::seconds(seconds);
                    let crypto = f.crypto();
                    let cancelled = db.write_tx_ret({
                        let crypto = crypto.clone();
                        move |tx| finish_in_tx(tx, &FinishSession {
                            session_id: id, reason, actual_sec: seconds as u32,
                            evidence_id: EvidenceId::new(), evidence_kind: None, note: Some("取消备注".into()),
                        }, &crypto, now)
                    }).unwrap();
                    assert_eq!(cancelled.state, SessionState::Finished);
                    assert_eq!(cancelled.actual_sec, 0);
                    assert_eq!(cancelled.ended_at, Some(now));
                    assert_eq!(cancelled.updated_at, now);
                    assert_eq!(cancelled.ended_reason, Some(reason));
                    let status = db.read(move |conn| super::super::tasks::get(conn, task)).unwrap().status;
                    assert_eq!(status, if scheduled { TaskStatus::Scheduled } else { TaskStatus::Ready });
                    assert!(db.read(move |conn| super::super::steps::get(conn, step)).unwrap().completed_at.is_none());
                    assert!(db.read(active).unwrap().is_none());
                    let repeated = db.write_tx_ret(move |tx| finish_in_tx(tx, &FinishSession {
                        session_id: id, reason: EndReason::Completed, actual_sec: 600,
                        evidence_id: EvidenceId::new(), evidence_kind: None, note: None,
                    }, &crypto, now + chrono::Duration::minutes(10))).unwrap();
                    assert_eq!(repeated, cancelled, "重复结束不能把取消改为完成");
                    let evidence_count: i64 = db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
                    assert_eq!(evidence_count, 0, "缓冲取消不得记账，包括带备注的取消");
                }
            }
        }
    }

    #[test]
    fn finish_uses_transaction_state_when_third_second_start_competes() {
        for tick_first in [false, true] {
            let f = fixture();
            let db = f.db();
            let crypto = f.crypto();
            let task = seed_task(&db);
            let began = ts("2026-12-04T08:00:00Z");
            let new = NewSession { started_at: began, ..new_session(task) };
            let id = new.id;
            db.write_tx(move |tx| start_in_tx(tx, &new, began).map(|_| ())).unwrap();
            // 请求准备时还是Starting；写事务最终观察的状态决定是否取消。
            let req = FinishSession {
                session_id: id, reason: EndReason::UserStop, actual_sec: 3,
                evidence_id: EvidenceId::new(), evidence_kind: None, note: None,
            };
            let now = began + chrono::Duration::seconds(3);
            if tick_first {
                db.write_tx(move |tx| apply_event_in_tx(tx, id, SessionEvent::Start, 0, now).map(|_| ())).unwrap();
            }
            let finished = db.write_tx_ret(move |tx| finish_in_tx(tx, &req, &crypto, now)).unwrap();
            assert_eq!(finished.actual_sec, if tick_first { 3 } else { 0 });
            assert_eq!(finished.ended_at, Some(now));
            let count: i64 = db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
            assert_eq!(count, if tick_first { 1 } else { 0 });
            if !tick_first {
                assert!(db.write_tx(move |tx| apply_event_in_tx(tx, id, SessionEvent::Start, 0, now).map(|_| ())).is_err());
                assert_eq!(db.read(move |conn| get(conn, id)).unwrap().actual_sec, 0);
            }
        }
    }

    #[test]
    fn starting_completed_remains_a_normal_completion_with_authoritative_end_time() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let step = seed_steps(&db, task, 1)[0];
        let began = ts("2026-12-04T08:00:00Z");
        let new = NewSession { started_at: began, step_id: Some(step), ..new_session(task) };
        let id = new.id;
        db.write_tx(move |tx| start_in_tx(tx, &new, began).map(|_| ())).unwrap();
        let now = began + chrono::Duration::seconds(2);
        let crypto = f.crypto();
        let finished = db.write_tx_ret(move |tx| finish_in_tx(tx, &FinishSession {
            session_id: id, reason: EndReason::Completed, actual_sec: 2,
            evidence_id: EvidenceId::new(), evidence_kind: None, note: None,
        }, &crypto, now)).unwrap();
        assert_eq!(finished.actual_sec, 2);
        assert_eq!(finished.ended_at, Some(now));
        assert_eq!(db.read(move |conn| super::super::tasks::get(conn, task)).unwrap().status, TaskStatus::Done);
        assert_eq!(db.read(move |conn| super::super::steps::get(conn, step)).unwrap().completed_at, Some(now));
        let occurred: String = db.read(|conn| Ok(conn.query_row("SELECT occurred_at FROM evidence", [], |row| row.get(0))?)).unwrap();
        assert_eq!(occurred, codec::fmt_ts(&now), "会话与证据必须使用同一权威结束时间");
    }

    #[test]
    fn starting_cancellation_preserves_terminal_task_status_and_rolls_back_on_failure() {
        for status in [TaskStatus::Done, TaskStatus::Archived] {
            let f = fixture();
            let db = f.db();
            let task = seed_task(&db);
            let new = new_session(task);
            let id = new.id;
            db.write_tx(move |tx| {
                start_in_tx(tx, &new, adhd_domain::now())?;
                tx.execute("UPDATE tasks SET status = ?2 WHERE id = ?1", params![task.to_string(), status.as_str()])?;
                cancel_starting_in_tx(tx, id, EndReason::Switch, adhd_domain::now()).map(|_| ())
            }).unwrap();
            assert_eq!(db.read(move |conn| super::super::tasks::get(conn, task)).unwrap().status, status);
        }
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let new = new_session(task);
        let id = new.id;
        db.write_tx(move |tx| start_in_tx(tx, &new, adhd_domain::now()).map(|_| ())).unwrap();
        let result = db.write_tx(move |tx| {
            cancel_starting_in_tx(tx, id, EndReason::UserStop, adhd_domain::now())?;
            tx.execute("UPDATE tasks SET missing_column = 1", [])?;
            Ok(())
        });
        assert!(result.is_err());
        let session = db.read(move |conn| get(conn, id)).unwrap();
        assert_eq!(session.state, SessionState::Starting);
        assert!(session.ended_at.is_none());
        assert_eq!(db.read(move |conn| super::super::tasks::get(conn, task)).unwrap().status, TaskStatus::Active);
    }

    fn checkpoint(db: &crate::actor::DbClient, id: SessionId) -> (Option<u32>, Option<Timestamp>) {
        db.read(move |conn| conn.query_row_and_then(
            "SELECT checkpoint_sec, checkpoint_at FROM sessions WHERE id = ?1",
            params![id.to_string()],
            |row| -> Result<_, StoreError> { Ok((super::super::opt_u32(row, 0)?, opt_ts(row, 1)?)) },
        )).unwrap()
    }

    #[test]
    fn checkpoint_lifecycle_preserves_segment_base_and_final_total() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let began = ts("2026-12-04T08:00:00Z");
        let new = NewSession { started_at: began, ..new_session(task) };
        let id = new.id;
        db.write_tx(move |tx| start_in_tx(tx, &new, began).map(|_| ())).unwrap();
        assert_eq!(checkpoint(&db, id), (Some(0), Some(began)));
        let running = db.write_tx_ret(move |tx| apply_event_in_tx(tx, id, SessionEvent::Start, 3, began + chrono::Duration::seconds(3))).unwrap();
        let sampled = began + chrono::Duration::seconds(8);
        assert!(db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &running, 8, sampled, 5)).unwrap());
        let running = db.read(move |conn| get(conn, id)).unwrap();
        assert_eq!(running.actual_sec, 0, "运行快照不能改变当前段基数");
        assert_eq!(running.started_at, began);
        assert!(!db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &running, 10, began + chrono::Duration::seconds(10), 5)).unwrap());
        db.write_tx(move |tx| extend_in_tx(tx, id, 5, began + chrono::Duration::seconds(11)).map(|_| ())).unwrap();
        assert_eq!(checkpoint(&db, id), (Some(8), Some(sampled)), "延长不得移动运行检查点");
        let paused_at = began + chrono::Duration::seconds(12);
        db.write_tx(move |tx| apply_event_in_tx(tx, id, SessionEvent::Pause, 12, paused_at).map(|_| ())).unwrap();
        assert_eq!(checkpoint(&db, id), (Some(12), Some(paused_at)));
        let resumed_at = began + chrono::Duration::hours(3);
        let resumed = db.write_tx_ret(move |tx| apply_event_in_tx(tx, id, SessionEvent::Resume, 12, resumed_at)).unwrap();
        assert_eq!(checkpoint(&db, id), (Some(12), Some(resumed_at)));
        assert!(db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &resumed, 17, resumed_at + chrono::Duration::seconds(5), 5)).unwrap());
        assert_eq!(db.read(move |conn| get(conn, id)).unwrap().actual_sec, 12);
        let ended = resumed_at + chrono::Duration::seconds(6);
        let crypto = f.crypto();
        let finished = db.write_tx_ret(move |tx| finish_in_tx(tx, &FinishSession {
            session_id: id, reason: EndReason::UserStop, actual_sec: 18,
            evidence_id: EvidenceId::new(), evidence_kind: None, note: None,
        }, &crypto, ended)).unwrap();
        assert_eq!(finished.actual_sec, 18, "检查点与新段不能重复相加");
        assert_eq!(checkpoint(&db, id), (Some(18), Some(ended)));
    }

    #[test]
    fn checkpoint_rejects_late_snapshot_after_pause_resume_or_finish() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let began = ts("2026-12-04T08:00:00Z");
        let new = NewSession { started_at: began, ..new_session(task) };
        let id = new.id;
        let old = db.write_tx_ret(move |tx| {
            start_in_tx(tx, &new, began)?;
            apply_event_in_tx(tx, id, SessionEvent::Start, 0, began)
        }).unwrap();
        let paused_at = began + chrono::Duration::seconds(20);
        db.write_tx(move |tx| apply_event_in_tx(tx, id, SessionEvent::Pause, 20, paused_at).map(|_| ())).unwrap();
        let late = old.clone();
        assert!(!db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &late, 200, paused_at, 0)).unwrap());
        let resumed_at = began + chrono::Duration::hours(3);
        let resumed = db.write_tx_ret(move |tx| apply_event_in_tx(tx, id, SessionEvent::Resume, 20, resumed_at)).unwrap();
        assert!(!db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &old, 200, resumed_at, 0)).unwrap());
        assert_eq!(checkpoint(&db, id), (Some(20), Some(resumed_at)), "迟到心跳不能污染新段");
        let crypto = f.crypto();
        db.write_tx(move |tx| finish_in_tx(tx, &FinishSession {
            session_id: id, reason: EndReason::UserStop, actual_sec: 20,
            evidence_id: EvidenceId::new(), evidence_kind: None, note: None,
        }, &crypto, resumed_at).map(|_| ())).unwrap();
        assert!(!db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &resumed, 300, resumed_at, 0)).unwrap());
        assert_eq!(checkpoint(&db, id), (Some(20), Some(resumed_at)));
    }

    #[test]
    fn startup_freeze_preserves_closed_segments_when_checkpoint_is_missing_or_stale() {
        let began = ts("2026-12-04T08:00:00Z");
        let sampled = began + chrono::Duration::seconds(10);
        for (saved_sec, saved_at, expected_actual, expected_anchor) in [
            (None, None, 300, began),
            (Some(50), Some(sampled), 300, began),
            (Some(500), Some(began - chrono::Duration::minutes(10)), 300, began),
            (Some(500), None, 300, began),
            (None, Some(sampled), 300, began),
            (Some(310), Some(sampled), 310, sampled),
        ] {
            let f = fixture();
            let db = f.db();
            let task = seed_task(&db);
            let id = insert_raw_session(&db, task, began, None, "running");
            db.write_tx(move |tx| {
                tx.execute(
                    "UPDATE sessions SET checkpoint_sec = ?2, checkpoint_at = ?3 WHERE id = ?1",
                    params![id.to_string(), saved_sec, saved_at.map(|at| codec::fmt_ts(&at))],
                )?;
                assert_eq!(freeze_unfinished_in_tx(tx, began + chrono::Duration::hours(5))?, 1);
                Ok(())
            }).unwrap();
            let paused = db.read(move |conn| get(conn, id)).unwrap();
            assert_eq!(paused.state, SessionState::Paused);
            assert_eq!(paused.actual_sec, expected_actual);
            assert_eq!(pause_anchor(&db, id), Some(expected_anchor));
            assert_eq!(checkpoint(&db, id), (Some(expected_actual), Some(expected_anchor)));
        }
    }

    #[test]
    fn checkpoint_owner_survives_wall_rollback_reopen_and_freezes_without_offline_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollback-checkpoint.sqlite");
        let path = path.to_str().unwrap();
        let writer = crate::actor::open_connection(path, false).unwrap();
        crate::migrate::apply(&writer).unwrap();
        let db = crate::actor::DbClient::start(writer, path).unwrap();
        let task = seed_task(&db);
        let began = ts("2026-12-04T08:00:00Z");
        let new = NewSession { started_at: began, ..new_session(task) };
        let id = new.id;
        let running = db.write_tx_ret(move |tx| {
            start_in_tx(tx, &new, began)?;
            apply_event_in_tx(tx, id, SessionEvent::Start, 3, began)
        }).unwrap();
        let sample_at = began - chrono::Duration::hours(1);
        let expected = running.clone();
        assert!(db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &expected, 8, sample_at, 5)).unwrap());
        let expected = running.clone();
        assert!(!db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &expected, 7, began, 0)).unwrap(), "累计不能回退");
        assert!(!db.write_tx_ret(move |tx| checkpoint_in_tx(tx, &running, 12, began, 5)).unwrap(), "只看累计差节流");
        db.shutdown().unwrap();
        drop(db);

        let writer = crate::actor::open_connection(path, false).unwrap();
        crate::migrate::apply(&writer).unwrap();
        let db = crate::actor::DbClient::start(writer, path).unwrap();
        let offline_now = began + chrono::Duration::days(2);
        assert_eq!(db.write_tx_ret(move |tx| freeze_unfinished_in_tx(tx, offline_now)).unwrap(), 1);
        let frozen = db.read(move |conn| get(conn, id)).unwrap();
        assert_eq!(frozen.state, SessionState::Paused);
        assert_eq!(frozen.actual_sec, 8, "新 owner 配对可信，不能因墙钟回拨丢失累计");
        assert_eq!(pause_anchor(&db, id), Some(sample_at));
        assert_eq!(db.write_tx_ret(move |tx| freeze_unfinished_in_tx(tx, offline_now)).unwrap(), 0);
        let resumed = db.write_tx_ret(move |tx| apply_event_in_tx(tx, id, SessionEvent::Resume, 8, offline_now)).unwrap();
        let new_owner: String = db.read(move |conn| Ok(conn.query_row(
            "SELECT checkpoint_started_at FROM sessions WHERE id = ?1", [id.to_string()], |row| row.get(0),
        )?)).unwrap();
        assert_eq!(new_owner, codec::fmt_ts(&resumed.started_at));
        assert_eq!(checkpoint(&db, id), (Some(8), Some(offline_now)), "显式恢复才开始新段");
        db.shutdown().unwrap();
    }

    #[test]
    fn checkpoint_freeze_rejects_wrong_owner_and_corrupt_pair_atomically() {
        let began = ts("2026-12-04T08:00:00Z");
        for corrupt in [false, true] {
            let f = fixture();
            let db = f.db();
            let task = seed_task(&db);
            let id = insert_raw_session(&db, task, began, None, "running");
            db.write_tx(move |tx| {
                tx.execute("UPDATE sessions SET checkpoint_sec = 310, checkpoint_at = ?2, checkpoint_started_at = ?3 WHERE id = ?1",
                    params![id.to_string(), codec::fmt_ts(&began),
                        if corrupt { "broken".to_string() } else { codec::fmt_ts(&(began - chrono::Duration::hours(1))) }])?;
                Ok(())
            }).unwrap();
            let result = db.write_tx_ret(move |tx| freeze_unfinished_in_tx(tx, began + chrono::Duration::hours(5)));
            let stored = db.read(move |conn| get(conn, id)).unwrap();
            if corrupt {
                assert_eq!(result.unwrap_err().code(), ErrorCode::E004);
                assert_eq!(stored.state, SessionState::Running, "损坏 checkpoint 阻止整笔冻结提交");
            } else {
                assert_eq!(result.unwrap(), 1);
                assert_eq!(stored.state, SessionState::Paused);
                assert_eq!(stored.actual_sec, 300, "错段 owner 即便墙钟看似合法也不可信");
            }
        }
    }

    /// 直接写库造一条会话（绕过状态机，测试窗口查询用）。
    fn insert_raw_session(
        db: &crate::actor::DbClient,
        task: TaskId,
        started_at: Timestamp,
        ended_at: Option<Timestamp>,
        state: &'static str,
    ) -> SessionId {
        let id = SessionId::new();
        let created = codec::fmt_ts(&started_at);
        db.write_tx(move |tx| {
            tx.execute(
                "INSERT INTO sessions (
                    id, task_id, planned_sec, started_at, ended_at, actual_sec, state,
                    ended_reason, created_at, updated_at
                 ) VALUES (?1, ?2, 600, ?3, ?4, 300, ?5, ?6, ?7, ?7)",
                params![
                    id.to_string(),
                    task.to_string(),
                    codec::fmt_ts(&started_at),
                    ended_at.map(|t| codec::fmt_ts(&t)),
                    state,
                    if state == "finished" { Some("completed") } else { None },
                    created,
                ],
            )?;
            Ok(())
        })
        .unwrap();
        id
    }

    #[test]
    fn list_for_time_returns_finished_within_window_and_skips_outside() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);

        let inside = insert_raw_session(
            &db,
            task,
            ts("2026-11-20T09:00:00Z"),
            Some(ts("2026-11-20T09:10:00Z")),
            "finished",
        );
        // ended_at 恰等于 to：右开区间，不返回。
        let at_to = insert_raw_session(
            &db,
            task,
            ts("2026-11-21T09:00:00Z"),
            Some(ts("2026-11-22T00:00:00Z")),
            "finished",
        );
        // ended_at 在窗口之前。
        let before = insert_raw_session(
            &db,
            task,
            ts("2026-11-18T09:00:00Z"),
            Some(ts("2026-11-18T09:10:00Z")),
            "finished",
        );
        // ended_at 在窗口之后。
        let after = insert_raw_session(
            &db,
            task,
            ts("2026-11-23T09:00:00Z"),
            Some(ts("2026-11-23T09:10:00Z")),
            "finished",
        );

        let rows = db
            .read(|c| list_for_time(c, ts("2026-11-20T00:00:00Z"), ts("2026-11-22T00:00:00Z")))
            .unwrap();
        let ids: Vec<SessionId> = rows.iter().map(|r| r.session.id).collect();
        assert_eq!(ids, vec![inside], "只有窗口内 finished 返回（to 为开区间）");
        assert!(!ids.contains(&at_to));
        assert!(!ids.contains(&before));
        assert!(!ids.contains(&after));
    }

    #[test]
    fn list_for_time_returns_running_regardless_of_window() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let running = insert_raw_session(
            &db,
            task,
            ts("2020-01-01T08:00:00Z"),
            None,
            "running",
        );
        let paused = insert_raw_session(
            &db,
            task,
            ts("2019-01-01T08:00:00Z"),
            None,
            "paused",
        );

        let rows = db
            .read(|c| list_for_time(c, ts("2026-11-20T00:00:00Z"), ts("2026-11-22T00:00:00Z")))
            .unwrap();
        let ids: Vec<SessionId> = rows.iter().map(|r| r.session.id).collect();
        assert!(ids.contains(&running), "进行中会话必须无条件返回");
        assert!(ids.contains(&paused), "非 finished 的暂停会话也必须返回");
    }

    #[test]
    fn list_for_time_fills_task_title() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        insert_raw_session(
            &db,
            task,
            ts("2026-11-20T09:00:00Z"),
            Some(ts("2026-11-20T09:10:00Z")),
            "finished",
        );

        let rows = db
            .read(|c| list_for_time(c, ts("2026-11-20T00:00:00Z"), ts("2026-11-22T00:00:00Z")))
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].task_title, "写周报", "task_title 必须取自 tasks.title");
    }

    #[test]
    fn list_for_time_orders_by_started_at_then_id() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        // 同一窗口内两条会话：第二段开始更晚，结果应按 started_at 升序返回。
        let early = insert_raw_session(
            &db,
            task,
            ts("2026-11-20T08:00:00Z"),
            Some(ts("2026-11-20T08:10:00Z")),
            "finished",
        );
        let late = insert_raw_session(
            &db,
            task,
            ts("2026-11-20T11:00:00Z"),
            Some(ts("2026-11-20T11:10:00Z")),
            "finished",
        );

        let rows = db
            .read(|c| list_for_time(c, ts("2026-11-20T00:00:00Z"), ts("2026-11-22T00:00:00Z")))
            .unwrap();
        let ids: Vec<SessionId> = rows.iter().map(|r| r.session.id).collect();
        assert_eq!(ids, vec![early, late], "按 started_at 升序");
        // 行内字段必须完整映射（explicit 列序与 row_to_session 对位）。
        assert_eq!(rows[0].session.planned_sec, 600);
        assert_eq!(rows[0].session.actual_sec, 300);
        assert_eq!(rows[0].session.state, SessionState::Finished);
        assert_eq!(rows[0].session.ended_reason, Some(EndReason::Completed));
    }

    #[test]
    fn list_for_time_caps_at_2001_rows() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db);
        let created = "2026-11-20T09:00:00.000Z";
        // 一次写事务内批量插入 2001 条窗口内 finished 会话。
        db.write_tx(move |tx| {
            for _ in 0..2001 {
                tx.execute(
                    "INSERT INTO sessions (
                        id, task_id, planned_sec, started_at, ended_at, actual_sec, state,
                        ended_reason, created_at, updated_at
                     ) VALUES (?1, ?2, 600, ?3, ?4, 300, 'finished', 'completed', ?5, ?5)",
                    params![
                        SessionId::new().to_string(),
                        task.to_string(),
                        "2026-11-20T09:00:00.000Z",
                        "2026-11-20T09:10:00.000Z",
                        created,
                    ],
                )?;
            }
            Ok(())
        })
        .unwrap();

        let rows = db
            .read(|c| list_for_time(c, ts("2026-11-20T00:00:00Z"), ts("2026-11-22T00:00:00Z")))
            .unwrap();
        assert_eq!(rows.len(), 2001, "LIMIT 2001 应返回上限 + 1，供调用方判断超限");
    }

    #[test]
    fn active_returns_none_after_finish() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let task = seed_task(&db);
        let s = new_session(task);
        let sid = s.id;
        db.write_tx(move |tx| start_in_tx(tx, &s, adhd_domain::now()).map(|_| ()))
            .unwrap();
        assert!(db.read(|c| active(c)).unwrap().is_some());
        let req = FinishSession {
            session_id: sid,
            reason: EndReason::TimeUp,
            actual_sec: 600,
            evidence_id: EvidenceId::new(),
            evidence_kind: None,
            note: None,
        };
        db.write_tx(move |tx| finish_in_tx(tx, &req, &crypto, adhd_domain::now()).map(|_| ()))
            .unwrap();
        assert!(db.read(|c| active(c)).unwrap().is_none());
    }
}

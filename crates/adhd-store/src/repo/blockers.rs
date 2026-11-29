//! blockers 仓储：卡点事件。
//!
//! 只记录「用户选择的 / 规则推断的」四类卡点之一，**没有第五个「其他」**。
//! 事件表不存用户原文，只存判定元数据。

use adhd_domain::blocker::{BlockerEvent, BlockerType, DetectSource};
use adhd_domain::ids::{BlockerEventId, TaskId};
use adhd_domain::Timestamp;
use rusqlite::{params, Connection};
use std::str::FromStr;

use super::{bool_col, ts};
use crate::codec;
use crate::error::StoreError;

/// 显式字段列表（严禁 `SELECT *`）。
const COLUMNS: &str =
    "id, task_id, blocker, detected_by, intervention_key, resolved, created_at, updated_at";

fn row_to_blocker(row: &rusqlite::Row<'_>) -> Result<BlockerEvent, StoreError> {
    Ok(BlockerEvent {
        id: BlockerEventId::from_str(&row.get::<_, String>(0)?)
            .map_err(|e| StoreError::Corrupt(format!("bad blocker id: {e}")))?,
        task_id: TaskId::from_str(&row.get::<_, String>(1)?)
            .map_err(|e| StoreError::Corrupt(format!("bad task id: {e}")))?,
        blocker: codec::blocker::from_str(&row.get::<_, String>(2)?)?,
        detected_by: codec::blocker::detect_from_str(&row.get::<_, String>(3)?)?,
        at: ts(row, 6)?,
        resolved: bool_col(row, 5)?,
    })
}

/// 新建卡点事件入参。
pub struct NewBlockerEvent<'a> {
    pub id: BlockerEventId,
    pub task_id: TaskId,
    pub blocker: BlockerType,
    pub detected_by: DetectSource,
    /// 解药模板键（≤64 字符），用于后续校准。
    pub intervention_key: Option<&'a str>,
}

/// 在事务内插入一条卡点事件。
pub fn insert_in_tx(
    tx: &rusqlite::Transaction<'_>,
    new: &NewBlockerEvent<'_>,
    now: Timestamp,
) -> Result<(), StoreError> {
    if let Some(key) = new.intervention_key {
        if key.chars().count() > 64 {
            return Err(StoreError::Invalid("intervention_key must be <= 64 chars".into()));
        }
    }
    let at = codec::fmt_ts(&now);
    tx.execute(
        "INSERT INTO blocker_events (
            id, task_id, blocker, detected_by, intervention_key, resolved, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6)",
        params![
            new.id.to_string(),
            new.task_id.to_string(),
            codec::blocker::to_str(new.blocker),
            codec::blocker::detect_to_str(new.detected_by),
            new.intervention_key,
            at,
        ],
    )?;
    Ok(())
}

/// 标记卡点已解决（用户按解药开始后调用）。
pub fn mark_resolved_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: BlockerEventId,
    now: Timestamp,
) -> Result<(), StoreError> {
    let n = tx.execute(
        "UPDATE blocker_events SET resolved = 1, updated_at = ?2 WHERE id = ?1",
        params![id.to_string(), codec::fmt_ts(&now)],
    )?;
    if n == 0 {
        return Err(StoreError::NotFound(format!("blocker event {id}")));
    }
    Ok(())
}

/// 某任务最近 N 条卡点事件（校准用，`limit <= 20`）。
pub fn recent_for_task(
    conn: &Connection,
    task_id: TaskId,
    limit: u32,
) -> Result<Vec<BlockerEvent>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM blocker_events WHERE task_id = ?1 \
         ORDER BY created_at DESC LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(
        params![task_id.to_string(), i64::from(limit.clamp(1, 20))],
        row_to_blocker,
    )?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 某卡点在指定天数内的出现次数（用于规则推荐权重）。
pub fn count_since(
    conn: &Connection,
    blocker: BlockerType,
    since: Timestamp,
) -> Result<u32, StoreError> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(1) FROM blocker_events WHERE blocker = ?1 AND created_at >= ?2",
        params![codec::blocker::to_str(blocker), codec::fmt_ts(&since)],
        |r| r.get(0),
    )?;
    Ok(u32::try_from(n).unwrap_or(0))
}

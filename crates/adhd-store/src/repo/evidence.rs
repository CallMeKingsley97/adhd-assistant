//! evidence 仓储：证据账本。
//!
//! 产品硬约束：**只存在正向事件**。表里没有 `failed` / `missed` / `streak` 任何列，
//! 本模块也不提供任何「按失败统计」的查询函数。
//! `note_enc` 为 L3 敏感字段，写入前加密、读取时解密。

use adhd_domain::evidence::{DateRange, EvidenceEvent, EvidenceKind};
use adhd_domain::ids::{EvidenceId, SessionId, TaskId};
use adhd_domain::{Date, Timestamp};
use rusqlite::{params, Connection};
use std::str::FromStr;

use super::{day_end_utc, day_start_utc, opt_text, opt_u16, ts};
use crate::codec;
use crate::crypto::aad;
use crate::error::StoreError;

/// 显式字段列表（严禁 `SELECT *`）。
const COLUMNS: &str =
    "id, kind, task_id, session_id, minutes, note_enc, occurred_at, created_at, updated_at";

/// 证据行 → 领域对象。`crypto` 为 `None` 时不解密 `note`（列表场景可省一次解密）。
fn row_to_evidence(
    row: &rusqlite::Row<'_>,
    crypto: Option<&crate::crypto::Crypto>,
) -> Result<EvidenceEvent, StoreError> {
    let id_str: String = row.get(0)?;
    let note_enc: Option<Vec<u8>> = row.get(5)?;
    let note = match (note_enc, crypto) {
        (Some(blob), Some(c)) => {
            c.decrypt_str_lossy(&blob, &aad("evidence", "note_enc", &id_str))
        }
        _ => None,
    };
    Ok(EvidenceEvent {
        id: EvidenceId::from_str(&id_str)
            .map_err(|e| StoreError::Corrupt(format!("bad evidence id: {e}")))?,
        kind: codec::evidence_kind::from_str(&row.get::<_, String>(1)?)?,
        task_id: opt_text(row, 2)?
            .map(|s| TaskId::from_str(&s))
            .transpose()
            .map_err(|e| StoreError::Corrupt(format!("bad task id: {e}")))?,
        minutes: opt_u16(row, 4)?,
        note,
        at: ts(row, 6)?,
    })
}

/// 新建证据入参。
pub struct NewEvidence<'a> {
    pub id: EvidenceId,
    pub kind: EvidenceKind,
    pub task_id: Option<TaskId>,
    pub session_id: Option<SessionId>,
    pub minutes: Option<u16>,
    pub note: Option<&'a str>,
    pub occurred_at: Timestamp,
}

/// 在事务内追加一条证据。
pub fn insert_in_tx(
    tx: &rusqlite::Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    new: &NewEvidence<'_>,
) -> Result<(), StoreError> {
    let id = new.id.to_string();
    let note_enc = match new.note {
        Some(note) => Some(crypto.encrypt_str(note, &aad("evidence", "note_enc", &id))?),
        None => None,
    };
    let at = codec::fmt_ts(&new.occurred_at);
    tx.execute(
        "INSERT INTO evidence (
            id, kind, task_id, session_id, minutes, note_enc, occurred_at, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?7)",
        params![
            id,
            codec::evidence_kind::to_str(new.kind),
            new.task_id.map(|t| t.to_string()),
            new.session_id.map(|s| s.to_string()),
            new.minutes.map(i64::from),
            note_enc,
            at,
        ],
    )?;
    Ok(())
}

/// 按日期范围查询（`occurred_at` 是写入时算好的归属时间，查询不改写）。
pub fn list_range(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    range: &DateRange,
) -> Result<Vec<EvidenceEvent>, StoreError> {
    let from = codec::fmt_ts(&day_start_utc(range.from));
    let to = codec::fmt_ts(&day_end_utc(range.to));
    let sql = format!(
        "SELECT {COLUMNS} FROM evidence WHERE occurred_at >= ?1 AND occurred_at < ?2 \
         ORDER BY occurred_at DESC, id DESC LIMIT 200"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(params![from, to], |r| row_to_evidence(r, Some(crypto)))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 导出专用：按日期范围取全部证据，不设 200 条上限。
///
/// 逐行读取后收集，导出的数据量是个人记录级别；静默截断反而会让用户
/// 以为自己完整备份了。
pub fn list_range_all(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    range: &DateRange,
) -> Result<Vec<EvidenceEvent>, StoreError> {
    let from = codec::fmt_ts(&day_start_utc(range.from));
    let to = codec::fmt_ts(&day_end_utc(range.to));
    let sql = format!(
        "SELECT {COLUMNS} FROM evidence WHERE occurred_at >= ?1 AND occurred_at < ?2 \
         ORDER BY occurred_at DESC, id DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(params![from, to], |r| row_to_evidence(r, Some(crypto)))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 单日证据（供日终回顾使用，不设 200 上限——单日事件量远小于该值，仍显式 LIMIT）。
pub fn list_day(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    date: Date,
) -> Result<Vec<EvidenceEvent>, StoreError> {
    let from = codec::fmt_ts(&day_start_utc(date));
    let to = codec::fmt_ts(&day_end_utc(date));
    let sql = format!(
        "SELECT {COLUMNS} FROM evidence WHERE occurred_at >= ?1 AND occurred_at < ?2 \
         ORDER BY occurred_at ASC, id ASC LIMIT 200"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(params![from, to], |r| row_to_evidence(r, Some(crypto)))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 取某任务最近一条证据（用于卡点复核）。
pub fn latest_for_task(
    conn: &Connection,
    task_id: TaskId,
) -> Result<Option<EvidenceEvent>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM evidence WHERE task_id = ?1 \
         ORDER BY occurred_at DESC, id DESC LIMIT 1"
    );
    match conn.query_row_and_then(&sql, params![task_id.to_string()], |r| {
        row_to_evidence(r, None)
    }) {
        Ok(ev) => Ok(Some(ev)),
        Err(crate::error::StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// 统计某日证据条数。
pub fn count_day(conn: &Connection, date: Date) -> Result<u16, StoreError> {
    let from = codec::fmt_ts(&day_start_utc(date));
    let to = codec::fmt_ts(&day_end_utc(date));
    let n: i64 = conn.query_row(
        "SELECT COUNT(1) FROM evidence WHERE occurred_at >= ?1 AND occurred_at < ?2",
        params![from, to],
        |r| r.get(0),
    )?;
    Ok(u16::try_from(n).unwrap_or(u16::MAX))
}

/// 统计某日总分钟数。
pub fn total_minutes(conn: &Connection, date: Date) -> Result<u16, StoreError> {
    let from = codec::fmt_ts(&day_start_utc(date));
    let to = codec::fmt_ts(&day_end_utc(date));
    let n: i64 = conn.query_row(
        "SELECT COALESCE(SUM(minutes), 0) FROM evidence \
         WHERE occurred_at >= ?1 AND occurred_at < ?2",
        params![from, to],
        |r| r.get(0),
    )?;
    Ok(u16::try_from(n).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_has_no_select_star() {
        assert!(!COLUMNS.contains('*'), "禁止 SELECT *");
        assert!(COLUMNS.contains("note_enc"));
    }
}

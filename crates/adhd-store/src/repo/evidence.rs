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

use super::{local_date_range_utc, opt_text, opt_u16, ts};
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

/// 按本地日期闭区间查询；时间戳保持真实 UTC，只转换查询边界。
pub fn list_range(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    range: &DateRange,
) -> Result<Vec<EvidenceEvent>, StoreError> {
    let (from, to) = local_range_strings(range.from, range.to)?;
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
    let (from, to) = local_range_strings(range.from, range.to)?;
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

/// 全部导出专用：不按日期或条数截断，保持真实时间戳和稳定顺序。
pub fn list_all(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
) -> Result<Vec<EvidenceEvent>, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM evidence ORDER BY occurred_at DESC, id DESC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then([], |row| row_to_evidence(row, Some(crypto)))?;
    rows.collect()
}

/// 单日证据（供日终回顾使用，不设 200 上限——单日事件量远小于该值，仍显式 LIMIT）。
pub fn list_day(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    date: Date,
) -> Result<Vec<EvidenceEvent>, StoreError> {
    let (from, to) = local_range_strings(date, date)?;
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
    let (from, to) = local_range_strings(date, date)?;
    let n: i64 = conn.query_row(
        "SELECT COUNT(1) FROM evidence WHERE occurred_at >= ?1 AND occurred_at < ?2",
        params![from, to],
        |r| r.get(0),
    )?;
    Ok(u16::try_from(n).unwrap_or(u16::MAX))
}

/// 统计某日总分钟数。
pub fn total_minutes(conn: &Connection, date: Date) -> Result<u16, StoreError> {
    let (from, to) = local_range_strings(date, date)?;
    let n: i64 = conn.query_row(
        "SELECT COALESCE(SUM(minutes), 0) FROM evidence \
         WHERE occurred_at >= ?1 AND occurred_at < ?2",
        params![from, to],
        |r| r.get(0),
    )?;
    Ok(u16::try_from(n).unwrap_or(u16::MAX))
}

fn local_range_strings(from: Date, to: Date) -> Result<(String, String), StoreError> {
    let (start, end) = local_date_range_utc(from, to)?;
    Ok((codec::fmt_ts(&start), codec::fmt_ts(&end)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    fn assert_local_queries(date: Date) {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let (start, end) = local_date_range_utc(date, date).unwrap();
        let stamps = [
            (start - chrono::Duration::milliseconds(1), 99),
            (start, 2),
            (start + chrono::Duration::hours(1), 3),
            (end - chrono::Duration::milliseconds(1), 5),
            (end, 77),
        ];
        db.write_tx({
            let crypto = crypto.clone();
            move |tx| {
                for (occurred_at, minutes) in stamps {
                    insert_in_tx(tx, &crypto, &NewEvidence {
                        id: EvidenceId::new(),
                        kind: EvidenceKind::PartialProgress,
                        task_id: None,
                        session_id: None,
                        minutes: Some(minutes),
                        note: None,
                        occurred_at,
                    })?;
                }
                Ok(())
            }
        }).unwrap();
        let expected = vec![start, start + chrono::Duration::hours(1), end - chrono::Duration::milliseconds(1)];
        let day = db.read({
            let crypto = crypto.clone();
            move |conn| list_day(conn, &crypto, date)
        }).unwrap();
        assert_eq!(day.iter().map(|event| event.at).collect::<Vec<_>>(), expected);
        assert_eq!(db.read(|conn| count_day(conn, date)).unwrap(), 3);
        assert_eq!(db.read(|conn| total_minutes(conn, date)).unwrap(), 10);
        for all in [false, true] {
            let listed = db.read({
                let crypto = crypto.clone();
                move |conn| {
                    let range = DateRange { from: date, to: date };
                    if all { list_range_all(conn, &crypto, &range) } else { list_range(conn, &crypto, &range) }
                }
            }).unwrap();
            assert_eq!(listed.iter().map(|event| event.at).collect::<Vec<_>>(), expected.iter().rev().copied().collect::<Vec<_>>());
        }
        let adjacent = db.read(move |conn| list_day(conn, &crypto, date.succ_opt().unwrap())).unwrap();
        assert_eq!(adjacent.len(), 1, "右边界必须归入下一本地日");
        assert_eq!(adjacent[0].at, end, "读取不可改写真实事件时间");
    }

    #[test]
    fn local_date_queries_agree_on_half_open_boundaries() {
        assert_local_queries(Date::from_ymd_opt(2026, 12, 4).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn local_date_queries_cover_real_dst_in_isolated_processes() {
        for (zone, date) in [
            ("Asia/Shanghai", "2026-12-04"),
            ("America/Los_Angeles", "2026-12-04"),
            ("America/New_York", "2026-03-08"),
            ("America/New_York", "2026-11-01"),
            ("America/Sao_Paulo", "2018-11-04"),
        ] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "repo::evidence::tests::local_date_queries_timezone_probe", "--nocapture"])
                .env("TZ", zone)
                .env("ADHD_EVIDENCE_DATE_PROBE", date)
                .output().expect("运行隔离时区仓储回归");
            assert!(output.status.success(), "{zone}/{date}: {}{}",
                String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
    }

    #[cfg(unix)]
    #[test]
    fn local_date_queries_timezone_probe() {
        if let Ok(raw) = std::env::var("ADHD_EVIDENCE_DATE_PROBE") {
            assert_local_queries(codec::parse_date(&raw).unwrap());
        }
    }

    #[test]
    fn columns_has_no_select_star() {
        assert!(!COLUMNS.contains('*'), "禁止 SELECT *");
        assert!(COLUMNS.contains("note_enc"));
    }

    #[test]
    fn list_all_includes_every_date_without_limit_and_keeps_stable_order() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        assert!(db.read(|conn| list_all(conn, &crypto)).unwrap().is_empty());
        let today = codec::parse_date("2026-12-04").unwrap();
        let (start, _) = local_date_range_utc(today, today).unwrap();
        let mut expected: Vec<_> = (0..205).map(|index| {
            let at = match index {
                0 => start - chrono::Duration::days(800),
                204 => start + chrono::Duration::days(500),
                _ => start + chrono::Duration::hours(1),
            };
            (EvidenceId::new(), at)
        }).collect();
        let inserted = expected.clone();
        db.write_tx({
            let crypto = crypto.clone();
            move |tx| {
                for (id, occurred_at) in inserted {
                    insert_in_tx(tx, &crypto, &NewEvidence {
                        id, kind: EvidenceKind::PartialProgress, task_id: None,
                        session_id: None, minutes: Some(1), note: Some("隔离备注"), occurred_at,
                    })?;
                }
                Ok(())
            }
        }).unwrap();
        expected.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| right.0.to_string().cmp(&left.0.to_string())));
        let rows = db.read(|conn| list_all(conn, &crypto)).unwrap();
        assert_eq!(rows.len(), 205);
        assert_eq!(rows.iter().map(|event| (event.id, event.at)).collect::<Vec<_>>(), expected,
            "跨全部日期导出，同时间戳按id稳定排序，不重写时间");
        assert!(rows.iter().all(|event| event.note.as_deref() == Some("隔离备注")));
        let range = DateRange { from: today, to: today };
        assert_eq!(db.read(|conn| list_range(conn, &crypto, &range)).unwrap().len(), 200,
            "普通账本查询仍保留本地日期范围和200条上限");
        assert_eq!(db.read(|conn| list_range_all(conn, &crypto, &range)).unwrap().len(), 203,
            "有范围的全量查询仍只返回指定日期");
    }
}

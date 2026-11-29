//! tasks 仓储。
//!
//! 全部 SQL 参数化、显式列字段、列表 `LIMIT` 上限 200 且支持 `(created_at,id)` 游标。
//! `raw_input_enc` 为 L3 敏感字段，写入前 AES-256-GCM 加密，读取时按需解密。

use adhd_domain::ids::TaskId;
use adhd_domain::task::{
    validate_title, CaptureSource, Granularity, InferenceMode, Task, TaskFilter, TaskPatch,
    TaskStatus,
};
use adhd_domain::Timestamp;
use rusqlite::types::Value;
use rusqlite::{params, Connection, OptionalExtension};
use std::str::FromStr;

use super::{limit_value, make_cursor, opt_text, opt_ts, opt_u16, ts, OptionalStore};
use crate::codec;
use crate::crypto::aad;
use crate::error::StoreError;

/// 显式字段列表（严禁 `SELECT *`）。
const COLUMNS: &str = "id, title, status, source, locale, granularity, est_min, inference, \
                       created_at, updated_at, archived_at";

fn row_to_task(row: &rusqlite::Row<'_>) -> Result<Task, StoreError> {
    Ok(Task {
        id: TaskId::from_str(&row.get::<_, String>(0)?)
            .map_err(|e| StoreError::Corrupt(format!("bad task id: {e}")))?,
        title: row.get(1)?,
        status: codec::task_status::from_str(&row.get::<_, String>(2)?)?,
        source: codec::capture_source::from_str(&row.get::<_, String>(3)?)?,
        locale: row.get(4)?,
        granularity: opt_text(row, 5)?
            .map(|s| codec::granularity::from_str(&s))
            .transpose()?,
        est_min: opt_u16(row, 6)?,
        inference: opt_text(row, 7)?
            .map(|s| codec::inference::from_str(&s))
            .transpose()?,
        created_at: ts(row, 8)?,
        updated_at: ts(row, 9)?,
        archived_at: opt_ts(row, 10)?,
    })
}

/// 新建任务的入参。`raw_input` 为原文（L3），落库前加密。
pub struct NewTask<'a> {
    pub id: TaskId,
    pub title: &'a str,
    pub raw_input: Option<&'a str>,
    pub status: TaskStatus,
    pub source: CaptureSource,
    pub locale: &'a str,
    pub granularity: Option<Granularity>,
    pub est_min: Option<u16>,
    pub inference: Option<InferenceMode>,
    pub created_at: Timestamp,
}

impl NewTask<'_> {
    /// 标题与长度校验（DB CHECK 之外的前置校验，返回 E001）。
    pub fn validate(&self) -> Result<(), StoreError> {
        validate_title(self.title)?;
        if self.locale.chars().count() > 16 {
            return Err(StoreError::Invalid("locale must be <= 16 chars".into()));
        }
        if let Some(est_min) = self.est_min {
            if est_min == 0 || est_min > 480 {
                return Err(StoreError::Invalid("est_min must be 1..=480".into()));
            }
        }
        Ok(())
    }
}

/// 在指定事务内插入任务。加密异常返回 E005。
pub fn insert_in_tx(
    tx: &rusqlite::Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    new: &NewTask<'_>,
) -> Result<(), StoreError> {
    new.validate()?;
    let id = new.id.to_string();
    let raw_enc = match new.raw_input {
        Some(raw) => Some(crypto.encrypt_str(raw, &aad("tasks", "raw_input_enc", &id))?),
        None => None,
    };
    let created = codec::fmt_ts(&new.created_at);
    tx.execute(
        "INSERT INTO tasks (
            id, title, raw_input_enc, status, source, locale, granularity, est_min, inference,
            created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
        params![
            id,
            new.title.trim(),
            raw_enc,
            codec::task_status::to_str(new.status),
            codec::capture_source::to_str(new.source),
            new.locale,
            new.granularity.map(codec::granularity::to_str),
            new.est_min.map(i64::from),
            new.inference.map(codec::inference::to_str),
            created,
        ],
    )?;
    Ok(())
}

/// 读取单个任务。
pub fn get(conn: &Connection, id: TaskId) -> Result<Task, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM tasks WHERE id = ?1");
    conn.query_row_and_then(&sql, params![id.to_string()], row_to_task)
        .optional_row()?
        .ok_or_else(|| StoreError::NotFound(format!("task {id}")))
}

/// 读取任务原文（解密）；无原文返回 `None`。
pub fn get_raw_input(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    id: TaskId,
) -> Result<Option<String>, StoreError> {
    let raw: Option<Vec<u8>> = conn
        .query_row(
            "SELECT raw_input_enc FROM tasks WHERE id = ?1",
            params![id.to_string()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("task {id}")))?;
    match raw {
        Some(ct) => Ok(Some(
            crypto.decrypt_str(&ct, &aad("tasks", "raw_input_enc", &id.to_string()))?,
        )),
        None => Ok(None),
    }
}

/// 列表查询。`status` / `date` / 游标均可选；固定 `LIMIT <=200`。
pub fn list(conn: &Connection, filter: &TaskFilter) -> Result<Vec<Task>, StoreError> {
    let limit = limit_value(filter.limit);
    let mut sql = format!("SELECT {COLUMNS} FROM tasks WHERE 1 = 1");
    let mut args: Vec<Value> = Vec::new();

    if let Some(status) = filter.status {
        sql.push_str(" AND status = ?");
        args.push(Value::Text(codec::task_status::to_str(status).to_string()));
    }
    if let Some(date) = filter.date {
        // created_at 存的是 RFC3339 UTC，按 UTC 日窗口过滤（日期归属在写入时已确定）。
        sql.push_str(" AND created_at >= ? AND created_at < ?");
        args.push(Value::Text(codec::fmt_ts(&super::day_start_utc(date))));
        args.push(Value::Text(codec::fmt_ts(&super::day_end_utc(date))));
    }
    if let Some(cursor) = &filter.cursor {
        let c = super::parse_cursor(cursor)?;
        sql.push_str(" AND (created_at < ? OR (created_at = ? AND id < ?))");
        args.push(Value::Text(c.at.clone()));
        args.push(Value::Text(c.at));
        args.push(Value::Text(c.id));
    }
    sql.push_str(" ORDER BY created_at DESC, id DESC LIMIT ?");
    args.push(Value::Integer(limit));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(rusqlite::params_from_iter(args.iter()), row_to_task)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 列出全部任务（**仅供数据导出**）。
///
/// 导出是用户的隐私承诺：静默截断到 200 条会让用户以为备份完整。
pub fn list_all(conn: &Connection) -> Result<Vec<Task>, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM tasks ORDER BY created_at DESC, id DESC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then([], row_to_task)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 列表的下一页游标。
pub fn next_cursor(items: &[Task]) -> Option<String> {
    items
        .last()
        .map(|t| make_cursor(&t.created_at, &t.id.to_string()))
}

/// 部分更新。`status` 变更由 domain 状态机校验合法迁移。
pub fn update_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: TaskId,
    patch: &TaskPatch,
    now: Timestamp,
) -> Result<Task, StoreError> {
    let current = get(tx, id)?;
    let mut next = current.clone();
    if let Some(title) = &patch.title {
        validate_title(title)?;
        next.title = title.trim().to_string();
    }
    if let Some(est_min) = patch.est_min {
        if est_min == 0 || est_min > 480 {
            return Err(StoreError::Invalid("est_min must be 1..=480".into()));
        }
        next.est_min = Some(est_min);
    }
    if let Some(status) = patch.status {
        next.status = current.status.transition_to(status)?;
    }
    next.updated_at = now;
    if next.status == TaskStatus::Archived && next.archived_at.is_none() {
        next.archived_at = Some(now);
    }

    tx.execute(
        "UPDATE tasks SET title = ?2, status = ?3, est_min = ?4, updated_at = ?5, archived_at = ?6
         WHERE id = ?1",
        params![
            id.to_string(),
            next.title,
            codec::task_status::to_str(next.status),
            next.est_min.map(i64::from),
            codec::fmt_ts(&next.updated_at),
            next.archived_at.map(|t| codec::fmt_ts(&t)),
        ],
    )?;
    Ok(next)
}

/// 仅更新 `updated_at`（会话结束等场景）。
pub fn touch_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: TaskId,
    now: Timestamp,
) -> Result<(), StoreError> {
    let changed = tx.execute(
        "UPDATE tasks SET updated_at = ?2 WHERE id = ?1",
        params![id.to_string(), codec::fmt_ts(&now)],
    )?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("task {id}")));
    }
    Ok(())
}

/// 软归档。
pub fn archive_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: TaskId,
    now: Timestamp,
) -> Result<(), StoreError> {
    let changed = tx.execute(
        "UPDATE tasks SET status = 'archived', archived_at = ?2, updated_at = ?2 WHERE id = ?1",
        params![id.to_string(), codec::fmt_ts(&now)],
    )?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("task {id}")));
    }
    Ok(())
}

/// 删除任务（steps / sessions 由外键级联）。
pub fn delete_in_tx(tx: &rusqlite::Transaction<'_>, id: TaskId) -> Result<(), StoreError> {
    let changed = tx.execute("DELETE FROM tasks WHERE id = ?1", params![id.to_string()])?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("task {id}")));
    }
    Ok(())
}

/// 任务总数（测试与统计用）。
pub fn count(conn: &Connection) -> Result<i64, StoreError> {
    Ok(conn.query_row("SELECT count(1) FROM tasks", [], |r| r.get(0))?)
}

/// 统计处于任一所给状态的任务数（悬浮条「今天还剩几件」用）。
///
/// 状态值是代码常量而非用户输入，占位符数量由调用方传入的切片长度决定，
/// 值仍逐个绑定，不做字符串拼接。
pub fn count_by_statuses(conn: &Connection, statuses: &[TaskStatus]) -> Result<u32, StoreError> {
    if statuses.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; statuses.len()].join(",");
    let sql = format!("SELECT count(1) FROM tasks WHERE status IN ({placeholders})");
    let args = statuses.iter().map(|s| codec::task_status::to_str(*s));
    let n: i64 = conn.query_row(&sql, rusqlite::params_from_iter(args), |r| r.get(0))?;
    Ok(n.clamp(0, u32::MAX as i64) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    fn new_task<'a>(id: TaskId, title: &'a str, raw: Option<&'a str>) -> NewTask<'a> {
        NewTask {
            id,
            title,
            raw_input: raw,
            status: TaskStatus::Captured,
            source: CaptureSource::Hotkey,
            locale: "zh-CN",
            granularity: None,
            est_min: None,
            inference: None,
            created_at: adhd_domain::now(),
        }
    }

    #[test]
    fn count_by_statuses_counts_only_requested() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        for (i, status) in [
            TaskStatus::Ready,
            TaskStatus::Ready,
            TaskStatus::Scheduled,
            TaskStatus::Done,
        ]
        .into_iter()
        .enumerate()
        {
            let title = format!("t{i}");
            let crypto = crypto.clone();
            db.write_tx(move |tx| {
                let mut task = new_task(TaskId::new(), &title, None);
                task.status = status;
                insert_in_tx(tx, &crypto, &task)
            })
            .unwrap();
        }
        assert_eq!(
            db.read(|c| count_by_statuses(c, &[TaskStatus::Ready, TaskStatus::Scheduled]))
                .unwrap(),
            3
        );
        assert_eq!(
            db.read(|c| count_by_statuses(c, &[])).unwrap(),
            0,
            "空状态列表不应拼出非法 SQL"
        );
    }

    #[test]
    fn insert_get_roundtrip_with_encrypted_raw() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let id = TaskId::new();
        let raw = "我今天焦虑得不行，写周报";
        db.write_tx({
            let crypto = crypto.clone();
            move |tx| insert_in_tx(tx, &crypto, &new_task(id, "写周报", Some(raw)))
        })
        .unwrap();

        let task = db.read(|c| get(c, id)).unwrap();
        assert_eq!(task.title, "写周报");
        assert_eq!(task.status, TaskStatus::Captured);

        let decrypted = db.read(|c| get_raw_input(c, &crypto, id)).unwrap();
        assert_eq!(decrypted.as_deref(), Some(raw));

        let blob: Vec<u8> = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT raw_input_enc FROM tasks WHERE id = ?1",
                    params![id.to_string()],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_ne!(blob, raw.as_bytes(), "raw_input_enc 必须是密文");
    }

    #[test]
    fn list_respects_limit_and_cursor() {
        let f = fixture();
        let db = f.db();
        for _ in 0..5 {
            let id = TaskId::new();
            let crypto = f.crypto();
            db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "任务", None)))
                .unwrap();
        }
        let filter = TaskFilter {
            limit: Some(2),
            ..Default::default()
        };
        let page1 = db.read(|c| list(c, &filter)).unwrap();
        assert_eq!(page1.len(), 2);
        let cursor = next_cursor(&page1).unwrap();
        let filter2 = TaskFilter {
            limit: Some(2),
            cursor: Some(cursor),
            ..Default::default()
        };
        let page2 = db.read(|c| list(c, &filter2)).unwrap();
        assert_eq!(page2.len(), 2);
        assert!(page1.iter().all(|a| page2.iter().all(|b| a.id != b.id)));
    }

    #[test]
    fn list_is_capped_at_200() {
        let f = fixture();
        let db = f.db();
        for _ in 0..210 {
            let id = TaskId::new();
            let crypto = f.crypto();
            db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "批量", None)))
                .unwrap();
        }
        let filter = TaskFilter {
            limit: Some(9999),
            ..Default::default()
        };
        assert_eq!(db.read(|c| list(c, &filter)).unwrap().len(), 200);
    }

    #[test]
    fn invalid_cursor_is_rejected() {
        let f = fixture();
        let filter = TaskFilter {
            cursor: Some("garbage".into()),
            ..Default::default()
        };
        let err = f.db().read(|c| list(c, &filter)).unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E001);
    }

    #[test]
    fn update_validates_transition() {
        let f = fixture();
        let db = f.db();
        let id = TaskId::new();
        let crypto = f.crypto();
        db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "任务", None)))
            .unwrap();
        let err = db
            .write_tx(move |tx| {
                update_in_tx(
                    tx,
                    id,
                    &TaskPatch {
                        status: Some(TaskStatus::Done),
                        ..Default::default()
                    },
                    adhd_domain::now(),
                )
                .map(|_| ())
            })
            .unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E003);
    }

    #[test]
    fn valid_transition_is_persisted() {
        let f = fixture();
        let db = f.db();
        let id = TaskId::new();
        let crypto = f.crypto();
        db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "任务", None)))
            .unwrap();
        let updated = db
            .write_tx_ret(move |tx| {
                update_in_tx(
                    tx,
                    id,
                    &TaskPatch {
                        title: Some("新标题".into()),
                        status: Some(TaskStatus::Ready),
                        est_min: Some(15),
                        ..Default::default()
                    },
                    adhd_domain::now(),
                )
            })
            .unwrap();
        assert_eq!(updated.title, "新标题");
        assert_eq!(updated.status, TaskStatus::Ready);
        assert_eq!(updated.est_min, Some(15));
    }

    #[test]
    fn filter_by_status_works() {
        let f = fixture();
        let filter = TaskFilter {
            status: Some(TaskStatus::Captured),
            ..Default::default()
        };
        assert!(f.db().read(|c| list(c, &filter)).unwrap().is_empty());
    }

    #[test]
    fn delete_removes_row() {
        let f = fixture();
        let db = f.db();
        let id = TaskId::new();
        let crypto = f.crypto();
        db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "任务", None)))
            .unwrap();
        db.write_tx(move |tx| delete_in_tx(tx, id)).unwrap();
        let err = db.read(|c| get(c, id)).unwrap_err();
        assert!(matches!(err, StoreError::NotFound(_)));
    }

    #[test]
    fn archive_sets_archived_at() {
        let f = fixture();
        let db = f.db();
        let id = TaskId::new();
        let crypto = f.crypto();
        db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "任务", None)))
            .unwrap();
        db.write_tx(move |tx| archive_in_tx(tx, id, adhd_domain::now()))
            .unwrap();
        let task = db.read(|c| get(c, id)).unwrap();
        assert_eq!(task.status, TaskStatus::Archived);
        assert!(task.archived_at.is_some());
    }

    #[test]
    fn touch_updates_timestamp_only() {
        let f = fixture();
        let db = f.db();
        let id = TaskId::new();
        let crypto = f.crypto();
        db.write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "任务", None)))
            .unwrap();
        let before = db.read(|c| get(c, id)).unwrap().updated_at;
        let later = adhd_domain::now() + chrono::Duration::seconds(10);
        db.write_tx(move |tx| touch_in_tx(tx, id, later)).unwrap();
        let after = db.read(|c| get(c, id)).unwrap().updated_at;
        assert!(after > before);
        assert_eq!(after, codec::truncate_ms(later));
    }

    #[test]
    fn missing_task_returns_e002() {
        let f = fixture();
        let err = f.db().read(|c| get(c, TaskId::new())).unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E002);
    }

    #[test]
    fn empty_title_is_rejected() {
        let f = fixture();
        let id = TaskId::new();
        let crypto = f.crypto();
        let err = f
            .db()
            .write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "   ", None)))
            .unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E001);
    }

    #[test]
    fn duplicate_id_does_not_partially_write() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        let id = TaskId::new();
        db.write_tx({
            let crypto = crypto.clone();
            move |tx| insert_in_tx(tx, &crypto, &new_task(id, "第一次", None))
        })
        .unwrap();
        let err = db
            .write_tx(move |tx| insert_in_tx(tx, &crypto, &new_task(id, "第二次", None)))
            .unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E004);
        assert_eq!(db.read(|c| count(c)).unwrap(), 1);
        assert_eq!(db.read(|c| get(c, id)).unwrap().title, "第一次");
    }
}
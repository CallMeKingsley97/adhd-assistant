//! steps 仓储。
//!
//! 应用一次拆解时用「校验 → 删旧 → 批量插新」在同一事务内完成，
//! 避免出现「旧步骤已删、新步骤只插了一半」的中间态。

use adhd_domain::ids::{StepId, TaskId};
use adhd_domain::task::Step;
use adhd_domain::Timestamp;
use rusqlite::{params, Connection};

use super::OptionalStore;
use std::str::FromStr;

use super::{opt_text, opt_ts, u16_col};
use crate::codec;
use crate::error::StoreError;

/// 显式字段列表（严禁 `SELECT *`）。
const COLUMNS: &str = "id, task_id, seq, action, done_when, est_min, kind, hint, completed_at";

/// 单任务步骤上限（与 DDL 的 `seq BETWEEN 0 AND 63` 对齐）。
pub const MAX_STEPS: usize = 64;

fn row_to_step(row: &rusqlite::Row<'_>) -> Result<Step, StoreError> {
    Ok(Step {
        id: StepId::from_str(&row.get::<_, String>(0)?)
            .map_err(|e| StoreError::Corrupt(format!("bad step id: {e}")))?,
        task_id: TaskId::from_str(&row.get::<_, String>(1)?)
            .map_err(|e| StoreError::Corrupt(format!("bad task id: {e}")))?,
        seq: u16_col(row, 2)?,
        action: row.get(3)?,
        done_when: opt_text(row, 4)?,
        est_min: u16_col(row, 5)?,
        kind: codec::step_kind::from_str(&row.get::<_, String>(6)?)?,
        hint: opt_text(row, 7)?,
        completed_at: opt_ts(row, 8)?,
    })
}

fn validate_step(step: &Step) -> Result<(), StoreError> {
    let action_len = step.action.trim().chars().count();
    if action_len == 0 || action_len > adhd_domain::task::ACTION_MAX {
        return Err(StoreError::Invalid(format!(
            "step action must be 1..={} chars, got {action_len}",
            adhd_domain::task::ACTION_MAX
        )));
    }
    if let Some(done_when) = &step.done_when {
        if done_when.chars().count() > adhd_domain::task::DONE_WHEN_MAX {
            return Err(StoreError::Invalid(format!(
                "done_when must be <= {} chars",
                adhd_domain::task::DONE_WHEN_MAX
            )));
        }
    }
    if !Step::EST_MIN_TIERS.contains(&step.est_min) {
        return Err(StoreError::Invalid(format!(
            "est_min {} is not an allowed tier",
            step.est_min
        )));
    }
    if step.seq as usize >= MAX_STEPS {
        return Err(StoreError::Invalid("step seq out of range".into()));
    }
    Ok(())
}

const INSERT_SQL: &str = "INSERT INTO steps (
        id, task_id, seq, action, done_when, est_min, kind, hint, completed_at, created_at, updated_at
     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)";

fn insert_with(
    stmt: &mut rusqlite::Statement<'_>,
    step: &Step,
    now: Timestamp,
) -> Result<(), StoreError> {
    stmt.execute(params![
        step.id.to_string(),
        step.task_id.to_string(),
        i64::from(step.seq),
        step.action.trim(),
        step.done_when.as_deref(),
        i64::from(step.est_min),
        codec::step_kind::to_str(step.kind),
        step.hint.as_deref(),
        step.completed_at.as_ref().map(codec::fmt_ts),
        codec::fmt_ts(&now),
    ])?;
    Ok(())
}

/// 列出全部步骤（**仅供数据导出**，按任务与 seq 排序）。
pub fn list_all(conn: &Connection) -> Result<Vec<Step>, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM steps ORDER BY task_id, seq");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then([], row_to_step)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 列出某任务的全部步骤（按 seq 升序）。
pub fn list_by_task(conn: &Connection, task_id: TaskId) -> Result<Vec<Step>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM steps WHERE task_id = ?1 ORDER BY seq ASC LIMIT {MAX_STEPS}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(params![task_id.to_string()], row_to_step)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 批量加载多个任务的步骤，按 `task_id` 分组。
///
/// `task_list` 需要给每个任务附带 `steps`（前端靠它恢复「下一步」）。
/// 逐任务查询会退化成 N+1，这里一次 `IN (...)` 取完再分组。
pub fn list_by_tasks(
    conn: &Connection,
    task_ids: &[TaskId],
) -> Result<std::collections::HashMap<TaskId, Vec<Step>>, StoreError> {
    let mut grouped: std::collections::HashMap<TaskId, Vec<Step>> =
        std::collections::HashMap::with_capacity(task_ids.len());
    if task_ids.is_empty() {
        return Ok(grouped);
    }

    // 占位符数量来自调用方传入的 id 列表长度，值仍走参数绑定。
    let placeholders = vec!["?"; task_ids.len()].join(",");
    let sql = format!(
        "SELECT {COLUMNS} FROM steps WHERE task_id IN ({placeholders}) \
         ORDER BY task_id, seq ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let args = task_ids.iter().map(|id| id.to_string());
    let rows = stmt.query_and_then(rusqlite::params_from_iter(args), row_to_step)?;
    for row in rows {
        let step = row?;
        grouped.entry(step.task_id).or_default().push(step);
    }
    Ok(grouped)
}

/// 仅未完成步骤（`idx_steps_task_open` 覆盖）。
pub fn list_open_by_task(conn: &Connection, task_id: TaskId) -> Result<Vec<Step>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM steps WHERE task_id = ?1 AND completed_at IS NULL \
         ORDER BY seq ASC LIMIT {MAX_STEPS}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(params![task_id.to_string()], row_to_step)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 读取单个步骤。
pub fn get(conn: &Connection, id: StepId) -> Result<Step, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM steps WHERE id = ?1");
    conn.query_row_and_then(&sql, params![id.to_string()], row_to_step)
        .optional_row()?
        .ok_or_else(|| StoreError::NotFound(format!("step {id}")))
}

/// 用一批新步骤整体替换任务的旧步骤（同事务）。任务不存在返回 E002。
pub fn replace_for_task_in_tx(
    tx: &rusqlite::Transaction<'_>,
    task_id: TaskId,
    steps: &[Step],
    now: Timestamp,
) -> Result<usize, StoreError> {
    let exists: i64 = tx.query_row(
        "SELECT count(1) FROM tasks WHERE id = ?1",
        params![task_id.to_string()],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Err(StoreError::NotFound(format!("task {task_id}")));
    }
    // 先全部校验，任何一步非法都不改动旧数据。
    for step in steps {
        validate_step(step)?;
        if step.task_id != task_id {
            return Err(StoreError::Invalid(
                "step.task_id must match the target task".into(),
            ));
        }
    }

    tx.execute(
        "DELETE FROM steps WHERE task_id = ?1",
        params![task_id.to_string()],
    )?;
    {
        let mut stmt = tx.prepare(INSERT_SQL)?;
        for step in steps {
            insert_with(&mut stmt, step, now)?;
        }
    }
    Ok(steps.len())
}

/// 新建单步（捕获后规则先返回一步、AI 再补齐时使用）。
pub fn insert_in_tx(
    tx: &rusqlite::Transaction<'_>,
    step: &Step,
    now: Timestamp,
) -> Result<(), StoreError> {
    validate_step(step)?;
    let mut stmt = tx.prepare(INSERT_SQL)?;
    insert_with(&mut stmt, step, now)
}

/// 标记单步完成（幂等：已完成的步骤不改 `completed_at`）。
pub fn complete_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: StepId,
    now: Timestamp,
) -> Result<Step, StoreError> {
    let changed = tx.execute(
        "UPDATE steps SET completed_at = COALESCE(completed_at, ?2), updated_at = ?2 WHERE id = ?1",
        params![id.to_string(), codec::fmt_ts(&now)],
    )?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("step {id}")));
    }
    get(tx, id)
}

/// 首次完成时间（用于「最小一件」与进度展示）。
pub fn first_completed_at(
    conn: &Connection,
    task_id: TaskId,
) -> Result<Option<Timestamp>, StoreError> {
    let raw: Option<String> = conn.query_row(
        "SELECT min(completed_at) FROM steps WHERE task_id = ?1 AND completed_at IS NOT NULL",
        params![task_id.to_string()],
        |r| r.get(0),
    )?;
    raw.map(|s| codec::parse_ts(&s)).transpose()
}

/// 删除任务的全部步骤（供任务删除/重建流程使用）。
pub fn delete_by_task_in_tx(
    tx: &rusqlite::Transaction<'_>,
    task_id: TaskId,
) -> Result<usize, StoreError> {
    Ok(tx.execute(
        "DELETE FROM steps WHERE task_id = ?1",
        params![task_id.to_string()],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use adhd_domain::task::StepKind;
    use crate::test_support::fixture;

    fn step(task: TaskId, seq: u16, action: &str) -> Step {
        Step {
            id: StepId::new(),
            task_id: task,
            seq,
            action: action.into(),
            done_when: Some("做完了".into()),
            est_min: 10,
            kind: StepKind::Physical,
            hint: None,
            completed_at: None,
        }
    }

    fn seed_task(db: &crate::actor::DbClient, task: TaskId) {
        db.write_tx(move |tx| {
            tx.execute(
                "INSERT INTO tasks (id,title,status,source,locale,created_at,updated_at)
                 VALUES (?1,'任务','ready','manual','zh-CN','2026-11-29T00:00:00Z','2026-11-29T00:00:00Z')",
                params![task.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn replace_keeps_only_latest_steps() {
        let f = fixture();
        let db = f.db();
        let task = TaskId::new();
        seed_task(&db, task);

        let first = vec![step(task, 0, "打开文档"), step(task, 1, "写标题")];
        db.write_tx(move |tx| {
            replace_for_task_in_tx(tx, task, &first, adhd_domain::now()).map(|_| ())
        })
        .unwrap();

        let second = vec![step(task, 0, "只写一行")];
        db.write_tx(move |tx| {
            replace_for_task_in_tx(tx, task, &second, adhd_domain::now()).map(|_| ())
        })
        .unwrap();

        let steps = db.read(|c| list_by_task(c, task)).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].action, "只写一行");
    }

    #[test]
    fn invalid_tier_is_rejected_without_touching_data() {
        let f = fixture();
        let db = f.db();
        let task = TaskId::new();
        seed_task(&db, task);

        let good = vec![step(task, 0, "打开文档")];
        db.write_tx(move |tx| {
            replace_for_task_in_tx(tx, task, &good, adhd_domain::now()).map(|_| ())
        })
        .unwrap();

        let mut bad = step(task, 0, "动作");
        bad.est_min = 7;
        let err = db
            .write_tx(move |tx| {
                replace_for_task_in_tx(tx, task, &[bad], adhd_domain::now()).map(|_| ())
            })
            .unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E001);
        let steps = db.read(|c| list_by_task(c, task)).unwrap();
        assert_eq!(steps.len(), 1, "非法批次不得删除旧步骤");
        assert_eq!(steps[0].action, "打开文档");
    }

    #[test]
    fn complete_is_idempotent() {
        let f = fixture();
        let db = f.db();
        let task = TaskId::new();
        seed_task(&db, task);
        let s = step(task, 0, "动作");
        let sid = s.id;
        db.write_tx(move |tx| insert_in_tx(tx, &s, adhd_domain::now()))
            .unwrap();

        db.write_tx(move |tx| complete_in_tx(tx, sid, adhd_domain::now()).map(|_| ()))
            .unwrap();
        let a = db.read(|c| get(c, sid)).unwrap().completed_at;
        assert!(a.is_some());

        db.write_tx(move |tx| complete_in_tx(tx, sid, adhd_domain::now()).map(|_| ()))
            .unwrap();
        let b = db.read(|c| get(c, sid)).unwrap().completed_at;
        assert_eq!(a, b, "重复完成不得改写 completed_at");
    }

    #[test]
    fn replace_on_missing_task_returns_e002() {
        let f = fixture();
        let db = f.db();
        let task = TaskId::new();
        let err = db
            .write_tx(move |tx| {
                replace_for_task_in_tx(tx, task, &[], adhd_domain::now()).map(|_| ())
            })
            .unwrap_err();
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E002);
    }

    #[test]
    fn open_steps_exclude_completed() {
        let f = fixture();
        let db = f.db();
        let task = TaskId::new();
        seed_task(&db, task);
        let done = Step {
            completed_at: Some(adhd_domain::now()),
            ..step(task, 0, "已完成")
        };
        let open = step(task, 1, "未完成");
        db.write_tx(move |tx| {
            replace_for_task_in_tx(tx, task, &[done, open], adhd_domain::now()).map(|_| ())
        })
        .unwrap();
        let rows = db.read(|c| list_open_by_task(c, task)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, "未完成");
    }
}
//! plans 仓储：每日计划与计划条目。
//!
//! 容量来自 `EnergyLevel::capacity_min()`（规则表，不可被 AI 改写）。
//! 超容量只做提示，**不阻断**——本模块不提供任何「拒绝超量」的写路径。

use adhd_domain::ids::{PlanId, TaskId};
use adhd_domain::plan::{Bucket, DayPlan, EnergyLevel, PlanItem, PlanItemInput, PlanSuggestion};
use adhd_domain::task::TaskStatus;
use adhd_domain::{Date, Timestamp};
use rusqlite::{params, Connection, OptionalExtension};

use super::{opt_u16, OptionalStore};
use crate::codec;
use crate::error::StoreError;

/// 显式字段列表（严禁 `SELECT *`）。
const PLAN_COLUMNS: &str =
    "id, plan_date, energy, capacity_min, replanned_cnt, created_at, updated_at";
const ITEM_COLUMNS: &str = "p.task_id, p.bucket, p.planned_min, p.moved_from, t.status";

/// 单日最多计划条目（防止一次塞入过多任务）。
pub const MAX_PLAN_ITEMS: usize = 30;

/// 计划基础行（不含条目）。
struct PlanBase {
    id: PlanId,
    date: Date,
    energy: EnergyLevel,
    capacity_min: u16,
    created_at: Timestamp,
    updated_at: Timestamp,
}

fn row_to_plan(row: &rusqlite::Row<'_>) -> Result<PlanBase, StoreError> {
    let id = row
        .get::<_, String>(0)?
        .parse::<uuid::Uuid>()
        .map(PlanId::from_uuid)
        .map_err(|e| StoreError::Corrupt(format!("bad plan id: {e}")))?;
    Ok(PlanBase {
        id,
        date: codec::parse_date(&row.get::<_, String>(1)?)?,
        energy: codec::energy::from_int(row.get::<_, i64>(2)?)?,
        capacity_min: opt_u16(row, 3)?.unwrap_or(0),
        created_at: codec::parse_ts(&row.get::<_, String>(5)?)?,
        updated_at: codec::parse_ts(&row.get::<_, String>(6)?)?,
    })
}

fn row_to_item(row: &rusqlite::Row<'_>) -> Result<PlanItem, StoreError> {
    row_to_item_at(row, 0)
}

fn row_to_item_at(row: &rusqlite::Row<'_>, offset: usize) -> Result<PlanItem, StoreError> {
    Ok(PlanItem {
        task_id: row
            .get::<_, String>(offset)?
            .parse::<uuid::Uuid>()
            .map(TaskId::from_uuid)
            .map_err(|e| StoreError::Corrupt(format!("bad task id: {e}")))?,
        bucket: codec::bucket::from_str(&row.get::<_, String>(offset + 1)?)?,
        planned_min: opt_u16(row, offset + 2)?.unwrap_or(0),
        moved_from: row
            .get::<_, Option<String>>(offset + 3)?
            .map(|s| codec::parse_date(&s))
            .transpose()?,
        done: codec::task_status::from_str(&row.get::<_, String>(offset + 4)?)?
            == TaskStatus::Done,
    })
}

/// 载入某日计划（含条目）；不存在返回 `None`。
pub fn get(conn: &Connection, date: Date) -> Result<Option<DayPlan>, StoreError> {
    let plan_sql = format!("SELECT {PLAN_COLUMNS} FROM day_plans WHERE plan_date = ?1");
    let base = conn
        .query_row_and_then(&plan_sql, params![codec::fmt_date(&date)], row_to_plan)
        .optional_row()?;
    let Some(base) = base else {
        return Ok(None);
    };

    let item_sql = format!(
        "SELECT {ITEM_COLUMNS} FROM plan_items p JOIN tasks t ON t.id = p.task_id \
         WHERE p.plan_id = ?1 ORDER BY p.bucket, p.created_at ASC"
    );
    let mut stmt = conn.prepare(&item_sql)?;
    let rows = stmt.query_and_then(params![base.id.to_string()], row_to_item)?;

    let mut items = Vec::new();
    for r in rows {
        items.push(r?);
    }
    let done_count = items.iter().filter(|i| i.done).count() as u16;

    Ok(Some(DayPlan {
        id: base.id,
        date: base.date,
        energy: base.energy,
        capacity_min: base.capacity_min,
        items,
        done_count,
        created_at: base.created_at,
        updated_at: base.updated_at,
    }))
}

/// 列出全部计划（**仅供数据导出**，含条目，按日期倒序）。
///
/// 条目一次取完再按 `plan_id` 分组，避免逐计划查询的 N+1。
pub fn list_all(conn: &Connection) -> Result<Vec<DayPlan>, StoreError> {
    list_with_task_filter(conn, None)
}

/// 载入引用某任务的完整计划，供任务完成后的事件刷新使用。
/// 计划与条目各批量查询一次，避免逐计划加载。
pub fn list_by_task(conn: &Connection, task_id: TaskId) -> Result<Vec<DayPlan>, StoreError> {
    list_with_task_filter(conn, Some(task_id))
}

fn list_with_task_filter(
    conn: &Connection,
    task_id: Option<TaskId>,
) -> Result<Vec<DayPlan>, StoreError> {
    let task_id = task_id.map(|id| id.to_string());
    let plan_sql = format!(
        "SELECT {PLAN_COLUMNS} FROM day_plans \
         WHERE ?1 IS NULL OR id IN (SELECT plan_id FROM plan_items WHERE task_id = ?1) \
         ORDER BY plan_date DESC"
    );
    let mut stmt = conn.prepare(&plan_sql)?;
    let rows = stmt.query_and_then(params![task_id], row_to_plan)?;
    let mut bases = Vec::new();
    for r in rows {
        bases.push(r?);
    }
    drop(stmt);

    let item_sql = format!(
        "SELECT p.plan_id, {ITEM_COLUMNS} FROM plan_items p JOIN tasks t ON t.id = p.task_id \
         WHERE ?1 IS NULL OR p.plan_id IN (SELECT plan_id FROM plan_items WHERE task_id = ?1) \
         ORDER BY p.plan_id, p.bucket, p.created_at ASC"
    );
    let mut stmt = conn.prepare(&item_sql)?;
    let rows = stmt.query_and_then(params![task_id], |row| -> Result<(String, PlanItem), StoreError> {
        Ok((row.get::<_, String>(0)?, row_to_item_at(row, 1)?))
    })?;
    let mut by_plan: std::collections::HashMap<String, Vec<PlanItem>> =
        std::collections::HashMap::new();
    for r in rows {
        let (plan_id, item) = r?;
        by_plan.entry(plan_id).or_default().push(item);
    }

    Ok(bases
        .into_iter()
        .map(|base| {
            let items = by_plan.remove(&base.id.to_string()).unwrap_or_default();
            let done_count = items.iter().filter(|i| i.done).count() as u16;
            DayPlan {
                id: base.id,
                date: base.date,
                energy: base.energy,
                capacity_min: base.capacity_min,
                items,
                done_count,
                created_at: base.created_at,
                updated_at: base.updated_at,
            }
        })
        .collect())
}

/// 设置（或创建）当日能量档 → 返回计划。容量由规则表决定。
pub fn set_energy_in_tx(
    tx: &rusqlite::Transaction<'_>,
    date: Date,
    level: EnergyLevel,
    now: Timestamp,
) -> Result<(), StoreError> {
    let capacity = level.capacity_min();
    let ts = codec::fmt_ts(&now);
    tx.execute(
        "INSERT INTO day_plans (id, plan_date, energy, capacity_min, replanned_cnt, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5)
         ON CONFLICT(plan_date) DO UPDATE SET energy = excluded.energy,
             capacity_min = excluded.capacity_min, updated_at = excluded.updated_at",
        params![
            PlanId::new().to_string(),
            codec::fmt_date(&date),
            i64::from(level.value()),
            i64::from(capacity),
            ts,
        ],
    )?;
    Ok(())
}

/// 全量替换当日条目（先确保计划存在）。
pub fn set_items_in_tx(
    tx: &rusqlite::Transaction<'_>,
    date: Date,
    items: &[PlanItemInput],
    now: Timestamp,
) -> Result<(), StoreError> {
    if items.len() > MAX_PLAN_ITEMS {
        return Err(StoreError::Invalid(format!(
            "at most {MAX_PLAN_ITEMS} plan items"
        )));
    }
    let plan_id: String = tx
        .query_row(
            "SELECT id FROM day_plans WHERE plan_date = ?1",
            params![codec::fmt_date(&date)],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| StoreError::Invalid("energy must be set before items".into()))?;

    // 先把旧条目里「这次不再保留」的任务退回 ready。
    //
    // 少了这一步，被移出计划的任务会一直停在 scheduled，永远出现在悬浮条的
    // 「今天还剩几件」里——用户删掉了它，却被告知还有的没做。
    //
    // 一条带 `IN (?,?,…)` 的 UPDATE，而不是「查出来再逐条改」：值仍然全部
    // 参数化，动态的只是占位符个数；每保存一次计划就执行一遍的热路径上，
    // 语句数不随条目增多而线性增长。
    let ts = codec::fmt_ts(&now);
    let kept: std::collections::HashSet<String> =
        items.iter().map(|i| i.task_id.to_string()).collect();
    let stale: Vec<String> = {
        let mut stmt = tx.prepare("SELECT task_id FROM plan_items WHERE plan_id = ?1")?;
        let rows = stmt.query_map(params![plan_id], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|id| !kept.contains(id))
            .collect()
    };
    if !stale.is_empty() {
        let placeholders = std::iter::repeat_n("?", stale.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "UPDATE tasks SET status = 'ready', updated_at = ? \
             WHERE status = 'scheduled' AND id IN ({placeholders})"
        );
        // 第一个参数是时间戳，其后是 stale 的 id
        let mut values: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(stale.len() + 1);
        values.push(&ts as &dyn rusqlite::ToSql);
        for id in &stale {
            values.push(id as &dyn rusqlite::ToSql);
        }
        tx.execute(&sql, values.as_slice())?;
    }

    tx.execute("DELETE FROM plan_items WHERE plan_id = ?1", params![plan_id])?;

    for item in items {
        if item.planned_min == 0 || item.planned_min > 480 {
            return Err(StoreError::Invalid("planned_min must be 1..=480".into()));
        }
        tx.execute(
            "INSERT INTO plan_items (
                id, plan_id, task_id, bucket, planned_min, moved_from, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6)",
            params![
                uuid::Uuid::now_v7().to_string(),
                plan_id,
                item.task_id.to_string(),
                codec::bucket::to_str(item.bucket),
                i64::from(item.planned_min),
                ts,
            ],
        )?;
        // 任务状态同步 → scheduled（幂等：已是 scheduled 时无变化）
        tx.execute(
            "UPDATE tasks SET status = 'scheduled', updated_at = ?2 \
             WHERE id = ?1 AND status IN ('ready','scheduled')",
            params![item.task_id.to_string(), ts],
        )?;
    }
    Ok(())
}

/// 计算容量差异（用于 replan 建议），不写库。
pub fn suggest(plan: &DayPlan, new_energy: EnergyLevel) -> PlanSuggestion {
    let capacity = new_energy.capacity_min();
    let total: u16 = plan
        .items
        .iter()
        .map(|i| i.planned_min)
        .fold(0u16, |a, b| a.saturating_add(b));
    let over = total > capacity;
    let mut suggestions = Vec::new();
    if over {
        suggestions.push(format!(
            "按 {} 档，今天大约有 {} 分钟，现在的安排多了 {} 分钟",
            new_energy.value(),
            capacity,
            total - capacity
        ));
        suggestions.push("可以把最不着急的一件挪到明天，不用删掉它".into());
    } else {
        suggestions.push("现在的安排和今天的力气匹配".into());
    }
    let defer = if over {
        plan.items
            .iter()
            .max_by_key(|i| i.planned_min)
            .map(|i| i.task_id)
    } else {
        None
    };
    PlanSuggestion {
        date: plan.date,
        energy: new_energy,
        capacity_min: capacity,
        total_min: total,
        over_capacity: over,
        suggestions,
        defer_task_id: defer,
    }
}

/// 把 `Bucket` 序列化成 DB 字面量（供外部测试使用）。
pub fn bucket_literal(bucket: Bucket) -> &'static str {
    codec::bucket::to_str(bucket)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    fn seed_task(db: &crate::actor::DbClient, status: TaskStatus) -> TaskId {
        let id = TaskId::new();
        db.write_tx(move |tx| {
            tx.execute(
                "INSERT INTO tasks (id, title, status, source, locale, created_at, updated_at)
                 VALUES (?1, '写周报', ?2, 'manual', 'zh-CN', '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z')",
                params![id.to_string(), status.as_str()],
            )?;
            Ok(())
        }).unwrap();
        id
    }

    fn seed_plan(db: &crate::actor::DbClient, day: u32, tasks: &[TaskId]) -> Date {
        let date = Date::from_ymd_opt(2026, 12, day).unwrap();
        let items: Vec<_> = tasks.iter().enumerate().map(|(index, task_id)| PlanItemInput {
            task_id: *task_id,
            bucket: if index == 0 { Bucket::Tiny } else { Bucket::Must },
            planned_min: 10,
        }).collect();
        db.write_tx(move |tx| {
            let now = adhd_domain::now();
            set_energy_in_tx(tx, date, EnergyLevel::E2, now)?;
            set_items_in_tx(tx, date, &items, now)
        }).unwrap();
        date
    }

    #[test]
    fn get_and_export_derive_done_from_task_status() {
        let f = fixture();
        let db = f.db();
        let statuses = TaskStatus::ALL;
        let tasks: Vec<_> = statuses.iter().map(|status| seed_task(&db, *status)).collect();
        let date = seed_plan(&db, 4, &tasks);
        let plan = db.read(|conn| get(conn, date)).unwrap().unwrap();
        assert_eq!(plan.done_count, 1);
        for (task, status) in tasks.iter().zip(statuses) {
            let item = plan.items.iter().find(|item| item.task_id == *task).unwrap();
            assert_eq!(item.done, status == TaskStatus::Done, "只有 done 状态视为完成");
        }
        assert_eq!(db.read(list_all).unwrap(), vec![plan]);

        let done = tasks[4];
        db.write_tx(move |tx| {
            tx.execute("UPDATE tasks SET status = 'ready' WHERE id = ?1", params![done.to_string()])?;
            Ok(())
        }).unwrap();
        let plan = db.read(|conn| get(conn, date)).unwrap().unwrap();
        assert_eq!(plan.done_count, 0, "读取必须跟随权威状态，不能使用缓存完成标记");
        assert!(plan.items.iter().all(|item| !item.done));
        assert_eq!(db.read(list_all).unwrap(), vec![plan]);
    }

    #[test]
    fn list_by_task_returns_all_items_of_only_referencing_plans() {
        let f = fixture();
        let db = f.db();
        let task = seed_task(&db, TaskStatus::Ready);
        let other = seed_task(&db, TaskStatus::Done);
        let first_date = seed_plan(&db, 4, &[task, other]);
        let second_date = seed_plan(&db, 5, &[task]);
        seed_plan(&db, 6, &[other]);
        let plans = db.read(|conn| list_by_task(conn, task)).unwrap();
        assert_eq!(plans.len(), 2, "不广播未引用该任务的计划");
        assert_eq!(plans[0], db.read(|conn| get(conn, second_date)).unwrap().unwrap());
        assert_eq!(plans[1], db.read(|conn| get(conn, first_date)).unwrap().unwrap());
        assert_eq!(plans[1].items.len(), 2, "事件需要完整计划而不是单条任务");
        assert_eq!(plans[1].done_count, 1);
    }
}

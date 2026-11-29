//! plan 命名空间：4 条命令。
//!
//! 容量来自能量档（规则表），**超容量只提示不阻断**——这一约束体现在
//! `set_items` 永不返回错误（除非条目本身非法），`replan` 只给建议。

use adhd_domain::error::AppError;
use adhd_domain::plan::{DayPlan, EnergyLevel, PlanItemInput, PlanSuggestion};
use adhd_domain::Date;
use adhd_store::repo::plans;

use crate::app_context::AppContext;
use crate::events::topic;

/// 读取某日计划；不存在返回 `None`（前端显示「还没安排今天」）。
pub async fn get(ctx: &AppContext, date: Date) -> Result<Option<DayPlan>, AppError> {
    ctx.db
        .read(move |conn| plans::get(conn, date))
        .map_err(AppError::from)
}

/// 设置能量档 → 返回当日计划。
pub async fn set_energy(
    ctx: &AppContext,
    date: Date,
    level: EnergyLevel,
) -> Result<DayPlan, AppError> {
    let now = ctx.clock.now();
    ctx.db
        .write_tx(move |tx| plans::set_energy_in_tx(tx, date, level, now))?;
    let plan = load_or_empty(ctx, date, level)?;
    // 载荷必须是完整的 `DayPlan`：前端事件表把 `plan://changed` 声明成
    // `DayPlan`，只发 `{date}` 会让消费方在 `plan.date` 之外读到 undefined，
    // 刷新后的界面反而变空。
    ctx.bus.emit_topic(topic::PLAN_CHANGED, &plan);
    Ok(plan)
}

/// 全量替换当日条目。
pub async fn set_items(
    ctx: &AppContext,
    date: Date,
    items: Vec<PlanItemInput>,
) -> Result<DayPlan, AppError> {
    let now = ctx.clock.now();
    ctx.db
        .write_tx(move |tx| plans::set_items_in_tx(tx, date, &items, now))?;
    let plan = load_or_empty(ctx, date, EnergyLevel::E3)?;
    // 同 `set_energy`：发完整计划，前端直接 setPlan，不必再拉一次。
    ctx.bus.emit_topic(topic::PLAN_CHANGED, &plan);
    Ok(plan)
}

/// 能量重评 → 只给建议，不改库。
pub async fn replan(
    ctx: &AppContext,
    date: Date,
    new_energy: EnergyLevel,
) -> Result<PlanSuggestion, AppError> {
    let plan = ctx
        .db
        .read(move |conn| plans::get(conn, date))?
        .ok_or_else(|| {
            AppError::new(adhd_domain::error::ErrorCode::E002).with_detail("当天还没有计划")
        })?;
    Ok(plans::suggest(&plan, new_energy))
}

/// 读取计划；若当日还没有能量档就用 `fallback` 构造一个空计划（不写库）。
fn load_or_empty(
    ctx: &AppContext,
    date: Date,
    fallback: EnergyLevel,
) -> Result<DayPlan, AppError> {
    if let Some(plan) = ctx.db.read(move |conn| plans::get(conn, date))? {
        return Ok(plan);
    }
    let now = ctx.clock.now();
    Ok(DayPlan {
        id: adhd_domain::ids::PlanId::new(),
        date,
        energy: fallback,
        capacity_min: fallback.capacity_min(),
        items: Vec::new(),
        done_count: 0,
        created_at: now,
        updated_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::ids::TaskId;
    use adhd_domain::plan::Bucket;
    use adhd_domain::task::{CaptureSource, TaskStatus};
    use adhd_store::repo::tasks::{insert_in_tx, NewTask};

    fn seed(ctx: &AppContext, title: &str) -> TaskId {
        let id = TaskId::new();
        let crypto = ctx.crypto.clone();
        let title = title.to_string();
        ctx.db
            .write_tx(move |tx| {
                insert_in_tx(
                    tx,
                    &crypto,
                    &NewTask {
                        id,
                        title: &title,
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

    fn date() -> Date {
        Date::from_ymd_opt(2026, 11, 29).unwrap()
    }

    #[tokio::test]
    async fn get_returns_none_before_energy_is_set() {
        let f = fixture();
        assert!(get(&f.ctx, date()).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn set_energy_creates_plan_with_capacity_from_table() {
        let f = fixture();
        let plan = set_energy(&f.ctx, date(), EnergyLevel::E1).await.unwrap();
        assert_eq!(plan.energy, EnergyLevel::E1);
        assert_eq!(plan.capacity_min, 45, "E1 容量必须来自规则表");
    }

    #[tokio::test]
    async fn plan_changed_event_carries_the_whole_plan() {
        // 前端事件表里 `plan://changed` 的载荷就是 `DayPlan`。发 `{date}`
        // 会让订阅方拿到一个只有 date 的残缺对象，setPlan 之后界面反而变空。
        let f = fixture();
        let mut rx = f.ctx.bus.subscribe();

        let expected = set_energy(&f.ctx, date(), EnergyLevel::E2).await.unwrap();
        let event = rx.recv().await.unwrap();
        assert_eq!(event.topic, topic::PLAN_CHANGED);
        let payload: DayPlan = serde_json::from_value(event.payload)
            .expect("plan://changed 的载荷必须能反序列化成 DayPlan");
        assert_eq!(payload, expected);
        assert!(payload.capacity_min > 0, "容量要随载荷一起到达");

        let updated = set_items(&f.ctx, date(), vec![]).await.unwrap();
        let event = rx.recv().await.unwrap();
        let payload: DayPlan = serde_json::from_value(event.payload).unwrap();
        assert_eq!(payload, updated);
    }

    #[tokio::test]
    async fn set_items_persists_and_syncs_task_status() {
        let f = fixture();
        let a = seed(&f.ctx, "写周报");
        let b = seed(&f.ctx, "回邮件");
        set_energy(&f.ctx, date(), EnergyLevel::E2).await.unwrap();

        let plan = set_items(
            &f.ctx,
            date(),
            vec![
                PlanItemInput {
                    task_id: a,
                    bucket: Bucket::Must,
                    planned_min: 30,
                },
                PlanItemInput {
                    task_id: b,
                    bucket: Bucket::Tiny,
                    planned_min: 10,
                },
            ],
        )
        .await
        .unwrap();
        assert_eq!(plan.items.len(), 2);

        let t = f
            .ctx
            .db
            .read(|c| adhd_store::repo::tasks::get(c, a))
            .unwrap();
        assert_eq!(t.status, TaskStatus::Scheduled);
    }

    #[tokio::test]
    async fn dropping_a_task_from_the_plan_sends_it_back_to_ready() {
        // 用户把一件任务从今天的计划里删掉：它必须回到 ready，
        // 否则会一直停在 scheduled，永远出现在悬浮条的「今天还剩几件」里。
        let f = fixture();
        let a = seed(&f.ctx, "写周报");
        let b = seed(&f.ctx, "回邮件");
        set_energy(&f.ctx, date(), EnergyLevel::E2).await.unwrap();

        set_items(
            &f.ctx,
            date(),
            vec![
                PlanItemInput {
                    task_id: a,
                    bucket: Bucket::Must,
                    planned_min: 30,
                },
                PlanItemInput {
                    task_id: b,
                    bucket: Bucket::Tiny,
                    planned_min: 10,
                },
            ],
        )
        .await
        .unwrap();

        // 只保留 a
        let plan = set_items(
            &f.ctx,
            date(),
            vec![PlanItemInput {
                task_id: a,
                bucket: Bucket::Must,
                planned_min: 30,
            }],
        )
        .await
        .unwrap();
        assert_eq!(plan.items.len(), 1);

        let status_of = |id| {
            f.ctx
                .db
                .read(move |c| adhd_store::repo::tasks::get(c, id))
                .unwrap()
                .status
        };
        assert_eq!(status_of(a), TaskStatus::Scheduled, "留下的仍是已安排");
        assert_eq!(
            status_of(b),
            TaskStatus::Ready,
            "被移出计划的任务必须退回 ready，不能继续算作「今天还没做」"
        );
    }

    #[tokio::test]
    async fn over_capacity_is_not_blocked() {
        let f = fixture();
        let a = seed(&f.ctx, "写周报");
        // E1 = 45 分钟，排 120 分钟：必须成功，只提示
        set_energy(&f.ctx, date(), EnergyLevel::E1).await.unwrap();
        let plan = set_items(
            &f.ctx,
            date(),
            vec![PlanItemInput {
                task_id: a,
                bucket: Bucket::Must,
                planned_min: 120,
            }],
        )
        .await
        .unwrap();
        assert_eq!(plan.items.len(), 1, "超容量不得阻断");
    }

    #[tokio::test]
    async fn replan_suggests_deferring_when_over() {
        let f = fixture();
        let a = seed(&f.ctx, "写周报");
        set_energy(&f.ctx, date(), EnergyLevel::E3).await.unwrap();
        set_items(
            &f.ctx,
            date(),
            vec![PlanItemInput {
                task_id: a,
                bucket: Bucket::Must,
                planned_min: 120,
            }],
        )
        .await
        .unwrap();

        let suggestion = replan(&f.ctx, date(), EnergyLevel::E1).await.unwrap();
        assert!(suggestion.over_capacity);
        assert_eq!(suggestion.defer_task_id, Some(a));
        assert!(!suggestion.suggestions.is_empty());
    }

    #[tokio::test]
    async fn replan_without_plan_returns_e002() {
        let f = fixture();
        assert_eq!(
            replan(&f.ctx, date(), EnergyLevel::E3).await.unwrap_err().code,
            adhd_domain::error::ErrorCode::E002
        );
    }
}

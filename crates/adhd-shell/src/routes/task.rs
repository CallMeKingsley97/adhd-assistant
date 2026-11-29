//! task 命名空间：5 条命令。

use adhd_domain::error::AppError;
use adhd_domain::ids::TaskId;
use adhd_domain::task::{Step, Task, TaskFilter, TaskPatch};
use adhd_store::repo::steps;
use serde::{Deserialize, Serialize};

use crate::app_context::AppContext;
use crate::events::topic;

/// 带步骤的任务（`task_list` / `task_get` 的返回项）。
///
/// `#[serde(flatten)]` 让线上的 JSON 形状仍是任务本体 + `steps`，
/// 与前端 `src/lib/ipc.ts::Task` 的可选 `steps` 字段对齐。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskWithSteps {
    #[serde(flatten)]
    pub task: Task,
    /// 按 `seq` 升序的步骤；没有步骤时为空数组。
    pub steps: Vec<Step>,
}

/// 列出任务（附带步骤）。
pub async fn list(ctx: &AppContext, filter: TaskFilter) -> Result<Vec<TaskWithSteps>, AppError> {
    ctx.db
        .read(|conn| {
            let tasks = adhd_store::repo::tasks::list(conn, &filter)?;
            let ids: Vec<TaskId> = tasks.iter().map(|t| t.id).collect();
            let mut by_task = steps::list_by_tasks(conn, &ids)?;
            Ok(tasks
                .into_iter()
                .map(|task| TaskWithSteps {
                    steps: by_task.remove(&task.id).unwrap_or_default(),
                    task,
                })
                .collect())
        })
        .map_err(AppError::from)
}

/// 读取单个任务（附带步骤）。
pub async fn get(ctx: &AppContext, id: TaskId) -> Result<TaskWithSteps, AppError> {
    ctx.db
        .read(|conn| {
            let task = adhd_store::repo::tasks::get(conn, id)?;
            let steps = steps::list_by_task(conn, id)?;
            Ok(TaskWithSteps { task, steps })
        })
        .map_err(AppError::from)
}

/// 部分更新任务。
pub async fn update(ctx: &AppContext, id: TaskId, patch: TaskPatch) -> Result<Task, AppError> {
    let now = ctx.clock.now();
    let updated = ctx
        .db
        .write_tx_ret(move |tx| adhd_store::repo::tasks::update_in_tx(tx, id, &patch, now))?;
    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": id.to_string(), "status": updated.status.as_str() }),
    );
    Ok(updated)
}

/// 归档任务（软删除）。
pub async fn archive(ctx: &AppContext, id: TaskId) -> Result<(), AppError> {
    let now = ctx.clock.now();
    ctx.db.write_tx(move |tx| adhd_store::repo::tasks::archive_in_tx(tx, id, now))?;
    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": id.to_string(), "status": "archived" }),
    );
    Ok(())
}

/// 删除任务（步骤级联删除）。
pub async fn delete(ctx: &AppContext, id: TaskId) -> Result<(), AppError> {
    ctx.db.write_tx(move |tx| {
        // 显式删步骤，不依赖 `PRAGMA foreign_keys` 是否在每条连接上都生效。
        steps::delete_by_task_in_tx(tx, id)?;
        adhd_store::repo::tasks::delete_in_tx(tx, id)
    })?;
    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({ "taskId": id.to_string(), "status": "deleted" }),
    );
    Ok(())
}

/// 读取任务的全部步骤。
pub async fn steps_of(ctx: &AppContext, id: TaskId) -> Result<Vec<adhd_domain::task::Step>, AppError> {
    ctx.db
        .read(|conn| steps::list_by_task(conn, id))
        .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::task::{CaptureSource, TaskStatus};
    use adhd_store::repo::tasks::{NewTask, insert_in_tx};

    fn seed(ctx: &AppContext) -> TaskId {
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
                        status: TaskStatus::Captured,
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
    async fn list_returns_seeded_task() {
        let f = fixture();
        seed(&f.ctx);
        let items = list(&f.ctx, TaskFilter::default()).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].task.title, "写周报");
    }

    #[tokio::test]
    async fn list_attaches_steps_without_n_plus_one() {
        let f = fixture();
        let id = seed(&f.ctx);
        for (seq, action) in ["打开文档", "写下三个关键词"].iter().enumerate() {
            let step = Step {
                id: adhd_domain::ids::StepId::new(),
                task_id: id,
                seq: seq as u16,
                action: (*action).into(),
                done_when: None,
                est_min: 5,
                kind: adhd_domain::task::StepKind::Physical,
                hint: None,
                completed_at: None,
            };
            let now = f.ctx.clock.now();
            f.ctx
                .db
                .write_tx(move |tx| adhd_store::repo::steps::insert_in_tx(tx, &step, now))
                .unwrap();
        }

        let items = list(&f.ctx, TaskFilter::default()).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].steps.len(), 2, "task_list 必须带上步骤");
        assert_eq!(items[0].steps[0].action, "打开文档");
        assert_eq!(items[0].steps[1].action, "写下三个关键词");

        let one = get(&f.ctx, id).await.unwrap();
        assert_eq!(one.steps.len(), 2, "task_get 同样带步骤");
    }

    #[tokio::test]
    async fn update_changes_title_and_status() {
        let f = fixture();
        let id = seed(&f.ctx);
        let updated = update(
            &f.ctx,
            id,
            TaskPatch {
                title: Some("写周报初稿".into()),
                status: Some(TaskStatus::Ready),
                est_min: Some(15),
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.title, "写周报初稿");
        assert_eq!(updated.status, TaskStatus::Ready);
    }

    #[tokio::test]
    async fn archive_marks_archived() {
        let f = fixture();
        let id = seed(&f.ctx);
        archive(&f.ctx, id).await.unwrap();
        let task = get(&f.ctx, id).await.unwrap();
        assert_eq!(task.task.status, TaskStatus::Archived);
        assert!(task.task.archived_at.is_some());
    }

    #[tokio::test]
    async fn delete_removes_row() {
        let f = fixture();
        let id = seed(&f.ctx);
        delete(&f.ctx, id).await.unwrap();
        assert_eq!(get(&f.ctx, id).await.unwrap_err().code, adhd_domain::error::ErrorCode::E002);
    }

    #[tokio::test]
    async fn missing_task_maps_to_e002() {
        let f = fixture();
        assert_eq!(
            get(&f.ctx, TaskId::new()).await.unwrap_err().code,
            adhd_domain::error::ErrorCode::E002
        );
    }
}

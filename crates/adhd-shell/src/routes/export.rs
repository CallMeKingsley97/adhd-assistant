//! 数据导出：JSON / Markdown，可选是否包含敏感原文。
//!
//! 约束（技术方案 4.6）：
//! - 默认**不含** `raw_input` / `note` / 草稿等 L3 字段（`include_sensitive = false`）；
//! - 导出文件写到用户选定目录，文件名带时间戳，避免覆盖；
//! - Markdown 版本只含人类可读内容，不含内部 ID（UUID）以外的机器字段。

use adhd_domain::error::AppError;
use adhd_domain::evidence::EvidenceKind;
use adhd_domain::task::TaskStatus;
use adhd_store::StoreError;
use serde::Serialize;

use crate::app_context::AppContext;

/// 导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Json,
    Markdown,
}

/// 导出目标。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPath {
    pub format: ExportFormat,
    /// 目标目录；`None` 时使用系统「下载」目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest: Option<String>,
}

/// 导出结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub bytes: u64,
    pub includes_sensitive: bool,
}

/// 导出载荷。
///
/// 覆盖隐私页承诺的「任务、步骤与记录」：步骤、会话、计划都必须在内，
/// 否则用户导出后无法复原拆解结果，也拿不回自己的时间记录。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportBundle {
    exported_at: String,
    app_version: &'static str,
    includes_sensitive: bool,
    tasks: Vec<ExportTask>,
    steps: Vec<ExportStep>,
    sessions: Vec<ExportSession>,
    evidence: Vec<ExportEvidence>,
    plans: Vec<ExportPlan>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportTask {
    id: String,
    title: String,
    status: &'static str,
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    raw_input: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportStep {
    task_id: String,
    seq: u16,
    action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    done_when: Option<String>,
    est_min: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hint: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportSession {
    id: String,
    task_id: String,
    planned_sec: u32,
    actual_sec: u32,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ended_reason: Option<&'static str>,
    started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ended_at: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportPlan {
    date: String,
    energy: u8,
    capacity_min: u16,
    items: Vec<ExportPlanItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportPlanItem {
    task_id: String,
    bucket: &'static str,
    planned_min: u16,
    moved_from: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportEvidence {
    kind: &'static str,
    at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    minutes: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// 应用版本（导出元数据）。
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 导出全部数据。
pub async fn export(
    ctx: &AppContext,
    dest: ExportPath,
    include_sensitive: bool,
) -> Result<ExportResult, AppError> {
    let bundle = collect(ctx, include_sensitive).await?;

    let dir = dest
        .dest
        .clone()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_export_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::from(StoreError::Io(e)))?;

    let stamp = ctx.clock.now().format("%Y%m%dT%H%M%S");
    let (name, body) = match dest.format {
        ExportFormat::Json => (
            format!("adhd-export-{stamp}.json"),
            serde_json::to_string_pretty(&bundle)
                .map_err(|e| AppError::from(StoreError::Json(e)))?,
        ),
        ExportFormat::Markdown => (format!("adhd-export-{stamp}.md"), render_markdown(&bundle)),
    };

    let path = dir.join(name);
    std::fs::write(&path, body.as_bytes())
        .map_err(|e| AppError::from(StoreError::Io(e)))?;

    Ok(ExportResult {
        path: path.to_string_lossy().to_string(),
        bytes: body.len() as u64,
        includes_sensitive: include_sensitive,
    })
}

fn default_export_dir() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Downloads")
}

async fn collect(ctx: &AppContext, include_sensitive: bool) -> Result<ExportBundle, AppError> {
    let now = ctx.clock.now();
    let crypto = ctx.crypto.clone();

    let (tasks, steps, sessions, plans, evidence) = ctx.db.read(move |conn| {
        // 不设 200 条上限：静默截断会让用户以为备份完整。
        let rows = adhd_store::repo::tasks::list_all(conn)?;
        let mut tasks = Vec::with_capacity(rows.len());
        for t in rows {
            let raw = if include_sensitive {
                adhd_store::repo::tasks::get_raw_input(conn, &crypto, t.id)?
            } else {
                None
            };
            tasks.push(ExportTask {
                id: t.id.to_string(),
                title: t.title,
                status: t.status.as_str(),
                created_at: adhd_store::codec::fmt_ts(&t.created_at),
                raw_input: raw,
            });
        }

        let steps = adhd_store::repo::steps::list_all(conn)?
            .into_iter()
            .map(|s| ExportStep {
                task_id: s.task_id.to_string(),
                seq: s.seq,
                action: s.action,
                done_when: s.done_when,
                est_min: s.est_min,
                completed_at: s.completed_at.map(|t| adhd_store::codec::fmt_ts(&t)),
                hint: if include_sensitive { s.hint } else { None },
            })
            .collect();

        let sessions = adhd_store::repo::sessions::list_all(conn)?
            .into_iter()
            .map(|s| ExportSession {
                id: s.id.to_string(),
                task_id: s.task_id.to_string(),
                planned_sec: s.planned_sec,
                actual_sec: s.actual_sec,
                state: s.state.as_str(),
                ended_reason: s.ended_reason.map(|r| r.as_str()),
                started_at: adhd_store::codec::fmt_ts(&s.started_at),
                ended_at: s.ended_at.map(|t| adhd_store::codec::fmt_ts(&t)),
            })
            .collect();

        let plans = adhd_store::repo::plans::list_all(conn)?
            .into_iter()
            .map(|p| ExportPlan {
                date: adhd_store::codec::fmt_date(&p.date),
                energy: p.energy.value(),
                capacity_min: p.capacity_min,
                items: p
                    .items
                    .into_iter()
                    .map(|i| ExportPlanItem {
                        task_id: i.task_id.to_string(),
                        bucket: adhd_store::repo::plans::bucket_literal(i.bucket),
                        planned_min: i.planned_min,
                        moved_from: i.moved_from.map(|d| adhd_store::codec::fmt_date(&d)),
                    })
                    .collect(),
            })
            .collect();

        let evidence = adhd_store::repo::evidence::list_all(conn, &crypto)?
            .into_iter()
            .map(|e| ExportEvidence {
                kind: e.kind.as_str(),
                at: adhd_store::codec::fmt_ts(&e.at),
                minutes: e.minutes,
                note: if include_sensitive { e.note } else { None },
            })
            .collect();

        Ok((tasks, steps, sessions, plans, evidence))
    })?;

    Ok(ExportBundle {
        exported_at: adhd_store::codec::fmt_ts(&now),
        app_version: APP_VERSION,
        includes_sensitive: include_sensitive,
        tasks,
        steps,
        sessions,
        plans,
        evidence,
    })
}

fn render_markdown(bundle: &ExportBundle) -> String {
    let mut out = String::new();
    out.push_str("# 我的记录\n\n");
    out.push_str(&format!("导出时间：{}\n\n", bundle.exported_at));
    if bundle.includes_sensitive {
        out.push_str("> ⚠️ 本文件包含你输入的原文与备注，请妥善保存。\n\n");
    }

    let mut steps_by_task: std::collections::HashMap<&str, Vec<&ExportStep>> =
        std::collections::HashMap::new();
    for step in &bundle.steps {
        steps_by_task.entry(step.task_id.as_str()).or_default().push(step);
    }

    out.push_str("## 任务\n\n");
    if bundle.tasks.is_empty() {
        out.push_str("_没有记录。_\n\n");
    }
    for t in &bundle.tasks {
        out.push_str(&format!("- **{}** · {}\n", t.title, status_label(t.status)));
        if let Some(raw) = &t.raw_input {
            out.push_str(&format!("  > {}\n", raw.replace('\n', " ")));
        }
        if let Some(steps) = steps_by_task.get(t.id.as_str()) {
            for step in steps {
                let done = if step.completed_at.is_some() { " ✓" } else { "" };
                out.push_str(&format!(
                    "  {}. {}{}（{} 分钟）\n",
                    step.seq + 1,
                    step.action,
                    done,
                    step.est_min
                ));
            }
        }
    }

    out.push_str("\n## 专注记录\n\n");
    if bundle.sessions.is_empty() {
        out.push_str("_还没有计时记录。_\n\n");
    }
    for s in &bundle.sessions {
        out.push_str(&format!(
            "- {} 分钟（计划 {} 分钟）· {}\n",
            s.actual_sec / 60,
            s.planned_sec / 60,
            s.ended_reason.map(end_reason_label).unwrap_or("进行中")
        ));
    }

    out.push_str("\n## 每日计划\n\n");
    if bundle.plans.is_empty() {
        out.push_str("_还没有计划。_\n\n");
    }
    for p in &bundle.plans {
        out.push_str(&format!(
            "- {} · 能量 {}/5 · 共 {} 分钟，{} 项\n",
            p.date,
            p.energy,
            p.capacity_min,
            p.items.len()
        ));
    }

    out.push_str("\n## 证据账本\n\n");
    if bundle.evidence.is_empty() {
        out.push_str("_今天没有记录。休息也是可以的一天。_\n\n");
    }
    for e in &bundle.evidence {
        out.push_str(&format!("- {} · {}\n", evidence_label(e.kind), e.at));
        if let Some(note) = &e.note {
            out.push_str(&format!("  > {}\n", note.replace('\n', " ")));
        }
    }
    out
}

fn end_reason_label(reason: &str) -> &'static str {
    match reason {
        "completed" => "做完了",
        "user_stop" => "主动停下",
        "switch" => "换了件事",
        "time_up" => "时间到了",
        _ => "结束",
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "captured" => "已记下",
        "ready" => "可以做",
        "scheduled" => "已排进今天",
        "active" => "正在进行",
        "done" => "做完了",
        "archived" => "已归档",
        _ => "记录",
    }
}

fn evidence_label(kind: &str) -> &'static str {
    match EvidenceKind::ALL
        .into_iter()
        .find(|k| k.as_str() == kind)
    {
        Some(k) => k.user_label(),
        None => "记录",
    }
}

/// `TaskStatus` → 中文标签（导出用）。
pub fn task_status_label(status: TaskStatus) -> &'static str {
    status_label(status.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    #[tokio::test]
    async fn export_json_writes_file() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let result = export(
            &f.ctx,
            ExportPath {
                format: ExportFormat::Json,
                dest: Some(dir.path().to_string_lossy().to_string()),
            },
            false,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&result.path).unwrap();
        assert!(content.contains("\"includesSensitive\": false"));
        assert!(result.bytes > 0);
    }

    #[tokio::test]
    async fn export_markdown_marks_sensitive() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let result = export(
            &f.ctx,
            ExportPath {
                format: ExportFormat::Markdown,
                dest: Some(dir.path().to_string_lossy().to_string()),
            },
            true,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&result.path).unwrap();
        assert!(content.contains("请妥善保存"));
        assert!(content.contains("休息也是可以"));
    }

    #[tokio::test]
    async fn non_sensitive_export_omits_raw_input() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        // 先塞一个带原文的任务
        let crypto = f.crypto();
        let id = adhd_domain::ids::TaskId::new();
        f.db()
            .write_tx(move |tx| {
                adhd_store::repo::tasks::insert_in_tx(
                    tx,
                    &crypto,
                    &adhd_store::repo::tasks::NewTask {
                        id,
                        title: "写周报",
                        raw_input: Some("我不想写但必须写"),
                        status: TaskStatus::Ready,
                        source: adhd_domain::task::CaptureSource::Manual,
                        locale: "zh-CN",
                        granularity: None,
                        est_min: None,
                        inference: None,
                        created_at: adhd_domain::now(),
                    },
                )
            })
            .unwrap();

        let result = export(
            &f.ctx,
            ExportPath {
                format: ExportFormat::Json,
                dest: Some(dir.path().to_string_lossy().to_string()),
            },
            false,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&result.path).unwrap();
        assert!(!content.contains("我不想写但必须写"), "默认导出不得含原文");
        assert!(content.contains("写周报"));
    }

    #[tokio::test]
    async fn export_includes_steps_sessions_and_plans() {
        // 隐私页明确告诉用户「内容包含任务、步骤与记录」。只导出任务和证据，
        // 用户拿回来的就不是可复原的备份。
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let crypto = f.crypto();
        let task = adhd_domain::ids::TaskId::new();
        let step = adhd_domain::task::Step {
            id: adhd_domain::ids::StepId::new(),
            task_id: task,
            seq: 0,
            action: "打开文档".into(),
            done_when: Some("文档打开了".into()),
            est_min: 5,
            kind: adhd_domain::task::StepKind::Physical,
            hint: None,
            completed_at: None,
        };
        f.db()
            .write_tx(move |tx| {
                adhd_store::repo::tasks::insert_in_tx(
                    tx,
                    &crypto,
                    &adhd_store::repo::tasks::NewTask {
                        id: task,
                        title: "写周报",
                        raw_input: None,
                        status: TaskStatus::Ready,
                        source: adhd_domain::task::CaptureSource::Manual,
                        locale: "zh-CN",
                        granularity: None,
                        est_min: None,
                        inference: None,
                        created_at: adhd_domain::now(),
                    },
                )?;
                adhd_store::repo::steps::insert_in_tx(tx, &step, adhd_domain::now())
            })
            .unwrap();

        let result = export(
            &f.ctx,
            ExportPath {
                format: ExportFormat::Json,
                dest: Some(dir.path().to_string_lossy().to_string()),
            },
            false,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&result.path).unwrap();
        assert!(content.contains("\"steps\""), "导出必须包含步骤");
        assert!(content.contains("打开文档"), "步骤内容必须真的写进去");
        assert!(content.contains("\"sessions\""), "导出必须包含会话记录");
        assert!(content.contains("\"plans\""), "导出必须包含每日计划");
    }

    #[tokio::test]
    async fn both_formats_export_all_evidence_dates_and_respect_sensitive_flag() {
        let (f, _clock) = crate::test_support::fixture_with_clock();
        let now = f.ctx.clock.now();
        let task = adhd_domain::ids::TaskId::new();
        let crypto = f.crypto();
        let mut expected: Vec<_> = (0..205).map(|index| {
            let at = match index {
                0 => now - chrono::Duration::days(800),
                204 => now + chrono::Duration::days(500),
                _ => now,
            };
            (adhd_domain::ids::EvidenceId::new(), at)
        }).collect();
        let inserted = expected.clone();
        f.db().write_tx(move |tx| {
            adhd_store::repo::tasks::insert_in_tx(tx, &crypto, &adhd_store::repo::tasks::NewTask {
                id: task, title: "隔离导出任务", raw_input: Some("仅敏感导出可见的原文"),
                status: TaskStatus::Ready, source: adhd_domain::task::CaptureSource::Manual,
                locale: "zh-CN", granularity: None, est_min: None, inference: None, created_at: now,
            })?;
            for (id, occurred_at) in inserted {
                adhd_store::repo::evidence::insert_in_tx(tx, &crypto, &adhd_store::repo::evidence::NewEvidence {
                    id, kind: EvidenceKind::PartialProgress, task_id: Some(task), session_id: None,
                    minutes: Some(1), note: Some("仅敏感导出可见的备注"), occurred_at,
                })?;
            }
            Ok(())
        }).unwrap();
        expected.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| right.0.to_string().cmp(&left.0.to_string())));
        let expected_times: Vec<_> = expected.iter().map(|(_, at)| adhd_store::codec::fmt_ts(at)).collect();
        for format in [ExportFormat::Json, ExportFormat::Markdown] {
            for sensitive in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let result = export(&f.ctx, ExportPath {
                    format, dest: Some(dir.path().to_string_lossy().to_string()),
                }, sensitive).await.unwrap();
                let content = std::fs::read_to_string(&result.path).unwrap();
                assert_eq!(result.includes_sensitive, sensitive);
                assert_eq!(result.bytes, content.len() as u64);
                assert_eq!(content.contains("仅敏感导出可见的原文"), sensitive);
                assert_eq!(content.contains("仅敏感导出可见的备注"), sensitive);
                assert!(content.contains("隔离导出任务"));
                match format {
                    ExportFormat::Json => {
                        let json: serde_json::Value = serde_json::from_str(&content).unwrap();
                        let events = json["evidence"].as_array().unwrap();
                        assert_eq!(events.len(), 205, "JSON必须包含旧记录、当天和未来记录，不能按日期或200条截断");
                        assert_eq!(events.iter().map(|event| event["at"].as_str().unwrap()).collect::<Vec<_>>(),
                            expected_times.iter().map(String::as_str).collect::<Vec<_>>());
                        assert!(events.iter().all(|event| event.get("note").is_some() == sensitive));
                        assert_eq!(json["tasks"][0].get("rawInput").is_some(), sensitive);
                    }
                    ExportFormat::Markdown => {
                        let evidence = content.split("## 证据账本\n\n").nth(1).unwrap();
                        let dates: Vec<_> = evidence.lines().filter_map(|line| {
                            line.strip_prefix("- ").and_then(|line| line.split_once(" · ").map(|(_, at)| at))
                        }).collect();
                        assert_eq!(dates, expected_times.iter().map(String::as_str).collect::<Vec<_>>(),
                            "Markdown必须导出同一全量bundle且保持排序和时间戳");
                        assert_eq!(evidence.matches("仅敏感导出可见的备注").count(), if sensitive { 205 } else { 0 });
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn both_formats_export_empty_database_with_either_sensitive_flag() {
        let f = fixture();
        for format in [ExportFormat::Json, ExportFormat::Markdown] {
            for sensitive in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let result = export(&f.ctx, ExportPath {
                    format, dest: Some(dir.path().to_string_lossy().to_string()),
                }, sensitive).await.unwrap();
                let content = std::fs::read_to_string(result.path).unwrap();
                match format {
                    ExportFormat::Json => {
                        let json: serde_json::Value = serde_json::from_str(&content).unwrap();
                        assert!(json["evidence"].as_array().unwrap().is_empty());
                        assert!(json["tasks"].as_array().unwrap().is_empty());
                        assert_eq!(json["includesSensitive"], sensitive);
                    }
                    ExportFormat::Markdown => {
                        assert!(content.contains("## 证据账本"));
                        assert!(content.contains("休息也是可以"));
                        assert_eq!(content.contains("请妥善保存"), sensitive);
                    }
                }
            }
        }
    }
}

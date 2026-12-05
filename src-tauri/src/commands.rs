//! 44 条 Tauri 命令：薄封装，业务逻辑全在 `adhd_shell::routes`。
//!
//! 约定（api-docs.md）：
//! - 全部 `async`，统一 `Result<T, AppError>`；
//! - 参数键为 camelCase（`#[tauri::command(rename_all = "camelCase")]`）；
//! - 命令名 snake_case，与 `src/lib/ipc.ts` 的 `IPC_COMMAND_NAMES` 一一对应。

use adhd_domain::blocker::{BlockerOption, BlockerType, Intervention};
use adhd_domain::capture::{CaptureRequest, CaptureResult, Draft};
use adhd_domain::error::AppError;
use adhd_domain::evidence::{CompassionCtx, CompassionUtterance, DateRange, DayReview, EvidenceEvent};
use adhd_domain::ids::{SessionId, TaskId};
use adhd_domain::llm::{LlmProfileInput, LlmProfileSummary, LlmTestResult};
use adhd_domain::plan_chat::{PlanChatReply, PlanChatRequest, PlanChatStatus};
use adhd_domain::plan::{DayPlan, EnergyLevel, PlanItemInput, PlanSuggestion};
use adhd_domain::session::Session;
use adhd_domain::settings::{AppSettings, CloseBehavior, ConsentId, ConsentState, SettingsPatch};
use adhd_domain::task::{Granularity, Step, Task, TaskFilter, TaskPatch};
use adhd_domain::time::TimeOverview;
use adhd_domain::Date;
use adhd_shell::platform::WindowLabel;
use adhd_shell::routes;
use tauri::{Manager, State};

use crate::state::TauriState;

// ── capture ────────────────────────────────────────────────────────────────

/// 提交捕获（规则先返回，AI 增强走事件）。
#[tauri::command]
pub async fn capture_submit(
    state: State<'_, TauriState>,
    req: CaptureRequest,
) -> Result<CaptureResult, AppError> {
    routes::capture::submit(&state.ctx, req).await
}

/// 读取草稿。
#[tauri::command]
pub async fn capture_draft_get(state: State<'_, TauriState>) -> Result<Option<Draft>, AppError> {
    routes::capture::draft_get(&state.ctx).await
}

/// 保存草稿。
#[tauri::command]
pub async fn capture_draft_save(
    state: State<'_, TauriState>,
    draft: Draft,
) -> Result<(), AppError> {
    routes::capture::draft_save(&state.ctx, draft).await
}

// ── task ───────────────────────────────────────────────────────────────────

/// 列出任务（含步骤）。
#[tauri::command]
pub async fn task_list(
    state: State<'_, TauriState>,
    filter: TaskFilter,
) -> Result<Vec<routes::task::TaskWithSteps>, AppError> {
    routes::task::list(&state.ctx, filter).await
}

/// 读取单个任务（含步骤）。
#[tauri::command]
pub async fn task_get(
    state: State<'_, TauriState>,
    id: TaskId,
) -> Result<routes::task::TaskWithSteps, AppError> {
    routes::task::get(&state.ctx, id).await
}

/// 部分更新任务。
#[tauri::command]
pub async fn task_update(
    state: State<'_, TauriState>,
    id: TaskId,
    patch: TaskPatch,
) -> Result<Task, AppError> {
    routes::task::update(&state.ctx, id, patch).await
}

/// 归档任务。
#[tauri::command]
pub async fn task_archive(state: State<'_, TauriState>, id: TaskId) -> Result<(), AppError> {
    routes::task::archive(&state.ctx, id).await
}

/// 删除任务。
#[tauri::command]
pub async fn task_delete(state: State<'_, TauriState>, id: TaskId) -> Result<(), AppError> {
    routes::task::delete(&state.ctx, id).await
}

// ── breakdown ──────────────────────────────────────────────────────────────

/// 开始拆解。
#[tauri::command]
pub async fn breakdown_begin(
    state: State<'_, TauriState>,
    task_id: TaskId,
    granularity: Granularity,
    opts: routes::breakdown::BreakdownOpts,
) -> Result<routes::breakdown::BreakdownStart, AppError> {
    routes::breakdown::begin(&state.ctx, task_id, granularity, opts).await
}

/// 重新拆解。
#[tauri::command]
pub async fn breakdown_regenerate(
    state: State<'_, TauriState>,
    task_id: TaskId,
    hint: Option<String>,
) -> Result<routes::breakdown::BreakdownStart, AppError> {
    routes::breakdown::regenerate(&state.ctx, task_id, hint).await
}

/// 应用步骤。
#[tauri::command]
pub async fn breakdown_apply(
    state: State<'_, TauriState>,
    task_id: TaskId,
    steps: Vec<Step>,
) -> Result<Task, AppError> {
    routes::breakdown::apply(&state.ctx, task_id, steps).await
}

/// 取消在途拆解。
#[tauri::command]
pub async fn breakdown_cancel(
    state: State<'_, TauriState>,
    request_id: String,
) -> Result<(), AppError> {
    routes::breakdown::cancel(&state.ctx, request_id).await
}

// ── session ────────────────────────────────────────────────────────────────

/// 启动会话。
#[tauri::command]
pub async fn session_start(
    state: State<'_, TauriState>,
    task_id: TaskId,
    step_index: u16,
    planned_min: u16,
    expected_active_id: Option<SessionId>,
) -> Result<Session, AppError> {
    routes::session::start_with_expected(&state.ctx, task_id, step_index, planned_min, expected_active_id).await
}

/// 暂停。
#[tauri::command]
pub async fn session_pause(
    state: State<'_, TauriState>,
    id: SessionId,
) -> Result<Session, AppError> {
    routes::session::pause(&state.ctx, id).await
}

/// 继续。
#[tauri::command]
pub async fn session_resume(
    state: State<'_, TauriState>,
    id: SessionId,
) -> Result<Session, AppError> {
    routes::session::resume(&state.ctx, id).await
}

/// 结束。
#[tauri::command]
pub async fn session_finish(
    state: State<'_, TauriState>,
    id: SessionId,
    outcome: routes::session::FinishOutcome,
) -> Result<Session, AppError> {
    routes::session::finish(&state.ctx, id, outcome).await
}

/// 延长 5 / 10 分钟。
#[tauri::command]
pub async fn session_extend(
    state: State<'_, TauriState>,
    id: SessionId,
    add_min: u16,
) -> Result<Session, AppError> {
    routes::session::extend(&state.ctx, id, add_min).await
}

/// 当前进行中的会话。
#[tauri::command]
pub async fn session_active(state: State<'_, TauriState>) -> Result<Option<Session>, AppError> {
    routes::session::active(&state.ctx).await
}

// ── blocker ────────────────────────────────────────────────────────────────

/// 四类卡点的推荐信号。
#[tauri::command]
pub async fn blocker_options(
    state: State<'_, TauriState>,
    task_id: TaskId,
) -> Result<Vec<BlockerOption>, AppError> {
    routes::blocker::options(&state.ctx, task_id).await
}

/// 应用卡点 → 解药。
#[tauri::command]
pub async fn blocker_apply(
    state: State<'_, TauriState>,
    task_id: TaskId,
    blocker: BlockerType,
    choice: Option<String>,
) -> Result<Intervention, AppError> {
    routes::blocker::apply(&state.ctx, task_id, blocker, choice).await
}

// ── plan ───────────────────────────────────────────────────────────────────

/// 读取某日计划。
#[tauri::command]
pub async fn plan_get(
    state: State<'_, TauriState>,
    date: Date,
) -> Result<Option<DayPlan>, AppError> {
    routes::plan::get(&state.ctx, date).await
}

/// 设置能量档。
#[tauri::command]
pub async fn plan_set_energy(
    state: State<'_, TauriState>,
    date: Date,
    level: EnergyLevel,
) -> Result<DayPlan, AppError> {
    routes::plan::set_energy(&state.ctx, date, level).await
}

/// 设置当日条目。
#[tauri::command]
pub async fn plan_set_items(
    state: State<'_, TauriState>,
    date: Date,
    items: Vec<PlanItemInput>,
) -> Result<DayPlan, AppError> {
    routes::plan::set_items(&state.ctx, date, items).await
}

/// 能量重评建议。
#[tauri::command]
pub async fn plan_replan(
    state: State<'_, TauriState>,
    date: Date,
    new_energy: EnergyLevel,
) -> Result<PlanSuggestion, AppError> {
    routes::plan::replan(&state.ctx, date, new_energy).await
}

// ── review ─────────────────────────────────────────────────────────────────

/// 证据时间流。
#[tauri::command]
pub async fn evidence_list(
    state: State<'_, TauriState>,
    range: DateRange,
) -> Result<Vec<EvidenceEvent>, AppError> {
    routes::review::evidence_list(&state.ctx, range).await
}

/// 日终回顾。
#[tauri::command]
pub async fn review_day(
    state: State<'_, TauriState>,
    date: Date,
) -> Result<DayReview, AppError> {
    routes::review::review_day(&state.ctx, date).await
}

/// 自我关怀话术。
#[tauri::command]
pub async fn compassion_get(
    state: State<'_, TauriState>,
    ctx: CompassionCtx,
) -> Result<CompassionUtterance, AppError> {
    routes::review::compassion_get(&state.ctx, ctx).await
}

// ── time ───────────────────────────────────────────────────────────────────

/// 时间页总览（本地日历日闭区间；纯读，无副作用）。
#[tauri::command]
pub async fn time_overview(
    state: State<'_, TauriState>,
    range: DateRange,
) -> Result<TimeOverview, AppError> {
    routes::time::overview(&state.ctx, range).await
}

// ── settings ───────────────────────────────────────────────────────────────

/// 读取全量设置（含四类同意状态）。
#[tauri::command]
pub async fn settings_get(
    state: State<'_, TauriState>,
) -> Result<routes::settings::SettingsSnapshot, AppError> {
    routes::settings::get(&state.ctx).await
}

/// 应用设置补丁。
#[tauri::command]
pub async fn settings_set(
    state: State<'_, TauriState>,
    patch: SettingsPatch,
) -> Result<AppSettings, AppError> {
    routes::settings::set(&state.ctx, patch).await
}

/// 设置同意。
#[tauri::command]
pub async fn consent_set(
    state: State<'_, TauriState>,
    consent_id: ConsentId,
    version: String,
    granted: bool,
) -> Result<ConsentState, AppError> {
    routes::settings::set_consent(&state.ctx, consent_id, version, granted).await
}

// ── llm ────────────────────────────────────────────────────────────────────

/// 保存（新建或更新）模型配置；只回显摘要，永不回显 Key。
#[tauri::command]
pub async fn llm_profile_save(
    state: State<'_, TauriState>,
    input: LlmProfileInput,
) -> Result<LlmProfileSummary, AppError> {
    routes::llm::save(&state.ctx, input).await
}

/// 删除模型配置；删除启用项会同时停用。
#[tauri::command]
pub async fn llm_profile_delete(state: State<'_, TauriState>, id: String) -> Result<(), AppError> {
    routes::llm::delete(&state.ctx, id).await
}

/// 启用 / 停用某套模型配置（`null` 表示停用全部）。
#[tauri::command]
pub async fn llm_profile_activate(
    state: State<'_, TauriState>,
    id: Option<String>,
) -> Result<(), AppError> {
    routes::llm::activate(&state.ctx, id).await
}

/// 测试连接（只发 ping，不需要云端同意，不计数）。
#[tauri::command]
pub async fn llm_test_connection(
    state: State<'_, TauriState>,
    id: String,
) -> Result<LlmTestResult, AppError> {
    routes::llm::test_connection(&state.ctx, id).await
}

// ── plan chat ──────────────────────────────────────────────────────────────

/// 今日对话状态（轮数 + 可用性）。
#[tauri::command]
pub async fn plan_chat_status(
    state: State<'_, TauriState>,
) -> Result<PlanChatStatus, AppError> {
    routes::plan_chat::status(&state.ctx).await
}

/// 发送一轮规划对话；永不写计划。
#[tauri::command]
pub async fn plan_chat_send(
    state: State<'_, TauriState>,
    req: PlanChatRequest,
) -> Result<PlanChatReply, AppError> {
    routes::plan_chat::send(&state.ctx, req).await
}

// ── privacy ────────────────────────────────────────────────────────────────

/// 导出全部数据。
#[tauri::command]
pub async fn privacy_export(
    state: State<'_, TauriState>,
    dest: routes::export::ExportPath,
    include_sensitive: bool,
) -> Result<routes::export::ExportResult, AppError> {
    routes::privacy::privacy_export(&state.ctx, dest, include_sensitive).await
}

/// 删除全部数据。
#[tauri::command]
pub async fn privacy_delete_all(
    state: State<'_, TauriState>,
    confirm: routes::privacy::DeleteConfirm,
) -> Result<(), AppError> {
    routes::privacy::delete_all(&state.ctx, confirm).await
}

// ── system ─────────────────────────────────────────────────────────────────

/// 本地危机检查（永不联网）。
#[tauri::command]
pub async fn crisis_check(
    state: State<'_, TauriState>,
    text: String,
) -> Result<routes::system::CrisisCheckResult, AppError> {
    routes::system::crisis_check(&state.ctx, text).await
}

/// 显示 / 隐藏悬浮条。
#[tauri::command]
pub async fn bar_toggle(state: State<'_, TauriState>, visible: bool) -> Result<bool, AppError> {
    routes::system::bar_toggle(&state.ctx, visible).await
}

/// 显示窗口（可附带一次跨窗口交接）。
#[tauri::command]
pub async fn window_show(
    state: State<'_, TauriState>,
    label: WindowLabel,
    handoff: Option<routes::system::WindowHandoff>,
) -> Result<(), AppError> {
    routes::system::window_show(&state.ctx, label, handoff).await
}

/// 执行关闭确认框里的选择（收进托盘 / 退出），并按需记住选择。
#[tauri::command]
pub async fn window_close_action(
    app: tauri::AppHandle,
    state: State<'_, TauriState>,
    action: crate::tray::WindowCloseAction,
    remember: bool,
) -> Result<(), AppError> {
    let behavior = action.as_behavior();

    // 「记住我的选择」失败只记录 warn，不阻断用户已经做出的动作。
    if remember {
        let patch = SettingsPatch {
            close_behavior: Some(behavior),
            ..Default::default()
        };
        if let Err(err) = routes::settings::set(&state.ctx, patch).await {
            tracing::warn!(
                target: "adhd_tauri",
                code = %err.code,
                "remember close behavior failed"
            );
        }
    }

    match behavior {
        CloseBehavior::MinimizeToTray => {
            let tray_available = app
                .try_state::<crate::tray::TrayAvailability>()
                .map(|availability| availability.available)
                .unwrap_or(false);
            if tray_available {
                if let Err(err) = state.ctx.platform.hide_window(WindowLabel::Main).await {
                    tracing::warn!(target: "adhd_tauri", error = %err, "hide main window failed");
                    return Err(AppError::from(err));
                }
            } else {
                // 托盘不可用时隐藏主窗等于让应用消失，直接退出。
                tracing::warn!(
                    target: "adhd_tauri",
                    "tray unavailable; quitting instead of hiding"
                );
                app.exit(0);
            }
        }
        CloseBehavior::Quit => app.exit(0),
        CloseBehavior::Ask => unreachable!("WindowCloseAction 不包含 ask"),
    }

    Ok(())
}

/// 遥测事件（opt-in 才入队）。
#[tauri::command]
pub async fn telemetry_event(
    state: State<'_, TauriState>,
    name: String,
    props: serde_json::Value,
) -> Result<(), AppError> {
    routes::system::telemetry_event(&state.ctx, name, props).await
}

/// 全部命令名（清单供测试核对数量、命名与命名空间覆盖）。
#[cfg(test)]
pub const COMMAND_NAMES: [&str; 44] = [
    "capture_submit",
    "capture_draft_get",
    "capture_draft_save",
    "task_list",
    "task_get",
    "task_update",
    "task_archive",
    "task_delete",
    "breakdown_begin",
    "breakdown_regenerate",
    "breakdown_apply",
    "breakdown_cancel",
    "session_start",
    "session_pause",
    "session_resume",
    "session_finish",
    "session_extend",
    "session_active",
    "blocker_options",
    "blocker_apply",
    "plan_get",
    "plan_set_energy",
    "plan_set_items",
    "plan_replan",
    "evidence_list",
    "review_day",
    "compassion_get",
    "time_overview",
    "settings_get",
    "settings_set",
    "consent_set",
    "llm_profile_save",
    "llm_profile_delete",
    "llm_profile_activate",
    "llm_test_connection",
    "plan_chat_status",
    "plan_chat_send",
    "privacy_export",
    "privacy_delete_all",
    "crisis_check",
    "bar_toggle",
    "window_show",
    "window_close_action",
    "telemetry_event",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_count_matches_contract() {
        // 技术方案 §3.3.9 与 api-docs 冻结 44 条；`task_get` 已随任务返回步骤，
        // 不需要额外的步骤查询命令；`time_overview` 为时间页新增的只读命令；
        // `window_close_action` 为关闭确认框的回传命令。
        assert_eq!(COMMAND_NAMES.len(), 44);
        let mut sorted = COMMAND_NAMES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), COMMAND_NAMES.len(), "命令名不得重复");
    }

    #[test]
    fn all_commands_are_snake_case() {
        for name in COMMAND_NAMES {
            assert!(
                name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{name} 必须为 snake_case"
            );
        }
    }

    #[test]
    fn namespaces_match_design() {
        // (前缀, 该命名空间下应有的一条命令)。`system` 组的命令不带统一前缀。
        let expected: [(&str, &str); 12] = [
            ("capture_", "capture_submit"),
            ("task_", "task_list"),
            ("breakdown_", "breakdown_begin"),
            ("session_", "session_start"),
            ("blocker_", "blocker_options"),
            ("plan_", "plan_get"),
            ("review_", "review_day"),
            ("time_", "time_overview"),
            ("settings_", "settings_get"),
            ("llm_", "llm_profile_save"),
            ("privacy_", "privacy_export"),
            ("", "crisis_check"),
        ];
        for (ns, required) in expected {
            assert!(
                COMMAND_NAMES.iter().any(|n| *n == required),
                "缺少命名空间 {ns} 的命令 {required}"
            );
        }
        // 规划对话 2 条
        for name in ["plan_chat_status", "plan_chat_send"] {
            assert!(COMMAND_NAMES.contains(&name), "缺少规划对话命令 {name}");
        }
        // system 组必须五条齐全
        for name in [
            "crisis_check",
            "bar_toggle",
            "window_show",
            "window_close_action",
            "telemetry_event",
        ] {
            assert!(COMMAND_NAMES.contains(&name), "缺少 system 命令 {name}");
        }
    }

    /// 前后端命令表必须逐字一致。
    ///
    /// 技术方案 3.3.4 原计划用 tauri-specta 生成 `ipc.ts`；实际是手写（见
    /// change-report 的偏差说明），而 CR-003/CR-013 两次契约漂移正来自「手写
    /// 类型与后端不同步」。这条测试把两份清单钉在一起：任何一侧改漏都会在
    /// `cargo test` 里炸掉，而不是等到运行时才发现。
    #[test]
    fn ipc_ts_command_list_matches_handlers() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/lib/ipc.ts");
        let source = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("读不到前端契约文件 {}: {e}", path.display())
        });

        // 只取 `IPC_COMMAND_NAMES` 数组这一段，避免把注释里的命令名算进来。
        let start = source
            .find("export const IPC_COMMAND_NAMES")
            .expect("ipc.ts 必须导出 IPC_COMMAND_NAMES");
        let body = &source[start..];
        let end = body.find("] as const").expect("IPC_COMMAND_NAMES 需要以 `] as const` 结尾");
        let frontend: Vec<String> = body[..end]
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                let rest = line.strip_prefix('"')?;
                let (name, _) = rest.split_once('"')?;
                Some(name.to_string())
            })
            .collect();

        assert_eq!(
            frontend.len(),
            COMMAND_NAMES.len(),
            "命令数不一致：前端 {} 条，后端 {} 条",
            frontend.len(),
            COMMAND_NAMES.len()
        );
        for name in COMMAND_NAMES {
            assert!(
                frontend.iter().any(|f| f == name),
                "后端注册了 {name}，但前端 ipc.ts 的 IPC_COMMAND_NAMES 没有它"
            );
        }
        for name in &frontend {
            assert!(
                COMMAND_NAMES.contains(&name.as_str()),
                "前端 ipc.ts 引用了 {name}，但后端没有注册该命令"
            );
        }
    }
}

//! 构建脚本：声明应用自定义命令并运行 tauri-build。
//!
//! `AppManifest::commands` 让 tauri-build 为本应用命令自动生成
//! `allow-<command>` / `deny-<command>` 权限；没有这一步，`capabilities/*.json`
//! 里就没有可引用的权限标识，所有 `invoke` 都会被 ACL 拒绝。
//!
//! 清单必须与 `src/commands.rs` 的 `#[tauri::command]` 一一对应。

const APP_COMMANDS: &[&str] = &[
    // capture
    "capture_submit",
    "capture_draft_get",
    "capture_draft_save",
    // task
    "task_list",
    "task_get",
    "task_update",
    "task_archive",
    "task_delete",
    // breakdown（AI 拆解 + 用户确认落步骤）
    "breakdown_begin",
    "breakdown_regenerate",
    "breakdown_apply",
    "breakdown_cancel",
    // session
    "session_start",
    "session_pause",
    "session_resume",
    "session_finish",
    "session_extend",
    "session_active",
    // blocker / plan / review
    "blocker_options",
    "blocker_apply",
    "plan_get",
    "plan_set_energy",
    "plan_set_items",
    "plan_replan",
    "evidence_list",
    "review_day",
    "compassion_get",
    // time（主窗：时间页只读总览）
    "time_overview",
    // settings / privacy
    "settings_get",
    "settings_set",
    "consent_set",
    // llm（设置窗：模型连接）
    "llm_profile_save",
    "llm_profile_delete",
    "llm_profile_activate",
    "llm_test_connection",
    // plan chat（主窗：规划对话）
    "plan_chat_status",
    "plan_chat_send",
    "privacy_export",
    "privacy_delete_all",
    // system
    "crisis_check",
    "bar_toggle",
    "window_show",
    "window_close_action",
    "telemetry_event",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS)),
    )
    .expect("failed to run tauri-build");
}

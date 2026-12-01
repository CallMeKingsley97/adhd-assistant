//! Tauri 应用入口。

mod bridge;
mod commands;
mod fullscreen;
mod platform;
mod state;

use tauri::Manager;

/// 命令注册表。新增命令必须同步加到这里与 `src/lib/ipc.ts`。
macro_rules! handlers {
    () => {
        tauri::generate_handler![
            commands::capture_submit,
            commands::capture_draft_get,
            commands::capture_draft_save,
            commands::task_list,
            commands::task_get,
            commands::task_update,
            commands::task_archive,
            commands::task_delete,
            commands::breakdown_begin,
            commands::breakdown_regenerate,
            commands::breakdown_apply,
            commands::breakdown_cancel,
            commands::session_start,
            commands::session_pause,
            commands::session_resume,
            commands::session_finish,
            commands::session_extend,
            commands::session_active,
            commands::blocker_options,
            commands::blocker_apply,
            commands::plan_get,
            commands::plan_set_energy,
            commands::plan_set_items,
            commands::plan_replan,
            commands::evidence_list,
            commands::review_day,
            commands::compassion_get,
            commands::time_overview,
            commands::settings_get,
            commands::settings_set,
            commands::consent_set,
            commands::llm_profile_save,
            commands::llm_profile_delete,
            commands::llm_profile_activate,
            commands::llm_test_connection,
            commands::plan_chat_status,
            commands::plan_chat_send,
            commands::privacy_export,
            commands::privacy_delete_all,
            commands::crisis_check,
            commands::bar_toggle,
            commands::window_show,
            commands::telemetry_event,
        ]
    };
}

/// 应用启动。
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,adhd_tauri=debug,adhd_shell=debug".into()),
        )
        .init();

    tauri::Builder::default()
        // 单实例：第二次启动唤起已有窗口，而不是开第二个进程
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        // dialog / fs / clipboard 三个插件曾经初始化过，但没有任何 capability
        // 或代码路径使用它们：导出走 Rust 侧 `std::fs`，复制走系统快捷键。
        // 留着只会把无用代码编进二进制、扩大攻击面。
        .setup(|app| {
            let state = state::TauriState::bootstrap(app.handle())
                .map_err(|e| format!("bootstrap failed: {e}"))?;

            // 事件桥 + 调度器需要在 async 运行时里跑。
            // `AppContext` 是克隆廉价的（db/platform/clock 都是 Arc），先取出副本再 manage。
            let ctx = state.ctx.clone();
            let handle = app.handle().clone();
            let bus = ctx.bus.clone();
            let ctx_for_scheduler = ctx.clone();
            tauri::async_runtime::spawn(async move {
                bridge::spawn_bridge(handle, bus);
                adhd_shell::scheduler::spawn_loops(ctx_for_scheduler);
            });

            // 启动后收尾（热键、悬浮条、草稿恢复提示）
            let ctx_after = ctx.clone();
            tauri::async_runtime::spawn(async move {
                state::after_setup(&ctx_after).await;
            });

            app.manage(state);
            Ok(())
        })
        // 主窗关闭 = 隐藏到托盘，而不是退出
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(handlers!())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// 移动端入口占位（M2 不承诺移动端，但 Tauri 需要该符号）。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run_mobile() {
    run();
}

//! Tauri 应用入口。

mod bridge;
mod commands;
mod fullscreen;
mod platform;
mod state;
mod tray;

use tauri::{Emitter, Manager};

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
            commands::window_close_action,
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
                let _ = w.unminimize();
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

            // 托盘在 bootstrap 之后、状态 manage 之前创建一次；失败只降级，不阻断启动。
            let tray_available = match tray::create_tray(app.handle(), &state.ctx.settings_now().locale)
            {
                Ok(()) => true,
                Err(err) => {
                    tracing::warn!(
                        target: "adhd_tauri",
                        error = %err,
                        "tray icon unavailable; close-to-tray falls back to quit"
                    );
                    false
                }
            };
            app.manage(tray::TrayAvailability {
                available: tray_available,
            });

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

            app.manage(state);

            // 窗口在状态就绪之后才创建。
            //
            // Tauri 会在 `setup()` **之前**按 `tauri.conf.json` 建好所有窗口
            // （`create` 默认为 true）。此时 `TauriState` 还没 `manage()`，
            // 而首次安装要建库、迁移、首次访问 Keychain（macOS 还会弹系统授权框），
            // 页面 JS 往往抢先就绪并发起 `settings_get`，命中
            // 「state not managed」——前端只水合一次设置，失败后
            // `consentVersion` 永远为空，同意卡就永久卡在「设置还没加载完」。
            //
            // 改为在这里按配置逐个建窗口：命令可用性与窗口可见性同时成立，
            // 不再存在「页面已就绪、后端还没装好」的窗口期。
            if let Err(err) = create_configured_windows(app.handle()) {
                // 主窗是应用唯一的常驻入口，建不出来就没有可用界面；
                // 其余窗口可在首次使用时由 platform 层按需重建，失败只降级。
                tracing::warn!(target: "adhd_tauri", error = %err, "create windows failed");
                if app.get_webview_window("main").is_none() {
                    return Err(format!("create main window: {err}").into());
                }
            }

            // 启动后收尾（热键、悬浮条、草稿恢复提示）。
            //
            // 必须排在建窗之后：`set_bar_visible` 在悬浮条窗口不存在时会
            // 按需创建它，与上面的批量建窗并发抢同一个 label 会有一个失败。
            let ctx_after = ctx.clone();
            tauri::async_runtime::spawn(async move {
                state::after_setup(&ctx_after).await;
            });

            // 主窗可见性兜底：窗口被隐藏了，应用就没有可用入口。
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.show();
            }

            Ok(())
        })
        // 主窗关闭按 closeBehavior 分流：询问 / 隐藏到托盘 / 退出。
        .on_window_event(|window, event| {
            let tauri::WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if window.label() != "main" {
                return;
            }
            api.prevent_close();

            let app = window.app_handle();
            let tray_available = app
                .try_state::<tray::TrayAvailability>()
                .map(|state| state.available)
                .unwrap_or(false);

            let action = match app.try_state::<state::TauriState>() {
                Some(state) => tray::close_request_action(
                    state.ctx.settings_now().close_behavior,
                    tray_available,
                ),
                None => {
                    // 启动早期状态尚未就绪：托盘可用则隐藏，否则退出，绝不留在
                    // 一个没有任何入口的隐藏窗口里。
                    tracing::warn!(target: "adhd_tauri", "close requested before state ready");
                    if tray_available {
                        tray::CloseRequestAction::Hide
                    } else {
                        tray::CloseRequestAction::Quit
                    }
                }
            };

            match action {
                tray::CloseRequestAction::Hide => {
                    if let Err(err) = window.hide() {
                        tracing::warn!(target: "adhd_tauri", error = %err, "hide main window failed");
                    }
                }
                tray::CloseRequestAction::Quit => app.exit(0),
                tray::CloseRequestAction::Prompt => {
                    // 窗口定向事件：只发给 main，不经 EventBus 广播到其他窗口。
                    if let Err(err) = window.emit(tray::EVENT_CLOSE_REQUESTED, ()) {
                        tracing::warn!(
                            target: "adhd_tauri",
                            error = %err,
                            "close-requested emit failed"
                        );
                        if tray_available {
                            let _ = window.hide();
                        } else {
                            app.exit(0);
                        }
                    }
                }
            }
        })
        .invoke_handler(handlers!())
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = event
            {
                if !has_visible_windows {
                    tray::reveal_main(app_handle);
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}

/// 移动端入口占位（M2 不承诺移动端，但 Tauri 需要该符号）。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run_mobile() {
    run();
}

/// 按 `tauri.conf.json` 创建全部窗口。
///
/// 所有窗口都带 `"create": false`，由这里在 `TauriState` 就绪后统一创建：
/// 让「命令可用」与「页面可加载」在时间上重合，消除首启竞态。
/// 已存在的窗口跳过，保证重复调用幂等。
fn create_configured_windows(app: &tauri::AppHandle) -> tauri::Result<()> {
    for config in &app.config().app.windows {
        if app.get_webview_window(&config.label).is_some() {
            continue;
        }
        tauri::WebviewWindowBuilder::from_config(app, config)?.build()?;
    }
    Ok(())
}

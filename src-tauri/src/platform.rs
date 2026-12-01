//! `TauriPlatform`：把 [`adhd_shell::Platform`] 落到 Tauri 的窗口/托盘/热键插件上。
//!
//! 关键约束（技术方案 3.5）：
//! - `capture` 与 `bar` 窗口**不得抢占前台焦点**：显示时用 `show()` 而非 `set_focus()`，
//!   并在 macOS 上依赖 `tauri.conf.json` 的 `focus: false` + 非激活面板；
//! - 全屏应用检测：macOS 用 CGWindowList（`src/fullscreen.rs`），Windows 待接；
//! - 热键注册失败必须返回 `PlatformError::HotkeyConflict`（E012）。

use std::collections::HashMap;
use std::sync::Mutex;

use adhd_shell::platform::{BarState, Platform, PlatformError, WindowLabel};
use async_trait::async_trait;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Tauri 平台实现。
pub struct TauriPlatform {
    app: AppHandle,
    /// 已注册的热键（accelerator → action），注销时需要。
    hotkeys: Mutex<HashMap<String, String>>,
    /// 悬浮条最近一次广播的状态（新窗口创建时补发）。
    last_bar_state: Mutex<BarState>,
}

impl TauriPlatform {
    /// 捕获窗的默认输入态尺寸（与 `tauri.conf.json` 一致）。
    const CAPTURE_HEIGHT: f64 = 64.0;

    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            hotkeys: Mutex::new(HashMap::new()),
            last_bar_state: Mutex::new(BarState::hidden()),
        }
    }

    /// 把捕获窗恢复到输入态高度。
    ///
    /// 高度常量是**逻辑像素**，必须用 `LogicalSize`：用 `PhysicalSize` 会
    /// 在 Retina（2x）上把 64 逻辑高的输入条缩成 32，结果卡反而被裁。
    fn reset_capture_height(&self, win: &tauri::WebviewWindow) -> Result<(), PlatformError> {
        let width = win
            .outer_size()
            .map_err(|e| PlatformError::Other(format!("capture size: {e}")))?
            .width as f64
            / win.scale_factor().unwrap_or(1.0);
        win.set_size(tauri::LogicalSize::new(width, Self::CAPTURE_HEIGHT))
            .map_err(|e| PlatformError::Other(format!("reset capture height: {e}")))
    }

    /// 取已有窗口；不存在时按 label 重建（webview 崩溃后恢复）。
    fn ensure_window(&self, label: WindowLabel) -> Result<tauri::WebviewWindow, PlatformError> {
        if let Some(w) = self.app.get_webview_window(label.as_str()) {
            return Ok(w);
        }
        let (url, w, h, transparent, top) = match label {
            WindowLabel::Main => ("index.html", 900.0, 700.0, false, false),
            WindowLabel::Capture => ("capture.html", 560.0, 64.0, true, true),
            WindowLabel::Bar => ("bar.html", 320.0, 44.0, true, true),
            WindowLabel::Settings => ("settings.html", 720.0, 640.0, false, false),
        };
        let builder = WebviewWindowBuilder::new(&self.app, label.as_str(), WebviewUrl::App(url.into()))
            .title(match label {
                WindowLabel::Main => "ADHD 卡点救援",
                WindowLabel::Capture => "记下一个念头",
                WindowLabel::Bar => "此刻",
                WindowLabel::Settings => "设置",
            })
            .inner_size(w, h)
            .visible(false)
            .focused(false)
            .decorations(matches!(label, WindowLabel::Main | WindowLabel::Settings))
            .transparent(transparent)
            .always_on_top(top)
            .skip_taskbar(matches!(label, WindowLabel::Capture | WindowLabel::Bar));

        builder
            .build()
            .map_err(|e| PlatformError::Other(format!("create window {}: {e}", label.as_str())))
    }
}

#[async_trait]
impl Platform for TauriPlatform {
    async fn show_window(&self, label: WindowLabel) -> Result<(), PlatformError> {
        let win = self.ensure_window(label)?;
        // 托盘 / Dock 恢复主窗时，窗口可能仍是最小化状态：先还原再显示，
        // 否则任务栏图标只闪一下，用户看不到窗口。
        if label == WindowLabel::Main {
            let _ = win.unminimize();
        }
        // 捕获窗每次重新出现都回到输入态尺寸：结果卡/危机卡会让窗口临时变高，
        // 若不复位，下次呼出会看到一大片空白。
        if label == WindowLabel::Capture {
            let _ = self.reset_capture_height(&win);
        }
        win.show()
            .map_err(|e| PlatformError::Other(format!("show {}: {e}", label.as_str())))?;
        // 只有 main / settings 允许抢焦点；capture / bar 保持非激活。
        if matches!(label, WindowLabel::Main | WindowLabel::Settings) {
            let _ = win.set_focus();
        }
        Ok(())
    }

    async fn hide_window(&self, label: WindowLabel) -> Result<(), PlatformError> {
        if let Some(win) = self.app.get_webview_window(label.as_str()) {
            // 隐藏时顺手把捕获窗恢复成输入条高度：用户可能是在结果态按 Esc
            // 直接关掉的，下次唤出不该看到一片空白。
            if label == WindowLabel::Capture {
                let _ = self.reset_capture_height(&win);
            }
            win.hide()
                .map_err(|e| PlatformError::Other(format!("hide {}: {e}", label.as_str())))?;
        }
        Ok(())
    }

    async fn set_window_height(&self, label: WindowLabel, height: f64) -> Result<(), PlatformError> {
        let win = self.ensure_window(label)?;
        // `height` 是逻辑像素（见 `routes::capture::height`），必须走 LogicalSize。
        let scale = win.scale_factor().unwrap_or(1.0);
        let width = win
            .outer_size()
            .map_err(|e| PlatformError::Other(format!("size {}: {e}", label.as_str())))?
            .width as f64
            / scale;
        win.set_size(tauri::LogicalSize::new(width, height))
            .map_err(|e| PlatformError::Other(format!("resize {}: {e}", label.as_str())))
    }

    async fn set_bar_visible(&self, visible: bool) -> Result<bool, PlatformError> {
        let win = self.ensure_window(WindowLabel::Bar)?;
        if visible {
            win.show()
                .map_err(|e| PlatformError::Other(format!("show bar: {e}")))?;
            // 定位到主屏右上角（吸附基线；用户拖动后由几何持久化覆盖）
            if let Ok(Some(monitor)) = win.current_monitor() {
                let size = win
                    .outer_size()
                    .map_err(|e| PlatformError::Other(format!("bar size: {e}")))?;
                let pos = monitor.position();
                let msize = monitor.size();
                let x = pos.x + msize.width as i32 - size.width as i32 - 16;
                let y = pos.y + 12;
                let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
            }
        } else {
            win.hide()
                .map_err(|e| PlatformError::Other(format!("hide bar: {e}")))?;
        }
        if let Ok(mut state) = self.last_bar_state.lock() {
            if !visible {
                state.mode = adhd_shell::platform::BarMode::Hidden;
            }
        }
        Ok(visible)
    }

    async fn register_hotkey(&self, accelerator: &str, action: &str) -> Result<(), PlatformError> {
        let shortcut: Shortcut = accelerator
            .parse()
            .map_err(|e| PlatformError::Other(format!("invalid accelerator {accelerator}: {e}")))?;

        let action_owned = action.to_string();
        self.app
            .global_shortcut()
            .on_shortcut(shortcut, move |app, _sc, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                match action_owned.as_str() {
                    "capture" => {
                        if let Some(w) = app.get_webview_window("capture") {
                            let _ = w.show();
                            // 捕获窗需要拿到输入焦点，但窗口本身不激活应用
                            let _ = w.set_focus();
                        }
                    }
                    "bar_toggle" => {
                        // 走设置写入路径，而不是直接 show/hide 窗口。
                        //
                        // 直接切窗口会让设置页的「显示悬浮条」开关与实际可见性
                        // 各说各话：用户用热键藏起悬浮条，设置页仍显示「已显示」，
                        // 下次改别的设置还会把悬浮条重新亮出来。
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let ctx = match app.try_state::<crate::state::TauriState>() {
                                Some(state) => state.ctx.clone(),
                                // 启动早期（state 尚未 manage）按下热键：忽略。
                                None => return,
                            };
                            let current = ctx.settings_now().bar_visible;
                            if let Err(err) =
                                adhd_shell::routes::system::bar_toggle(&ctx, !current).await
                            {
                                tracing::warn!(
                                    target: "adhd_tauri",
                                    code = err.code.as_str(),
                                    "bar hotkey toggle failed"
                                );
                            }
                        });
                    }
                    other => {
                        tracing::warn!(target: "adhd_tauri", other, "unknown hotkey action");
                    }
                }
            })
            .map_err(|e| PlatformError::HotkeyConflict(format!("{accelerator}: {e}")))?;

        if let Ok(mut map) = self.hotkeys.lock() {
            map.insert(accelerator.to_string(), action.to_string());
        }
        Ok(())
    }

    async fn unregister_hotkey(&self, accelerator: &str) -> Result<(), PlatformError> {
        let shortcut: Shortcut = accelerator
            .parse()
            .map_err(|e| PlatformError::Other(format!("invalid accelerator {accelerator}: {e}")))?;
        self.app
            .global_shortcut()
            .unregister(shortcut)
            .map_err(|e| PlatformError::Other(format!("unregister {accelerator}: {e}")))?;
        if let Ok(mut map) = self.hotkeys.lock() {
            map.remove(accelerator);
        }
        Ok(())
    }

    async fn notify(&self, title: &str, body: &str) -> Result<(), PlatformError> {
        use tauri_plugin_notification::NotificationExt;
        self.app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|e| PlatformError::PermissionDenied(format!("notify: {e}")))
    }

    async fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError> {
        use tauri_plugin_autostart::ManagerExt;
        let manager = self.app.autolaunch();
        if enabled {
            manager
                .enable()
                .map_err(|e| PlatformError::Other(format!("enable autostart: {e}")))
        } else {
            manager
                .disable()
                .map_err(|e| PlatformError::Other(format!("disable autostart: {e}")))
        }
    }

    async fn is_fullscreen_app_active(&self) -> Result<bool, PlatformError> {
        // 检测逻辑在 `fullscreen` 模块（macOS 走 CGWindowList，Windows 待真机
        // 兼容矩阵验证）。这里的 `Result` 语义是「查不到」，不是「查了没有」：
        // 调度器只在检测出错时按「没有全屏」处理，绝不误藏悬浮条。
        crate::fullscreen::is_fullscreen_app_active()
            .map_err(PlatformError::Other)
    }

    async fn cursor_display_id(&self) -> Result<Option<String>, PlatformError> {
        // 用主屏作为捕获窗定位的默认显示；多屏精确定位由窗口几何持久化覆盖。
        let monitor = self
            .app
            .primary_monitor()
            .map_err(|e| PlatformError::Other(format!("primary monitor: {e}")))?;
        Ok(monitor.map(|m| m.name().cloned().unwrap_or_else(|| "primary".into())))
    }

    async fn broadcast_bar_state(&self, state: &BarState) -> Result<(), PlatformError> {
        if let Ok(mut last) = self.last_bar_state.lock() {
            *last = state.clone();
        }
        use tauri::Emitter;
        self.app
            .emit_to("bar", "bar://state", state)
            .map_err(|e| PlatformError::Other(format!("emit bar state: {e}")))
    }
}

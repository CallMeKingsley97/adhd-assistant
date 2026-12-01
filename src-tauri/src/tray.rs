//! 系统托盘 / macOS 菜单栏：创建、菜单、恢复主窗与关闭策略。
//!
//! 契约（技术方案 §D4–§D8）：
//! - 托盘在 `setup` 中创建一次，按 id 幂等；
//! - 创建失败不阻断启动，由 [`TrayAvailability`] 记录，关闭策略据此降级；
//! - 关闭确认走主窗定向事件 [`EVENT_CLOSE_REQUESTED`]，不经 EventBus。

use adhd_domain::settings::CloseBehavior;
use adhd_shell::platform::WindowLabel;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::TauriState;

/// 托盘图标 id（幂等创建用）。
pub const TRAY_ID: &str = "main-tray";
/// 菜单项 id：「打开主窗口」。
pub const MENU_OPEN: &str = "tray-open";
/// 菜单项 id：「设置」。
pub const MENU_SETTINGS: &str = "tray-settings";
/// 菜单项 id：「退出程序」。
pub const MENU_QUIT: &str = "tray-quit";
/// 主窗定向事件：请求前端弹出关闭确认框。
pub const EVENT_CLOSE_REQUESTED: &str = "window://close-requested";

/// 托盘是否可用。创建失败时 `available = false`，关闭策略降级为退出。
#[derive(Debug, Clone, Copy)]
pub struct TrayAvailability {
    pub available: bool,
}

/// 托盘菜单文案（启动时按 `AppSettings.locale` 固定一次）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    pub open: &'static str,
    pub settings: &'static str,
    pub quit: &'static str,
    pub tooltip: &'static str,
}

/// `zh*` → 中文；`en*` → 英文；其他 → 中文（产品默认）。
pub fn labels_for_locale(locale: &str) -> TrayLabels {
    let normalized = locale.trim().to_ascii_lowercase();
    if normalized.starts_with("en") {
        TrayLabels {
            open: "Open Main Window",
            settings: "Settings",
            quit: "Quit",
            tooltip: "ADHD Rescue",
        }
    } else {
        TrayLabels {
            open: "打开主窗口",
            settings: "设置",
            quit: "退出程序",
            tooltip: "ADHD 卡点救援",
        }
    }
}

/// 主窗关闭时的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseRequestAction {
    /// 交给前端弹确认框
    Prompt,
    /// 隐藏主窗（托盘可用）
    Hide,
    /// 退出整个应用
    Quit,
}

/// 关闭策略纯函数（技术方案 §D6）。
///
/// 关键约束：`MinimizeToTray` 在托盘不可用时必须返回 `Quit`——
/// 隐藏到不存在入口的托盘会复刻本需求要修的「应用不可达」问题。
pub fn close_request_action(behavior: CloseBehavior, tray_available: bool) -> CloseRequestAction {
    match behavior {
        CloseBehavior::Ask => CloseRequestAction::Prompt,
        CloseBehavior::MinimizeToTray if tray_available => CloseRequestAction::Hide,
        CloseBehavior::MinimizeToTray => CloseRequestAction::Quit,
        CloseBehavior::Quit => CloseRequestAction::Quit,
    }
}

/// `window_close_action` 的 action 参数：类型层面排除 `ask`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowCloseAction {
    MinimizeToTray,
    Quit,
}

impl WindowCloseAction {
    pub fn as_behavior(self) -> CloseBehavior {
        match self {
            WindowCloseAction::MinimizeToTray => CloseBehavior::MinimizeToTray,
            WindowCloseAction::Quit => CloseBehavior::Quit,
        }
    }
}

/// 创建托盘图标。已存在则直接返回，重复调用不会创建第二个图标。
pub fn create_tray(app: &AppHandle, locale: &str) -> tauri::Result<()> {
    if app.tray_by_id(TRAY_ID).is_some() {
        return Ok(());
    }

    let labels = labels_for_locale(locale);
    let open = MenuItem::with_id(app, MENU_OPEN, labels.open, true, None::<&str>)?;
    let settings = MenuItem::with_id(app, MENU_SETTINGS, labels.settings, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, labels.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &settings, &separator, &quit])?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("default window icon".into()))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip(labels.tooltip)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reveal_main(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => reveal_main(app),
            MENU_SETTINGS => reveal_window(app, WindowLabel::Settings),
            MENU_QUIT => app.exit(0),
            _ => {}
        })
        .build(app)?;

    Ok(())
}

/// 恢复并聚焦主窗（托盘左键 / 菜单 / macOS Dock Reopen）。
pub fn reveal_main(app: &AppHandle) {
    reveal_window(app, WindowLabel::Main);
}

fn reveal_window(app: &AppHandle, label: WindowLabel) {
    // `TauriState` 就绪时走平台抽象，保证最小化还原、崩溃重建等逻辑一致。
    if let Some(state) = app.try_state::<TauriState>() {
        let ctx = state.ctx.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = ctx.platform.show_window(label).await {
                tracing::warn!(
                    target: "adhd_tauri",
                    window = label.as_str(),
                    error = %err,
                    "tray show window failed"
                );
            }
        });
        return;
    }
    // 启动早期（state 尚未 manage）：直接操作已有窗口，不阻塞托盘响应。
    if let Some(win) = app.get_webview_window(label.as_str()) {
        let _ = win.unminimize();
        let _ = win.show();
        if matches!(label, WindowLabel::Main | WindowLabel::Settings) {
            let _ = win.set_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_request_action_matches_fallback_matrix() {
        assert_eq!(
            close_request_action(CloseBehavior::Ask, true),
            CloseRequestAction::Prompt
        );
        assert_eq!(
            close_request_action(CloseBehavior::Ask, false),
            CloseRequestAction::Prompt
        );
        assert_eq!(
            close_request_action(CloseBehavior::MinimizeToTray, true),
            CloseRequestAction::Hide
        );
        assert_eq!(
            close_request_action(CloseBehavior::MinimizeToTray, false),
            CloseRequestAction::Quit,
            "托盘不可用时绝不能隐藏主窗"
        );
        assert_eq!(
            close_request_action(CloseBehavior::Quit, true),
            CloseRequestAction::Quit
        );
        assert_eq!(
            close_request_action(CloseBehavior::Quit, false),
            CloseRequestAction::Quit
        );
    }

    #[test]
    fn labels_follow_locale() {
        assert_eq!(labels_for_locale("zh-CN").open, "打开主窗口");
        assert_eq!(labels_for_locale("zh-CN").settings, "设置");
        assert_eq!(labels_for_locale("zh-CN").quit, "退出程序");

        assert_eq!(labels_for_locale("en-US").open, "Open Main Window");
        assert_eq!(labels_for_locale("en-US").settings, "Settings");
        assert_eq!(labels_for_locale("en-US").quit, "Quit");

        // 空串与未知语言按产品默认（中文）兜底。
        assert_eq!(labels_for_locale("").open, "打开主窗口");
        assert_eq!(labels_for_locale("fr-FR").open, "打开主窗口");
    }

    #[test]
    fn window_close_action_maps_to_behavior() {
        assert_eq!(
            WindowCloseAction::MinimizeToTray.as_behavior(),
            CloseBehavior::MinimizeToTray
        );
        assert_eq!(WindowCloseAction::Quit.as_behavior(), CloseBehavior::Quit);
    }

    #[test]
    fn close_action_wire_values_exclude_ask() {
        assert_eq!(
            serde_json::from_str::<WindowCloseAction>("\"minimize_to_tray\"").unwrap(),
            WindowCloseAction::MinimizeToTray
        );
        assert_eq!(
            serde_json::from_str::<WindowCloseAction>("\"quit\"").unwrap(),
            WindowCloseAction::Quit
        );
        assert!(
            serde_json::from_str::<WindowCloseAction>("\"ask\"").is_err(),
            "action 必须在类型层面排除 ask"
        );
    }

    #[test]
    fn labels_tooltip_and_locale_normalization() {
        assert_eq!(labels_for_locale("en-US").tooltip, "ADHD Rescue");
        assert_eq!(labels_for_locale("en").open, "Open Main Window");
        assert_eq!(
            labels_for_locale(" EN-us ").quit,
            "Quit",
            "大小写与空白需归一化"
        );
        assert_eq!(labels_for_locale("zh-CN").tooltip, "ADHD 卡点救援");
        assert_eq!(labels_for_locale("zh").settings, "设置");
        assert_eq!(
            labels_for_locale("ja-JP").tooltip,
            "ADHD 卡点救援",
            "未知语言按产品默认（中文）兜底"
        );
    }

    #[test]
    fn close_event_name_matches_frontend_contract() {
        assert_eq!(EVENT_CLOSE_REQUESTED, "window://close-requested");
    }
}

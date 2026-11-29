//! 平台抽象：窗口 / 托盘 / 热键 / 通知 / 自启 / 空闲 / 全屏。
//!
//! 命令层只依赖本 trait，不出现任何 `#[cfg(target_os)]`。
//! `src-tauri` 注入真实实现（`TauriPlatform`），单测注入 [`NoopPlatform`]。

use adhd_domain::error::{AppError, ErrorCode};
use async_trait::async_trait;

/// 平台能力错误。命令层统一映射到 E013（系统权限缺失）或 E012（热键冲突）。
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    /// 热键被其他应用占用。
    #[error("hotkey conflict: {0}")]
    HotkeyConflict(String),
    /// 缺少系统权限（通知 / 辅助功能 / 屏幕录制）。
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    /// 平台不支持该能力（Linux M2 不承诺）。
    #[error("unsupported on this platform: {0}")]
    Unsupported(String),
    /// 其他系统调用失败。
    #[error("platform error: {0}")]
    Other(String),
}

impl From<PlatformError> for AppError {
    fn from(err: PlatformError) -> Self {
        let code = match &err {
            PlatformError::HotkeyConflict(_) => ErrorCode::E012,
            PlatformError::PermissionDenied(_) => ErrorCode::E013,
            PlatformError::Unsupported(_) => ErrorCode::E013,
            PlatformError::Other(_) => ErrorCode::E015,
        };
        AppError::new(code).with_detail(err.to_string())
    }
}

/// 四个窗口的逻辑标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowLabel {
    Main,
    Capture,
    Bar,
    Settings,
}

impl WindowLabel {
    /// Tauri 侧的窗口 label（与 `tauri.conf.json` 一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            WindowLabel::Main => "main",
            WindowLabel::Capture => "capture",
            WindowLabel::Bar => "bar",
            WindowLabel::Settings => "settings",
        }
    }
}

/// 悬浮条的模式。`capture_hint` 仅用于「今天什么都没记」时的引导态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarMode {
    Hidden,
    Idle,
    Running,
    Paused,
    Overtime,
    CaptureHint,
}

impl BarMode {
    pub fn as_str(self) -> &'static str {
        match self {
            BarMode::Hidden => "hidden",
            BarMode::Idle => "idle",
            BarMode::Running => "running",
            BarMode::Paused => "paused",
            BarMode::Overtime => "overtime",
            BarMode::CaptureHint => "capture_hint",
        }
    }
}

/// 悬浮条状态（`bar://state` 事件载荷）。
///
/// 字段与前端 `src/lib/ipc.ts::BarState` 一一对应：悬浮条窗口的 capability
/// 只有会话控制命令，`sessionId` 必须从这里带回，否则暂停/继续无从下手。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarState {
    pub mode: BarMode,
    /// 当前任务标题（无会话时为「下一件」的标题）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 剩余秒数（无会话时为 `None`）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_sec: Option<u32>,
    /// 超时秒数（未超时为 `None`）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overtime_sec: Option<u32>,
    /// 今天还没做的任务数
    pub idle_count: u32,
    /// 活跃会话 id（无会话时为 `None`）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl BarState {
    /// 隐藏态。
    pub fn hidden() -> Self {
        BarState {
            mode: BarMode::Hidden,
            title: None,
            remaining_sec: None,
            overtime_sec: None,
            idle_count: 0,
            session_id: None,
        }
    }

    /// 无活跃会话时的空闲态。
    pub fn idle(next_title: Option<String>, idle_count: u32) -> Self {
        BarState {
            mode: BarMode::Idle,
            title: next_title,
            remaining_sec: None,
            overtime_sec: None,
            idle_count,
            session_id: None,
        }
    }
}

/// 平台能力集合。
#[async_trait]
pub trait Platform: Send + Sync {
    /// 显示（必要时创建）一个窗口。`capture` / `bar` 不得抢占前台焦点。
    async fn show_window(&self, label: WindowLabel) -> Result<(), PlatformError>;

    /// 隐藏窗口。
    async fn hide_window(&self, label: WindowLabel) -> Result<(), PlatformError>;

    /// 调整窗口高度（宽度不变）。
    ///
    /// 捕获窗是固定 560×64 的输入条，但解析结果与危机转介卡片高出很多；
    /// WebView 无法改变原生窗口尺寸，必须由这一侧临时加高再恢复。
    async fn set_window_height(&self, label: WindowLabel, height: f64) -> Result<(), PlatformError>;

    /// 设置悬浮条可见性，返回实际生效值。
    async fn set_bar_visible(&self, visible: bool) -> Result<bool, PlatformError>;

    /// 注册/更新全局热键。
    async fn register_hotkey(&self, accelerator: &str, action: &str) -> Result<(), PlatformError>;

    /// 注销全局热键。
    async fn unregister_hotkey(&self, accelerator: &str) -> Result<(), PlatformError>;

    /// 发送系统通知（用户未开启通知时由调用方跳过）。
    async fn notify(&self, title: &str, body: &str) -> Result<(), PlatformError>;

    /// 设置开机自启。
    async fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError>;

    /// 当前是否有全屏应用在前台（用于自动隐藏悬浮条）。
    async fn is_fullscreen_app_active(&self) -> Result<bool, PlatformError>;

    /// 光标所在显示器的标识（capture 窗定位用）。
    async fn cursor_display_id(&self) -> Result<Option<String>, PlatformError>;

    /// 推送悬浮条状态。实现方负责发给 `bar` 窗口。
    async fn broadcast_bar_state(&self, state: &BarState) -> Result<(), PlatformError>;
}

/// 空实现：用于单测与无 GUI 环境。所有操作都是 no-op。
pub struct NoopPlatform;

#[async_trait]
impl Platform for NoopPlatform {
    async fn show_window(&self, _label: WindowLabel) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn hide_window(&self, _label: WindowLabel) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn set_window_height(&self, _label: WindowLabel, _height: f64) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn set_bar_visible(&self, visible: bool) -> Result<bool, PlatformError> {
        Ok(visible)
    }
    async fn register_hotkey(&self, _acc: &str, _act: &str) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn unregister_hotkey(&self, _acc: &str) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn notify(&self, _title: &str, _body: &str) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn set_autostart(&self, _enabled: bool) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn is_fullscreen_app_active(&self) -> Result<bool, PlatformError> {
        Ok(false)
    }
    async fn cursor_display_id(&self) -> Result<Option<String>, PlatformError> {
        Ok(None)
    }
    async fn broadcast_bar_state(&self, _state: &BarState) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_conflict_maps_to_e012() {
        let e: AppError = PlatformError::HotkeyConflict("Alt+Shift+Space".into()).into();
        assert_eq!(e.code, ErrorCode::E012);
    }

    #[test]
    fn permission_denied_maps_to_e013() {
        let e: AppError = PlatformError::PermissionDenied("notification".into()).into();
        assert_eq!(e.code, ErrorCode::E013);
    }

    #[test]
    fn window_labels_match_tauri_config() {
        assert_eq!(WindowLabel::Main.as_str(), "main");
        assert_eq!(WindowLabel::Capture.as_str(), "capture");
        assert_eq!(WindowLabel::Bar.as_str(), "bar");
        assert_eq!(WindowLabel::Settings.as_str(), "settings");
    }

    #[tokio::test]
    async fn noop_platform_never_fails() {
        let p = NoopPlatform;
        p.show_window(WindowLabel::Main).await.unwrap();
        assert_eq!(p.set_bar_visible(true).await.unwrap(), true);
        assert!(!p.is_fullscreen_app_active().await.unwrap());
    }

    #[test]
    fn bar_state_serializes_to_frontend_shape() {
        let state = BarState {
            mode: BarMode::Running,
            title: Some("写开题".into()),
            remaining_sec: Some(120),
            overtime_sec: None,
            idle_count: 3,
            session_id: Some("0192f".into()),
        };
        let v = serde_json::to_value(&state).unwrap();
        // 前端 `src/lib/ipc.ts::BarState` 依赖这些键名
        assert_eq!(v["mode"], "running");
        assert_eq!(v["title"], "写开题");
        assert_eq!(v["remainingSec"], 120);
        assert_eq!(v["idleCount"], 3);
        assert_eq!(v["sessionId"], "0192f");
        assert!(v.get("overtimeSec").is_none(), "未超时不应出现 overtimeSec");
    }

    #[test]
    fn idle_bar_state_has_no_session() {
        let v = serde_json::to_value(BarState::idle(None, 0)).unwrap();
        assert_eq!(v["mode"], "idle");
        assert_eq!(v["idleCount"], 0);
        assert!(v.get("sessionId").is_none());
        assert!(v.get("remainingSec").is_none());
    }
}

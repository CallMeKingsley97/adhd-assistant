//! Tauri 事件桥：把 `adhd_shell::EventBus` 接到 Tauri 的 `emit`。
//!
//! 总线是 Rust 内部的广播；前端只看得到这里转发出去的副本。

use adhd_shell::events::AppEvent;
use tauri::{AppHandle, Emitter};

/// 订阅总线并由后台任务转发到所有窗口。
pub fn spawn_bridge(app: AppHandle, bus: adhd_shell::EventBus) -> tokio::task::JoinHandle<()> {
    // 必须有订阅者，否则 `EventBus::emit` 会直接丢弃（防止无界增长）
    let mut rx = bus.subscribe();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(AppEvent { topic, payload }) => {
                    if let Err(err) = app.emit(&topic, payload) {
                        tracing::warn!(target: "adhd_tauri", %topic, %err, "emit failed");
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!(target: "adhd_tauri", skipped, "event subscriber lagged");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

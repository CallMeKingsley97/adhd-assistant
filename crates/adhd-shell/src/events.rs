//! 事件总线：Rust → UI 的 11 类事件。
//!
//! 事件只是**通知**，不是事实源——写库成功后才广播，广播失败不影响命令成功。
//! 命令层通过 [`EventBus::emit`] 发布，`src-tauri` 把总线接到 Tauri 的 `emit`。

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::broadcast;

/// 事件主题（与技术方案 3.2 的事件表一一对应）。
pub mod topic {
    /// 悬浮条状态。
    pub const BAR_STATE: &str = "bar://state";
    /// 会话每秒心跳。
    pub const SESSION_TICK: &str = "session://tick";
    /// 拆解流式增量。
    pub const BREAKDOWN_CHUNK: &str = "breakdown://chunk";
    /// 拆解完成。
    pub const BREAKDOWN_DONE: &str = "breakdown://done";
    /// 其它窗口请求主窗「为某任务打开拆解面板」（跨窗口交接）。
    pub const BREAKDOWN_REQUESTED: &str = "breakdown://requested";
    /// 拆解失败（前端回退规则结果）。
    pub const BREAKDOWN_FAILED: &str = "breakdown://failed";
    /// 任务状态变化。
    pub const TASK_CHANGED: &str = "task://changed";
    /// 计划变化。
    pub const PLAN_CHANGED: &str = "plan://changed";
    /// 需要用户确认同意。
    pub const CONSENT_REQUIRED: &str = "consent://required";
    /// 危机内容拦截。
    pub const CRISIS_TRIGGERED: &str = "crisis://triggered";
    /// 设置变化。
    pub const SETTINGS_CHANGED: &str = "settings://changed";
    /// 发现新版本。
    pub const UPDATE_AVAILABLE: &str = "app://update-available";
}

/// 一条事件。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEvent {
    /// 主题（`topic::*` 之一）。
    pub topic: String,
    /// 载荷（各主题自定义，见 `api-docs.md` §附录）。
    pub payload: serde_json::Value,
}

impl AppEvent {
    /// 构造一条事件。
    pub fn new(topic: &str, payload: impl Serialize) -> Self {
        Self {
            topic: topic.to_string(),
            payload: serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        }
    }
}

/// 广播总线。使用 `tokio::sync::broadcast`，慢订阅者丢弃旧事件而不是阻塞写路径。
#[derive(Clone)]
pub struct EventBus {
    tx: Arc<broadcast::Sender<AppEvent>>,
    /// 是否真的有人订阅（无人订阅时直接丢弃，避免内存增长）。
    has_receiver: Arc<std::sync::atomic::AtomicBool>,
}

impl EventBus {
    /// 容量 256 足够覆盖前端一次渲染周期内的事件洪峰。
    pub const CAPACITY: usize = 256;

    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(Self::CAPACITY);
        Self {
            tx: Arc::new(tx),
            has_receiver: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// 发布事件。广播失败（无订阅者）不算错误。
    pub fn emit(&self, event: AppEvent) {
        if !self.has_receiver.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        // `send` 只在完全没有接收者时返回 Err，这里忽略即可。
        let _ = self.tx.send(event);
    }

    /// 发布一个主题 + 载荷。
    pub fn emit_topic(&self, topic: &str, payload: impl Serialize) {
        self.emit(AppEvent::new(topic, payload));
    }

    /// 订阅事件流。返回的 receiver 可以多个并存。
    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.has_receiver
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.tx.subscribe()
    }

    /// 当前订阅者数量（诊断用）。
    pub fn receiver_count(&self) -> usize {
        self.tx.receiver_count()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emit_without_subscriber_is_silent() {
        let bus = EventBus::new();
        bus.emit_topic(topic::BAR_STATE, serde_json::json!({"visible": true}));
        assert_eq!(bus.receiver_count(), 0);
    }

    #[tokio::test]
    async fn subscriber_receives_events_in_order() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        bus.emit_topic(topic::TASK_CHANGED, serde_json::json!({"n": 1}));
        bus.emit_topic(topic::TASK_CHANGED, serde_json::json!({"n": 2}));

        let a = rx.recv().await.unwrap();
        let b = rx.recv().await.unwrap();
        assert_eq!(a.payload["n"], 1);
        assert_eq!(b.payload["n"], 2);
        assert_eq!(a.topic, topic::TASK_CHANGED);
    }

    #[test]
    fn every_topic_is_stable_string() {
        let all = [
            topic::BAR_STATE,
            topic::SESSION_TICK,
            topic::BREAKDOWN_CHUNK,
            topic::BREAKDOWN_DONE,
            topic::BREAKDOWN_REQUESTED,
            topic::BREAKDOWN_FAILED,
            topic::TASK_CHANGED,
            topic::PLAN_CHANGED,
            topic::CONSENT_REQUIRED,
            topic::CRISIS_TRIGGERED,
            topic::SETTINGS_CHANGED,
            topic::UPDATE_AVAILABLE,
        ];
        assert_eq!(all.len(), 12, "技术方案 11 类事件 + 跨窗口拆解交接");
        for t in all {
            assert!(t.contains("://"), "事件主题必须带命名空间前缀: {t}");
        }
    }
}

//! 纯本地规则引擎。这一层的所有产出都不依赖网络，且必须可确定性复现。

pub mod blocker;
pub mod breaker;
pub mod capacity;
pub mod compassion;
pub mod crisis;

/// 规则文案（zh-CN）。目录化便于后续加 en-US，不做运行时切换。
pub mod copy {
    /// 规则模式标识（UI 渲染「简化模式」，无贬义）。
    pub const RULE_MODE_LABEL: &str = "简化模式";
    /// 云端不可用时的中性提示。
    pub const CLOUD_UNAVAILABLE_HINT: &str = "智能增强暂时不可用，先用简化模式。";
    /// 配额用尽时的中性提示。
    pub const QUOTA_EXHAUSTED_HINT: &str = "今天的智能次数用完了，简化模式也能用。";
    /// 超时提示。
    pub const TIMEOUT_HINT: &str = "这次生成有点慢，先用规则结果。";
}

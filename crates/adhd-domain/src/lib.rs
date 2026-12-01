//! adhd-domain：纯契约层。
//!
//! 本 crate 只定义类型、状态机与错误码，不依赖 Tauri / SQLite / 网络 / 异步运行时。
//! 上层（store / intelligence / shell）只能消费这里冻结的契约，不得重复定义同名字段。

pub mod blocker;
pub mod breakdown;
pub mod capture;
pub mod error;
pub mod evidence;
pub mod ids;
pub mod llm;
pub mod plan;
pub mod plan_chat;
pub mod session;
pub mod settings;
pub mod task;
pub mod time;

/// 冻结的 JSON Schema（供 intelligence 层校验 AI 输出）
pub mod schema {
    /// 拆解结果 schema（对应技术方案 2.2）
    pub const BREAKDOWN_V1: &str = include_str!("schema/breakdown_v1.json");
    /// 自我关怀话术 schema（对应技术方案 2.6）
    pub const COMPASSION_V1: &str = include_str!("schema/compassion_v1.json");
    /// 卡点解药 schema（对应技术方案 2.5）
    pub const INTERVENTION_V1: &str = include_str!("schema/intervention_v1.json");
}

/// 统一时间类型（UTC）。
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// 统一日期类型（本地日历日）。
pub type Date = chrono::NaiveDate;

/// 返回当前 UTC 时间。集中一处，便于测试替换。
pub fn now() -> Timestamp {
    chrono::Utc::now()
}

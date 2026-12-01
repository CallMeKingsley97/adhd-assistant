//! 业务服务层：43 条命令背后的实现。
//!
//! 命令层（`src-tauri`）只做参数反序列化 + 调用本层 + 错误转换，
//! 本层不依赖 Tauri，可在无 GUI 环境完整单测。
//!
//! **不做 glob 重导出**：各命名空间都有 `get` / `apply` 这类同名函数，
//! 调用方一律用 `routes::task::get(...)` 的显式路径，避免歧义。

pub mod blocker;
pub mod breakdown;
pub mod capture;
pub mod export;
pub mod llm;
pub mod plan;
pub mod plan_chat;
pub mod privacy;
pub mod review;
pub mod session;
pub mod settings;
pub mod system;
pub mod task;
pub mod time;

//! adhd-shell：应用层。
//!
//! 本 crate **不依赖 Tauri**——窗口、托盘、热键等平台能力通过 [`platform::Platform`]
//! trait 抽象，由 `src-tauri` 注入实现。这样：
//! - 命令层可以在无 GUI 的环境下单测（用 `platform::NoopPlatform`）；
//! - macOS / Windows 的平台差异集中在一个 trait 后面，命令层不出现 `#[cfg]`。
//!
//! 结构（技术方案 3.3.3）：
//! - [`AppContext`]：命令层共享状态（db / settings / ai / hub / clock）；
//! - [`commands`]：43 条命令，按 12 个命名空间分文件；
//! - [`consent_gate`]：命令前置同意检查（E010）；
//! - [`routes`]：HTTP 无关的「业务服务层」，命令只是它的薄封装。

pub mod app_context;
pub mod ai_runtime;
pub mod clock;
pub mod consent_gate;
pub mod crash;
pub mod events;
pub mod llm_bootstrap;
pub mod platform;
pub mod routes;
pub mod scheduler;

#[cfg(test)]
pub mod test_support;

pub use app_context::AppContext;
pub use clock::Clock;
pub use events::EventBus;
pub use platform::{NoopPlatform, Platform, PlatformError};

use adhd_domain::error::{AppError, ErrorCode};

/// `AppError::internal` 的便捷构造（`detail` 只允许出现标识符与长度）。
pub fn internal(detail: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::E015).with_detail(detail.into())
}

/// 把 `StoreError` 转成 `AppError`（`StoreError` 已有 `From` 实现，此处仅统一入口）。
pub fn from_store(err: adhd_store::StoreError) -> AppError {
    AppError::from(err)
}

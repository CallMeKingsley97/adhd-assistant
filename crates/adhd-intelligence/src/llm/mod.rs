//! LLM 编排层：Provider 抽象 + Prompt 组装 + 校验重试 + 缓存与预算。
//!
//! 核心契约（技术方案 3.5）：**AI 只做增强，规则永远是兜底**。
//! 任何一条失败路径都必须能退回 [`crate::rules`] 的确定性产出。

pub mod budget;
pub mod cache;
pub mod prompt;
pub mod provider;
pub mod providers;
pub mod sanitize;
pub mod validate;

pub use validate::{
    validate_breakdown, validate_compassion, validate_intervention, validate_plan_chat,
    PlanChatValidationCtx, ValidatedOutcome, ValidatedPlanChat, PLAN_DRAFT_INVALID_KEY,
};

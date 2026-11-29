//! adhd-intelligence：智能层（确定性规则引擎 + 可选 LLM 增强）。
//!
//! 设计原则：**规则永远是兜底与校验者**，AI 只做增强。
//! 任何时刻，即使完全没有网络与 API Key，本 crate 也必须能产出可执行的步骤、
//! 卡点解药与自我关怀话术。

pub mod llm;
pub mod rules;
pub mod safety;

pub use llm::{budget, cache, prompt, provider, providers, validate};
pub use rules::*;
pub use safety::{crisis_error, ensure_safe, precheck, referral_copy};

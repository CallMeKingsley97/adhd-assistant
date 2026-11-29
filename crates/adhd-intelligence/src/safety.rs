//! 危机预检的统一入口。所有会接触用户原文的命令都先过这里。
//!
//! 硬约束：**命中危机时绝不发起任何网络请求**（技术方案 4.4）。

use adhd_domain::error::{AppError, ErrorCode};

pub use crate::rules::crisis::{
    detect, referral_copy, CrisisDetection, CrisisLayer, CrisisVerdict, REFERRAL_COPY,
};

/// 预检结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Precheck {
    pub detection: CrisisDetection,
    /// 是否允许继续后续流程（含网络增强）
    pub may_proceed: bool,
}

/// 对用户输入做危机预检。
///
/// - 命中 `Crisis` → `may_proceed = false`，调用方必须返回 [`crisis_error`]
/// - 其余情况 → `may_proceed = true`
pub fn precheck(text: &str) -> Precheck {
    let detection = detect(text);
    let may_proceed = detection.verdict != CrisisVerdict::Crisis;
    Precheck {
        detection,
        may_proceed,
    }
}

/// 把危机结果转成统一错误。UI 收到 E011 后渲染 `CrisisCard`。
pub fn crisis_error() -> AppError {
    AppError::new(ErrorCode::E011).with_key("error.crisis_intercepted")
}

/// 便捷封装：命中即返回 Err(E011)。
pub fn ensure_safe(text: &str) -> Result<Precheck, AppError> {
    let result = precheck(text);
    if result.may_proceed {
        Ok(result)
    } else {
        Err(crisis_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_direct_crisis_expression() {
        let err = ensure_safe("我不想活了").expect_err("必须拦截");
        assert_eq!(err.code, ErrorCode::E011);
        assert!(!err.retryable, "危机拦截不可重试");
    }

    #[test]
    fn allows_negated_expression() {
        let out = ensure_safe("我不会自杀的，放心").expect("否定语境不应转介");
        assert!(out.may_proceed);
    }

    #[test]
    fn allows_normal_task() {
        assert!(ensure_safe("写周报").unwrap().may_proceed);
    }

    #[test]
    fn crisis_error_has_correct_key() {
        let e = crisis_error();
        assert_eq!(e.code, ErrorCode::E011);
        assert_eq!(e.message_key, "error.crisis_intercepted");
    }

    #[test]
    fn referral_copy_contains_all_hotlines() {
        let copy = referral_copy();
        assert!(copy.contains("12356"));
        assert!(copy.contains("010-82951332"));
        assert!(copy.contains("120"));
        assert!(copy.contains("我不是医疗专业人员"), "必须声明 AI 身份边界");
    }

    #[test]
    fn precheck_reports_layer() {
        let p = precheck("我想轻生");
        assert_eq!(p.detection.verdict, CrisisVerdict::Crisis);
        assert!(!p.may_proceed);
    }
}

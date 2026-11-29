use crate::error::{AppError, ErrorCode};
use crate::ids::TaskId;
use serde::{Deserialize, Serialize};

/// 捕获原文长度上限（超过则提示先记重点，不丢原文）。
pub const CAPTURE_TEXT_MAX: usize = 500;
/// 提交所需最短长度。
pub const CAPTURE_TEXT_MIN: usize = 2;

/// 捕获请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRequest {
    /// 1..=500 字
    pub text: String,
    pub source: crate::task::CaptureSource,
    /// 例如 "zh-CN"
    pub locale: String,
}

impl CaptureRequest {
    pub fn validate(&self) -> Result<(), AppError> {
        let trimmed = self.text.trim();
        if trimmed.chars().count() < CAPTURE_TEXT_MIN {
            return Err(AppError::new(ErrorCode::E001).with_detail("内容太短"));
        }
        if self.text.chars().count() > CAPTURE_TEXT_MAX {
            return Err(AppError::new(ErrorCode::E001)
                .with_detail(format!("内容不能超过 {CAPTURE_TEXT_MAX} 字")));
        }
        Ok(())
    }
}

/// 捕获结果。`parsed` 的 inference 表明是规则还是 AI 增强。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureResult {
    pub task_id: TaskId,
    pub parsed: crate::breakdown::ParsedTask,
    pub mode: crate::task::InferenceMode,
    pub latency_ms: u32,
}

/// 崩溃恢复草稿。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub text: String,
    pub updated_at: crate::Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::CaptureSource;

    fn req(text: &str) -> CaptureRequest {
        CaptureRequest {
            text: text.into(),
            source: CaptureSource::Hotkey,
            locale: "zh-CN".into(),
        }
    }

    #[test]
    fn rejects_too_short() {
        assert!(req("a").validate().is_err());
        assert!(req("  ").validate().is_err());
    }

    #[test]
    fn accepts_minimum() {
        assert!(req("写作").validate().is_ok(), "达到 2 字即可提交");
    }

    #[test]
    fn accepts_maximum_boundary() {
        let ok = "好".repeat(CAPTURE_TEXT_MAX);
        assert!(req(&ok).validate().is_ok());
        let too_long = "好".repeat(CAPTURE_TEXT_MAX + 1);
        let err = req(&too_long).validate().expect_err("超长应拒绝");
        assert_eq!(err.code, ErrorCode::E001);
    }
}

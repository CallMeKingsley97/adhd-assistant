//! 存储层内部错误类型与到领域错误码的映射。
//!
//! 所有对外方法最终返回 [`adhd_domain::error::AppError`]；内部仓储保持 `StoreError`
//! 以便区分「未找到 / 冲突 / 超时」等语义。错误 `detail` 只允许出现表名、列名、
//! 标识符与长度，**禁止拼入用户文本**（见技术方案 4.8 日志脱敏）。

use adhd_domain::error::{AppError, ErrorCode};

/// 存储层错误。
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite 执行失败（磁盘满、损坏、约束冲突等）。
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 加解密失败（密文损坏或密钥不匹配）。
    #[error("crypto error: {0}")]
    Crypto(String),
    /// 操作系统钥匙串访问失败。
    #[error("keychain error: {0}")]
    Keychain(String),
    /// 目标行不存在。
    #[error("not found: {0}")]
    NotFound(String),
    /// 参数或数据格式非法。
    #[error("invalid data: {0}")]
    Invalid(String),
    /// 状态冲突（例如已有进行中的会话）。
    #[error("conflict: {0}")]
    Conflict(String),
    /// 事务超过 5 秒预算。
    #[error("transaction timeout: {0}")]
    Timeout(String),
    /// 数据库内容不可解释（例如未知枚举值）。
    #[error("corrupt data: {0}")]
    Corrupt(String),
    /// 文件系统错误（迁移文件、导出落盘等）。
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON 序列化/反序列化错误。
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// 内部不变量被破坏（写线程 panic、线程池中毒等）。
    #[error("internal error: {0}")]
    Internal(String),
}

impl StoreError {
    /// 映射到全链路错误码（技术方案 3.3.1）。
    pub fn code(&self) -> ErrorCode {
        match self {
            StoreError::Sqlite(_) | StoreError::Io(_) | StoreError::Timeout(_) => ErrorCode::E004,
            StoreError::Crypto(_) | StoreError::Keychain(_) => ErrorCode::E005,
            StoreError::NotFound(_) => ErrorCode::E002,
            StoreError::Invalid(_) | StoreError::Corrupt(_) => ErrorCode::E001,
            StoreError::Conflict(_) => ErrorCode::E003,
            StoreError::Json(_) | StoreError::Internal(_) => ErrorCode::E015,
        }
    }
}impl From<StoreError> for AppError {
    fn from(err: StoreError) -> Self {
        AppError::new(err.code()).with_detail(err.to_string())
    }
}

impl From<AppError> for StoreError {
    /// 领域校验（`validate_title`、`Session::apply` 等）在仓储内部回退成
    /// 对应的存储错误语义，便于上层统一按 `StoreError::code()` 出码。
    fn from(err: AppError) -> Self {
        let detail = err.detail.unwrap_or(err.message_key);
        match err.code {
            ErrorCode::E002 => StoreError::NotFound(detail),
            ErrorCode::E003 => StoreError::Conflict(detail),
            ErrorCode::E001 => StoreError::Invalid(detail),
            ErrorCode::E004 => StoreError::Timeout(detail),
            ErrorCode::E005 => StoreError::Crypto(detail),
            _ => StoreError::Internal(detail),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_spec() {
        assert_eq!(
            StoreError::NotFound("x".into()).code(),
            ErrorCode::E002,
            "未找到应为 E002"
        );
        assert_eq!(
            StoreError::Conflict("x".into()).code(),
            ErrorCode::E003,
            "状态冲突应为 E003"
        );
        assert_eq!(
            StoreError::Crypto("x".into()).code(),
            ErrorCode::E005,
            "加解密失败应为 E005"
        );
        assert_eq!(
            StoreError::Timeout("x".into()).code(),
            ErrorCode::E004,
            "事务超时应为可重试的 E004"
        );
    }

    #[test]
    fn app_error_keeps_retry_semantics() {
        let e: AppError = StoreError::Timeout("finish".into()).into();
        assert_eq!(e.code, ErrorCode::E004);
        assert!(e.retryable);
    }
}
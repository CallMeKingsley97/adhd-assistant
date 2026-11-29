use serde::{Deserialize, Serialize};

/// 全链路统一错误码，与技术方案 3.3.1 表格一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// 参数校验失败
    E001,
    /// 资源不存在
    E002,
    /// 状态冲突
    E003,
    /// 存储失败
    E004,
    /// 加解密失败
    E005,
    /// 网络不可达
    E006,
    /// AI 超时
    E007,
    /// AI 输出不符合 Schema
    E008,
    /// 当日 AI 配额用尽
    E009,
    /// 缺少必要同意
    E010,
    /// 危机内容拦截
    E011,
    /// 热键冲突
    E012,
    /// 系统权限缺失
    E013,
    /// Provider 限流
    E014,
    /// 内部错误
    E015,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 15] = [
        ErrorCode::E001,
        ErrorCode::E002,
        ErrorCode::E003,
        ErrorCode::E004,
        ErrorCode::E005,
        ErrorCode::E006,
        ErrorCode::E007,
        ErrorCode::E008,
        ErrorCode::E009,
        ErrorCode::E010,
        ErrorCode::E011,
        ErrorCode::E012,
        ErrorCode::E013,
        ErrorCode::E014,
        ErrorCode::E015,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::E001 => "E001",
            ErrorCode::E002 => "E002",
            ErrorCode::E003 => "E003",
            ErrorCode::E004 => "E004",
            ErrorCode::E005 => "E005",
            ErrorCode::E006 => "E006",
            ErrorCode::E007 => "E007",
            ErrorCode::E008 => "E008",
            ErrorCode::E009 => "E009",
            ErrorCode::E010 => "E010",
            ErrorCode::E011 => "E011",
            ErrorCode::E012 => "E012",
            ErrorCode::E013 => "E013",
            ErrorCode::E014 => "E014",
            ErrorCode::E015 => "E015",
        }
    }

    /// 该错误码默认是否可重试。
    pub fn default_retryable(self) -> bool {
        matches!(
            self,
            ErrorCode::E003
                | ErrorCode::E004
                | ErrorCode::E006
                | ErrorCode::E007
                | ErrorCode::E008
                | ErrorCode::E013
                | ErrorCode::E014
                | ErrorCode::E015
        )
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("未知错误码: {s}")))
    }
}

/// 统一错误结构。UI 只按 `message_key` 取本地化文案，不解析字符串。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: ErrorCode,
    /// i18n 键名，例如 `error.state_conflict`
    pub message_key: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// E010 专用：缺的是哪一项同意。前端据此直接弹出对应授权卡，
    /// 不必解析 `detail` 文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_id: Option<String>,
    /// E010 专用：当前同意文案版本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code,
            message_key: default_message_key(code).to_string(),
            retryable: code.default_retryable(),
            detail: None,
            consent_id: None,
            version: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.message_key = key.into();
        self
    }

    /// 标注缺失的同意项与其文案版本（E010）。
    pub fn with_consent(mut self, consent_id: impl Into<String>, version: impl Into<String>) -> Self {
        self.consent_id = Some(consent_id.into());
        self.version = Some(version.into());
        self
    }
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self::new(code)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.detail {
            Some(d) => write!(f, "[{}] {} ({d})", self.code, self.message_key),
            None => write!(f, "[{}] {}", self.code, self.message_key),
        }
    }
}

impl std::error::Error for AppError {}

/// 语义化为 E003 的便捷构造。
pub fn state_conflict(detail: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::E003).with_detail(detail)
}

fn default_message_key(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::E001 => "error.invalid_argument",
        ErrorCode::E002 => "error.not_found",
        ErrorCode::E003 => "error.state_conflict",
        ErrorCode::E004 => "error.storage_failed",
        ErrorCode::E005 => "error.crypto_failed",
        ErrorCode::E006 => "error.network_unreachable",
        ErrorCode::E007 => "error.ai_timeout",
        ErrorCode::E008 => "error.ai_schema_mismatch",
        ErrorCode::E009 => "error.ai_quota_exceeded",
        ErrorCode::E010 => "error.consent_required",
        ErrorCode::E011 => "error.crisis_intercepted",
        ErrorCode::E012 => "error.hotkey_conflict",
        ErrorCode::E013 => "error.permission_missing",
        ErrorCode::E014 => "error.provider_rate_limited",
        ErrorCode::E015 => "error.internal",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_codes_are_stable_strings() {
        let expected: Vec<String> = (1..=15).map(|i| format!("E{i:03}")).collect();
        let actual: Vec<String> = ErrorCode::ALL.iter().map(|c| c.as_str().to_string()).collect();
        assert_eq!(expected, actual, "错误码必须连续且为 E001..E015");
    }

    #[test]
    fn parse_roundtrip() {
        for code in ErrorCode::ALL {
            assert_eq!(ErrorCode::parse(code.as_str()), Some(code));
        }
        assert_eq!(ErrorCode::parse("E099"), None);
    }

    #[test]
    fn serde_roundtrip() {
        for code in ErrorCode::ALL {
            let json = serde_json::to_string(&code).expect("序列化");
            assert_eq!(json, format!("\"{}\"", code.as_str()));
            let back: ErrorCode = serde_json::from_str(&json).expect("反序列化");
            assert_eq!(code, back);
        }
    }

    #[test]
    fn app_error_keeps_key_and_flag() {
        let e = AppError::new(ErrorCode::E007);
        assert_eq!(e.message_key, "error.ai_timeout");
        assert!(e.retryable, "E007 必须可重试");

        let e2 = AppError::new(ErrorCode::E011);
        assert!(!e2.retryable, "危机拦截不可重试");
    }

    #[test]
    fn consent_error_carries_id_and_version_for_the_ui() {
        let e = AppError::new(ErrorCode::E010)
            .with_key("consent.cloud_llm")
            .with_consent("cloud_llm", "v1");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["code"], "E010");
        assert_eq!(v["consentId"], "cloud_llm");
        assert_eq!(v["version"], "v1");

        // 普通错误不应多出这两个键
        let plain = serde_json::to_value(AppError::new(ErrorCode::E015)).unwrap();
        assert!(plain.get("consentId").is_none());
        assert!(plain.get("version").is_none());
    }

    #[test]
    fn retryable_matches_spec() {
        let retryable = [
            ErrorCode::E003,
            ErrorCode::E004,
            ErrorCode::E006,
            ErrorCode::E007,
            ErrorCode::E008,
            ErrorCode::E013,
            ErrorCode::E014,
            ErrorCode::E015,
        ];
        for code in ErrorCode::ALL {
            assert_eq!(
                code.default_retryable(),
                retryable.contains(&code),
                "{code} 的重试语义与技术方案 3.3.1 不一致"
            );
        }
    }
}

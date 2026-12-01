use serde::{Deserialize, Serialize};

/// 语气风格。影响规则文案集与 AI system prompt，不改变事实内容。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneStyle {
    /// 温和（默认）
    Gentle,
    /// 中性
    Neutral,
    /// 直接
    Direct,
}

impl Default for ToneStyle {
    fn default() -> Self {
        ToneStyle::Gentle
    }
}

/// 需要用户单独同意的项目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentId {
    /// 敏感个人信息处理（情绪/健康线索）
    SensitiveHealth,
    /// 云端 LLM
    CloudLlm,
    /// 云端语音转写
    CloudAsr,
    /// 遥测
    Telemetry,
}

impl ConsentId {
    pub const ALL: [ConsentId; 4] = [
        ConsentId::SensitiveHealth,
        ConsentId::CloudLlm,
        ConsentId::CloudAsr,
        ConsentId::Telemetry,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ConsentId::SensitiveHealth => "sensitive_health",
            ConsentId::CloudLlm => "cloud_llm",
            ConsentId::CloudAsr => "cloud_asr",
            ConsentId::Telemetry => "telemetry",
        }
    }
}

/// 某项同意的状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentState {
    pub consent_id: ConsentId,
    pub version: String,
    pub granted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<crate::Timestamp>,
}

/// 语音转写位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsrMode {
    /// 本地 Whisper.cpp（默认，不联网）
    Local,
    /// 云端（需单独同意）
    Cloud,
}

impl Default for AsrMode {
    fn default() -> Self {
        AsrMode::Local
    }
}

/// 关闭主窗口后的行为。
///
/// 默认 `Ask`：首次关闭询问用户，用户记住选择后写入具体值。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    /// 每次关闭主窗时询问（默认）
    #[default]
    Ask,
    /// 收进系统托盘 / 菜单栏
    MinimizeToTray,
    /// 退出整个应用
    Quit,
}

/// 全量设置。默认值必须满足：通知关、遥测关、语音本地、语气温和。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// 语气风格
    pub tone: ToneStyle,
    /// 通知总开关（**默认关闭**）
    pub notifications_enabled: bool,
    /// 日终收尾时间 "HH:MM"
    pub day_close_time: String,
    /// 休息提醒（每 45 分钟），默认关
    pub break_reminder_enabled: bool,
    /// 捕获热键
    pub hotkey_capture: String,
    /// 悬浮条显隐热键
    pub hotkey_bar_toggle: String,
    /// 语音转写模式（默认本地）
    pub asr_mode: AsrMode,
    /// 云端 AI 开关
    pub cloud_llm_enabled: bool,
    /// 遥测（**默认关闭**）
    pub telemetry_enabled: bool,
    /// 动效偏好
    pub reduce_motion: MotionPreference,
    /// 高对比
    pub high_contrast: bool,
    /// 色弱友好
    pub color_vision_friendly: bool,
    /// 字号缩放 0.9..=1.3
    pub font_scale: f32,
    /// 主题：auto / light / dark
    pub theme: ThemeMode,
    /// 悬浮条是否显示
    pub bar_visible: bool,
    /// 全屏应用时隐藏悬浮条
    pub hide_bar_on_fullscreen: bool,
    /// 关闭主窗口后的行为（默认询问）
    pub close_behavior: CloseBehavior,
    /// 年龄闸门（<18 被阻断）
    pub age_gate: AgeGate,
    /// UI 语言
    pub locale: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            tone: ToneStyle::Gentle,
            notifications_enabled: false,
            day_close_time: "21:00".into(),
            break_reminder_enabled: false,
            hotkey_capture: "Alt+Shift+Space".into(),
            hotkey_bar_toggle: "CmdOrCtrl+Shift+B".into(),
            asr_mode: AsrMode::Local,
            cloud_llm_enabled: true,
            telemetry_enabled: false,
            reduce_motion: MotionPreference::Auto,
            high_contrast: false,
            color_vision_friendly: false,
            font_scale: 1.0,
            theme: ThemeMode::Auto,
            bar_visible: true,
            hide_bar_on_fullscreen: true,
            close_behavior: CloseBehavior::Ask,
            age_gate: AgeGate::Adult,
            locale: "zh-CN".into(),
        }
    }
}

impl AppSettings {
    /// 校验取值范围。越界返回 E001。
    pub fn validate(&self) -> Result<(), crate::error::AppError> {
        use crate::error::{AppError, ErrorCode};
        if !(0.9..=1.3).contains(&self.font_scale) {
            return Err(AppError::new(ErrorCode::E001).with_detail("字号缩放需在 0.9–1.3"));
        }
        if !is_valid_hhmm(&self.day_close_time) {
            return Err(AppError::new(ErrorCode::E001).with_detail("日终时间需为 HH:MM"));
        }
        Ok(())
    }

    /// 是否允许使用云端 AI（同时受开关与同意控制）。
    pub fn cloud_llm_allowed(&self, consent: &ConsentState) -> bool {
        self.cloud_llm_enabled && consent.granted
    }
}

/// 动效偏好。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionPreference {
    /// 跟随系统 prefers-reduced-motion
    #[default]
    Auto,
    /// 强制减少动效
    Reduce,
    /// 允许完整动效
    Full,
}

/// 主题模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Auto,
    Light,
    Dark,
}

/// 年龄闸门。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeGate {
    /// 未声明
    Unknown,
    /// 已声明成年
    Adult,
    /// 未成年人，功能阻断
    BlockedMinor,
}

fn is_valid_hhmm(s: &str) -> bool {
    let Some((h, m)) = s.split_once(':') else {
        return false;
    };
    if h.len() != 2 || m.len() != 2 {
        return false;
    }
    if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (Ok(h), Ok(m)) = (h.parse::<u8>(), m.parse::<u8>()) else {
        return false;
    };
    h < 24 && m < 60
}

/// 设置补丁：None 表示不改。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<ToneStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notifications_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_close_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_reminder_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey_capture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey_bar_toggle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asr_mode: Option<AsrMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_llm_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduce_motion: Option<MotionPreference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_contrast: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_vision_friendly: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_bar_on_fullscreen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_behavior: Option<CloseBehavior>,
}

impl SettingsPatch {
    pub fn apply_to(self, s: &mut AppSettings) {
        macro_rules! set_if_some {
            ($field:ident) => {
                if let Some(v) = self.$field {
                    s.$field = v;
                }
            };
        }
        set_if_some!(tone);
        set_if_some!(notifications_enabled);
        if let Some(v) = self.day_close_time {
            s.day_close_time = v;
        }
        set_if_some!(break_reminder_enabled);
        if let Some(v) = self.hotkey_capture {
            s.hotkey_capture = v;
        }
        if let Some(v) = self.hotkey_bar_toggle {
            s.hotkey_bar_toggle = v;
        }
        set_if_some!(asr_mode);
        set_if_some!(cloud_llm_enabled);
        set_if_some!(telemetry_enabled);
        set_if_some!(reduce_motion);
        set_if_some!(high_contrast);
        set_if_some!(color_vision_friendly);
        if let Some(v) = self.font_scale {
            s.font_scale = v;
        }
        set_if_some!(theme);
        set_if_some!(bar_visible);
        set_if_some!(hide_bar_on_fullscreen);
        set_if_some!(close_behavior);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_product_requirements() {
        let s = AppSettings::default();
        assert!(!s.notifications_enabled, "通知必须默认关闭");
        assert!(!s.telemetry_enabled, "遥测必须默认关闭");
        assert_eq!(s.asr_mode, AsrMode::Local, "语音默认本地");
        assert_eq!(s.tone, ToneStyle::Gentle, "语气默认温和");
        assert!(s.cloud_llm_enabled);
        assert!(s.hide_bar_on_fullscreen);
        assert_eq!(s.font_scale, 1.0);
        assert_eq!(s.reduce_motion, MotionPreference::Auto, "动效默认跟随系统");
        assert_eq!(s.close_behavior, CloseBehavior::Ask, "关闭行为默认询问");
    }

    #[test]
    fn close_behavior_serializes_as_snake_case_under_camel_case_key() {
        let json = serde_json::to_value(AppSettings::default()).unwrap();
        assert_eq!(json["closeBehavior"], "ask");
        assert_eq!(
            serde_json::to_value(CloseBehavior::MinimizeToTray).unwrap(),
            "minimize_to_tray"
        );
        assert_eq!(serde_json::to_value(CloseBehavior::Quit).unwrap(), "quit");
    }

    #[test]
    fn default_settings_validate() {
        assert!(AppSettings::default().validate().is_ok());
    }

    #[test]
    fn font_scale_bounds() {
        let mut s = AppSettings::default();
        s.font_scale = 0.85;
        assert!(s.validate().is_err());
        s.font_scale = 1.31;
        assert!(s.validate().is_err());
        s.font_scale = 0.9;
        assert!(s.validate().is_ok());
        s.font_scale = 1.3;
        assert!(s.validate().is_ok());
    }

    #[test]
    fn day_close_time_format() {
        for ok in ["21:00", "00:00", "23:59", "09:05"] {
            let mut s = AppSettings::default();
            s.day_close_time = ok.into();
            assert!(s.validate().is_ok(), "{ok} 应合法");
        }
        for bad in ["21:0", "24:00", "21:60", "abc", ""] {
            let mut s = AppSettings::default();
            s.day_close_time = bad.into();
            assert!(s.validate().is_err(), "{bad} 应非法");
        }
    }

    #[test]
    fn patch_only_changes_provided_fields() {
        let mut s = AppSettings::default();
        let patch = SettingsPatch {
            tone: Some(ToneStyle::Direct),
            font_scale: Some(1.2),
            ..Default::default()
        };
        patch.apply_to(&mut s);
        assert_eq!(s.tone, ToneStyle::Direct);
        assert_eq!(s.font_scale, 1.2);
        assert!(!s.notifications_enabled, "未提供的字段不得被改动");
    }

    #[test]
    fn close_behavior_patch_wire_shape_and_apply() {
        // 线上 SettingsPatch 形状：camelCase 键 + snake_case 枚举值。
        let patch: SettingsPatch =
            serde_json::from_value(serde_json::json!({ "closeBehavior": "minimize_to_tray" }))
                .expect("SettingsPatch 必须接受 closeBehavior 键");
        assert_eq!(patch.close_behavior, Some(CloseBehavior::MinimizeToTray));

        let mut s = AppSettings::default();
        patch.apply_to(&mut s);
        assert_eq!(s.close_behavior, CloseBehavior::MinimizeToTray);
        assert_eq!(s.tone, ToneStyle::Gentle, "未提供的字段不得被改动");
        assert_eq!(s.locale, "zh-CN", "未提供的字段不得被改动");

        let err = serde_json::from_value::<SettingsPatch>(
            serde_json::json!({ "closeBehavior": "bogus" }),
        );
        assert!(err.is_err(), "非法 closeBehavior 必须被 serde 拒绝");
    }

    #[test]
    fn cloud_llm_requires_both_switch_and_consent() {
        let s = AppSettings::default();
        let mut consent = ConsentState {
            consent_id: ConsentId::CloudLlm,
            version: "v1".into(),
            granted: false,
            granted_at: None,
        };
        assert!(!s.cloud_llm_allowed(&consent), "未同意则不允许");
        consent.granted = true;
        assert!(s.cloud_llm_allowed(&consent));
    }

    #[test]
    fn four_consents_defined() {
        assert_eq!(ConsentId::ALL.len(), 4);
        assert_eq!(ConsentId::SensitiveHealth.as_str(), "sensitive_health");
    }
}

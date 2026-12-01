//! 行值编解码：领域枚举 ↔ DDL 中的 TEXT 字面量，以及时间/日期格式。
//!
//! DDL 的 CHECK 约束已经限定了取值集合；这里的解码遇到未知值返回 `Corrupt`，
//! 而不是静默兜底成默认值（避免把脏数据当作正常状态写回）。

use adhd_domain::blocker::{BlockerType, DetectSource};
use adhd_domain::evidence::EvidenceKind;
use adhd_domain::plan::{Bucket, EnergyLevel};
use adhd_domain::settings::{
    AgeGate, AsrMode, CloseBehavior, ConsentId, MotionPreference, ThemeMode, ToneStyle,
};
use adhd_domain::task::{CaptureSource, Granularity, InferenceMode, StepKind, TaskStatus};
use adhd_domain::session::{EndReason, SessionState};
use adhd_domain::{Date, Timestamp};

use chrono::Timelike;

use crate::error::StoreError;

/// RFC3339 UTC（毫秒精度）。
pub fn fmt_ts(ts: &Timestamp) -> String {
    ts.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// 当前 UTC 时间。
pub fn now_ts() -> Timestamp {
    chrono::Utc::now()
}

/// 解析 RFC3339 时间。
pub fn parse_ts(raw: &str) -> Result<Timestamp, StoreError> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .map_err(|e| StoreError::Corrupt(format!("bad timestamp: {e}")))
}

/// 截断到毫秒——与 [`fmt_ts`] 的存储精度对齐。
///
/// 存库时纳秒被丢弃，因此「写入值」与「读回值」只有在毫秒精度下才可比较。
pub fn truncate_ms(ts: Timestamp) -> Timestamp {
    ts.with_nanosecond(ts.timestamp_subsec_millis() * 1_000_000)
        .unwrap_or(ts)
}

/// `YYYY-MM-DD`。
pub fn fmt_date(date: &Date) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// 解析 `YYYY-MM-DD`。
pub fn parse_date(raw: &str) -> Result<Date, StoreError> {
    Date::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|e| StoreError::Corrupt(format!("bad date: {e}")))
}

/// 通用「未知字面量」错误。
fn unknown(ty: &str, value: &str) -> StoreError {
    StoreError::Corrupt(format!("unknown {ty}: {value}"))
}

pub mod task_status {
    use super::*;

    pub fn to_str(s: TaskStatus) -> &'static str {
        s.as_str()
    }

    pub fn from_str(raw: &str) -> Result<TaskStatus, StoreError> {
        TaskStatus::ALL
            .into_iter()
            .find(|s| s.as_str() == raw)
            .ok_or_else(|| unknown("task_status", raw))
    }
}

pub mod capture_source {
    use super::*;

    pub fn to_str(s: CaptureSource) -> &'static str {
        match s {
            CaptureSource::Hotkey => "hotkey",
            CaptureSource::Voice => "voice",
            CaptureSource::Manual => "manual",
            CaptureSource::Import => "import",
        }
    }

    pub fn from_str(raw: &str) -> Result<CaptureSource, StoreError> {
        Ok(match raw {
            "hotkey" => CaptureSource::Hotkey,
            "voice" => CaptureSource::Voice,
            "manual" => CaptureSource::Manual,
            "import" => CaptureSource::Import,
            _ => return Err(unknown("capture_source", raw)),
        })
    }
}

pub mod granularity {
    use super::*;

    pub fn to_str(g: Granularity) -> &'static str {
        g.as_str()
    }

    pub fn from_str(raw: &str) -> Result<Granularity, StoreError> {
        Ok(match raw {
            "L1" => Granularity::L1,
            "L2" => Granularity::L2,
            "L3" => Granularity::L3,
            _ => return Err(unknown("granularity", raw)),
        })
    }
}

pub mod inference {
    use super::*;

    pub fn to_str(m: InferenceMode) -> &'static str {
        match m {
            InferenceMode::Ai => "ai",
            InferenceMode::Rule => "rule",
            InferenceMode::Cached => "cached",
        }
    }

    pub fn from_str(raw: &str) -> Result<InferenceMode, StoreError> {
        Ok(match raw {
            "ai" => InferenceMode::Ai,
            "rule" => InferenceMode::Rule,
            "cached" => InferenceMode::Cached,
            _ => return Err(unknown("inference", raw)),
        })
    }
}

pub mod step_kind {
    use super::*;

    pub fn to_str(k: StepKind) -> &'static str {
        match k {
            StepKind::Physical => "physical",
            StepKind::Think => "think",
            StepKind::Communicate => "communicate",
            StepKind::Switch => "switch",
        }
    }

    pub fn from_str(raw: &str) -> Result<StepKind, StoreError> {
        Ok(match raw {
            "physical" => StepKind::Physical,
            "think" => StepKind::Think,
            "communicate" => StepKind::Communicate,
            "switch" => StepKind::Switch,
            _ => return Err(unknown("step_kind", raw)),
        })
    }
}

pub mod session_state {
    use super::*;

    pub fn to_str(s: SessionState) -> &'static str {
        s.as_str()
    }

    pub fn from_str(raw: &str) -> Result<SessionState, StoreError> {
        SessionState::ALL
            .into_iter()
            .find(|s| s.as_str() == raw)
            .ok_or_else(|| unknown("session_state", raw))
    }
}

pub mod end_reason {
    use super::*;

    pub fn to_str(r: EndReason) -> &'static str {
        r.as_str()
    }

    pub fn from_str(raw: &str) -> Result<EndReason, StoreError> {
        EndReason::ALL
            .into_iter()
            .find(|r| r.as_str() == raw)
            .ok_or_else(|| unknown("end_reason", raw))
    }
}

pub mod blocker {
    use super::*;

    pub fn to_str(b: BlockerType) -> &'static str {
        b.as_str()
    }

    pub fn from_str(raw: &str) -> Result<BlockerType, StoreError> {
        BlockerType::ALL
            .into_iter()
            .find(|b| b.as_str() == raw)
            .ok_or_else(|| unknown("blocker", raw))
    }

    pub fn detect_to_str(d: DetectSource) -> &'static str {
        match d {
            DetectSource::UserSelected => "user_selected",
            DetectSource::RuleInferred => "rule_inferred",
        }
    }

    pub fn detect_from_str(raw: &str) -> Result<DetectSource, StoreError> {
        Ok(match raw {
            "user_selected" => DetectSource::UserSelected,
            "rule_inferred" => DetectSource::RuleInferred,
            _ => return Err(unknown("detect_source", raw)),
        })
    }
}

pub mod evidence_kind {
    use super::*;

    pub fn to_str(k: EvidenceKind) -> &'static str {
        k.as_str()
    }

    pub fn from_str(raw: &str) -> Result<EvidenceKind, StoreError> {
        EvidenceKind::ALL
            .into_iter()
            .find(|k| k.as_str() == raw)
            .ok_or_else(|| unknown("evidence_kind", raw))
    }
}

pub mod energy {
    use super::*;

    pub fn to_int(e: EnergyLevel) -> i64 {
        e.value() as i64
    }

    pub fn from_int(raw: i64) -> Result<EnergyLevel, StoreError> {
        let v = u8::try_from(raw).map_err(|_| unknown("energy", &raw.to_string()))?;
        EnergyLevel::from_value(v).map_err(|_| unknown("energy", &raw.to_string()))
    }
}

pub mod bucket {
    use super::*;

    pub fn to_str(b: Bucket) -> &'static str {
        match b {
            Bucket::Must => "must",
            Bucket::Want => "want",
            Bucket::Tiny => "tiny",
        }
    }

    pub fn from_str(raw: &str) -> Result<Bucket, StoreError> {
        Ok(match raw {
            "must" => Bucket::Must,
            "want" => Bucket::Want,
            "tiny" => Bucket::Tiny,
            _ => return Err(unknown("bucket", raw)),
        })
    }
}

pub mod consent {
    use super::*;

    pub fn to_str(c: ConsentId) -> &'static str {
        c.as_str()
    }

    pub fn from_str(raw: &str) -> Result<ConsentId, StoreError> {
        ConsentId::ALL
            .into_iter()
            .find(|c| c.as_str() == raw)
            .ok_or_else(|| unknown("consent_id", raw))
    }
}

pub mod tone {
    use super::*;

    pub fn to_str(t: ToneStyle) -> &'static str {
        match t {
            ToneStyle::Gentle => "gentle",
            ToneStyle::Neutral => "neutral",
            ToneStyle::Direct => "direct",
        }
    }

    pub fn from_str(raw: &str) -> Result<ToneStyle, StoreError> {
        Ok(match raw {
            "gentle" => ToneStyle::Gentle,
            "neutral" => ToneStyle::Neutral,
            "direct" => ToneStyle::Direct,
            _ => return Err(unknown("tone", raw)),
        })
    }
}

pub mod asr {
    use super::*;

    pub fn to_str(a: AsrMode) -> &'static str {
        match a {
            AsrMode::Local => "local",
            AsrMode::Cloud => "cloud",
        }
    }

    pub fn from_str(raw: &str) -> Result<AsrMode, StoreError> {
        Ok(match raw {
            "local" => AsrMode::Local,
            "cloud" => AsrMode::Cloud,
            _ => return Err(unknown("asr_mode", raw)),
        })
    }
}

pub mod motion {
    use super::*;

    pub fn to_str(m: MotionPreference) -> &'static str {
        match m {
            MotionPreference::Auto => "auto",
            MotionPreference::Reduce => "reduce",
            MotionPreference::Full => "full",
        }
    }

    pub fn from_str(raw: &str) -> Result<MotionPreference, StoreError> {
        Ok(match raw {
            "auto" => MotionPreference::Auto,
            "reduce" => MotionPreference::Reduce,
            "full" => MotionPreference::Full,
            _ => return Err(unknown("motion", raw)),
        })
    }
}

pub mod theme {
    use super::*;

    pub fn to_str(t: ThemeMode) -> &'static str {
        match t {
            ThemeMode::Auto => "auto",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn from_str(raw: &str) -> Result<ThemeMode, StoreError> {
        Ok(match raw {
            "auto" => ThemeMode::Auto,
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => return Err(unknown("theme", raw)),
        })
    }
}

pub mod age_gate {
    use super::*;

    pub fn to_str(a: AgeGate) -> &'static str {
        match a {
            AgeGate::Unknown => "unknown",
            AgeGate::Adult => "adult",
            AgeGate::BlockedMinor => "blocked_minor",
        }
    }

    pub fn from_str(raw: &str) -> Result<AgeGate, StoreError> {
        Ok(match raw {
            "unknown" => AgeGate::Unknown,
            "adult" => AgeGate::Adult,
            "blocked_minor" => AgeGate::BlockedMinor,
            _ => return Err(unknown("age_gate", raw)),
        })
    }
}

pub mod close_behavior {
    use super::*;

    pub fn to_str(b: CloseBehavior) -> &'static str {
        match b {
            CloseBehavior::Ask => "ask",
            CloseBehavior::MinimizeToTray => "minimize_to_tray",
            CloseBehavior::Quit => "quit",
        }
    }

    pub fn from_str(raw: &str) -> Result<CloseBehavior, StoreError> {
        Ok(match raw {
            "ask" => CloseBehavior::Ask,
            "minimize_to_tray" => CloseBehavior::MinimizeToTray,
            "quit" => CloseBehavior::Quit,
            _ => return Err(unknown("close_behavior", raw)),
        })
    }
}

// 未使用的宏在后续扩展迁移时可能会用到；移除以避免告警。
#[allow(dead_code)]
fn _codec_marker() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_roundtrips() {
        for s in TaskStatus::ALL {
            assert_eq!(task_status::from_str(task_status::to_str(s)).unwrap(), s);
        }
        for s in SessionState::ALL {
            assert_eq!(session_state::from_str(session_state::to_str(s)).unwrap(), s);
        }
        for r in EndReason::ALL {
            assert_eq!(end_reason::from_str(end_reason::to_str(r)).unwrap(), r);
        }
        for b in BlockerType::ALL {
            assert_eq!(blocker::from_str(blocker::to_str(b)).unwrap(), b);
        }
        for k in EvidenceKind::ALL {
            assert_eq!(evidence_kind::from_str(evidence_kind::to_str(k)).unwrap(), k);
        }
        for e in EnergyLevel::ALL {
            assert_eq!(energy::from_int(energy::to_int(e)).unwrap(), e);
        }
        for c in ConsentId::ALL {
            assert_eq!(consent::from_str(consent::to_str(c)).unwrap(), c);
        }
    }

    #[test]
    fn unknown_values_are_corrupt() {
        assert!(matches!(
            task_status::from_str("bogus"),
            Err(StoreError::Corrupt(_))
        ));
        assert!(matches!(
            energy::from_int(9),
            Err(StoreError::Corrupt(_))
        ));
        assert!(matches!(
            close_behavior::from_str("bogus"),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn close_behavior_codec_roundtrips_all_values() {
        for (behavior, raw) in [
            (CloseBehavior::Ask, "ask"),
            (CloseBehavior::MinimizeToTray, "minimize_to_tray"),
            (CloseBehavior::Quit, "quit"),
        ] {
            assert_eq!(close_behavior::to_str(behavior), raw);
            assert_eq!(close_behavior::from_str(raw).unwrap(), behavior);
        }
    }

    #[test]
    fn timestamps_roundtrip_utc() {
        let now = now_ts();
        let raw = fmt_ts(&now);
        assert!(raw.ends_with('Z'));
        assert_eq!(parse_ts(&raw).unwrap(), truncate_ms(now));
    }

    #[test]
    fn dates_roundtrip() {
        let d = Date::from_ymd_opt(2026, 11, 29).unwrap();
        assert_eq!(fmt_date(&d), "2026-11-29");
        assert_eq!(parse_date("2026-11-29").unwrap(), d);
        assert!(parse_date("2026/11/29").is_err());
    }
}
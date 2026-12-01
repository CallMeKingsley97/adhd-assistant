//! 时间页契约：`TimeOverview` 系列类型与范围校验。
//!
//! 本模块只定义 IPC 返回形状与入参校验，不做任何查询或聚合。
//! 所有时长都是**实际专注秒**（不是墙钟跨度）；日期是本地日历日。

use serde::{Deserialize, Serialize};

use crate::error::{AppError, ErrorCode};
use crate::evidence::DateRange;
use crate::ids::{SessionId, TaskId};
use crate::session::SessionState;
use crate::{Date, Timestamp};

/// 时间页单次查询允许的最大跨度（天）。
///
/// 与 `adhd-shell` 的 `routes/review.rs` 校验同源（366 天），防止一次拉全库。
pub const MAX_OVERVIEW_DAYS: u32 = 366;

/// 时间页单次查询允许返回的最大会话数。
///
/// 查询结果超过此值由路由层返回 E001，禁止静默截断。
pub const MAX_OVERVIEW_SESSIONS: usize = 2000;

/// 时间页中的一条会话（已按归属日裁剪绘制区间）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeSession {
    /// 会话标识
    pub id: SessionId,
    /// 所属任务标识
    pub task_id: TaskId,
    /// 任务「当前」标题（改名后历史会话显示新名）
    pub task_title: String,
    /// 计划时长（秒），供前端由 tick 反算 live elapsed
    pub planned_sec: u32,
    /// 会话开始时间
    pub started_at: Timestamp,
    /// 会话结束时间；进行中会话为空
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    /// 归属到该日的实际专注秒（不是墙钟跨度）
    pub actual_sec: u32,
    /// 会话五态：starting/running/paused/overtime/finished
    pub state: SessionState,
    /// 绘制区间起点（已裁剪到当日 00:00..24:00）
    pub display_start_at: Timestamp,
    /// 绘制区间终点（已裁剪到当日 00:00..24:00）
    pub display_end_at: Timestamp,
    /// 起点是否被 00:00 裁剪（true 表示跨零点「延续」标记）
    pub clipped_start: bool,
}

/// 时间页中的一天。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeDay {
    /// 本地日历日
    pub date: Date,
    /// 当日总实际专注秒
    pub total_actual_sec: u32,
    /// 当日会话，按 (display_start_at, id) 升序
    pub sessions: Vec<TimeSession>,
}

/// 时间页的任务维度汇总。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeTaskTotal {
    /// 任务标识
    pub task_id: TaskId,
    /// 任务「当前」标题
    pub task_title: String,
    /// 该任务在范围内的总实际专注秒
    pub actual_sec: u32,
    /// 该任务在范围内的会话数
    pub session_count: u32,
}

/// 时间页总览。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeOverview {
    /// 回显请求范围（本地日历日闭区间）
    pub range: DateRange,
    /// 按 range.to → range.from 倒序的每日数据（今天在前，含空日）
    pub days: Vec<TimeDay>,
    /// 范围内总实际专注秒
    pub total_actual_sec: u32,
    /// 任务维度汇总，按 (actual_sec 降序, title 升序, id 升序)
    pub task_totals: Vec<TimeTaskTotal>,
    /// 进行中会话标识；仅当其归属日落在 range 内时存在
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_session_id: Option<SessionId>,
}

/// 校验时间页范围；不合法返回 E001，文案与 `routes/review.rs` 逐字一致。
pub fn validate_range(range: &DateRange) -> Result<(), AppError> {
    if range.from > range.to {
        return Err(AppError::new(ErrorCode::E001).with_detail("range.from 不能晚于 range.to"));
    }
    if (range.to - range.from).num_days() > i64::from(MAX_OVERVIEW_DAYS) {
        return Err(AppError::new(ErrorCode::E001).with_detail("时间范围不能超过一年"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> Date {
        Date::from_ymd_opt(y, m, d).expect("测试日期必须合法")
    }

    fn ts(rfc3339: &str) -> Timestamp {
        rfc3339.parse().expect("测试时间必须是合法 RFC3339")
    }

    fn sample_session() -> TimeSession {
        TimeSession {
            id: SessionId::new(),
            task_id: TaskId::new(),
            task_title: "写周报".to_string(),
            planned_sec: 1500,
            started_at: ts("2026-12-01T01:00:00Z"),
            ended_at: Some(ts("2026-12-01T01:25:00Z")),
            actual_sec: 1500,
            state: SessionState::Finished,
            display_start_at: ts("2026-12-01T01:00:00Z"),
            display_end_at: ts("2026-12-01T01:25:00Z"),
            clipped_start: false,
        }
    }

    fn sample_overview(active_session_id: Option<SessionId>) -> TimeOverview {
        TimeOverview {
            range: DateRange {
                from: date(2026, 12, 1),
                to: date(2026, 12, 1),
            },
            days: vec![TimeDay {
                date: date(2026, 12, 1),
                total_actual_sec: 1500,
                sessions: vec![sample_session()],
            }],
            total_actual_sec: 1500,
            task_totals: vec![TimeTaskTotal {
                task_id: TaskId::new(),
                task_title: "写周报".to_string(),
                actual_sec: 1500,
                session_count: 1,
            }],
            active_session_id,
        }
    }

    #[test]
    fn constants_match_contract() {
        assert_eq!(MAX_OVERVIEW_DAYS, 366);
        assert_eq!(MAX_OVERVIEW_SESSIONS, 2000);
    }

    #[test]
    fn overview_serializes_to_camel_case_without_active_session() {
        let json = serde_json::to_string(&sample_overview(None)).expect("序列化");
        for key in [
            "totalActualSec",
            "displayStartAt",
            "clippedStart",
            "taskTotals",
            "sessionCount",
        ] {
            assert!(json.contains(key), "缺少 camelCase 键 {key}：{json}");
        }
        for key in ["total_actual_sec", "display_start_at", "activeSessionId"] {
            assert!(!json.contains(key), "不应出现键 {key}：{json}");
        }
    }

    #[test]
    fn overview_serializes_active_session_id_when_present() {
        let json = serde_json::to_string(&sample_overview(Some(SessionId::new()))).expect("序列化");
        assert!(
            json.contains("activeSessionId"),
            "缺少 activeSessionId：{json}"
        );
    }

    #[test]
    fn overview_roundtrips_through_json() {
        let original = sample_overview(Some(SessionId::new()));
        let json = serde_json::to_string(&original).expect("序列化");
        let back: TimeOverview = serde_json::from_str(&json).expect("反序列化");
        assert_eq!(back, original);
    }

    #[test]
    fn running_session_omits_ended_at_and_serializes_snake_case_state() {
        let mut session = sample_session();
        session.ended_at = None;
        session.state = SessionState::Running;
        let json = serde_json::to_value(&session).expect("序列化");
        assert!(
            json.get("endedAt").is_none(),
            "进行中会话不得出现 endedAt 键：{json}"
        );
        assert_eq!(
            json.get("state").and_then(|value| value.as_str()),
            Some("running"),
            "SessionState 必须是 snake_case 字符串"
        );
        // 与 tech-design §3.3.1 冻结的键集逐字一致（camelCase）。
        for key in [
            "id",
            "taskId",
            "taskTitle",
            "plannedSec",
            "startedAt",
            "actualSec",
            "displayStartAt",
            "displayEndAt",
            "clippedStart",
        ] {
            assert!(json.get(key).is_some(), "缺少键 {key}：{json}");
        }
    }

    #[test]
    fn date_range_deserializes_from_iso_dates() {
        let range: DateRange =
            serde_json::from_str(r#"{"from":"2026-12-01","to":"2026-12-02"}"#).expect("反序列化");
        assert_eq!(range.from, date(2026, 12, 1));
        assert_eq!(range.to, date(2026, 12, 2));
    }

    #[test]
    fn validate_range_rejects_reversed_range() {
        let err = validate_range(&DateRange {
            from: date(2026, 12, 2),
            to: date(2026, 12, 1),
        })
        .expect_err("倒序范围必须被拒绝");
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(err.detail.as_deref(), Some("range.from 不能晚于 range.to"));
    }

    #[test]
    fn validate_range_rejects_more_than_one_year() {
        // 2026-01-01..2027-01-03 跨 367 天
        let err = validate_range(&DateRange {
            from: date(2026, 1, 1),
            to: date(2027, 1, 3),
        })
        .expect_err("超过 366 天必须被拒绝");
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(err.detail.as_deref(), Some("时间范围不能超过一年"));
    }

    #[test]
    fn validate_range_accepts_same_day() {
        validate_range(&DateRange {
            from: date(2026, 12, 1),
            to: date(2026, 12, 1),
        })
        .expect("同日范围必须通过");
    }

    #[test]
    fn validate_range_accepts_exactly_one_year() {
        // 2026-01-01..2027-01-02 恰好 366 天
        validate_range(&DateRange {
            from: date(2026, 1, 1),
            to: date(2027, 1, 2),
        })
        .expect("366 天跨度必须通过");
    }
}

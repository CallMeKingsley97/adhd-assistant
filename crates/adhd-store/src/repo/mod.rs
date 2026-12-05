//! 仓储层：全部 SQL 参数化、显式字段列表、列表 LIMIT ≤200。
//!
//! 约定：
//! - 读函数接收 `&Connection`（来自读连接池），写函数接收 `&Transaction` 或 `DbClient`；
//! - 每个模块公开 `*_in_tx` 版本，供上层把多个写组合进同一事务；
//! - 行 → 领域对象的转换集中在各模块的 `row_to_*`，遇到未知枚举值返回 `Corrupt`；
//! - 敏感列（`*_enc`）在写入前加密、读出后解密，AAD 绑定表名/列名/行 ID。

pub mod ai;
pub mod blockers;
pub mod consents;
pub mod evidence;
pub mod llm;
pub mod plans;
pub mod sessions;
pub mod settings;
pub mod steps;
pub mod tasks;

use adhd_domain::{Date, Timestamp};
use chrono::{Local, TimeZone, Utc};
use rusqlite::Row;

use crate::error::StoreError;

/// 把「零行」视为 `None` 的辅助 trait。
///
/// `rusqlite::OptionalExtension::optional` 只作用于 `Result<T, rusqlite::Error>`，
/// 而本层 `query_row_and_then` 返回的是 `StoreError`，故需要自己的版本。
pub trait OptionalStore<T> {
    /// 零行 → `Ok(None)`，其余错误原样上抛。
    fn optional_row(self) -> Result<Option<T>, StoreError>;
}

impl<T> OptionalStore<T> for Result<T, StoreError> {
    fn optional_row(self) -> Result<Option<T>, StoreError> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows)) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// 游标上限（与 `TaskFilter::MAX_LIMIT` 一致）。
pub const MAX_LIMIT: u32 = 200;

/// 把用户传入的 limit 收敛到 1..=200。
pub fn clamp_limit(limit: Option<u32>) -> i64 {
    limit.unwrap_or(50).clamp(1, MAX_LIMIT) as i64
}

/// 日期 → 当日 00:00 UTC（用于 `>=` 边界）。
pub fn day_start_utc(date: Date) -> Timestamp {
    date.and_hms_opt(0, 0, 0)
        .map(|n| n.and_utc())
        .unwrap_or_else(|| Timestamp::default())
}

/// 日期 → 次日 00:00 UTC（用于 `<` 边界）。
pub fn day_end_utc(date: Date) -> Timestamp {
    date.succ_opt()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|n| n.and_utc())
        .unwrap_or_else(|| Timestamp::default())
}

/// 本地日历日的开始，转换为 UTC 时刻。
/// 重叠午夜选择较早时刻；午夜跳变时寻找当天首个有效秒，整日不存在则返回 E001。
pub fn local_day_start_utc(date: Date) -> Result<Timestamp, StoreError> {
    for second in 0..86_400 {
        let naive = date
            .and_hms_opt(second / 3600, (second % 3600) / 60, second % 60)
            .ok_or_else(|| StoreError::Invalid("local date is out of range".into()))?;
        if let Some(start) = Local.from_local_datetime(&naive).earliest() {
            let utc = start.with_timezone(&Utc);
            // 时区转换器可能在跳变的精确边界返回旧 offset；必须往返验证，
            // 防止把不存在的午夜映射到下一日（例如 Apia 跳过整日）。
            if utc.with_timezone(&Local).naive_local() == naive {
                return Ok(utc);
            }
        }
    }
    Err(StoreError::Invalid(format!("local date {date} does not exist")))
}

/// 本地日期闭区间 → UTC 半开窗口；两端分别解析，不能假设每日恒为 24 小时。
pub fn local_date_range_utc(from: Date, to: Date) -> Result<(Timestamp, Timestamp), StoreError> {
    if from > to {
        return Err(StoreError::Invalid("range.from must not exceed range.to".into()));
    }
    let next = to.succ_opt()
        .ok_or_else(|| StoreError::Invalid("range.to has no following date".into()))?;
    // 即使起止边界可解析，也不能把不存在的末日悄悄当成一个正常日期。
    if from != to {
        local_day_start_utc(to)?;
    }
    Ok((local_day_start_utc(from)?, local_day_start_utc(next)?))
}

/// 生成 `LIMIT` 值，保证不超过 200。
pub fn limit_value(limit: Option<u32>) -> i64 {
    clamp_limit(limit)
}

/// 读取可空 TEXT 列。
pub fn opt_text(row: &Row<'_>, idx: usize) -> Result<Option<String>, StoreError> {
    Ok(row.get::<_, Option<String>>(idx)?)
}

/// 读取可空时间列。
pub fn opt_ts(row: &Row<'_>, idx: usize) -> Result<Option<Timestamp>, StoreError> {
    match row.get::<_, Option<String>>(idx)? {
        Some(raw) => Ok(Some(crate::codec::parse_ts(&raw)?)),
        None => Ok(None),
    }
}

/// 读取必填时间列。
pub fn ts(row: &Row<'_>, idx: usize) -> Result<Timestamp, StoreError> {
    crate::codec::parse_ts(&row.get::<_, String>(idx)?)
}

/// 读取可空整数列到 u16。
pub fn opt_u16(row: &Row<'_>, idx: usize) -> Result<Option<u16>, StoreError> {
    let raw: Option<i64> = row.get(idx)?;
    raw.map(|v| {
        u16::try_from(v).map_err(|_| StoreError::Corrupt(format!("u16 out of range: {v}")))
    })
    .transpose()
}

/// 读取必填整数列到 u16。
pub fn u16_col(row: &Row<'_>, idx: usize) -> Result<u16, StoreError> {
    let raw: i64 = row.get(idx)?;
    u16::try_from(raw).map_err(|_| StoreError::Corrupt(format!("u16 out of range: {raw}")))
}

/// 读取可空整数列到 u32。
pub fn opt_u32(row: &Row<'_>, idx: usize) -> Result<Option<u32>, StoreError> {
    let raw: Option<i64> = row.get(idx)?;
    raw.map(|v| {
        u32::try_from(v).map_err(|_| StoreError::Corrupt(format!("u32 out of range: {v}")))
    })
    .transpose()
}

/// 读取必填整数列到 u32。
pub fn u32_col(row: &Row<'_>, idx: usize) -> Result<u32, StoreError> {
    let raw: i64 = row.get(idx)?;
    u32::try_from(raw).map_err(|_| StoreError::Corrupt(format!("u32 out of range: {raw}")))
}

/// 布尔 ↔ INTEGER(0/1)。
pub fn bool_col(row: &Row<'_>, idx: usize) -> Result<bool, StoreError> {
    Ok(row.get::<_, i64>(idx)? != 0)
}

/// 游标 `"{created_at}|{id}"` 的解析结果。
pub struct Cursor {
    pub at: String,
    pub id: String,
}

/// 解析游标；格式非法返回 E001。
pub fn parse_cursor(raw: &str) -> Result<Cursor, StoreError> {
    match raw.split_once('|') {
        Some((at, id)) if !at.is_empty() && !id.is_empty() => Ok(Cursor {
            at: at.to_string(),
            id: id.to_string(),
        }),
        _ => Err(StoreError::Invalid("cursor must be `{timestamp}|{id}`".into())),
    }
}

/// 组装 `{created_at}|{id}` 游标。
pub fn make_cursor(at: &Timestamp, id: &str) -> String {
    format!("{}|{}", crate::codec::fmt_ts(at), id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_day_bounds_reject_reversed_or_overflowing_dates() {
        let date = Date::from_ymd_opt(2026, 12, 4).unwrap();
        assert!(matches!(local_date_range_utc(date, date.pred_opt().unwrap()), Err(StoreError::Invalid(_))));
        assert!(matches!(local_date_range_utc(Date::MAX, Date::MAX), Err(StoreError::Invalid(_))));
    }

    #[cfg(unix)]
    #[test]
    fn local_day_bounds_use_real_timezone_transitions() {
        for (zone, case) in [
            ("Asia/Shanghai", "positive"),
            ("America/Los_Angeles", "negative"),
            ("America/New_York", "spring"),
            ("America/New_York", "fall"),
            ("America/Sao_Paulo", "midnight_gap"),
            ("Pacific/Apia", "missing_day"),
        ] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "repo::tests::local_day_bounds_timezone_probe", "--nocapture"])
                .env("TZ", zone)
                .env("ADHD_LOCAL_DAY_PROBE", case)
                .output().expect("运行独立时区测试进程");
            assert!(output.status.success(), "{zone}/{case}: {}{}",
                String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
    }

    #[cfg(unix)]
    #[test]
    fn local_day_bounds_timezone_probe() {
        let Ok(case) = std::env::var("ADHD_LOCAL_DAY_PROBE") else { return; };
        if case == "missing_day" {
            let date = Date::from_ymd_opt(2011, 12, 30).unwrap();
            assert!(matches!(local_day_start_utc(date), Err(StoreError::Invalid(_))));
            assert!(matches!(local_date_range_utc(date, date), Err(StoreError::Invalid(_))));
            return;
        }
        let (raw_date, raw_start, raw_end, hours) = match case.as_str() {
            "positive" => ("2026-12-04", "2026-12-03T16:00:00Z", "2026-12-04T16:00:00Z", 24),
            "negative" => ("2026-12-04", "2026-12-04T08:00:00Z", "2026-12-05T08:00:00Z", 24),
            "spring" => ("2026-03-08", "2026-03-08T05:00:00Z", "2026-03-09T04:00:00Z", 23),
            "fall" => ("2026-11-01", "2026-11-01T04:00:00Z", "2026-11-02T05:00:00Z", 25),
            "midnight_gap" => ("2018-11-04", "2018-11-04T03:00:00Z", "2018-11-05T02:00:00Z", 23),
            _ => panic!("unknown timezone case"),
        };
        let date = crate::codec::parse_date(raw_date).unwrap();
        let (start, end) = local_date_range_utc(date, date).unwrap();
        assert_eq!(start, crate::codec::parse_ts(raw_start).unwrap());
        assert_eq!(end, crate::codec::parse_ts(raw_end).unwrap());
        assert_eq!((end - start).num_hours(), hours);
        assert_eq!(start.with_timezone(&Local).date_naive(), date);
        assert_eq!(end.with_timezone(&Local).date_naive(), date.succ_opt().unwrap());
    }
}

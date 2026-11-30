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
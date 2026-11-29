//! ai 仓储：AI 缓存、用量、遥测队列、危机事件。
//!
//! - `ai_cache.response_enc` 含用户文本，必须加密；命中时更新 `last_hit_at` / `hit_count`。
//! - `ai_usage` 按 `(day, provider)` 累计，用于日配额校验（不做精确计费）。
//! - `telemetry_queue` 只存枚举/数值，**禁止自由文本**（长度 ≤512）。
//! - `crisis_events` 只存判定元数据，**永不存原文**。

use adhd_domain::Timestamp;
use rusqlite::{params, Connection, OptionalExtension};
use std::time::Duration;

use crate::codec;
use crate::crypto::aad;
use crate::error::StoreError;

/// 缓存默认 TTL（7 天）。
pub const DEFAULT_TTL_SECS: u32 = 604_800;

/// 读取缓存（解密）。过期条目视为未命中（由调用方决定是否清理）。
pub fn cache_get(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    key: &str,
) -> Result<Option<String>, StoreError> {
    let row = conn
        .query_row(
            "SELECT response_enc, created_at, ttl_sec FROM ai_cache WHERE cache_key = ?1",
            params![key],
            |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((blob, created, ttl)) = row else {
        return Ok(None);
    };

    let created_at = codec::parse_ts(&created)?;
    let age = chrono::Utc::now().signed_duration_since(created_at);
    if age.num_seconds() >= ttl {
        return Ok(None);
    }

    let text = crypto.decrypt_str_lossy(&blob, &aad("ai_cache", "response_enc", key));
    if text.is_some() {
        touch_hit(conn, key)?;
    }
    Ok(text)
}

/// 记录一次命中（`last_hit_at` + `hit_count`）。
fn touch_hit(conn: &Connection, key: &str) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE ai_cache SET last_hit_at = ?2, hit_count = hit_count + 1 WHERE cache_key = ?1",
        params![key, codec::fmt_ts(&chrono::Utc::now())],
    )?;
    Ok(())
}

/// 写入缓存（加密）。`mode` 只接受 `ai` / `rule`。
pub fn cache_put_in_tx(
    tx: &rusqlite::Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    key: &str,
    value: &str,
    mode: &str,
    ttl: Duration,
    now: Timestamp,
) -> Result<(), StoreError> {
    if mode != "ai" && mode != "rule" {
        return Err(StoreError::Invalid("mode must be ai or rule".into()));
    }
    let enc = crypto.encrypt_str(value, &aad("ai_cache", "response_enc", key))?;
    let ts = codec::fmt_ts(&now);
    let ttl_secs = ttl.as_secs().min(u64::from(u32::MAX)) as i64;
    tx.execute(
        "INSERT INTO ai_cache (cache_key, response_enc, mode, created_at, last_hit_at, hit_count, ttl_sec)
         VALUES (?1, ?2, ?3, ?4, ?4, 0, ?5)
         ON CONFLICT(cache_key) DO UPDATE SET response_enc = excluded.response_enc,
             mode = excluded.mode, created_at = excluded.created_at,
             last_hit_at = excluded.last_hit_at, ttl_sec = excluded.ttl_sec",
        params![key, enc, mode, ts, ttl_secs],
    )?;
    Ok(())
}

/// 清除全部缓存（隐私删除 / 密钥恢复时调用）。
pub fn cache_clear_in_tx(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
    tx.execute("DELETE FROM ai_cache", [])?;
    Ok(())
}

/// 累加当日用量。
pub fn usage_add_in_tx(
    tx: &rusqlite::Transaction<'_>,
    day: &str,
    provider: &str,
    tokens_in: u32,
    tokens_out: u32,
    now: Timestamp,
) -> Result<(), StoreError> {
    if provider.chars().count() > 32 {
        return Err(StoreError::Invalid("provider must be <= 32 chars".into()));
    }
    tx.execute(
        "INSERT INTO ai_usage (day, provider, requests, tokens_in, tokens_out, updated_at)
         VALUES (?1, ?2, 1, ?3, ?4, ?5)
         ON CONFLICT(day, provider) DO UPDATE SET
             requests   = ai_usage.requests + 1,
             tokens_in  = ai_usage.tokens_in + excluded.tokens_in,
             tokens_out = ai_usage.tokens_out + excluded.tokens_out,
             updated_at = excluded.updated_at",
        params![
            day,
            provider,
            i64::from(tokens_in),
            i64::from(tokens_out),
            codec::fmt_ts(&now)
        ],
    )?;
    Ok(())
}

/// 读取某日总请求数（跨 provider 求和）。
pub fn usage_today(conn: &Connection, day: &str) -> Result<u32, StoreError> {
    let n: i64 = conn.query_row(
        "SELECT COALESCE(SUM(requests), 0) FROM ai_usage WHERE day = ?1",
        params![day],
        |r| r.get(0),
    )?;
    Ok(u32::try_from(n).unwrap_or(0))
}

/// 入队一条遥测（**调用方保证已 opt-in 且 props 已过滤**）。
pub fn telemetry_enqueue_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    name: &str,
    props_json: &str,
    now: Timestamp,
) -> Result<(), StoreError> {
    if name.chars().count() > 48 {
        return Err(StoreError::Invalid("telemetry name must be <= 48 chars".into()));
    }
    if props_json.chars().count() > 512 {
        return Err(StoreError::Invalid("telemetry props must be <= 512 chars".into()));
    }
    tx.execute(
        "INSERT INTO telemetry_queue (id, name, props_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, name, props_json, codec::fmt_ts(&now)],
    )?;
    Ok(())
}

/// 记录一次危机判定（**只存层与动作，绝不存原文**）。
pub fn crisis_log_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    layer: &str,
    action: &str,
    now: Timestamp,
) -> Result<(), StoreError> {
    if !matches!(layer, "keyword" | "semantic" | "user_report") {
        return Err(StoreError::Invalid("unknown crisis layer".into()));
    }
    if !matches!(action, "referral_shown" | "session_blocked") {
        return Err(StoreError::Invalid("unknown crisis action".into()));
    }
    tx.execute(
        "INSERT INTO crisis_events (id, layer, action, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, layer, action, codec::fmt_ts(&now)],
    )?;
    Ok(())
}

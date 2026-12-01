//! settings 仓储：键值表 + 全量设置装配。
//!
//! 一半字段是明文（`value_plain`），敏感项（云端 ASR 授权令牌等）走 `value_enc`。
//! 读取时把 KV 折叠成 `AppSettings`；缺失的键用默认值填充（新版本加字段不迁移数据）。
//! 校验（取值范围）在 `AppSettings::validate` 统一做，本模块只负责存取。

use adhd_domain::settings::{
    AppSettings, AsrMode, CloseBehavior, ConsentId, ConsentState, MotionPreference, SettingsPatch,
    ToneStyle,
};
use adhd_domain::Timestamp;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::codec;
use crate::crypto::aad;
use crate::error::StoreError;

/// 设置键名（全部 ≤64 字符）。
pub mod keys {
    pub const TONE: &str = "tone";
    pub const NOTIFICATIONS_ENABLED: &str = "notifications_enabled";
    pub const DAY_CLOSE_TIME: &str = "day_close_time";
    pub const BREAK_REMINDER_ENABLED: &str = "break_reminder_enabled";
    pub const HOTKEY_CAPTURE: &str = "hotkey_capture";
    pub const HOTKEY_BAR_TOGGLE: &str = "hotkey_bar_toggle";
    pub const ASR_MODE: &str = "asr_mode";
    pub const CLOUD_LLM_ENABLED: &str = "cloud_llm_enabled";
    pub const TELEMETRY_ENABLED: &str = "telemetry_enabled";
    pub const REDUCE_MOTION: &str = "reduce_motion";
    pub const HIGH_CONTRAST: &str = "high_contrast";
    pub const COLOR_VISION_FRIENDLY: &str = "color_vision_friendly";
    pub const FONT_SCALE: &str = "font_scale";
    pub const THEME: &str = "theme";
    pub const BAR_VISIBLE: &str = "bar_visible";
    pub const HIDE_BAR_ON_FULLSCREEN: &str = "hide_bar_on_fullscreen";
    pub const CLOSE_BEHAVIOR: &str = "close_behavior";
    pub const AGE_GATE: &str = "age_gate";
    pub const LOCALE: &str = "locale";
    /// 捕获窗崩溃恢复草稿（加密存放）
    pub const DRAFT_CAPTURE: &str = "draft.capture";
}

fn read_plain(conn: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    conn.query_row(
        "SELECT value_plain FROM settings WHERE key = ?1",
        params![key],
        |r| r.get::<_, Option<String>>(0),
    )
    .optional()
    .map(|v| v.flatten())
    .map_err(Into::into)
}

fn read_plain_tx(tx: &Transaction<'_>, key: &str) -> Result<Option<String>, StoreError> {
    tx.query_row(
        "SELECT value_plain FROM settings WHERE key = ?1",
        params![key],
        |r| r.get::<_, Option<String>>(0),
    )
    .optional()
    .map(|v| v.flatten())
    .map_err(Into::into)
}

fn parse_bool(raw: Option<String>, default: bool) -> bool {
    match raw.as_deref() {
        Some("1") | Some("true") => true,
        Some("0") | Some("false") => false,
        _ => default,
    }
}

fn read_f64(conn: &Connection, key: &str, default: f32) -> Result<f32, StoreError> {
    Ok(read_plain(conn, key)?
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(default))
}

fn read_tone(conn: &Connection) -> Result<ToneStyle, StoreError> {
    match read_plain(conn, keys::TONE)? {
        Some(v) => codec::tone::from_str(&v),
        None => Ok(ToneStyle::default()),
    }
}

fn read_asr(conn: &Connection) -> Result<AsrMode, StoreError> {
    match read_plain(conn, keys::ASR_MODE)? {
        Some(v) => codec::asr::from_str(&v),
        None => Ok(AsrMode::default()),
    }
}

fn read_close_behavior(conn: &Connection) -> Result<CloseBehavior, StoreError> {
    match read_plain(conn, keys::CLOSE_BEHAVIOR)? {
        Some(v) => codec::close_behavior::from_str(&v),
        None => Ok(CloseBehavior::default()),
    }
}

/// 读取全量设置。缺失键用默认值补齐。
pub fn load(conn: &Connection) -> Result<AppSettings, StoreError> {
    let d = AppSettings::default();
    Ok(AppSettings {
        tone: read_tone(conn)?,
        notifications_enabled: parse_bool(
            read_plain(conn, keys::NOTIFICATIONS_ENABLED)?,
            d.notifications_enabled,
        ),
        day_close_time: read_plain(conn, keys::DAY_CLOSE_TIME)?
            .unwrap_or(d.day_close_time),
        break_reminder_enabled: parse_bool(
            read_plain(conn, keys::BREAK_REMINDER_ENABLED)?,
            d.break_reminder_enabled,
        ),
        hotkey_capture: read_plain(conn, keys::HOTKEY_CAPTURE)?.unwrap_or(d.hotkey_capture),
        hotkey_bar_toggle: read_plain(conn, keys::HOTKEY_BAR_TOGGLE)?
            .unwrap_or(d.hotkey_bar_toggle),
        asr_mode: read_asr(conn)?,
        cloud_llm_enabled: parse_bool(
            read_plain(conn, keys::CLOUD_LLM_ENABLED)?,
            d.cloud_llm_enabled,
        ),
        telemetry_enabled: parse_bool(
            read_plain(conn, keys::TELEMETRY_ENABLED)?,
            d.telemetry_enabled,
        ),
        reduce_motion: match read_plain(conn, keys::REDUCE_MOTION)? {
            Some(v) => codec::motion::from_str(&v)?,
            None => MotionPreference::default(),
        },
        high_contrast: parse_bool(read_plain(conn, keys::HIGH_CONTRAST)?, d.high_contrast),
        color_vision_friendly: parse_bool(
            read_plain(conn, keys::COLOR_VISION_FRIENDLY)?,
            d.color_vision_friendly,
        ),
        font_scale: read_f64(conn, keys::FONT_SCALE, d.font_scale)?,
        theme: match read_plain(conn, keys::THEME)? {
            Some(v) => codec::theme::from_str(&v)?,
            None => d.theme,
        },
        bar_visible: parse_bool(read_plain(conn, keys::BAR_VISIBLE)?, d.bar_visible),
        hide_bar_on_fullscreen: parse_bool(
            read_plain(conn, keys::HIDE_BAR_ON_FULLSCREEN)?,
            d.hide_bar_on_fullscreen,
        ),
        close_behavior: read_close_behavior(conn)?,
        age_gate: match read_plain(conn, keys::AGE_GATE)? {
            Some(v) => codec::age_gate::from_str(&v)?,
            None => d.age_gate,
        },
        locale: read_plain(conn, keys::LOCALE)?.unwrap_or(d.locale),
    })
}

pub(crate) fn put_plain_in_tx(
    tx: &Transaction<'_>,
    key: &str,
    value: &str,
    now: Timestamp,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, ?2, NULL, ?3)
         ON CONFLICT(key) DO UPDATE SET value_plain = excluded.value_plain,
             value_enc = NULL, updated_at = excluded.updated_at",
        params![key, value, codec::fmt_ts(&now)],
    )?;
    Ok(())
}

pub(crate) fn put_enc_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    key: &str,
    value: &str,
    now: Timestamp,
) -> Result<(), StoreError> {
    let enc = crypto.encrypt_str(value, &aad("settings", "value_enc", key))?;
    tx.execute(
        "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, NULL, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_plain = NULL,
             value_enc = excluded.value_enc, updated_at = excluded.updated_at",
        params![key, enc, codec::fmt_ts(&now)],
    )?;
    Ok(())
}

fn b(v: bool) -> &'static str {
    if v {
        "1"
    } else {
        "0"
    }
}

/// 应用补丁（None 字段不改）。返回更新后的全量设置。
pub fn apply_patch_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    patch: &SettingsPatch,
    now: Timestamp,
) -> Result<(), StoreError> {
    macro_rules! set_bool {
        ($field:expr, $key:expr) => {
            if let Some(v) = $field {
                put_plain_in_tx(tx, $key, b(v), now)?;
            }
        };
    }
    if let Some(v) = patch.tone {
        put_plain_in_tx(tx, keys::TONE, codec::tone::to_str(v), now)?;
    }
    set_bool!(patch.notifications_enabled, keys::NOTIFICATIONS_ENABLED);
    if let Some(v) = &patch.day_close_time {
        put_plain_in_tx(tx, keys::DAY_CLOSE_TIME, v, now)?;
    }
    set_bool!(patch.break_reminder_enabled, keys::BREAK_REMINDER_ENABLED);
    if let Some(v) = &patch.hotkey_capture {
        put_plain_in_tx(tx, keys::HOTKEY_CAPTURE, v, now)?;
    }
    if let Some(v) = &patch.hotkey_bar_toggle {
        put_plain_in_tx(tx, keys::HOTKEY_BAR_TOGGLE, v, now)?;
    }
    if let Some(v) = patch.asr_mode {
        put_plain_in_tx(tx, keys::ASR_MODE, codec::asr::to_str(v), now)?;
    }
    set_bool!(patch.cloud_llm_enabled, keys::CLOUD_LLM_ENABLED);
    set_bool!(patch.telemetry_enabled, keys::TELEMETRY_ENABLED);
    if let Some(v) = patch.reduce_motion {
        put_plain_in_tx(tx, keys::REDUCE_MOTION, codec::motion::to_str(v), now)?;
    }
    set_bool!(patch.high_contrast, keys::HIGH_CONTRAST);
    set_bool!(patch.color_vision_friendly, keys::COLOR_VISION_FRIENDLY);
    if let Some(v) = patch.font_scale {
        put_plain_in_tx(tx, keys::FONT_SCALE, &format!("{v}"), now)?;
    }
    if let Some(v) = patch.theme {
        put_plain_in_tx(tx, keys::THEME, codec::theme::to_str(v), now)?;
    }
    set_bool!(patch.bar_visible, keys::BAR_VISIBLE);
    set_bool!(patch.hide_bar_on_fullscreen, keys::HIDE_BAR_ON_FULLSCREEN);
    if let Some(v) = patch.close_behavior {
        put_plain_in_tx(
            tx,
            keys::CLOSE_BEHAVIOR,
            codec::close_behavior::to_str(v),
            now,
        )?;
    }
    let _ = crypto; // 当前补丁里没有必须加密的项；保留参数以便未来扩展
    Ok(())
}

/// 读取捕获草稿（解密）；不存在返回 `None`。
/// 读取捕获草稿（明文 + 保存时间）。
///
/// 返回写入时间而不是「现在」：前端用它显示「上次写到一半」，
/// 报当前时间会让用户以为草稿刚刚更新过。
pub fn get_draft(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
) -> Result<Option<(String, Timestamp)>, StoreError> {
    let row: Option<(Vec<u8>, String)> = conn
        .query_row(
            "SELECT value_enc, updated_at FROM settings WHERE key = ?1",
            params![keys::DRAFT_CAPTURE],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .and_then(|(blob, ts): (Option<Vec<u8>>, String)| blob.map(|b| (b, ts)));
    let Some((blob, ts)) = row else {
        return Ok(None);
    };
    Ok(crypto
        .decrypt_str_lossy(&blob, &aad("settings", "value_enc", keys::DRAFT_CAPTURE))
        .and_then(|text| codec::parse_ts(&ts).ok().map(|at| (text, at))))
}

/// 保存捕获草稿（加密）；空字符串等价于清空。
pub fn set_draft_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    text: &str,
    now: Timestamp,
) -> Result<(), StoreError> {
    let trimmed: String = text.chars().take(500).collect();
    if trimmed.is_empty() {
        tx.execute(
            "DELETE FROM settings WHERE key = ?1",
            params![keys::DRAFT_CAPTURE],
        )?;
        return Ok(());
    }
    put_enc_in_tx(tx, crypto, keys::DRAFT_CAPTURE, &trimmed, now)
}

/// 读取单项明文设置（供少量热路径使用，避免全量装配）。
pub fn get_plain(conn: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    read_plain(conn, key)
}

/// 事务内读取单项明文（供命令在同一事务里读-改-写）。
pub fn get_plain_in_tx(tx: &Transaction<'_>, key: &str) -> Result<Option<String>, StoreError> {
    read_plain_tx(tx, key)
}

/// 事务内读取并解密单项加密值；不存在、未加密或解密失败均返回 `None`。
///
/// 供 `repo::llm` 等模块复用 `settings` 表的 `value_enc` 约定，避免各模块
/// 各自拼 DDL。解密失败**不**抛出：密钥暂时不可用时上层按「无配置」降级。
pub(crate) fn get_enc_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    key: &str,
) -> Result<Option<String>, StoreError> {
    let blob: Option<Option<Vec<u8>>> = tx
        .query_row(
            "SELECT value_enc FROM settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    let Some(blob) = blob.flatten() else {
        return Ok(None);
    };
    Ok(crypto.decrypt_str_lossy(&blob, &aad("settings", "value_enc", key)))
}

/// 读取并解密单项加密值（非事务版本）；语义同 [`get_enc_in_tx`]。
pub(crate) fn get_enc(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
    key: &str,
) -> Result<Option<String>, StoreError> {
    let blob: Option<Option<Vec<u8>>> = conn
        .query_row(
            "SELECT value_enc FROM settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    let Some(blob) = blob.flatten() else {
        return Ok(None);
    };
    Ok(crypto.decrypt_str_lossy(&blob, &aad("settings", "value_enc", key)))
}

/// 变更的键名列表（供 `settings://changed` 事件只广播变化项）。
pub fn changed_keys(patch: &SettingsPatch) -> Vec<&'static str> {
    let mut out = Vec::new();
    if patch.tone.is_some() {
        out.push(keys::TONE);
    }
    if patch.notifications_enabled.is_some() {
        out.push(keys::NOTIFICATIONS_ENABLED);
    }
    if patch.day_close_time.is_some() {
        out.push(keys::DAY_CLOSE_TIME);
    }
    if patch.break_reminder_enabled.is_some() {
        out.push(keys::BREAK_REMINDER_ENABLED);
    }
    if patch.hotkey_capture.is_some() {
        out.push(keys::HOTKEY_CAPTURE);
    }
    if patch.hotkey_bar_toggle.is_some() {
        out.push(keys::HOTKEY_BAR_TOGGLE);
    }
    if patch.asr_mode.is_some() {
        out.push(keys::ASR_MODE);
    }
    if patch.cloud_llm_enabled.is_some() {
        out.push(keys::CLOUD_LLM_ENABLED);
    }
    if patch.telemetry_enabled.is_some() {
        out.push(keys::TELEMETRY_ENABLED);
    }
    if patch.reduce_motion.is_some() {
        out.push(keys::REDUCE_MOTION);
    }
    if patch.high_contrast.is_some() {
        out.push(keys::HIGH_CONTRAST);
    }
    if patch.color_vision_friendly.is_some() {
        out.push(keys::COLOR_VISION_FRIENDLY);
    }
    if patch.font_scale.is_some() {
        out.push(keys::FONT_SCALE);
    }
    if patch.theme.is_some() {
        out.push(keys::THEME);
    }
    if patch.bar_visible.is_some() {
        out.push(keys::BAR_VISIBLE);
    }
    if patch.hide_bar_on_fullscreen.is_some() {
        out.push(keys::HIDE_BAR_ON_FULLSCREEN);
    }
    if patch.close_behavior.is_some() {
        out.push(keys::CLOSE_BEHAVIOR);
    }
    out
}

/// 读取所有同意状态（缺失的按「未授予」返回）。
pub fn load_consents(conn: &Connection) -> Result<Vec<ConsentState>, StoreError> {
    let mut out = Vec::new();
    for id in ConsentId::ALL {
        let row = conn
            .query_row(
                "SELECT version, granted, granted_at FROM consents WHERE consent_id = ?1",
                params![id.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)? != 0,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        out.push(match row {
            Some((version, granted, granted_at)) => ConsentState {
                consent_id: id,
                version,
                granted,
                granted_at: granted_at.map(|s| codec::parse_ts(&s)).transpose()?,
            },
            None => ConsentState {
                consent_id: id,
                version: "0".into(),
                granted: false,
                granted_at: None,
            },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_close_behavior_defaults_to_ask() {
        let f = crate::test_support::fixture();
        let loaded = f.db().read(load).unwrap();
        assert_eq!(loaded.close_behavior, CloseBehavior::Ask);
    }

    #[test]
    fn close_behavior_patch_writes_plain_text_and_roundtrips() {
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let patch = SettingsPatch {
            close_behavior: Some(CloseBehavior::Quit),
            ..Default::default()
        };
        assert_eq!(changed_keys(&patch), vec![keys::CLOSE_BEHAVIOR]);

        f.db()
            .write_tx(move |tx| apply_patch_in_tx(tx, &crypto, &patch, adhd_domain::now()))
            .unwrap();

        let loaded = f.db().read(load).unwrap();
        assert_eq!(loaded.close_behavior, CloseBehavior::Quit);
        assert_eq!(
            f.db()
                .read(|conn| get_plain(conn, keys::CLOSE_BEHAVIOR))
                .unwrap()
                .as_deref(),
            Some("quit")
        );
    }

    #[test]
    fn unknown_close_behavior_literal_is_corrupt() {
        let f = crate::test_support::fixture();
        f.db()
            .write_tx(|tx| put_plain_in_tx(tx, keys::CLOSE_BEHAVIOR, "bogus", adhd_domain::now()))
            .unwrap();
        let err = f.db().read(load).unwrap_err();
        assert!(
            matches!(err, StoreError::Corrupt(_)),
            "未知值必须报 Corrupt"
        );
    }
}

//! consents 仓储：同意状态。
//!
//! 合规要求（技术方案 4.2）：撤回同意写 `revoked_at`，**不删除记录**；
//! `copy_version` 记录用户当时看到的文案版本，作为同意证据保留。

use adhd_domain::settings::{ConsentId, ConsentState};
use adhd_domain::Timestamp;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::codec;
use crate::error::StoreError;

/// 写入或撤回一项同意。`version` 为文案版本，`granted = false` 时写 `revoked_at`。
pub fn set_in_tx(
    tx: &Transaction<'_>,
    consent_id: ConsentId,
    version: &str,
    granted: bool,
    now: Timestamp,
) -> Result<(), StoreError> {
    if version.is_empty() || version.chars().count() > 16 {
        return Err(StoreError::Invalid("version must be 1..=16 chars".into()));
    }
    let ts = codec::fmt_ts(&now);
    tx.execute(
        "INSERT INTO consents (consent_id, version, granted, granted_at, revoked_at, copy_version, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?2, ?6)
         ON CONFLICT(consent_id) DO UPDATE SET
             version      = excluded.version,
             granted      = excluded.granted,
             granted_at   = CASE WHEN excluded.granted = 1 THEN excluded.granted_at ELSE consents.granted_at END,
             revoked_at   = CASE WHEN excluded.granted = 0 THEN excluded.updated_at ELSE NULL END,
             copy_version = excluded.copy_version,
             updated_at   = excluded.updated_at",
        params![
            consent_id.as_str(),
            version,
            i64::from(granted),
            if granted { Some(ts.clone()) } else { None },
            if granted { None } else { Some(ts.clone()) },
            ts,
        ],
    )?;
    Ok(())
}

/// 协议版本常量（供上层传参，避免散落魔法字符串）。
///
/// v2：文案覆盖「任务标题、时长与对话内容会发送给所配置的 AI 服务」，
/// 旧同意因此失效并要求重新确认（合规要求，见技术方案 §3.3.10）。
pub const COPY_VERSION: &str = "v2";

/// 读取单项同意状态；未记录时返回「未授予 + version 0」。
pub fn get(conn: &Connection, consent_id: ConsentId) -> Result<ConsentState, StoreError> {
    let row = conn
        .query_row(
            "SELECT version, granted, granted_at FROM consents WHERE consent_id = ?1",
            params![consent_id.as_str()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)? != 0,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?;
    Ok(match row {
        Some((version, granted, granted_at)) => ConsentState {
            consent_id,
            version,
            granted,
            granted_at: granted_at.map(|s| codec::parse_ts(&s)).transpose()?,
        },
        None => ConsentState {
            consent_id,
            version: "0".into(),
            granted: false,
            granted_at: None,
        },
    })
}

/// 是否已授予某项同意（**不看版本**）。
///
/// 需要判断「同意的文案版本是否仍然有效」时不要用这个，直接用
/// [`get`] 拿 `ConsentState` 比较 `version`——旧版本同意必须失效。
pub fn is_granted(conn: &Connection, consent_id: ConsentId) -> Result<bool, StoreError> {
    Ok(get(conn, consent_id)?.granted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_version_is_versioned() {
        assert_eq!(COPY_VERSION, "v2", "文案版本变更时必须同步升版");
    }
}

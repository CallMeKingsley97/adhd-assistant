//! 同意门（consent gate）：敏感操作前的 E010 检查。
//!
//! 规则（技术方案 4.3）：
//! - 处理敏感健康线索（捕获、卡点、自我关怀）前必须已同意 `SensitiveHealth`；
//! - 调用云端 LLM 前必须已同意 `CloudLlm` 且 `cloud_llm_enabled = true`；
//! - 云端语音前必须已同意 `CloudAsr`；
//! - 遥测必须 opt-in。
//!
//! 未同意时**不是报错弹窗**，而是广播 `consent://required` 让 UI 走同意流程，
//! 同时命令返回 E010。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::settings::{ConsentId, ConsentState};
use adhd_store::repo::consents;

use crate::events::{topic, EventBus};

/// 同意文案版本。改文案即升版本，旧同意自动失效并要求重新确认。
pub const CONSENT_COPY_VERSION: &str = consents::COPY_VERSION;

/// 检查某项同意是否已授予。未授予返回 E010。
pub fn require_granted(
    conn: &rusqlite::Connection,
    consent_id: ConsentId,
) -> Result<ConsentState, AppError> {
    let state = consents::get(conn, consent_id)?;
    if state.granted && state.version == CONSENT_COPY_VERSION {
        return Ok(state);
    }
    Err(AppError::new(ErrorCode::E010)
        .with_key(format!("consent.{}", consent_id.as_str()))
        .with_consent(consent_id.as_str(), CONSENT_COPY_VERSION))
}

/// 未授予时广播 `consent://required` 并返回 E010。
pub fn gate(
    conn: &rusqlite::Connection,
    bus: &EventBus,
    consent_id: ConsentId,
) -> Result<(), AppError> {
    match require_granted(conn, consent_id) {
        Ok(_) => Ok(()),
        Err(err) => {
            bus.emit_topic(
                topic::CONSENT_REQUIRED,
                serde_json::json!({
                    "consentId": consent_id.as_str(),
                    "version": CONSENT_COPY_VERSION,
                }),
            );
            Err(err)
        }
    }
}

/// 敏感健康线索的固定前置（capture / blocker / compassion 共用）。
pub fn gate_sensitive_health(
    conn: &rusqlite::Connection,
    bus: &EventBus,
) -> Result<(), AppError> {
    gate(conn, bus, ConsentId::SensitiveHealth)
}

/// 面向 [`adhd_store::DbClient`] 的同意门：借一条读连接完成检查。
///
/// 与 [`require_granted`] 共用同一套判定（`granted` **且** 版本为当前文案版本），
/// 否则文案升版后旧同意会继续生效，违反合规设计。
pub fn gate_on_db(
    db: &adhd_store::DbClient,
    bus: &EventBus,
    consent_id: ConsentId,
) -> Result<(), AppError> {
    let state = db.read(move |conn| consents::get(conn, consent_id))?;
    if state.granted && state.version == CONSENT_COPY_VERSION {
        return Ok(());
    }
    bus.emit_topic(
        topic::CONSENT_REQUIRED,
        serde_json::json!({
            "consentId": consent_id.as_str(),
            "version": CONSENT_COPY_VERSION,
        }),
    );
    Err(AppError::new(ErrorCode::E010)
        .with_key(format!("consent.{}", consent_id.as_str()))
        .with_consent(consent_id.as_str(), CONSENT_COPY_VERSION))
}

/// 云端 LLM 前置（DB 版）：同意 + 用户开关双闸。任一不满足都返回 E010 并广播
/// `consent://required`，供 `plan_chat_send` 这类「拿不到读连接」的命令使用。
pub fn gate_cloud_llm_on_db(
    db: &adhd_store::DbClient,
    bus: &EventBus,
    cloud_llm_enabled: bool,
) -> Result<(), AppError> {
    gate_on_db(db, bus, ConsentId::CloudLlm)?;
    if !cloud_llm_enabled {
        return Err(AppError::new(ErrorCode::E010)
            .with_key("consent.cloud_llm_disabled")
            .with_consent(ConsentId::CloudLlm.as_str(), CONSENT_COPY_VERSION));
    }
    Ok(())
}

/// 云端 LLM 前置：同意 + 用户开关双闸。任一不满足都返回 E010。
pub fn gate_cloud_llm(
    conn: &rusqlite::Connection,
    bus: &EventBus,
    cloud_llm_enabled: bool,
) -> Result<(), AppError> {
    gate(conn, bus, ConsentId::CloudLlm)?;
    if !cloud_llm_enabled {
        return Err(AppError::new(ErrorCode::E010)
            .with_key("consent.cloud_llm_disabled")
            .with_consent(ConsentId::CloudLlm.as_str(), CONSENT_COPY_VERSION));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    #[test]
    fn ungranted_consent_returns_e010() {
        let f = fixture();
        let bus = EventBus::new();
        let err = f.db().read(|c| {
            Ok(gate_sensitive_health(c, &bus)
                .err()
                .map(|e| e.code)
                .unwrap_or(ErrorCode::E015))
        })
        .unwrap();
        assert_eq!(err, ErrorCode::E010);
    }

    #[test]
    fn granted_consent_passes() {
        let f = fixture();
        let bus = EventBus::new();
        f.db()
            .write_tx(|tx| {
                consents::set_in_tx(
                    tx,
                    ConsentId::SensitiveHealth,
                    CONSENT_COPY_VERSION,
                    true,
                    adhd_domain::now(),
                )
                .map_err(Into::into)
            })
            .unwrap();
        let ok = f
            .db()
            .read(|c| Ok(gate_sensitive_health(c, &bus).is_ok()))
            .unwrap();
        assert!(ok);
    }

    #[test]
    fn revoked_consent_fails_again() {
        let f = fixture();
        let bus = EventBus::new();
        f.db()
            .write_tx(|tx| {
                consents::set_in_tx(
                    tx,
                    ConsentId::SensitiveHealth,
                    CONSENT_COPY_VERSION,
                    true,
                    adhd_domain::now(),
                )
                .map_err(Into::into)
            })
            .unwrap();
        assert!(f
            .db()
            .read(|c| Ok(gate_sensitive_health(c, &bus).is_ok()))
            .unwrap());

        f.db()
            .write_tx(|tx| {
                consents::set_in_tx(
                    tx,
                    ConsentId::SensitiveHealth,
                    CONSENT_COPY_VERSION,
                    false,
                    adhd_domain::now(),
                )
                .map_err(Into::into)
            })
            .unwrap();
        let code = f
            .db()
            .read(|c| Ok(gate_sensitive_health(c, &bus).err().map(|e| e.code)))
            .unwrap();
        assert_eq!(code, Some(ErrorCode::E010));
    }

    #[test]
    fn stale_consent_version_is_rejected() {
        let f = fixture();
        // 用旧版本号授予同意：文案升版后旧同意必须失效
        f.db()
            .write_tx(|tx| {
                consents::set_in_tx(
                    tx,
                    ConsentId::SensitiveHealth,
                    "v0",
                    true,
                    adhd_domain::now(),
                )
                .map_err(Into::into)
            })
            .unwrap();
        let bus = EventBus::new();
        let code = f
            .db()
            .read(|c| Ok(gate_sensitive_health(c, &bus).err().map(|e| e.code)))
            .unwrap();
        assert_eq!(
            code,
            Some(ErrorCode::E010),
            "旧版本同意不得继续生效（require_granted 路径）"
        );

        let err = gate_on_db(&f.db(), &bus, ConsentId::SensitiveHealth).unwrap_err();
        assert_eq!(
            err.code,
            ErrorCode::E010,
            "gate_on_db 必须与 require_granted 口径一致"
        );
    }

    #[test]
    fn cloud_llm_needs_both_consent_and_switch() {
        let f = fixture();
        let bus = EventBus::new();
        f.db()
            .write_tx(|tx| {
                consents::set_in_tx(
                    tx,
                    ConsentId::CloudLlm,
                    CONSENT_COPY_VERSION,
                    true,
                    adhd_domain::now(),
                )
                .map_err(Into::into)
            })
            .unwrap();

        let with_switch = f
            .db()
            .read(|c| Ok(gate_cloud_llm(c, &bus, true).is_ok()))
            .unwrap();
        assert!(with_switch);

        let without = f
            .db()
            .read(|c| Ok(gate_cloud_llm(c, &bus, false).err().map(|e| e.code)))
            .unwrap();
        assert_eq!(
            without,
            Some(ErrorCode::E010),
            "开关关闭时即使已同意也不得调用云端"
        );
    }
}

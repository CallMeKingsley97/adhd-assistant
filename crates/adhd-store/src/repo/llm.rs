//! llm 仓储：用户自带模型配置与规划对话轮次（技术方案 §3.3.2）。
//!
//! 存储形态（复用 `settings` KV，零迁移）：
//! - `llm.profiles`：`LlmProfile[]` 的 JSON **密文**（`value_enc`）；
//! - `llm.active_id`：启用配置 id（`value_plain`）；停用时**删除该行**；
//! - `plan_chat.day` / `plan_chat.rounds`：轮次计数（明文）。
//!
//! 安全约束：
//! - 解密失败（钥匙串临时密钥等）按「无配置」处理并 `warn`，日志只记 key 名；
//! - 任何函数都不打印配置内容或 Key。

use adhd_domain::llm::{LlmProfile, MAX_LLM_PROFILES};
use adhd_domain::Timestamp;
use rusqlite::{params, Connection, Transaction};

use crate::error::StoreError;

use super::settings::{
    get_enc, get_enc_in_tx, get_plain, get_plain_in_tx, put_enc_in_tx, put_plain_in_tx,
};

/// 存储键名（全部 ≤64 字符）。
pub mod keys {
    /// 配置列表 JSON 密文。
    pub const LLM_PROFILES: &str = "llm.profiles";
    /// 启用配置 id（明文）；停用时该行删除。
    pub const LLM_ACTIVE_ID: &str = "llm.active_id";
    /// 轮次计数所属本地日期 `YYYY-MM-DD`。
    pub const PLAN_CHAT_DAY: &str = "plan_chat.day";
    /// 当日已完成对话轮数。
    pub const PLAN_CHAT_ROUNDS: &str = "plan_chat.rounds";
}

/// 读取配置列表（解密）。解密或解析失败一律按空列表降级。
pub fn load_profiles(
    conn: &Connection,
    crypto: &crate::crypto::Crypto,
) -> Result<Vec<LlmProfile>, StoreError> {
    let raw = get_enc(conn, crypto, keys::LLM_PROFILES)?;
    Ok(parse_profiles(raw))
}

/// 事务内读取配置列表（解密）。
pub fn load_profiles_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
) -> Result<Vec<LlmProfile>, StoreError> {
    let raw = get_enc_in_tx(tx, crypto, keys::LLM_PROFILES)?;
    Ok(parse_profiles(raw))
}

/// 解析失败 → 空列表 + `warn`（只记 key 名，不记内容）。
fn parse_profiles(raw: Option<String>) -> Vec<LlmProfile> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<LlmProfile>>(&raw) {
        Ok(list) => list,
        Err(_) => {
            tracing::warn!(
                target: "adhd_store::repo::llm",
                key = keys::LLM_PROFILES,
                "profile list unreadable; treating as empty"
            );
            Vec::new()
        }
    }
}

/// 读取启用配置 id。
pub fn active_id(conn: &Connection) -> Result<Option<String>, StoreError> {
    Ok(get_plain(conn, keys::LLM_ACTIVE_ID)?.filter(|s| !s.trim().is_empty()))
}

/// 事务内读取启用配置 id。
pub fn active_id_in_tx(tx: &Transaction<'_>) -> Result<Option<String>, StoreError> {
    Ok(get_plain_in_tx(tx, keys::LLM_ACTIVE_ID)?.filter(|s| !s.trim().is_empty()))
}

/// 整体覆盖配置列表与启用项。
///
/// 先校验数量与每条字段；任何一条非法都返回 `E001`（detail 只含字段名与长度）。
/// `active_id = None` 时删除 `llm.active_id` 行，而不是写入空串——
/// 读取侧才会看到「没有启用项」而不是「启用了一个空 id」。
///
/// **悬空启用项自动清理**：若 `active_id` 指向的配置不在 `profiles` 里
/// （典型场景：`llm.profiles` 解密失败降级为空列表，而 `llm.active_id` 行
/// 仍然存在），这里把它当作未启用处理并删除该行，**不报错**。否则用户
/// 在 Keychain 临时不可用后重新添加模型会恒返回 E001，永远无法恢复。
pub fn save_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    profiles: &[LlmProfile],
    active_id: Option<&str>,
    now: Timestamp,
) -> Result<(), StoreError> {
    if profiles.len() > MAX_LLM_PROFILES {
        return Err(StoreError::Invalid(format!(
            "profiles must be <= {MAX_LLM_PROFILES}"
        )));
    }
    for p in profiles {
        p.validate()?;
    }
    // 悬空引用一律归一化为「未启用」，让保存路径可自愈。
    let active_id = active_id.filter(|id| profiles.iter().any(|p| p.id == *id));

    let json = serde_json::to_string(profiles)?;
    put_enc_in_tx(tx, crypto, keys::LLM_PROFILES, &json, now)?;
    match active_id {
        Some(id) => put_plain_in_tx(tx, keys::LLM_ACTIVE_ID, id, now)?,
        None => {
            tx.execute(
                "DELETE FROM settings WHERE key = ?1",
                params![keys::LLM_ACTIVE_ID],
            )?;
        }
    }
    Ok(())
}

/// 删除一套配置；若它正是启用项则同时清空启用项。返回剩余列表。
pub fn delete_in_tx(
    tx: &Transaction<'_>,
    crypto: &crate::crypto::Crypto,
    id: &str,
    now: Timestamp,
) -> Result<Vec<LlmProfile>, StoreError> {
    let mut profiles = load_profiles_in_tx(tx, crypto)?;
    let before = profiles.len();
    profiles.retain(|p| p.id != id);
    if profiles.len() == before {
        return Err(StoreError::NotFound(format!("llm profile {id}")));
    }
    let active = active_id_in_tx(tx)?;
    let next_active = active.as_deref().filter(|active| *active != id);
    save_in_tx(tx, crypto, &profiles, next_active, now)?;
    Ok(profiles)
}

/// 读取当日轮次；日期不符（跨日）返回 0。
pub fn rounds_today(conn: &Connection, day: &str) -> Result<u32, StoreError> {
    let stored_day = get_plain(conn, keys::PLAN_CHAT_DAY)?;
    if stored_day.as_deref() != Some(day) {
        return Ok(0);
    }
    let stored = get_plain(conn, keys::PLAN_CHAT_ROUNDS)?;
    Ok(stored
        .as_deref()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0))
}

/// 同一事务内判断日期并累加轮次：跨日先归零再 +1，返回新计数。
pub fn increment_rounds_in_tx(
    tx: &Transaction<'_>,
    day: &str,
    now: Timestamp,
) -> Result<u32, StoreError> {
    let stored_day = get_plain_in_tx(tx, keys::PLAN_CHAT_DAY)?;
    let same_day = stored_day.as_deref() == Some(day);
    let current = if same_day {
        get_plain_in_tx(tx, keys::PLAN_CHAT_ROUNDS)?
            .as_deref()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0)
    } else {
        0
    };
    let next = current.saturating_add(1);
    put_plain_in_tx(tx, keys::PLAN_CHAT_DAY, day, now)?;
    put_plain_in_tx(tx, keys::PLAN_CHAT_ROUNDS, &next.to_string(), now)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::aad;
    use adhd_domain::error::ErrorCode;
    use adhd_domain::llm::{LlmProfile, LlmProtocol};

    fn profile(id: &str, key: &str) -> LlmProfile {
        LlmProfile {
            id: id.into(),
            name: "配置".into(),
            protocol: LlmProtocol::OpenAiCompat,
            base_url: "https://api.example.com/v1".into(),
            model: "m1".into(),
            api_key: key.into(),
        }
    }

    /// 用一次性事务写入配置（测试夹具只有内存库，事务必须显式提交）。
    fn save(
        db: &crate::actor::DbClient,
        crypto: &crate::crypto::Crypto,
        profiles: &[LlmProfile],
        active: Option<&str>,
    ) {
        let crypto = crypto.clone();
        let profiles = profiles.to_vec();
        let active = active.map(str::to_string);
        db.write_tx(move |tx| {
            save_in_tx(
                tx,
                &crypto,
                &profiles,
                active.as_deref(),
                adhd_domain::now(),
            )
        })
        .unwrap();
    }

    #[test]
    fn encrypted_roundtrip_keeps_plain_column_empty() {
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let p = profile("p1", "sk-secret-1");
        save(&f.db(), &crypto, std::slice::from_ref(&p), Some("p1"));

        let loaded = f.db().read(|c| load_profiles(c, &crypto)).unwrap();
        assert_eq!(loaded, vec![p]);

        let (plain, enc): (Option<String>, Option<Vec<u8>>) = f
            .db()
            .read(|c| {
                Ok(c.query_row(
                    "SELECT value_plain, value_enc FROM settings WHERE key = ?1",
                    params![keys::LLM_PROFILES],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap();
        assert!(plain.is_none(), "配置列表必须只存在密文列");
        assert!(enc.is_some_and(|b| !b.is_empty()), "密文不能为空");
        assert_eq!(f.db().read(active_id).unwrap().as_deref(), Some("p1"));
    }

    #[test]
    fn deleting_active_profile_clears_active_row() {
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let profiles = vec![profile("p1", "k1"), profile("p2", "k2")];
        save(&f.db(), &crypto, &profiles, Some("p1"));

        let crypto_for_delete = crypto.clone();
        let remaining = f
            .db()
            .write_tx_ret(move |tx| delete_in_tx(tx, &crypto_for_delete, "p1", adhd_domain::now()))
            .unwrap();
        assert_eq!(remaining.len(), 1);
        assert!(
            f.db().read(active_id).unwrap().is_none(),
            "删除启用项后不得残留 active_id 行"
        );
        let loaded = f.db().read(|c| load_profiles(c, &crypto)).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "p2");
    }

    #[test]
    fn deleting_missing_profile_returns_e002() {
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let err = f
            .db()
            .write_tx_ret(move |tx| delete_in_tx(tx, &crypto, "nope", adhd_domain::now()))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::E002);
    }

    #[test]
    fn corrupt_ciphertext_degrades_to_empty() {
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        // 直接写入一段无法解密的密文
        f.db()
            .write_tx(|tx| {
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, NULL, ?2, ?3)",
                    params![
                        keys::LLM_PROFILES,
                        vec![1u8, 2, 3, 4],
                        crate::codec::fmt_ts(&adhd_domain::now())
                    ],
                )?;
                Ok(())
            })
            .unwrap();
        let loaded = f.db().read(|c| load_profiles(c, &crypto)).unwrap();
        assert!(loaded.is_empty(), "解密失败必须降级为空列表");
    }

    #[test]
    fn dangling_active_is_cleared_on_save_without_error() {
        // 场景：密文损坏 → 读取为空列表，但 llm.active_id 行仍指向旧配置。
        // 之后用户重新添加一套配置必须成功，且悬空的 active_id 被清掉，
        // 否则「重新添加恒 E001」会让配置永久无法恢复（R2-003）。
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let now = crate::codec::fmt_ts(&adhd_domain::now());
        f.db()
            .write_tx(move |tx| {
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, NULL, ?2, ?3)",
                    params![keys::LLM_PROFILES, vec![9u8, 9, 9], now],
                )?;
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, ?2, NULL, ?3)",
                    params![keys::LLM_ACTIVE_ID, "dangling-id", now],
                )?;
                Ok(())
            })
            .unwrap();

        let loaded = f.db().read(|c| load_profiles(c, &crypto)).unwrap();
        assert!(loaded.is_empty(), "前提：密文损坏按空列表降级");
        // 悬空 active 仍在库中
        assert_eq!(
            f.db().read(active_id).unwrap().as_deref(),
            Some("dangling-id"),
            "前提：读取侧未物理清理"
        );

        // 重新添加一套配置：沿用读取到的悬空 active（复刻 routes::llm::save 的旧逻辑）
        save(
            &f.db(),
            &crypto,
            &[profile("p-new", "k-new")],
            Some("dangling-id"),
        );

        let loaded = f.db().read(|c| load_profiles(c, &crypto)).unwrap();
        assert_eq!(loaded.len(), 1, "新增配置必须保存成功");
        assert_eq!(loaded[0].id, "p-new");
        assert!(
            f.db().read(active_id).unwrap().is_none(),
            "悬空 active_id 必须被自动清空，而不是让保存报错"
        );
    }

    #[test]
    fn round_counter_accumulates_and_resets_across_days() {
        let f = crate::test_support::fixture();
        let now = adhd_domain::now();
        let first = f
            .db()
            .write_tx_ret(move |tx| increment_rounds_in_tx(tx, "2026-11-30", now))
            .unwrap();
        assert_eq!(first, 1);
        let second = f
            .db()
            .write_tx_ret(move |tx| increment_rounds_in_tx(tx, "2026-11-30", now))
            .unwrap();
        assert_eq!(second, 2, "同日累加");
        assert_eq!(f.db().read(|c| rounds_today(c, "2026-11-30")).unwrap(), 2);
        assert_eq!(
            f.db().read(|c| rounds_today(c, "2026-12-01")).unwrap(),
            0,
            "跨日读取返回 0"
        );
        let next_day = f
            .db()
            .write_tx_ret(move |tx| increment_rounds_in_tx(tx, "2026-12-01", now))
            .unwrap();
        assert_eq!(next_day, 1, "跨日归零后加一");
    }

    #[test]
    fn rejects_ninth_profile_and_validation_errors() {
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let mut many = Vec::new();
        for i in 0..9 {
            many.push(profile(&format!("p{i}"), "k"));
        }
        let crypto_for_ninth = crypto.clone();
        let err = f
            .db()
            .write_tx(move |tx| save_in_tx(tx, &crypto_for_ninth, &many, None, adhd_domain::now()))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::E001);

        let bad = LlmProfile {
            api_key: String::new(),
            ..profile("p1", "k")
        };
        let err = f
            .db()
            .write_tx(move |tx| save_in_tx(tx, &crypto, &[bad], None, adhd_domain::now()))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::E001);
    }

    #[test]
    fn saving_without_active_deletes_the_row_and_stays_recoverable() {
        // 停用（active = None）必须物理删除该行；之后再次启用要能正常写回。
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let p = profile("p1", "k1");
        save(&f.db(), &crypto, std::slice::from_ref(&p), Some("p1"));
        assert_eq!(f.db().read(active_id).unwrap().as_deref(), Some("p1"));

        save(&f.db(), &crypto, std::slice::from_ref(&p), None);
        assert!(
            f.db().read(active_id).unwrap().is_none(),
            "停用时必须 DELETE 而不是写入空串"
        );

        save(&f.db(), &crypto, std::slice::from_ref(&p), Some("p1"));
        assert_eq!(
            f.db().read(active_id).unwrap().as_deref(),
            Some("p1"),
            "重新启用必须写回"
        );
    }

    #[test]
    fn corrupt_ciphertext_roundtrip_is_not_recoverable_but_save_overwrites() {
        // 解密失败按空列表降级是既有行为；这里锁定「再次保存能覆盖坏密文」。
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        f.db()
            .write_tx(|tx| {
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, NULL, ?2, ?3)",
                    params![keys::LLM_PROFILES, vec![0xdeu8, 0xad], crate::codec::fmt_ts(&adhd_domain::now())],
                )?;
                Ok(())
            })
            .unwrap();

        let p = profile("p1", "k1");
        save(&f.db(), &crypto, std::slice::from_ref(&p), Some("p1"));
        let loaded = f.db().read(|c| load_profiles(c, &crypto)).unwrap();
        assert_eq!(loaded, vec![p], "坏密文必须被新配置整体覆盖");
    }

    #[test]
    fn delete_non_active_profile_keeps_active() {
        // 删除非启用项不能误清启用项（与 delete_in_tx 的 next_active 过滤一致）。
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let profiles = vec![profile("p1", "k1"), profile("p2", "k2")];
        save(&f.db(), &crypto, &profiles, Some("p1"));

        let crypto_for_delete = crypto.clone();
        let remaining = f
            .db()
            .write_tx_ret(move |tx| delete_in_tx(tx, &crypto_for_delete, "p2", adhd_domain::now()))
            .unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "p1");
        assert_eq!(
            f.db().read(active_id).unwrap().as_deref(),
            Some("p1"),
            "删除非启用项不得改动启用项"
        );
    }

    #[test]
    fn rounds_survive_reopen_and_ignore_garbage_values() {
        // 计数以明文存 KV：读回时不能被历史脏值（非数字）带崩。
        let f = crate::test_support::fixture();
        let now = adhd_domain::now();
        f.db()
            .write_tx_ret(move |tx| increment_rounds_in_tx(tx, "2026-11-30", now))
            .unwrap();
        f.db()
            .write_tx(|tx| {
                tx.execute(
                    "UPDATE settings SET value_plain = 'not-a-number' WHERE key = ?1",
                    params![keys::PLAN_CHAT_ROUNDS],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            f.db().read(|c| rounds_today(c, "2026-11-30")).unwrap(),
            0,
            "脏计数必须按 0 处理，而不是报错"
        );

        // 下一次累加从 0 起算，而不是 panic。
        let now = adhd_domain::now();
        let next = f
            .db()
            .write_tx_ret(move |tx| increment_rounds_in_tx(tx, "2026-11-30", now))
            .unwrap();
        assert_eq!(next, 1);
    }

    #[test]
    fn aad_binds_the_key_name() {
        // 同一个加密器、不同 key 名的 AAD 不能互解：配置密文不得与草稿互换。
        let f = crate::test_support::fixture();
        let crypto = f.crypto();
        let cipher = crypto
            .encrypt_str("[]", &aad("settings", "value_enc", keys::LLM_PROFILES))
            .unwrap();
        assert!(crypto
            .decrypt_str_lossy(&cipher, &aad("settings", "value_enc", keys::LLM_ACTIVE_ID))
            .is_none());
    }
}

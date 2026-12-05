//! 字段级加密：AES-256-GCM + OS Keychain 主密钥。
//!
//! 设计要点（技术方案 3.3.2 / 4.1 / 4.2）：
//! - L3 敏感字段（`raw_input_enc` / `note_enc` / `settings.value_enc` /
//!   `ai_cache.response_enc`）一律以密文 BLOB 落盘。
//! - 密文格式：`[12B nonce][ciphertext||16B tag]`，每次加密随机 nonce，绝不复用。
//! - 主密钥 32 字节，首次启动生成后以十六进制写入 OS Keychain（`keyring` crate），
//!   **不落盘、不写日志**；日志只允许出现密钥指纹（sha256 前 8 位 hex）。
//! - AAD 绑定 `(table, column, row-id)`，防止密文在不同字段/行之间被调换。
//! - 钥匙串不可用时进程内降级到临时密钥（只用于本次运行，重启即失），并暴露
//!   `recovery` 恢复路径：不可解密则丢弃敏感字段并重建，不阻塞应用启动。

use aes_gcm::aead::{AeadInPlace, KeyInit, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Key, Nonce};
use sha2::{Digest, Sha256};
use std::sync::Arc;

use crate::error::StoreError;

/// 主密钥长度（AES-256）。
pub const KEY_LEN: usize = 32;
/// GCM nonce 长度。
pub const NONCE_LEN: usize = 12;
/// GCM 认证标签长度。
pub const TAG_LEN: usize = 16;

const KEYRING_SERVICE: &str = "com.adhdrescue.db-master-key";
const KEYRING_USER: &str = "master-key-v1";

/// 密钥来源，用于诊断与恢复策略（不暴露密钥本体）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// 从 OS Keychain 读取成功。
    Keychain,
    /// 首次运行生成并写入 Keychain。
    KeychainCreated,
    /// Keychain 不可用，使用进程内临时密钥（本次运行结束后失效）。
    Ephemeral,
}

/// 注入点，便于测试替换真实钥匙串。
pub trait KeyStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, StoreError>;
    fn store(&self, secret: &str) -> Result<(), StoreError>;
    fn delete(&self) -> Result<(), StoreError>;
}

/// 真实实现：macOS Keychain / Windows Credential Manager（经 `keyring` crate）。
pub struct KeychainKeyStore;

impl KeyStore for KeychainKeyStore {
    fn load(&self) -> Result<Option<String>, StoreError> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|e| StoreError::Keychain(format!("open entry: {e}")))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(StoreError::Keychain(format!("get password: {e}"))),
        }
    }

    fn store(&self, secret: &str) -> Result<(), StoreError> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|e| StoreError::Keychain(format!("open entry: {e}")))?;
        entry
            .set_password(secret)
            .map_err(|e| StoreError::Keychain(format!("set password: {e}")))
    }

    fn delete(&self) -> Result<(), StoreError> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|e| StoreError::Keychain(format!("open entry: {e}")))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(StoreError::Keychain(format!("delete credential: {e}"))),
        }
    }
}

/// 字段加密器。克隆成本极低（内部 `Arc`），可跨线程共享。
#[derive(Clone)]
pub struct Crypto {
    cipher: Arc<Aes256Gcm>,
    source: KeySource,
    /// 密钥指纹（sha256 前 8 位 hex），仅用于日志/审计。
    fingerprint: String,
}

impl std::fmt::Debug for Crypto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Crypto")
            .field("key_fingerprint", &self.fingerprint)
            .field("source", &self.source)
            .finish()
    }
}

impl Crypto {
    /// 从 OS Keychain 载入主密钥；不存在则生成并写入。
    /// Keychain 不可用时退回进程内临时密钥（`KeySource::Ephemeral`），不阻塞调用方。
    pub fn from_keychain() -> Self {
        Self::with_store(&KeychainKeyStore)
    }

    /// 指定 KeyStore 的构造（测试注入）。
    pub fn with_store(store: &dyn KeyStore) -> Self {
        match Self::try_from_store(store) {
            Ok(c) => c,
            Err(err) => {
                tracing::warn!(
                    target: "adhd_store::crypto",
                    error = %err,
                    "keychain unavailable; falling back to ephemeral key"
                );
                let key = Aes256Gcm::generate_key(OsRng);
                Self::from_key_slice(key.as_slice(), KeySource::Ephemeral)
            }
        }
    }

    /// 严格模式：Keychain 失败直接返回错误（供需要强保证的调用方）。
    pub fn try_from_keychain() -> Result<Self, StoreError> {
        Self::try_from_store(&KeychainKeyStore)
    }

    /// 用显式 32 字节密钥构造（测试 / 恢复路径）。
    pub fn from_key_bytes(key: &[u8; KEY_LEN]) -> Self {
        Self::from_key_slice(key, KeySource::Keychain)
    }

    fn try_from_store(store: &dyn KeyStore) -> Result<Self, StoreError> {
        if let Some(secret) = store.load()? {
            let key = decode_key(&secret)?;
            return Ok(Self::from_key_slice(&key, KeySource::Keychain));
        }
        let key = Aes256Gcm::generate_key(OsRng);
        store.store(&encode_key(key.as_slice()))?;
        Ok(Self::from_key_slice(
            key.as_slice(),
            KeySource::KeychainCreated,
        ))
    }

    fn from_key_slice(key: &[u8], source: KeySource) -> Self {
        let digest = Sha256::digest(key);
        Self {
            cipher: Arc::new(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key))),
            source,
            fingerprint: hex8(&digest),
        }
    }

    /// 密钥来源。
    pub fn source(&self) -> KeySource {
        self.source
    }

    /// 是否是临时密钥（意味着已有密文无法解密）。
    pub fn is_ephemeral(&self) -> bool {
        self.source == KeySource::Ephemeral
    }

    /// 密钥指纹（sha256 前 8 位 hex），用于日志与审计，不可反推密钥。
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// 加密明文，`aad` 必须与 `decrypt` 时完全一致。
    pub fn encrypt(&self, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, StoreError> {
        // 临时密钥只在当前进程有效。拒绝用它生成会写入持久库的密文，
        // 避免调用方得到“保存成功”但重启后必然无法解密的数据。
        if self.is_ephemeral() {
            return Err(StoreError::Crypto(
                "temporary key cannot persist encrypted data".into(),
            ));
        }
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let mut buf = plaintext.to_vec();
        self.cipher
            .encrypt_in_place(&nonce, aad, &mut buf)
            .map_err(|_| StoreError::Crypto("encrypt failed".into()))?;
        let mut out = Vec::with_capacity(NONCE_LEN + buf.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&buf);
        Ok(out)
    }

    /// 解密。密文短于 nonce+tag 或认证失败一律 E005。
    pub fn decrypt(&self, ciphertext: &[u8], aad: &[u8]) -> Result<Vec<u8>, StoreError> {
        if ciphertext.len() < NONCE_LEN + TAG_LEN {
            return Err(StoreError::Crypto(format!(
                "ciphertext too short: len={}",
                ciphertext.len()
            )));
        }
        let (nonce_bytes, rest) = ciphertext.split_at(NONCE_LEN);
        let nonce = Nonce::from_slice(nonce_bytes);
        let mut buf = rest.to_vec();
        self.cipher
            .decrypt_in_place(nonce, aad, &mut buf)
            .map_err(|_| StoreError::Crypto("decrypt failed (bad key or corrupted)".into()))?;
        Ok(buf)
    }

    /// 加密文本字段，返回 BLOB。
    pub fn encrypt_str(&self, plaintext: &str, aad: &[u8]) -> Result<Vec<u8>, StoreError> {
        self.encrypt(plaintext.as_bytes(), aad)
    }

    /// 解密文本字段（UTF-8 校验失败视为数据损坏）。
    pub fn decrypt_str(&self, ciphertext: &[u8], aad: &[u8]) -> Result<String, StoreError> {
        let bytes = self.decrypt(ciphertext, aad)?;
        String::from_utf8(bytes).map_err(|_| StoreError::Crypto("plaintext is not utf-8".into()))
    }

    /// 尽力解密：失败返回 `None` 而不中断流程（用于历史数据恢复）。
    pub fn decrypt_str_lossy(&self, ciphertext: &[u8], aad: &[u8]) -> Option<String> {
        self.decrypt_str(ciphertext, aad).ok()
    }
}

/// 恢复策略：当密文无法解密（主密钥丢失/轮换）时，清除敏感字段但保留非敏感结构。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryPolicy {
    /// 是否把无法解密的字段置为 NULL（保留行本身）。
    pub null_unreadable_fields: bool,
    /// 是否重建主密钥（旧密文永久失效）。
    pub rotate_key: bool,
}

impl Default for RecoveryPolicy {
    fn default() -> Self {
        Self {
            null_unreadable_fields: true,
            rotate_key: false,
        }
    }
}

impl RecoveryPolicy {
    /// 生成新的主密钥并覆盖 Keychain；返回新 Crypto。用于「用户重置」场景。
    pub fn rotate(store: &dyn KeyStore) -> Result<Crypto, StoreError> {
        let key = Aes256Gcm::generate_key(OsRng);
        store.store(&encode_key(key.as_slice()))?;
        let mut bytes = [0u8; KEY_LEN];
        bytes.copy_from_slice(key.as_slice());
        Ok(Crypto::from_key_bytes(&bytes))
    }
}

/// 恢复函数：主密钥丢失时丢弃敏感字段并重建，不阻塞启动。
///
/// 行为：
/// 1. 现有 `Crypto` 无法解密任何密文时，调用方可直接切换到新密钥；
/// 2. 本函数把 `raw_input_enc` / `note_enc` / `settings.value_enc` 中
///    「无法解密」的行字段置 NULL（数据不可恢复，但应用仍可用），并清空 `ai_cache`；
/// 3. 返回受影响的字段计数，供调用方记录审计事件（不含内容）。
///
/// 四条语句必须**全成或全不成**：中途失败留下「一部分字段清空、一部分还是
/// 解不开的密文」，会让下一次启动的判定依据自相矛盾。
pub fn recover_sensitive_fields(conn: &rusqlite::Connection) -> Result<RecoveryReport, StoreError> {
    let tx = conn.unchecked_transaction()?;
    let mut report = RecoveryReport::default();
    // 敏感字段一律清空——调用本函数的前提是主密钥已不可用。
    report.tasks_raw_input = tx.execute(
        "UPDATE tasks SET raw_input_enc = NULL WHERE raw_input_enc IS NOT NULL",
        [],
    )? as u64;
    report.evidence_notes = tx.execute(
        "UPDATE evidence SET note_enc = NULL WHERE note_enc IS NOT NULL",
        [],
    )? as u64;
    report.settings_secrets = tx.execute(
        "UPDATE settings SET value_enc = NULL WHERE value_enc IS NOT NULL",
        [],
    )? as u64;
    report.ai_cache_entries = tx.execute("DELETE FROM ai_cache", [])? as u64;
    tx.commit()?;
    Ok(report)
}

/// 恢复结果计数（不含任何明文）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub tasks_raw_input: u64,
    pub evidence_notes: u64,
    pub settings_secrets: u64,
    pub ai_cache_entries: u64,
}

impl RecoveryReport {
    pub fn total(&self) -> u64 {
        self.tasks_raw_input + self.evidence_notes + self.settings_secrets + self.ai_cache_entries
    }
}

fn encode_key(key: &[u8]) -> String {
    // 无外部 base64 依赖：使用十六进制编码存入钥匙串。
    let mut s = String::with_capacity(key.len() * 2);
    for b in key {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn decode_key(secret: &str) -> Result<Vec<u8>, StoreError> {
    let trimmed = secret.trim();
    if trimmed.len() != KEY_LEN * 2 {
        return Err(StoreError::Keychain(format!(
            "unexpected key length: {}",
            trimmed.len()
        )));
    }
    let mut out = Vec::with_capacity(KEY_LEN);
    for i in (0..trimmed.len()).step_by(2) {
        let byte = u8::from_str_radix(&trimmed[i..i + 2], 16)
            .map_err(|e| StoreError::Keychain(format!("bad key hex: {e}")))?;
        out.push(byte);
    }
    Ok(out)
}

fn hex8(bytes: &[u8]) -> String {
    bytes.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// 构造 AAD 的统一入口，避免各仓储手写字符串。
pub fn aad(table: &str, column: &str, row_id: &str) -> Vec<u8> {
    format!("{table}.{column}@{row_id}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryStore {
        secret: Mutex<Option<String>>,
    }

    impl KeyStore for MemoryStore {
        fn load(&self) -> Result<Option<String>, StoreError> {
            Ok(self.secret.lock().unwrap().clone())
        }
        fn store(&self, secret: &str) -> Result<(), StoreError> {
            *self.secret.lock().unwrap() = Some(secret.to_string());
            Ok(())
        }
        fn delete(&self) -> Result<(), StoreError> {
            *self.secret.lock().unwrap() = None;
            Ok(())
        }
    }

    struct FailingStore;

    impl KeyStore for FailingStore {
        fn load(&self) -> Result<Option<String>, StoreError> {
            Err(StoreError::Keychain("test failure".into()))
        }

        fn store(&self, _secret: &str) -> Result<(), StoreError> {
            Err(StoreError::Keychain("test failure".into()))
        }

        fn delete(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    fn crypto_with(store: &MemoryStore) -> Crypto {
        Crypto::try_from_store(store).expect("memory store 不应失败")
    }

    #[test]
    fn ephemeral_key_rejects_persistent_encryption() {
        let c = Crypto::with_store(&FailingStore);
        assert!(c.is_ephemeral());

        let err = c
            .encrypt(b"sensitive text", b"settings.value_enc@test")
            .expect_err("临时密钥不得生成可持久化密文");
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E005);
        assert!(!err.to_string().contains("sensitive text"));

        let err = c
            .encrypt_str("sensitive text", b"settings.value_enc@test")
            .expect_err("encrypt_str 也必须继承临时密钥保护");
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E005);
        assert!(!err.to_string().contains("sensitive text"));
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let store = MemoryStore::default();
        let c = crypto_with(&store);
        let aad = aad("tasks", "raw_input_enc", "abc");
        let ct = c.encrypt_str("我今天焦虑得不行", &aad).unwrap();
        assert_ne!(&ct, "我今天焦虑得不行".as_bytes(), "落盘必须是密文");
        let pt = c.decrypt_str(&ct, &aad).unwrap();
        assert_eq!(pt, "我今天焦虑得不行");
    }

    #[test]
    fn key_persists_across_instances() {
        let store = MemoryStore::default();
        let c1 = crypto_with(&store);
        let aad = aad("evidence", "note_enc", "e1");
        let ct = c1.encrypt_str("只写了三行", &aad).unwrap();
        let c2 = crypto_with(&store);
        assert_eq!(c2.decrypt_str(&ct, &aad).unwrap(), "只写了三行");
        assert_eq!(c1.fingerprint(), c2.fingerprint());
    }

    #[test]
    fn aad_binding_rejects_cross_field_swap() {
        let store = MemoryStore::default();
        let c = crypto_with(&store);
        let ct = c
            .encrypt_str("secret", &aad("tasks", "raw_input_enc", "a"))
            .unwrap();
        let err = c
            .decrypt_str(&ct, &aad("tasks", "raw_input_enc", "b"))
            .expect_err("换行号必须失败");
        assert!(matches!(err, StoreError::Crypto(_)));
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let store = MemoryStore::default();
        let c = crypto_with(&store);
        let aad = aad("settings", "value_enc", "k");
        let mut ct = c.encrypt_str("token", &aad).unwrap();
        let last = ct.len() - 1;
        ct[last] ^= 0xff;
        assert!(c.decrypt_str(&ct, &aad).is_err());
    }

    #[test]
    fn random_nonce_produces_distinct_ciphertexts() {
        let store = MemoryStore::default();
        let c = crypto_with(&store);
        let aad = aad("evidence", "note_enc", "x");
        let a = c.encrypt_str("same", &aad).unwrap();
        let b = c.encrypt_str("same", &aad).unwrap();
        assert_ne!(a, b, "同一明文两次加密必须产生不同密文");
    }

    #[test]
    fn short_ciphertext_is_rejected() {
        let store = MemoryStore::default();
        let c = crypto_with(&store);
        assert!(c.decrypt(&[0u8; 10], b"x").is_err());
    }

    #[test]
    fn lost_key_yields_crypto_error_not_panic() {
        let store = MemoryStore::default();
        let c1 = crypto_with(&store);
        let aad = aad("tasks", "raw_input_enc", "t");
        let ct = c1.encrypt_str("原文", &aad).unwrap();
        // 模拟密钥丢失：清空并生成新密钥。
        store.delete().unwrap();
        let c2 = crypto_with(&store);
        let err = c2.decrypt_str(&ct, &aad).expect_err("新密钥不能解旧密文");
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E005);
        assert!(c2.decrypt_str_lossy(&ct, &aad).is_none());
    }

    #[test]
    fn key_fingerprint_is_stable_and_short() {
        let store = MemoryStore::default();
        let c = crypto_with(&store);
        assert_eq!(c.fingerprint().len(), 8, "指纹只取 sha256 前 4 字节");
        let c2 = crypto_with(&store);
        assert_eq!(c.fingerprint(), c2.fingerprint());
    }

    #[test]
    fn recovery_nulls_sensitive_columns() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::migrate::apply(&conn).unwrap();
        conn.execute(
            "INSERT INTO tasks (id,title,raw_input_enc,status,source,locale,created_at,updated_at)
             VALUES ('t1','写周报',x'00','captured','manual','zh-CN','2026-11-29T00:00:00Z','2026-11-29T00:00:00Z')",
            [],
        )
        .unwrap();
        let report = recover_sensitive_fields(&conn).unwrap();
        assert_eq!(report.tasks_raw_input, 1);
        let left: Option<Vec<u8>> = conn
            .query_row("SELECT raw_input_enc FROM tasks WHERE id = 't1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(left.is_none(), "恢复后敏感字段必须为空");
        let title: String = conn
            .query_row("SELECT title FROM tasks WHERE id = 't1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "写周报", "非敏感字段必须保留");
    }
}

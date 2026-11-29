//! adhd-store：SQLite 持久层。
//!
//! 架构（技术方案 3.3.2）：
//! - **单写 actor**：所有写操作经 `std::sync::mpsc` 串行化到唯一写连接，消除 `SQLITE_BUSY`；
//! - **读连接池**：2 条只读连接，WAL 下与写并发；
//! - **字段级加密**：`raw_input_enc` / `note_enc` / `settings.value_enc` / `ai_cache.response_enc`
//!   以 AES-256-GCM 落盘，主密钥在 OS Keychain；
//! - **仓储层**：全部 SQL 参数化、显式字段、列表 LIMIT ≤200。

pub mod actor;
pub mod codec;
pub mod crypto;
pub mod error;
pub mod migrate;
pub mod repo;

#[cfg(test)]
pub mod test_support;

pub use actor::DbClient;
pub use error::StoreError;

/// 默认数据库文件名（相对于 app data dir）。
pub const DB_FILE: &str = "adhd.db";

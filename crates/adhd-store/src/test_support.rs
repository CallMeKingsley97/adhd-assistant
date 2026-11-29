//! 测试夹具：独立内存库 + 固定密钥。
//!
//! 每个测试使用唯一的共享缓存内存 URI，彼此隔离；迁移在建库时一次应用。
//! 密钥固定为 `[7u8; 32]`，避免测试触碰真实 OS Keychain。

#![cfg(test)]

use crate::actor::{open_connection, DbClient};
use crate::crypto::{Crypto, KEY_LEN};
use crate::migrate;

/// 单个测试的数据库与加密器。
pub struct Fixture {
    db: DbClient,
    crypto: Crypto,
}

impl Fixture {
    /// 数据库句柄（克隆廉价）。
    pub fn db(&self) -> DbClient {
        self.db.clone()
    }

    /// 固定密钥加密器（克隆廉价）。
    pub fn crypto(&self) -> Crypto {
        self.crypto.clone()
    }
}

/// 建一个全新的隔离内存库。
pub fn fixture() -> Fixture {
    let name = uuid::Uuid::now_v7().simple();
    let path = format!("file:adhd_test_{name}?mode=memory&cache=shared");
    let writer = open_connection(&path, false).expect("open in-memory writer");
    migrate::apply(&writer).expect("apply migrations");
    let db = DbClient::start(writer, &path).expect("start DbClient");
    let crypto = Crypto::from_key_bytes(&[7u8; KEY_LEN]);
    Fixture { db, crypto }
}

//! 版本化迁移：以 `schema_migrations` 记录已应用版本，启动时顺序补齐未应用迁移。
//!
//! 约束（技术方案 3.3.2 / sql-standard S5-S6）：
//! - 每个迁移在**单个事务**内执行，DDL 失败整体回滚并返回 E004；
//! - 重复执行幂等：已记录版本的迁移不会再次执行；
//! - 迁移 SQL 内禁止 `BEGIN/COMMIT/VACUUM`（VACUUM 在 `purge` 中单独执行）；
//! - 迁移失败不回写 `schema_migrations`，可在修复后重试。

use adhd_domain::Timestamp;
use rusqlite::{Connection, OptionalExtension};

use crate::error::StoreError;

/// 迁移定义。
pub struct Migration {
    /// 单调递增版本号，写入 `schema_migrations.version`。
    pub version: u32,
    /// 迁移 SQL（可含多条语句）。
    pub sql: &'static str,
}

/// 全部迁移，按版本升序。
pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    sql: include_str!("../migrations/0001_init.sql"),
}];

/// 最新版本号。
pub fn latest_version() -> u32 {
    MIGRATIONS.iter().map(|m| m.version).max().unwrap_or(0)
}

/// 建表语句是否已存在（避免在空库上访问不存在的表）。
fn has_migrations_table(conn: &Connection) -> Result<bool, StoreError> {
    let count: i64 = conn.query_row(
        "SELECT count(1) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
        [],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// 当前已应用的最高版本（空库返回 0）。
pub fn current_version(conn: &Connection) -> Result<u32, StoreError> {
    if !has_migrations_table(conn)? {
        return Ok(0);
    }
    let version: Option<u32> = conn
        .query_row("SELECT max(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .optional()?
        .flatten();
    Ok(version.unwrap_or(0))
}

/// 应用所有未执行迁移。幂等。
pub fn apply(conn: &Connection) -> Result<MigrationReport, StoreError> {
    apply_all(conn, MIGRATIONS)
}

/// 指定迁移集合的应用入口（测试注入失败迁移用）。
pub fn apply_all(conn: &Connection, migrations: &[Migration]) -> Result<MigrationReport, StoreError> {
    let mut report = MigrationReport::default();
    let applied = applied_versions(conn)?;

    for m in migrations {
        if applied.contains(&m.version) {
            report.skipped += 1;
            continue;
        }
        run_one(conn, m)?;
        report.applied.push(m.version);
    }
    report.version_after = current_version(conn)?;
    Ok(report)
}

fn applied_versions(conn: &Connection) -> Result<Vec<u32>, StoreError> {
    if !has_migrations_table(conn)? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare("SELECT version FROM schema_migrations")?;
    let rows = stmt.query_map([], |row| row.get::<_, u32>(0))?;
    let mut out = Vec::new();
    for v in rows {
        out.push(v?);
    }
    Ok(out)
}

fn run_one(conn: &Connection, m: &Migration) -> Result<(), StoreError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(m.sql)?;
    // 0001 自建 schema_migrations；后续迁移沿用同一张表。
    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
        rusqlite::params![m.version, now_rfc3339()],
    )?;
    tx.commit()?;
    tracing::info!(
        target: "adhd_store::migrate",
        version = m.version,
        "migration applied"
    );
    Ok(())
}

/// 迁移执行结果摘要。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// 本次实际应用的版本。
    pub applied: Vec<u32>,
    /// 已存在被跳过的数量。
    pub skipped: usize,
    /// 完成后库内版本。
    pub version_after: u32,
}

fn now_rfc3339() -> String {
    format_rfc3339(&chrono::Utc::now())
}

pub(crate) fn format_rfc3339(ts: &Timestamp) -> String {
    ts.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn
    }

    const TABLE_COUNT_SQL: &str = "SELECT count(1) FROM sqlite_master \
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%'";

    #[test]
    fn migrates_empty_database_and_is_idempotent() {
        let conn = mem();
        assert_eq!(current_version(&conn).unwrap(), 0);

        let first = apply(&conn).unwrap();
        assert_eq!(first.applied, vec![1]);
        assert_eq!(first.version_after, 1);

        let tables: i64 = conn.query_row(TABLE_COUNT_SQL, [], |r| r.get(0)).unwrap();
        // 13 张业务表 + schema_migrations。
        assert_eq!(tables, 14, "DDL 必须建出 13 张表 + schema_migrations");

        let second = apply(&conn).unwrap();
        assert!(second.applied.is_empty(), "重复执行不得再次应用");
        assert_eq!(second.skipped, 1);
        assert_eq!(second.version_after, 1);

        let rows: i64 = conn
            .query_row("SELECT count(1) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "schema_migrations 只应有一条记录");
    }

    #[test]
    fn all_declared_tables_exist() {
        let conn = mem();
        apply(&conn).unwrap();
        for table in [
            "tasks",
            "steps",
            "sessions",
            "blocker_events",
            "evidence",
            "day_plans",
            "plan_items",
            "consents",
            "settings",
            "ai_cache",
            "ai_usage",
            "crisis_events",
            "telemetry_queue",
        ] {
            let exists: i64 = conn
                .query_row(
                    "SELECT count(1) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "缺少表 {table}");
        }
    }

    #[test]
    fn failed_migration_rolls_back_entirely() {
        let conn = mem();
        apply(&conn).unwrap();

        // 版本 2 的第一条语句合法、第二条非法：整体必须回滚。
        static BAD: Migration = Migration {
            version: 2,
            sql: "CREATE TABLE probe_ok (id INTEGER PRIMARY KEY);\n\
                  CREATE TABLE probe_bad (id INTEGER PRIMARY KEY, oops INTEGER CHECK(oops IN (1,2);",
        };
        let err = apply_all(&conn, std::slice::from_ref(&BAD)).expect_err("非法 DDL 必须失败");
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E004);

        let probe: i64 = conn
            .query_row(
                "SELECT count(1) FROM sqlite_master WHERE type='table' AND name='probe_ok'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(probe, 0, "失败迁移的前半段必须被回滚");
        assert_eq!(current_version(&conn).unwrap(), 1, "不得记录失败的版本");
    }

    #[test]
    fn migration_version_records_timestamp() {
        let conn = mem();
        apply(&conn).unwrap();
        let applied_at: String = conn
            .query_row(
                "SELECT applied_at FROM schema_migrations WHERE version = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(applied_at.ends_with('Z'), "时间必须是 RFC3339 UTC");
        assert!(applied_at.contains('T'));
    }

    #[test]
    fn applies_onto_existing_database() {
        let conn = mem();
        conn.execute_batch("CREATE TABLE legacy_note (id TEXT PRIMARY KEY);")
            .unwrap();
        let report = apply(&conn).unwrap();
        assert_eq!(report.applied, vec![1]);
        // 旧表不受影响。
        let exists: i64 = conn
            .query_row(
                "SELECT count(1) FROM sqlite_master WHERE name='legacy_note'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 1);
    }
}
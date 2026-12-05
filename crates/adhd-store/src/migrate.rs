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
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("../migrations/0001_init.sql"),
    },
    Migration {
        version: 2,
        sql: include_str!("../migrations/0002_session_paused_at.sql"),
    },
    Migration {
        version: 3,
        sql: include_str!("../migrations/0003_session_checkpoint.sql"),
    },
    Migration {
        version: 4,
        sql: include_str!("../migrations/0004_checkpoint_segment.sql"),
    },
];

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
        assert_eq!(first.applied, MIGRATIONS.iter().map(|migration| migration.version).collect::<Vec<_>>());
        assert_eq!(first.version_after, latest_version());

        let tables: i64 = conn.query_row(TABLE_COUNT_SQL, [], |r| r.get(0)).unwrap();
        // 13 张业务表 + schema_migrations。
        assert_eq!(tables, 14, "DDL 必须建出 13 张表 + schema_migrations");

        let second = apply(&conn).unwrap();
        assert!(second.applied.is_empty(), "重复执行不得再次应用");
        assert_eq!(second.skipped, MIGRATIONS.len());
        assert_eq!(second.version_after, latest_version());

        let rows: i64 = conn
            .query_row("SELECT count(1) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows as usize, MIGRATIONS.len(), "每项迁移只应有一条记录");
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

        // 下一版本的第一条语句合法、第二条非法：整体必须回滚。
        let bad = Migration {
            version: latest_version() + 1,
            sql: "CREATE TABLE probe_ok (id INTEGER PRIMARY KEY);\n\
                  CREATE TABLE probe_bad (id INTEGER PRIMARY KEY, oops INTEGER CHECK(oops IN (1,2);",
        };
        let err = apply_all(&conn, std::slice::from_ref(&bad)).expect_err("非法 DDL 必须失败");
        assert_eq!(err.code(), adhd_domain::error::ErrorCode::E004);

        let probe: i64 = conn
            .query_row(
                "SELECT count(1) FROM sqlite_master WHERE type='table' AND name='probe_ok'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(probe, 0, "失败迁移的前半段必须被回滚");
        assert_eq!(current_version(&conn).unwrap(), latest_version(), "不得记录失败的版本");
        let failed_versions: i64 = conn.query_row(
            "SELECT count(1) FROM schema_migrations WHERE version = ?1",
            [bad.version], |row| row.get(0),
        ).unwrap();
        assert_eq!(failed_versions, 0, "失败迁移不能被标记为已应用");
    }

    #[test]
    fn migration_version_records_timestamp() {
        let conn = mem();
        apply(&conn).unwrap();
        let applied_at: String = conn
            .query_row(
                "SELECT applied_at FROM schema_migrations WHERE version = ?1",
                [latest_version()],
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
        assert_eq!(report.applied, MIGRATIONS.iter().map(|migration| migration.version).collect::<Vec<_>>());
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

    #[test]
    fn upgrades_legacy_paused_session_and_remains_idempotent_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy-paused.sqlite");
        let conn = Connection::open(&path).unwrap();
        apply_all(&conn, &MIGRATIONS[..1]).unwrap();
        let task = adhd_domain::ids::TaskId::new().to_string();
        let session = adhd_domain::ids::SessionId::new().to_string();
        conn.execute(
            "INSERT INTO tasks (id, title, status, created_at, updated_at)
             VALUES (?1, '读论文', 'active', '2026-12-04T08:00:00Z', '2026-12-04T08:00:00Z')",
            [&task],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, task_id, planned_sec, started_at, actual_sec, state, created_at, updated_at)
             VALUES (?1, ?2, 600, '2026-12-04T08:20:00Z', 900, 'paused', '2026-12-04T08:00:00Z', '2026-12-04T08:25:00Z')",
            rusqlite::params![session, task],
        ).unwrap();
        let report = apply(&conn).unwrap();
        assert_eq!(report.applied, MIGRATIONS[1..].iter().map(|migration| migration.version).collect::<Vec<_>>());
        let legacy: (String, i64, Option<String>) = conn.query_row(
            "SELECT state, actual_sec, paused_at FROM sessions WHERE id = ?1",
            [&session], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).unwrap();
        assert_eq!(legacy, ("paused".into(), 900, None), "迁移不能猜测历史暂停锚或改账本秒数");
        drop(conn);

        let reopened = Connection::open(&path).unwrap();
        let repeated = apply(&reopened).unwrap();
        assert!(repeated.applied.is_empty());
        assert_eq!(repeated.skipped, MIGRATIONS.len());
        assert_eq!(repeated.version_after, latest_version());
        let anchors: i64 = reopened.query_row(
            "SELECT count(1) FROM pragma_table_info('sessions') WHERE name = 'paused_at'",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(anchors, 1, "重复迁移不得重复添加列");
    }

    #[test]
    fn checkpoint_migration_preserves_legacy_running_data_and_is_idempotent_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy-checkpoint.sqlite");
        let conn = Connection::open(&path).unwrap();
        apply_all(&conn, &MIGRATIONS[..2]).unwrap();
        conn.execute(
            "INSERT INTO tasks (id, title, status, created_at, updated_at)
             VALUES ('task', '读论文', 'active', '2026-12-04T08:00:00Z', '2026-12-04T08:00:00Z')", [],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, task_id, planned_sec, started_at, actual_sec, state, created_at, updated_at)
             VALUES ('session', 'task', 600, '2026-12-04T08:20:00Z', 300, 'running',
                     '2026-12-04T08:00:00Z', '2026-12-04T08:25:00Z')", [],
        ).unwrap();
        assert_eq!(apply(&conn).unwrap().applied, MIGRATIONS[2..].iter().map(|migration| migration.version).collect::<Vec<_>>());
        let row: (String, i64, Option<i64>, Option<String>) = conn.query_row(
            "SELECT state, actual_sec, checkpoint_sec, checkpoint_at FROM sessions WHERE id = 'session'", [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ).unwrap();
        assert_eq!(row, ("running".into(), 300, None, None), "迁移不得猜测旧运行检查点");
        drop(conn);
        let reopened = Connection::open(&path).unwrap();
        let report = apply(&reopened).unwrap();
        assert!(report.applied.is_empty());
        let columns: i64 = reopened.query_row(
            "SELECT count(1) FROM pragma_table_info('sessions') WHERE name IN ('checkpoint_sec', 'checkpoint_at')",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(columns, 2);
    }

    #[test]
    fn checkpoint_migration_failure_rolls_back_first_column_and_version() {
        let conn = mem();
        apply_all(&conn, &MIGRATIONS[..2]).unwrap();
        // 第二列故意冲突，验证 0003 的第一条 ALTER 也会回滚。
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN checkpoint_at TEXT;").unwrap();
        assert!(apply(&conn).is_err());
        let columns: i64 = conn.query_row(
            "SELECT count(1) FROM pragma_table_info('sessions') WHERE name = 'checkpoint_sec'",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(columns, 0);
        assert_eq!(current_version(&conn).unwrap(), 2);
    }

    #[test]
    fn checkpoint_owner_migration_preserves_legacy_pairs_and_failure_does_not_record_version() {
        let conn = mem();
        apply_all(&conn, &MIGRATIONS[..3]).unwrap();
        conn.execute_batch("INSERT INTO tasks (id, title, status, created_at, updated_at)
            VALUES ('task', '旧配对', 'active', '2026-12-04T08:00:00Z', '2026-12-04T08:00:00Z');
            INSERT INTO sessions (id, task_id, planned_sec, started_at, actual_sec, state, created_at, updated_at,
                checkpoint_sec, checkpoint_at)
            VALUES ('session', 'task', 600, '2026-12-04T08:00:00Z', 300, 'running',
                '2026-12-04T08:00:00Z', '2026-12-04T08:00:00Z', 310, '2026-12-04T08:00:10Z');").unwrap();
        assert_eq!(apply(&conn).unwrap().applied, vec![4]);
        let pair: (u32, String, Option<String>) = conn.query_row(
            "SELECT checkpoint_sec, checkpoint_at, checkpoint_started_at FROM sessions", [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).unwrap();
        assert_eq!(pair, (310, "2026-12-04T08:00:10Z".into(), None), "不猜测或回填旧 owner");
        assert!(apply(&conn).unwrap().applied.is_empty());

        let broken = mem();
        apply_all(&broken, &MIGRATIONS[..3]).unwrap();
        broken.execute_batch("ALTER TABLE sessions ADD COLUMN checkpoint_started_at TEXT;").unwrap();
        assert_eq!(apply(&broken).unwrap_err().code(), adhd_domain::error::ErrorCode::E004);
        assert_eq!(current_version(&broken).unwrap(), 3);
        let recorded: i64 = broken.query_row("SELECT count(1) FROM schema_migrations WHERE version = 4", [], |row| row.get(0)).unwrap();
        assert_eq!(recorded, 0);
    }
}

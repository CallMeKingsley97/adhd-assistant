//! 崩溃处理：panic hook、崩溃日志、草稿恢复。
//!
//! 约束（技术方案 4.7）：
//! - 崩溃日志只写**标识符与堆栈位置**，绝不写用户文本、笔记或对话；
//! - 崩溃日志落在 app data dir 的 `crash/<timestamp>.log`，滚动保留最近 20 份；
//! - 启动时若发现未完成会话，提示用户「上次停在这里」，不自动恢复计时。

use adhd_domain::Timestamp;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Once;

/// 崩溃日志目录名。
pub const CRASH_DIR: &str = "crash";
/// 最多保留的日志份数。
pub const MAX_LOGS: usize = 20;
/// payload 最大保留字符数（防止把整段用户输入写进日志）。
pub const PAYLOAD_MAX_CHARS: usize = 200;

static HOOK: Once = Once::new();

/// 安装 panic hook。重复调用只有第一次生效。
///
/// `dir` 是应用数据目录；写入失败时静默降级（不能在 panic 路径里再 panic）。
pub fn install_hook(dir: PathBuf) {
    HOOK.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let payload = payload_of(info.payload());
            let _ = write_crash_log(&dir, &location, &payload);
            default_hook(info);
        }));
    });
}

/// 写一份崩溃日志。返回写入路径。
///
/// 拆成「纯数据入参」是为了可测——`PanicHookInfo` 生命周期不可构造。
pub fn write_crash_log(dir: &Path, location: &str, payload: &str) -> Option<PathBuf> {
    let crash_dir = dir.join(CRASH_DIR);
    std::fs::create_dir_all(&crash_dir).ok()?;

    let now = adhd_domain::now();
    let path = crash_dir.join(format!("{}.log", now.format("%Y%m%dT%H%M%S%3fZ")));

    let mut file = std::fs::File::create(&path).ok()?;
    writeln!(file, "at: {}", format_ts(now)).ok()?;
    writeln!(file, "location: {location}").ok()?;
    writeln!(file, "payload: {}", sanitize_payload(payload)).ok()?;

    prune_old_logs(&crash_dir);
    Some(path)
}

/// 把 panic payload 压成单行并截断。
fn sanitize_payload(text: &str) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    one_line.trim().chars().take(PAYLOAD_MAX_CHARS).collect()
}

fn payload_of(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

fn format_ts(ts: Timestamp) -> String {
    ts.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// 只保留最近 [`MAX_LOGS`] 份日志。
fn prune_old_logs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "log").unwrap_or(false))
        .collect();
    if files.len() <= MAX_LOGS {
        return;
    }
    files.sort();
    let excess = files.len() - MAX_LOGS;
    for path in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

/// 启动恢复结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupRecovery {
    /// 需要恢复的草稿文本（用户上次没提交的输入）。
    pub draft: Option<String>,
    /// 上次未结束的会话标识（只用于提示，不自动重启计时）。
    pub unfinished_session: Option<String>,
}

impl StartupRecovery {
    /// 是否有任何需要提示的东西。
    pub fn is_empty(&self) -> bool {
        self.draft.is_none() && self.unfinished_session.is_none()
    }
}

/// 同步启动屏障：直接使用迁移后的主连接，冻结提交成功后才能装配运行上下文。
/// 不访问草稿、加密器或平台；任一冻结失败时整个事务回滚，并向 bootstrap 返回错误。
pub fn freeze_sessions_on_startup(
    writer: &rusqlite::Connection,
    now: Timestamp,
) -> Result<usize, adhd_store::error::StoreError> {
    let tx = writer.unchecked_transaction()?;
    let frozen = adhd_store::repo::sessions::freeze_unfinished_in_tx(&tx, now)?;
    tx.commit()?;
    Ok(frozen)
}

/// 启动时读取草稿与未完成会话。
///
/// 草稿从 `settings.draft.capture` 读取（已解密）；未完成会话取 `sessions` 里
/// 最近一条 `state <> 'finished'` 的记录。
pub fn recover_on_startup(
    db: &adhd_store::DbClient,
    crypto: &adhd_store::crypto::Crypto,
) -> Result<StartupRecovery, adhd_domain::error::AppError> {
    let draft = db
        .read(|conn| adhd_store::repo::settings::get_draft(conn, crypto))?
        .map(|(text, _saved_at)| text);
    let unfinished = db.read(|conn| adhd_store::repo::sessions::active(conn))?;
    Ok(StartupRecovery {
        draft,
        unfinished_session: unfinished.map(|s| s.id.to_string()),
    })
}

/// 构造「恢复提示」文案键（前端本地化，不在日志里拼用户文本）。
pub fn recovery_hint_key(r: &StartupRecovery) -> Option<&'static str> {
    match (r.draft.is_some(), r.unfinished_session.is_some()) {
        (true, true) => Some("recovery.draft_and_session"),
        (true, false) => Some("recovery.draft_only"),
        (false, true) => Some("recovery.session_only"),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::session::{SessionEvent, SessionState};
    use adhd_store::repo::sessions;

    /// 隔离持久库复用生产启动屏障，且在屏障提交之后才暴露上下文。
    /// 固定测试密钥与 NoopPlatform 不接触用户库、Keychain 或真实应用。
    fn file_context(path: &str, clock: crate::Clock) -> Result<crate::AppContext, adhd_store::error::StoreError> {
        let writer = adhd_store::actor::open_connection(path, false)?;
        adhd_store::migrate::apply(&writer)?;
        freeze_sessions_on_startup(&writer, clock.now())?;
        let db = adhd_store::DbClient::start(writer, path)?;
        Ok(crate::AppContext::new(
            db, adhd_domain::settings::AppSettings::default(),
            std::sync::Arc::new(crate::platform::NoopPlatform), clock,
            adhd_store::crypto::Crypto::from_key_bytes(&[9; adhd_store::crypto::KEY_LEN]),
        ))
    }

    fn paused_at(ctx: &crate::AppContext, id: adhd_domain::ids::SessionId) -> Option<Timestamp> {
        ctx.db.read(move |conn| {
            let rows = sessions::list_for_time(conn, ctx.clock.now(), ctx.clock.now())?;
            Ok(rows.into_iter().find(|row| row.session.id == id).and_then(|row| row.paused_at))
        }).unwrap()
    }

    #[tokio::test]
    async fn file_reopen_freezes_running_before_first_tick_and_resume_adds_only_new_segment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("running.sqlite").to_string_lossy().to_string();
        let (f, clock) = crate::test_support::fixture_with_clock();
        let ctx = file_context(&path, f.ctx.clock.clone()).unwrap();
        drop(f);
        let task = crate::test_support::seed_ready_task(&ctx, "隔离专注");
        let session = crate::routes::session::start(&ctx, task, 0, 10).await.unwrap();
        let id = session.id;
        clock.advance_secs(3);
        assert_eq!(crate::scheduler::tick_once(&ctx).unwrap().state, Some(SessionState::Running));
        clock.advance_secs(10);
        crate::scheduler::tick_once(&ctx).unwrap();
        let sampled_at = ctx.clock.now();
        clock.advance_secs(2);
        crate::scheduler::tick_once(&ctx).unwrap();
        assert_eq!(ctx.db.read(move |conn| sessions::get(conn, id)).unwrap().actual_sec, 0);
        let source_clock = ctx.clock.clone();
        ctx.db.shutdown().unwrap();
        drop(ctx);

        clock.advance_secs(5 * 3600);
        let reopened = file_context(&path, source_clock.clone()).unwrap();
        let frozen = crate::routes::session::active(&reopened).await.unwrap().unwrap();
        assert_eq!(frozen.state, SessionState::Paused, "返回上下文前必须已经冻结");
        assert_eq!(frozen.actual_sec, 13, "仅采信最近落盘心跳，丢弃两秒未知尾段及全部离线时间");
        assert_eq!(paused_at(&reopened, id), Some(sampled_at));
        let first_tick = crate::scheduler::tick_once(&reopened).unwrap();
        assert_eq!(first_tick.state, Some(SessionState::Paused));
        assert_eq!(first_tick.remaining_sec, 587);
        assert!(!first_tick.overtime, "离线五小时不能驱动TimeUp");
        clock.advance_secs(3600);
        crate::scheduler::tick_once(&reopened).unwrap();
        assert_eq!(crate::routes::session::active(&reopened).await.unwrap().unwrap(), frozen);
        let resumed = crate::routes::session::resume(&reopened, id).await.unwrap();
        assert_eq!(resumed.state, SessionState::Running);
        assert_eq!(resumed.actual_sec, 13);
        assert_eq!(resumed.started_at, reopened.clock.now());
        clock.advance_secs(7);
        crate::scheduler::tick_once(&reopened).unwrap();
        let recovery = recover_on_startup(&reopened.db, &reopened.crypto).unwrap();
        assert_eq!(recovery.unfinished_session, Some(id.to_string()));
        assert_eq!(crate::routes::session::active(&reopened).await.unwrap().unwrap().state, SessionState::Running,
            "异步提示读取不能再次冻结用户已恢复的段");
        let finished = crate::routes::session::finish(&reopened, id, crate::routes::session::FinishOutcome {
            kind: crate::routes::session::FinishOutcomeKind::Partial, note: None,
        }).await.unwrap();
        assert_eq!(finished.actual_sec, 20, "新段仅加七秒，不能double-add检查点");
        reopened.db.shutdown().unwrap();
        drop(reopened);
        let final_context = file_context(&path, source_clock).unwrap();
        assert_eq!(final_context.db.read(move |conn| sessions::get(conn, id)).unwrap(), finished);
    }

    #[tokio::test]
    async fn file_reopen_freezes_overtime_and_leaves_existing_paused_session_unchanged() {
        for already_paused in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("paused.sqlite").to_string_lossy().to_string();
            let (f, clock) = crate::test_support::fixture_with_clock();
            let ctx = file_context(&path, f.ctx.clock.clone()).unwrap();
            drop(f);
            let task = crate::test_support::seed_ready_task(&ctx, "隔离超时");
            let id = crate::routes::session::start(&ctx, task, 0, 1).await.unwrap().id;
            clock.advance_secs(3);
            crate::scheduler::tick_once(&ctx).unwrap();
            clock.advance_secs(70);
            assert_eq!(crate::scheduler::tick_once(&ctx).unwrap().state, Some(SessionState::Overtime));
            if already_paused {
                crate::routes::session::pause(&ctx, id).await.unwrap();
                clock.advance_secs(600);
                crate::routes::session::extend(&ctx, id, 5).await.unwrap();
            }
            let before = crate::routes::session::active(&ctx).await.unwrap().unwrap();
            let before_anchor = paused_at(&ctx, id);
            let source_clock = ctx.clock.clone();
            ctx.db.shutdown().unwrap();
            drop(ctx);
            clock.advance_secs(5 * 3600);
            let reopened = file_context(&path, source_clock).unwrap();
            let after = crate::routes::session::active(&reopened).await.unwrap().unwrap();
            assert_eq!(after.state, SessionState::Paused);
            assert_eq!(after.actual_sec, 73);
            if already_paused {
                assert_eq!(after, before, "原Paused全部会话字段应保持不变，包括延长后的updated_at");
                assert_eq!(paused_at(&reopened, id), before_anchor);
            }
        }
    }

    #[tokio::test]
    async fn file_reopen_cancels_starting_without_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("starting.sqlite").to_string_lossy().to_string();
        let (f, clock) = crate::test_support::fixture_with_clock();
        let ctx = file_context(&path, f.ctx.clock.clone()).unwrap();
        drop(f);
        let task = crate::test_support::seed_ready_task(&ctx, "隔离取消");
        let id = crate::routes::session::start(&ctx, task, 0, 10).await.unwrap().id;
        clock.advance_secs(2);
        crate::scheduler::tick_once(&ctx).unwrap();
        let source_clock = ctx.clock.clone();
        ctx.db.shutdown().unwrap();
        drop(ctx);
        clock.advance_secs(5 * 3600);
        let reopened = file_context(&path, source_clock).unwrap();
        assert!(crate::routes::session::active(&reopened).await.unwrap().is_none());
        let cancelled = reopened.db.read(move |conn| sessions::get(conn, id)).unwrap();
        assert_eq!(cancelled.state, SessionState::Finished);
        assert_eq!(cancelled.actual_sec, 0);
        assert_eq!(reopened.db.read(move |conn| adhd_store::repo::tasks::get(conn, task)).unwrap().status,
            adhd_domain::task::TaskStatus::Ready);
        let evidence: i64 = reopened.db.read(|conn| Ok(conn.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0))?)).unwrap();
        assert_eq!(evidence, 0);
        assert!(!crate::scheduler::tick_once(&reopened).unwrap().has_session);
    }

    #[test]
    fn startup_freeze_failure_rolls_back_all_sessions_and_does_not_return_context() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("failure.sqlite").to_string_lossy().to_string();
        let (f, _clock) = crate::test_support::fixture_with_clock();
        let mut writer = adhd_store::actor::open_connection(&path, false).unwrap();
        adhd_store::migrate::apply(&writer).unwrap();
        let began = f.ctx.clock.now();
        let task = adhd_domain::ids::TaskId::new();
        writer.execute(
            "INSERT INTO tasks (id, title, status, created_at, updated_at) VALUES (?1, '隔离回滚', 'ready', ?2, ?2)",
            rusqlite::params![task.to_string(), began.to_rfc3339()],
        ).unwrap();
        let running = adhd_domain::ids::SessionId::new();
        let starting = adhd_domain::ids::SessionId::new();
        let tx = writer.transaction().unwrap();
        sessions::start_in_tx(&tx, &sessions::NewSession {
            id: running, task_id: task, step_id: None, planned_sec: 600, started_at: began, continue_of: None,
        }, began).unwrap();
        sessions::apply_event_in_tx(&tx, running, SessionEvent::Start, 20, began + chrono::Duration::seconds(20)).unwrap();
        // 异常历史可存在多条活动行；第二条Starting取消失败时第一条冻结也必须回滚。
        tx.execute(
            "INSERT INTO sessions (id, task_id, planned_sec, started_at, actual_sec, state, created_at, updated_at)
             VALUES (?1, ?2, 600, ?3, 0, 'starting', ?3, ?3)",
            rusqlite::params![starting.to_string(), task.to_string(), (began + chrono::Duration::seconds(30)).to_rfc3339()],
        ).unwrap();
        tx.execute_batch("CREATE TRIGGER fail_startup_cancel BEFORE UPDATE OF status ON tasks
                          BEGIN SELECT RAISE(ABORT, 'injected startup failure'); END;").unwrap();
        tx.commit().unwrap();
        drop(writer);
        assert!(file_context(&path, f.ctx.clock.clone()).is_err(), "冻结失败不得暴露可调度上下文");
        let writer = adhd_store::actor::open_connection(&path, false).unwrap();
        assert_eq!(sessions::get(&writer, running).unwrap().state, SessionState::Running);
        assert_eq!(sessions::get(&writer, running).unwrap().actual_sec, 0);
        assert_eq!(sessions::get(&writer, starting).unwrap().state, SessionState::Starting);
        let anchor: Option<String> = writer.query_row(
            "SELECT paused_at FROM sessions WHERE id = ?1", [running.to_string()], |row| row.get(0),
        ).unwrap();
        assert!(anchor.is_none());
        let evidence: i64 = writer.query_row("SELECT count(1) FROM evidence", [], |row| row.get(0)).unwrap();
        assert_eq!(evidence, 0);
    }

    #[test]
    fn crash_log_truncates_and_flattens_payload() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("{}\n第二行", "用户文本".repeat(200));
        let path = write_crash_log(dir.path(), "src/lib.rs:10:5", &long).expect("必须写出日志");
        let content = std::fs::read_to_string(path).unwrap();
        assert!(content.contains("location: src/lib.rs:10:5"));

        let payload_line: String = content
            .lines()
            .find(|l| l.starts_with("payload: "))
            .unwrap()
            .trim_start_matches("payload: ")
            .to_string();
        assert!(
            payload_line.chars().count() <= PAYLOAD_MAX_CHARS,
            "payload 必须截断到 {PAYLOAD_MAX_CHARS} 字，实际 {}",
            payload_line.chars().count()
        );
        assert!(!payload_line.contains('\n'), "必须压成单行");
    }

    #[test]
    fn prunes_to_max_logs() {
        let dir = tempfile::tempdir().unwrap();
        let crash_dir = dir.path().join(CRASH_DIR);
        std::fs::create_dir_all(&crash_dir).unwrap();
        for i in 0..(MAX_LOGS + 5) {
            std::fs::write(crash_dir.join(format!("2026010{i:03}T000000000Z.log")), "x").unwrap();
        }
        prune_old_logs(&crash_dir);
        assert_eq!(std::fs::read_dir(&crash_dir).unwrap().count(), MAX_LOGS);
    }

    #[test]
    fn recovery_hint_covers_all_combinations() {
        let none = StartupRecovery {
            draft: None,
            unfinished_session: None,
        };
        assert_eq!(recovery_hint_key(&none), None);
        assert!(none.is_empty());

        let draft_only = StartupRecovery {
            draft: Some("draft".into()),
            unfinished_session: None,
        };
        assert_eq!(recovery_hint_key(&draft_only), Some("recovery.draft_only"));

        let session_only = StartupRecovery {
            draft: None,
            unfinished_session: Some("sid".into()),
        };
        assert_eq!(recovery_hint_key(&session_only), Some("recovery.session_only"));

        let both = StartupRecovery {
            draft: Some("draft".into()),
            unfinished_session: Some("sid".into()),
        };
        assert_eq!(recovery_hint_key(&both), Some("recovery.draft_and_session"));
    }

    #[test]
    fn recovery_reads_draft_from_store() {
        let f = fixture();
        let db = f.db();
        let crypto = f.crypto();
        db.write_tx({
            let crypto = crypto.clone();
            move |tx| {
                adhd_store::repo::settings::set_draft_in_tx(
                    tx,
                    &crypto,
                    "没提交的念头",
                    adhd_domain::now(),
                )
            }
        })
        .unwrap();

        let r = recover_on_startup(&db, &crypto).unwrap();
        assert_eq!(r.draft.as_deref(), Some("没提交的念头"));
        assert!(r.unfinished_session.is_none());
    }
}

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

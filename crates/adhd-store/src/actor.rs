//! 单写 actor：所有写操作经 `std::sync::mpsc` 串行化到唯一写连接；
//! 读操作走独立只读连接池（WAL 允许读写并发）。
//!
//! 设计要点（技术方案 3.3.2）：
//! - 只启动 1 条写连接，避免 SQLite 写锁竞争与 BUSY 重试；
//! - 读连接池 2 条，用 `Mutex<Vec<Connection>>` 复用，不按请求新建连接；
//! - 写线程不持有长事务：每个写命令自带事务边界，默认 5s 预算；
//! - 命令通过闭包携带返回值，写线程按序执行并回传 `Result`。
//!
//! `busy_timeout=5000` 由连接 PRAGMA 设置（SQLite 层等待锁），外层再以
//! `recv_timeout` 兜底防止调用方无限挂起。

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use rusqlite::{Connection, OpenFlags};

use crate::error::StoreError;

/// 事务超时预算（秒）。
pub const TX_TIMEOUT_SECS: u64 = 5;
/// 读取连接池容量。
pub const READ_POOL_SIZE: usize = 2;

/// 事务写任务。
type TxJob = Box<dyn FnOnce(&rusqlite::Transaction<'_>) -> Result<(), StoreError> + Send>;
/// 带回返回值的事务写任务（类型擦除后由调用方 downcast 还原）。
type TxJobRet =
    Box<dyn FnOnce(&rusqlite::Transaction<'_>) -> Result<Box<dyn Any + Send>, StoreError> + Send>;
/// 无事务任务（PRAGMA / VACUUM 等）。
type ExecJob = Box<dyn FnOnce(&Connection) -> Result<(), StoreError> + Send>;

enum WriteCmd {
    Tx {
        job: TxJob,
        reply: Sender<Result<(), StoreError>>,
    },
    TxRet {
        job: TxJobRet,
        reply: Sender<Result<Box<dyn Any + Send>, StoreError>>,
    },
    Exec {
        job: ExecJob,
        reply: Sender<Result<(), StoreError>>,
    },
    Shutdown,
}

/// 数据库句柄。克隆成本低（`Arc`），可跨线程共享。
#[derive(Clone)]
pub struct DbClient {
    write_tx: Sender<WriteCmd>,
    readers: Arc<Mutex<Vec<Connection>>>,
    path: Arc<String>,
    closed: Arc<AtomicBool>,
}

impl std::fmt::Debug for DbClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbClient")
            .field("read_pool", &self.readers.lock().map(|r| r.len()).unwrap_or(0))
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .finish()
    }
}

impl DbClient {
    /// 从已建好的主连接启动写线程，并额外开 `READ_POOL_SIZE` 条只读连接。
    ///
    /// `path` 用于打开读连接，必须与写连接指向同一数据库（内存库用共享缓存 URI）。
    pub fn start(writer: Connection, path: &str) -> Result<Self, StoreError> {
        let (write_tx, write_rx) = mpsc::channel::<WriteCmd>();
        let mut readers = Vec::with_capacity(READ_POOL_SIZE);
        for _ in 0..READ_POOL_SIZE {
            readers.push(open_connection(path, false)?);
        }

        thread::Builder::new()
            .name("adhd-store-writer".into())
            .spawn(move || writer_loop(writer, write_rx))
            .map_err(|e| StoreError::Internal(format!("spawn writer: {e}")))?;

        Ok(Self {
            write_tx,
            readers: Arc::new(Mutex::new(readers)),
            path: Arc::new(path.to_string()),
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 是否已关闭。
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// 在写线程内执行一个带事务的任务。
    ///
    /// `job` 内不要自行 `BEGIN/COMMIT`；事务由本方法包裹，`job` 返回 `Err` 时回滚。
    pub fn write_tx<F>(&self, job: F) -> Result<(), StoreError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), StoreError> + Send + 'static,
    {
        self.write_tx_with_timeout(job, Duration::from_secs(TX_TIMEOUT_SECS))
    }

    /// 指定超时的事务写入。超时返回 E004（可重试）。
    pub fn write_tx_with_timeout<F>(&self, job: F, timeout: Duration) -> Result<(), StoreError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), StoreError> + Send + 'static,
    {
        self.ensure_open()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        self.write_tx
            .send(WriteCmd::Tx {
                job: Box::new(job),
                reply: reply_tx,
            })
            .map_err(|_| StoreError::Internal("writer thread is gone".into()))?;

        match reply_rx.recv_timeout(timeout + Duration::from_secs(1)) {
            Ok(res) => res,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                tracing::error!(
                    target: "adhd_store::actor",
                    timeout_ms = timeout.as_millis() as u64,
                    "write transaction exceeded budget"
                );
                Err(StoreError::Timeout("transaction exceeded 5s budget".into()))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(StoreError::Internal("writer thread disconnected".into()))
            }
        }
    }

    /// 在写线程里执行一条无需事务的语句（PRAGMA / VACUUM 等）。
    pub fn exec<F>(&self, job: F) -> Result<(), StoreError>
    where
        F: FnOnce(&Connection) -> Result<(), StoreError> + Send + 'static,
    {
        self.ensure_open()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        self.write_tx
            .send(WriteCmd::Exec {
                job: Box::new(job),
                reply: reply_tx,
            })
            .map_err(|_| StoreError::Internal("writer thread is gone".into()))?;
        reply_rx
            .recv_timeout(Duration::from_secs(TX_TIMEOUT_SECS + 1))
            .map_err(|_| StoreError::Internal("writer thread disconnected".into()))?
    }

    /// 借出一条读连接执行只读查询。
    pub fn read<F, T>(&self, f: F) -> Result<T, StoreError>
    where
        F: FnOnce(&Connection) -> Result<T, StoreError>,
    {
        let pooled = {
            let mut pool = self
                .readers
                .lock()
                .map_err(|_| StoreError::Internal("read pool poisoned".into()))?;
            pool.pop()
        };
        let conn = match pooled {
            Some(c) => c,
            None => open_connection(&self.path, false)?,
        };
        let out = f(&conn);
        if let Ok(mut pool) = self.readers.lock() {
            if pool.len() < READ_POOL_SIZE {
                pool.push(conn);
            }
        }
        out
    }

    /// 在写线程内执行一个带返回值的事务任务。
    ///
    /// 与 [`DbClient::write_tx`] 相同的提交/回滚语义，额外把闭包返回值带回调用线程。
    /// 用于「写后立即返回实体」的命令（如 `task_update`、`session_finish`），
    /// 避免调用方再开一次读事务（会读到中间态或被别的事务插队）。
    pub fn write_tx_ret<T, F>(&self, job: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<T, StoreError> + Send + 'static,
    {
        self.ensure_open()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        let erased = Box::new(
            move |tx: &rusqlite::Transaction<'_>| -> Result<Box<dyn Any + Send>, StoreError> {
                job(tx).map(|v| Box::new(v) as Box<dyn Any + Send>)
            },
        );
        self.write_tx
            .send(WriteCmd::TxRet {
                job: erased,
                reply: reply_tx,
            })
            .map_err(|_| StoreError::Internal("writer thread is gone".into()))?;

        let boxed = match reply_rx.recv_timeout(Duration::from_secs(TX_TIMEOUT_SECS + 1)) {
            Ok(res) => res?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                tracing::error!(
                    target: "adhd_store::actor",
                    timeout_ms = TX_TIMEOUT_SECS * 1000,
                    "write transaction exceeded budget"
                );
                return Err(StoreError::Timeout("transaction exceeded 5s budget".into()));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(StoreError::Internal("writer thread disconnected".into()));
            }
        };
        boxed
            .downcast::<T>()
            .map(|b| *b)
            .map_err(|_| StoreError::Internal("transaction return type mismatch".into()))
    }

    /// 异步封装：在 blocking 线程池执行事务写。
    pub async fn write_tx_async<F>(&self, job: F) -> Result<(), StoreError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), StoreError> + Send + 'static,
    {
        let client = self.clone();
        tokio::task::spawn_blocking(move || client.write_tx(job))
            .await
            .map_err(|e| StoreError::Internal(format!("blocking task failed: {e}")))?
    }

    /// 异步封装：在 blocking 线程池执行只读查询。
    pub async fn read_async<F, T>(&self, f: F) -> Result<T, StoreError>
    where
        F: FnOnce(&Connection) -> Result<T, StoreError> + Send + 'static,
        T: Send + 'static,
    {
        let client = self.clone();
        tokio::task::spawn_blocking(move || client.read(f))
            .await
            .map_err(|e| StoreError::Internal(format!("blocking task failed: {e}")))?
    }

    /// 优雅关闭：通知写线程退出。
    pub fn shutdown(&self) -> Result<(), StoreError> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let _ = self.write_tx.send(WriteCmd::Shutdown);
        Ok(())
    }

    fn ensure_open(&self) -> Result<(), StoreError> {
        if self.is_closed() {
            return Err(StoreError::Internal("database client is closed".into()));
        }
        Ok(())
    }
}

impl Drop for DbClient {
    fn drop(&mut self) {
        // 仅在最后一个句柄释放时关闭写线程。
        if Arc::strong_count(&self.path) == 1 {
            let _ = self.shutdown();
        }
    }
}

fn writer_loop(mut conn: Connection, rx: Receiver<WriteCmd>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            WriteCmd::Tx { job, reply } => {
                let result = run_in_tx(&mut conn, job);
                let _ = reply.send(result);
            }
            WriteCmd::TxRet { job, reply } => {
                let result = run_in_tx_ret(&mut conn, job);
                let _ = reply.send(result);
            }
            WriteCmd::Exec { job, reply } => {
                let result = job(&conn);
                let _ = reply.send(result);
            }
            WriteCmd::Shutdown => {
                let _ = conn.execute_batch("PRAGMA optimize;");
                break;
            }
        }
    }
}

fn run_in_tx(conn: &mut Connection, job: TxJob) -> Result<(), StoreError> {
    let tx = conn.transaction()?;
    match job(&tx) {
        Ok(()) => tx.commit().map_err(StoreError::from),
        Err(e) => {
            let _ = tx.rollback();
            Err(e)
        }
    }
}

fn run_in_tx_ret(
    conn: &mut Connection,
    job: TxJobRet,
) -> Result<Box<dyn Any + Send>, StoreError> {
    let tx = conn.transaction()?;
    match job(&tx) {
        Ok(v) => {
            tx.commit().map_err(StoreError::from)?;
            Ok(v)
        }
        Err(e) => {
            let _ = tx.rollback();
            Err(e)
        }
    }
}

/// 按路径打开连接。内存库使用共享缓存 URI（`file:...?mode=memory&cache=shared`）。
///
/// 对 crate 外公开是刻意的：上层（`adhd-shell`、`src-tauri`）需要在启动时
/// 先建连接、跑迁移，再把主连接交给 [`DbClient::start`]。
pub fn open_connection(path: &str, read_only: bool) -> Result<Connection, StoreError> {
    let is_uri = path.starts_with("file:");
    let flags = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI
    } else if is_uri {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_CREATE
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    };
    let conn = Connection::open_with_flags(path, flags)?;
    apply_pragmas(&conn)?;
    Ok(conn)
}

/// 所有连接共用的 PRAGMA（技术方案 3.3.2）。
///
/// `journal_mode=WAL` 对内存库是 no-op；`foreign_keys` / `busy_timeout` /
/// `secure_delete` 都是连接级设置，必须每条连接单独设置。
pub(crate) fn apply_pragmas(conn: &Connection) -> Result<(), StoreError> {
    // journal_mode 返回一行结果，必须用 query_row 而不是 execute。
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    tracing::debug!(target: "adhd_store::actor", journal_mode = %mode, "pragmas applied");
    conn.execute_batch(
        "PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA secure_delete = ON;",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn temp_db() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db").to_string_lossy().to_string();
        let conn = open_connection(&path, false).unwrap();
        crate::migrate::apply(&conn).unwrap();
        (dir, path)
    }

    fn start(path: &str) -> DbClient {
        let writer = open_connection(path, false).unwrap();
        crate::migrate::apply(&writer).unwrap();
        DbClient::start(writer, path).unwrap()
    }

    #[test]
    fn sequential_writes_are_serialized() {
        let (_dir, path) = temp_db();
        let db = start(&path);
        for i in 0..50 {
            let id = format!("id-{i}");
            db.write_tx(move |tx| {
                tx.execute(
                    "INSERT INTO tasks (id,title,status,source,locale,created_at,updated_at)
                     VALUES (?1,'串行写','captured','manual','zh-CN','2026-11-29T00:00:00Z','2026-11-29T00:00:00Z')",
                    rusqlite::params![id],
                )?;
                Ok(())
            })
            .unwrap();
        }
        let count: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM tasks", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 50);
    }

    #[test]
    fn concurrent_writers_never_hit_busy() {
        let (_dir, path) = temp_db();
        let db = start(&path);
        let errors = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for t in 0..8 {
            let db = db.clone();
            let errors = errors.clone();
            handles.push(std::thread::spawn(move || {
                for i in 0..20 {
                    let id = format!("t{t}-{i}");
                    if let Err(e) = db.write_tx(move |tx| {
                        tx.execute(
                            "INSERT INTO tasks (id,title,status,source,locale,created_at,updated_at)
                             VALUES (?1,'并发写','captured','manual','zh-CN','2026-11-29T00:00:00Z','2026-11-29T00:00:00Z')",
                            rusqlite::params![id],
                        )?;
                        Ok(())
                    }) {
                        if !matches!(e, StoreError::Timeout(_)) {
                            errors.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(errors.load(Ordering::SeqCst), 0, "并发写不得出现 BUSY/事务错误");
        let count: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM tasks", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 160);
    }

    #[test]
    fn reader_pool_survives_concurrent_reads() {
        let (_dir, path) = temp_db();
        let db = start(&path);
        let mut handles = Vec::new();
        for _ in 0..6 {
            let db = db.clone();
            handles.push(std::thread::spawn(move || {
                for _ in 0..50 {
                    let n: i64 = db
                        .read(|c| Ok(c.query_row("SELECT count(1) FROM tasks", [], |r| r.get(0))?))
                        .unwrap();
                    assert_eq!(n, 0);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn job_error_rolls_back_transaction() {
        let (_dir, path) = temp_db();
        let db = start(&path);
        let res = db.write_tx(|tx| {
            tx.execute(
                "INSERT INTO tasks (id,title,status,source,locale,created_at,updated_at)
                 VALUES ('tx1','应在回滚后消失','captured','manual','zh-CN','2026-11-29T00:00:00Z','2026-11-29T00:00:00Z')",
                [],
            )?;
            Err(StoreError::Invalid("injected failure".into()))
        });
        assert!(res.is_err());
        let count: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM tasks", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 0, "job 返回 Err 时必须回滚");
    }

    #[test]
    fn pragmas_are_connection_scoped() {
        let (_dir, path) = temp_db();
        let conn = open_connection(&path, false).unwrap();
        let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        let sd: i64 = conn.query_row("PRAGMA secure_delete", [], |r| r.get(0)).unwrap();
        let bt: i64 = conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
        let jm: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 1);
        assert_eq!(sd, 1);
        assert_eq!(bt, 5000);
        assert_eq!(jm.to_lowercase(), "wal");
    }

    #[test]
    fn write_after_shutdown_fails_cleanly() {
        let (_dir, path) = temp_db();
        let db = start(&path);
        db.shutdown().unwrap();
        let res = db.write_tx(|_tx| Ok(()));
        assert!(res.is_err(), "关闭后写入必须失败而不是 panic");
    }
}
//! 测试夹具：内存库 + 固定密钥 + 上下文。
//!
//! 复用 `adhd-store::test_support` 的内存库，并额外装配一个 Noop 平台的
//! [`AppContext`]，让命令层测试只需要关心业务行为。

#![cfg(test)]

use std::sync::Arc;

use adhd_domain::ids::TaskId;
use adhd_domain::settings::AppSettings;
use adhd_domain::task::{CaptureSource, TaskStatus};
use adhd_store::actor::{open_connection, DbClient};
use adhd_store::crypto::{Crypto, KEY_LEN};
use adhd_store::migrate;
use adhd_store::repo::tasks::NewTask;

use crate::app_context::AppContext;
use crate::clock::Clock;
use crate::platform::{BarState, NoopPlatform, Platform, PlatformError, WindowLabel};

/// 记录调用的平台：用于验证「设置热键时真的去找平台注册了」这类副作用。
#[derive(Default)]
pub struct RecordingPlatform {
    /// 按调用顺序记录的 `register:<action>:<accel>` / `unregister:<accel>`。
    pub calls: std::sync::Mutex<Vec<String>>,
    /// 为 true 时注册一律返回热键冲突。
    pub fail_registration: std::sync::atomic::AtomicBool,
    /// 第 N 次（从 1 起，含）及之后的注册调用失败；0 表示不启用。
    /// 用来构造「两个热键只成功了一个」的中间态。
    pub fail_from_register: std::sync::atomic::AtomicUsize,
    /// 已发生的注册调用次数。
    pub register_attempts: std::sync::atomic::AtomicUsize,
    /// 模拟「当前有全屏应用在前台」。
    pub fullscreen: std::sync::atomic::AtomicBool,
    /// `set_bar_visible` 收到的最后一次值。
    pub bar_visible: std::sync::atomic::AtomicBool,
    /// 记录通知调用（标题、正文）；测试可注入通知失败。
    pub notifications: std::sync::Mutex<Vec<(String, String)>>,
    pub fail_notification: std::sync::atomic::AtomicBool,
    pub notification_attempts: std::sync::atomic::AtomicUsize,
    /// 暂停通知 future，验证提醒锚在 await 前已推进且不重复准入。
    pub block_notification: std::sync::atomic::AtomicBool,
    pub notification_started: tokio::sync::Notify,
    pub notification_release: tokio::sync::Notify,
}

impl RecordingPlatform {
    /// 按调用顺序读取记录。
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

#[async_trait::async_trait]
impl Platform for RecordingPlatform {
    async fn show_window(&self, _label: WindowLabel) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn hide_window(&self, _label: WindowLabel) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn set_window_height(
        &self,
        _label: WindowLabel,
        _height: f64,
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn set_bar_visible(&self, visible: bool) -> Result<bool, PlatformError> {
        self.bar_visible
            .store(visible, std::sync::atomic::Ordering::SeqCst);
        Ok(visible)
    }
    async fn register_hotkey(&self, accelerator: &str, action: &str) -> Result<(), PlatformError> {
        if self
            .fail_registration
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(PlatformError::HotkeyConflict(accelerator.into()));
        }
        let n = self
            .register_attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let fail_from = self.fail_from_register.load(std::sync::atomic::Ordering::SeqCst);
        if fail_from != 0 && n >= fail_from {
            return Err(PlatformError::HotkeyConflict(accelerator.into()));
        }
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(format!("register:{action}:{accelerator}"));
        }
        Ok(())
    }
    async fn unregister_hotkey(&self, accelerator: &str) -> Result<(), PlatformError> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(format!("unregister:{accelerator}"));
        }
        Ok(())
    }
    async fn notify(&self, title: &str, body: &str) -> Result<(), PlatformError> {
        self.notification_attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.block_notification.load(std::sync::atomic::Ordering::SeqCst) {
            self.notification_started.notify_one();
            self.notification_release.notified().await;
        }
        if self.fail_notification.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PlatformError::Other("injected notification failure".into()));
        }
        if let Ok(mut calls) = self.notifications.lock() {
            calls.push((title.to_string(), body.to_string()));
        }
        Ok(())
    }
    async fn set_autostart(&self, _enabled: bool) -> Result<(), PlatformError> {
        Ok(())
    }
    async fn is_fullscreen_app_active(&self) -> Result<bool, PlatformError> {
        Ok(self.fullscreen.load(std::sync::atomic::Ordering::SeqCst))
    }
    async fn cursor_display_id(&self) -> Result<Option<String>, PlatformError> {
        Ok(None)
    }
    async fn broadcast_bar_state(&self, _state: &BarState) -> Result<(), PlatformError> {
        Ok(())
    }
}

/// 单个测试的上下文。
pub struct Fixture {
    pub ctx: AppContext,
}

impl Fixture {
    /// 数据库句柄。
    pub fn db(&self) -> DbClient {
        self.ctx.db.clone()
    }

    /// 加密器。
    pub fn crypto(&self) -> Crypto {
        self.ctx.crypto.clone()
    }
}

/// 建一个隔离内存库并装配上下文。
pub fn fixture() -> Fixture {
    fixture_with_settings(AppSettings::default())
}

/// 可手动推进的时钟，用于测试状态机随时间演进。
#[derive(Clone)]
pub struct ManualClock {
    inner: Arc<ManualClockInner>,
}

struct ManualClockInner {
    wall_ms: std::sync::atomic::AtomicI64,
    mono_ms: std::sync::atomic::AtomicU64,
}

impl ManualClock {
    fn new() -> Self {
        let base = 1_800_000_000_000u64;
        Self {
            inner: Arc::new(ManualClockInner {
                wall_ms: std::sync::atomic::AtomicI64::new(base as i64),
                mono_ms: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }

    /// 让时钟前进若干秒。
    pub fn advance_secs(&self, secs: u64) {
        self.advance_wall_secs(secs as i64);
        self.advance_monotonic_ms(secs * 1000);
    }

    pub fn advance_wall_secs(&self, secs: i64) {
        self.inner.wall_ms.fetch_add(secs * 1000, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn advance_monotonic_ms(&self, ms: u64) {
        self.inner.mono_ms.fetch_add(ms, std::sync::atomic::Ordering::SeqCst);
    }
}

impl crate::clock::ClockSource for ManualClock {
    fn wall_now(&self) -> adhd_domain::Timestamp {
        chrono::DateTime::from_timestamp_millis(
            self.inner.wall_ms.load(std::sync::atomic::Ordering::SeqCst),
        )
        .expect("valid timestamp")
    }
    fn monotonic_elapsed_ms(&self) -> u64 {
        self.inner.mono_ms.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// 建一个记录平台调用的夹具（热键、悬浮条等副作用可断言）。
pub fn fixture_with_platform() -> (Fixture, Arc<RecordingPlatform>) {
    let name = uuid::Uuid::now_v7().simple();
    let path = format!("file:adhd_shell_test_{name}?mode=memory&cache=shared");
    let writer = open_connection(&path, false).expect("open in-memory writer");
    migrate::apply(&writer).expect("apply migrations");
    let db = DbClient::start(writer, &path).expect("start DbClient");
    let crypto = Crypto::from_key_bytes(&[9u8; KEY_LEN]);
    let platform = Arc::new(RecordingPlatform::default());

    let ctx = AppContext::new(
        db,
        AppSettings::default(),
        platform.clone(),
        Clock::real(),
        crypto,
    );
    (Fixture { ctx }, platform)
}

/// 建一个使用可推进时钟的夹具。时钟与夹具共享同一份时间，调用
/// `ManualClock::advance_secs` 即可模拟「3 秒过去了」。
pub fn fixture_with_clock() -> (Fixture, ManualClock) {
    let manual = ManualClock::new();
    let name = uuid::Uuid::now_v7().simple();
    let path = format!("file:adhd_shell_test_{name}?mode=memory&cache=shared");
    let writer = open_connection(&path, false).expect("open in-memory writer");
    migrate::apply(&writer).expect("apply migrations");
    let db = DbClient::start(writer, &path).expect("start DbClient");
    let crypto = Crypto::from_key_bytes(&[9u8; KEY_LEN]);

    let ctx = AppContext::new(
        db,
        AppSettings::default(),
        Arc::new(NoopPlatform),
        Clock::with_source(Arc::new(manual.clone())),
        crypto,
    );
    (Fixture { ctx }, manual)
}

/// 可推进单调时钟 + 可记录通知的平台夹具。
pub fn fixture_with_clock_and_platform() -> (Fixture, ManualClock, Arc<RecordingPlatform>) {
    let manual = ManualClock::new();
    let name = uuid::Uuid::now_v7().simple();
    let path = format!("file:adhd_shell_test_{name}?mode=memory&cache=shared");
    let writer = open_connection(&path, false).expect("open in-memory writer");
    migrate::apply(&writer).expect("apply migrations");
    let db = DbClient::start(writer, &path).expect("start DbClient");
    let crypto = Crypto::from_key_bytes(&[9u8; KEY_LEN]);
    let platform = Arc::new(RecordingPlatform::default());
    let ctx = AppContext::new(
        db,
        AppSettings::default(),
        platform.clone(),
        Clock::with_source(Arc::new(manual.clone())),
        crypto,
    );
    (Fixture { ctx }, manual, platform)
}

/// 指定初始设置。
pub fn fixture_with_settings(settings: AppSettings) -> Fixture {
    let name = uuid::Uuid::now_v7().simple();
    let path = format!("file:adhd_shell_test_{name}?mode=memory&cache=shared");
    let writer = open_connection(&path, false).expect("open in-memory writer");
    migrate::apply(&writer).expect("apply migrations");
    let db = DbClient::start(writer, &path).expect("start DbClient");
    let crypto = Crypto::from_key_bytes(&[9u8; KEY_LEN]);

    let ctx = AppContext::new(
        db,
        settings,
        Arc::new(NoopPlatform),
        Clock::real(),
        crypto,
    );
    Fixture { ctx }
}

/// 插入一条指定状态的任务，返回其 id。
pub fn seed_task_with_status(
    ctx: &AppContext,
    title: &str,
    status: TaskStatus,
) -> TaskId {
    let id = TaskId::new();
    let now = ctx.clock.now();
    let crypto = ctx.crypto.clone();
    let title = title.to_string();
    ctx.db
        .write_tx(move |tx| {
            let new = NewTask {
                id,
                title: &title,
                raw_input: None,
                status,
                source: CaptureSource::Manual,
                locale: "zh-CN",
                granularity: None,
                est_min: Some(30),
                inference: None,
                created_at: now,
            };
            adhd_store::repo::tasks::insert_in_tx(tx, &crypto, &new)
        })
        .expect("seed task");
    id
}

/// 插入一条 `ready` 任务（不解析、不拆步），返回其 id。
pub fn seed_ready_task(ctx: &AppContext, title: &str) -> TaskId {
    seed_task_with_status(ctx, title, TaskStatus::Ready)
}

/// 固定输出的假聊天运行时：记录调用次数与最近一次请求，供门控测试断言
/// 「未同意/危机时根本没有调用运行时」。
pub struct FakeChatRuntime {
    /// 被调用的次数（成功进入 `plan_chat` 才 +1）。
    pub calls: std::sync::atomic::AtomicUsize,
    /// 最近一次请求的 allowed taskId 数。
    pub last_allowed: std::sync::Mutex<Vec<String>>,
    /// 最近一次请求的 history 条数（验证服务端截断）。
    pub last_history_len: std::sync::atomic::AtomicUsize,
    /// 最近一次请求 history 首条的角色（验证首条为 user）。
    pub last_history_first_role: std::sync::Mutex<Option<adhd_domain::plan_chat::ChatRole>>,
    /// 返回值；`None` 时返回 E015。
    pub reply: std::sync::Mutex<Option<crate::ai_runtime::PlanChatOutcome>>,
}

impl Default for FakeChatRuntime {
    fn default() -> Self {
        Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            last_allowed: std::sync::Mutex::new(Vec::new()),
            last_history_len: std::sync::atomic::AtomicUsize::new(0),
            last_history_first_role: std::sync::Mutex::new(None),
            reply: std::sync::Mutex::new(None),
        }
    }
}

#[async_trait::async_trait]
impl crate::ai_runtime::AiRuntime for FakeChatRuntime {
    fn available(&self) -> bool {
        true
    }

    async fn enhance(
        &self,
        _req: &crate::ai_runtime::EnhanceRequest,
    ) -> Result<crate::ai_runtime::EnhanceOutcome, adhd_domain::error::AppError> {
        Err(adhd_domain::error::AppError::new(
            adhd_domain::error::ErrorCode::E015,
        ))
    }

    async fn plan_chat(
        &self,
        req: &crate::ai_runtime::PlanChatRunRequest,
    ) -> Result<crate::ai_runtime::PlanChatOutcome, adhd_domain::error::AppError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut allowed) = self.last_allowed.lock() {
            *allowed = req.allowed_task_ids.iter().map(|id| id.to_string()).collect();
        }
        self.last_history_len
            .store(req.history.len(), std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut role) = self.last_history_first_role.lock() {
            *role = req.history.first().map(|turn| turn.role);
        }
        if let Ok(reply) = self.reply.lock() {
            if let Some(outcome) = reply.clone() {
                return Ok(outcome);
            }
        }
        Err(adhd_domain::error::AppError::new(
            adhd_domain::error::ErrorCode::E015,
        ))
    }
}

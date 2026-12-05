//! `AppContext`：命令层共享状态。
//!
//! 由 `src-tauri` 在启动时构造一次，注入 Tauri 的 managed state。
//! 单测可自行构造（`db` 用内存库、`platform` 用 `NoopPlatform`）。

use std::future::{poll_fn, Future};
use std::pin::pin;
use std::sync::{atomic::{AtomicU64, Ordering}, Arc, Mutex, RwLock};
use std::task::Poll;

use adhd_domain::settings::AppSettings;
use adhd_domain::session::{Session, SessionState};
use adhd_domain::{ids::SessionId, Timestamp};
use adhd_store::DbClient;

use crate::clock::Clock;
use crate::events::EventBus;
use crate::platform::Platform;

/// 会话读取、提交与进程内计时锚共用此短锁。锁序 SessionOps → DB；不跨 await。
#[derive(Clone, Default)]
pub struct SessionOps {
    inner: Arc<Mutex<SessionTiming>>,
}

#[derive(Clone)]
struct SessionAnchor {
    id: SessionId,
    started_at: Timestamp,
    base_actual_sec: u32,
    mono_start_ms: u64,
}

#[derive(Clone, Default)]
pub(crate) struct SessionTiming {
    anchor: Option<SessionAnchor>,
    needs_recovery: bool,
}

impl SessionOps {
    pub(crate) fn lock(&self) -> Result<std::sync::MutexGuard<'_, SessionTiming>, adhd_domain::error::AppError> {
        let guard = self.inner.lock().map_err(|_| adhd_domain::error::AppError::new(
            adhd_domain::error::ErrorCode::E004,
        ).with_detail("session timing needs restart recovery"))?;
        if guard.needs_recovery {
            return Err(adhd_domain::error::AppError::new(adhd_domain::error::ErrorCode::E004)
                .with_detail("session transaction outcome unknown; restart recovery required"));
        }
        Ok(guard)
    }
}

impl SessionTiming {
    /// 无匹配锚时仅信落盘基数，读取旧会话不能创建锚或补算墙钟差分。
    pub(crate) fn elapsed_sec(&self, session: &Session, mono_now_ms: u64) -> u32 {
        if self.needs_recovery || session.ended_at.is_some()
            || matches!(session.state, SessionState::Paused | SessionState::Finished)
        {
            return session.actual_sec;
        }
        let Some(anchor) = self.anchor.as_ref().filter(|anchor| {
            anchor.id == session.id && anchor.started_at == session.started_at
                && anchor.base_actual_sec == session.actual_sec
        }) else { return session.actual_sec; };
        let seconds = mono_now_ms.saturating_sub(anchor.mono_start_ms) / 1000;
        anchor.base_actual_sec.saturating_add(seconds.min(u64::from(u32::MAX)) as u32)
    }

    pub(crate) fn register(&mut self, session: &Session, mono_start_ms: u64) {
        self.anchor = Some(SessionAnchor {
            id: session.id, started_at: session.started_at,
            base_actual_sec: session.actual_sec, mono_start_ms,
        });
    }

    pub(crate) fn clear(&mut self, id: SessionId) {
        if self.anchor.as_ref().is_some_and(|anchor| anchor.id == id) {
            self.anchor = None;
        }
    }

    /// recv_timeout 不代表 writer 已回滚；未知提交结果后禁止继续推进直到重启冻结。
    pub(crate) fn committed<T>(&mut self, result: Result<T, adhd_store::error::StoreError>)
        -> Result<T, adhd_store::error::StoreError>
    {
        if matches!(&result, Err(adhd_store::error::StoreError::Timeout(_))) {
            self.needs_recovery = true;
        }
        result
    }
}

/// 克隆上下文共享的云端授权代际；递增后旧请求不能继续发送或回填结果。
#[derive(Clone, Default)]
pub struct AiAuthorization {
    epoch: Arc<AtomicU64>,
    admission: Arc<Mutex<()>>,
}

impl AiAuthorization {
    pub fn current(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub fn invalidate(&self) -> u64 {
        let _guard = self.admission.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn is_current(&self, epoch: u64) -> bool {
        self.current() == epoch
    }

    /// 每次同步 poll 与撤回共享准入锁；不持锁跨 await。
    /// 只有实际首 poll 才算准入，用量记录随后在锁外执行，避免数据库锁顺序。
    pub(crate) async fn poll_authorized<F: Future>(
        &self,
        epoch: u64,
        future: F,
        admitted: &mut bool,
        mut on_first_poll: impl FnMut(),
    ) -> Result<F::Output, adhd_domain::error::AppError> {
        let mut future = pin!(future);
        poll_fn(|cx| {
            let (result, first_poll) = {
                let _guard = self.admission.lock().unwrap_or_else(|e| e.into_inner());
                if !self.is_current(epoch) {
                    return Poll::Ready(Err(adhd_domain::error::AppError::new(
                        adhd_domain::error::ErrorCode::E010,
                    )));
                }
                let first_poll = !*admitted;
                *admitted = true;
                (future.as_mut().poll(cx), first_poll)
            };
            if first_poll {
                on_first_poll();
            }
            result.map(Ok)
        }).await
    }
}

/// 设置缓存：读多写少，`RwLock` 足够。
///
/// 写路径统一走 [`SettingsCache::replace`]，调用方负责同步落库并广播
/// `settings://changed`——缓存本身不做 IO。
#[derive(Clone)]
pub struct SettingsCache {
    inner: Arc<RwLock<AppSettings>>,
}

/// 休息提醒的进程内单调锚。锚只在功能启用期间存在，跨进程不恢复。
#[derive(Clone, Default)]
pub struct BreakReminderState {
    anchor_ms: Arc<Mutex<Option<u64>>>,
}

impl BreakReminderState {
    fn new(enabled: bool, now_ms: u64) -> Self {
        Self { anchor_ms: Arc::new(Mutex::new(enabled.then_some(now_ms))) }
    }

    /// 到达阈值时原子地推进锚并返回 true。调用者不得持锁跨 await。
    fn due(&self, enabled: impl FnOnce() -> bool, now_ms: u64, period_ms: u64) -> bool {
        let Ok(mut anchor) = self.anchor_ms.lock() else {
            return false;
        };
        if !enabled() {
            *anchor = None;
            return false;
        }
        let Some(started) = *anchor else {
            *anchor = Some(now_ms);
            return false;
        };
        if now_ms.saturating_sub(started) < period_ms {
            return false;
        }
        // 先推进锚，再由调用者 await 平台通知；成功或失败都只算一次。
        *anchor = Some(now_ms);
        true
    }

    /// 开关发布与提醒准入共享锁，同一 tick 内 off/on 也会从开启时刻重建锚。
    fn replace_settings(&self, cache: &SettingsCache, next: AppSettings, now_ms: u64) {
        let mut anchor = self.anchor_ms.lock().unwrap_or_else(|error| error.into_inner());
        let previous = cache.snapshot();
        if previous.notifications_enabled != next.notifications_enabled
            || previous.break_reminder_enabled != next.break_reminder_enabled
        {
            *anchor = (next.notifications_enabled && next.break_reminder_enabled).then_some(now_ms);
        }
        cache.replace(next);
    }
}

impl SettingsCache {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            inner: Arc::new(RwLock::new(settings)),
        }
    }

    /// 读一份快照（克隆，避免持锁跨 await）。
    pub fn snapshot(&self) -> AppSettings {
        self.inner
            .read()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// 整体替换（设置已落库之后调用）。
    pub fn replace(&self, next: AppSettings) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = next;
        }
    }

    /// 只读某字段。
    pub fn map<T>(&self, f: impl FnOnce(&AppSettings) -> T) -> T {
        let snapshot = self.snapshot();
        f(&snapshot)
    }
}

/// AI 运行时槽位：可重建的 `Option<Arc<dyn AiRuntime>>`。
///
/// 配置变更（保存/删除/启用）后由 [`AppContext::rebuild_ai`] 整体替换；
/// 读路径拿克隆，不持锁跨 await。
#[derive(Clone, Default)]
pub struct AiSlot {
    inner: Arc<RwLock<Option<Arc<dyn crate::ai_runtime::AiRuntime>>>>,
}

impl AiSlot {
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前运行时。
    pub fn get(&self) -> Option<Arc<dyn crate::ai_runtime::AiRuntime>> {
        self.inner.read().ok().and_then(|g| g.clone())
    }

    /// 替换运行时。
    pub fn set(&self, ai: Option<Arc<dyn crate::ai_runtime::AiRuntime>>) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = ai;
        }
    }
}

impl std::fmt::Debug for AiSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiSlot")
            .field("configured", &self.get().is_some())
            .finish()
    }
}

/// AI 运行时工厂：每次 `build` 从 KV 重读配置（无状态）。
pub trait AiRuntimeFactory: Send + Sync {
    /// 依据当前上下文构建运行时；配置不可用时返回 `None`（规则模式）。
    fn build(&self, ctx: &AppContext) -> Option<Arc<dyn crate::ai_runtime::AiRuntime>>;
}

/// 应用上下文。
#[derive(Clone)]
pub struct AppContext {
    /// SQLite actor 句柄。
    pub db: DbClient,
    /// 设置缓存。
    pub settings: SettingsCache,
    /// 事件总线。
    pub bus: EventBus,
    /// 平台能力。
    pub platform: Arc<dyn Platform>,
    /// 时钟。
    pub clock: Clock,
    /// 字段加密器（写敏感列用）。
    pub crypto: adhd_store::crypto::Crypto,
    /// AI 增强运行时。`None` = 未配置 Provider（规则模式，完全可用）。
    pub ai: AiSlot,
    /// 运行时工厂：配置变更后据此重建。
    pub ai_factory: Arc<RwLock<Option<Arc<dyn AiRuntimeFactory>>>>,
    pub ai_authorization: AiAuthorization,
    /// 共享的久坐提醒锚，所有 AppContext clone 共用。
    pub break_reminder: BreakReminderState,
    /// 所有 clone 共用的活动会话计时事实与操作临界区。
    pub session_ops: SessionOps,
}

impl AppContext {
    /// 装配上下文。
    pub fn new(
        db: DbClient,
        settings: AppSettings,
        platform: Arc<dyn Platform>,
        clock: Clock,
        crypto: adhd_store::crypto::Crypto,
    ) -> Self {
        let break_reminder = BreakReminderState::new(
            settings.notifications_enabled && settings.break_reminder_enabled,
            clock.elapsed_ms(),
        );
        Self {
            db,
            settings: SettingsCache::new(settings),
            bus: EventBus::new(),
            platform,
            clock,
            crypto,
            ai: AiSlot::new(),
            ai_factory: Arc::new(RwLock::new(None)),
            ai_authorization: AiAuthorization::default(),
            break_reminder,
            session_ops: SessionOps::default(),
        }
    }

    /// 注入 AI 增强运行时（未调用时保持规则模式）。
    pub fn with_ai(self, ai: std::sync::Arc<dyn crate::ai_runtime::AiRuntime>) -> Self {
        self.ai.set(Some(ai));
        self
    }

    /// 注入运行时工厂（启动时调用一次）。
    pub fn with_ai_factory(self, factory: Arc<dyn AiRuntimeFactory>) -> Self {
        if let Ok(mut guard) = self.ai_factory.write() {
            *guard = Some(factory);
        }
        self
    }

    /// 当前 AI 运行时。
    pub fn ai_now(&self) -> Option<Arc<dyn crate::ai_runtime::AiRuntime>> {
        self.ai.get()
    }

    /// 直接替换运行时（测试与工厂内部使用）。
    pub fn set_ai(&self, ai: Option<Arc<dyn crate::ai_runtime::AiRuntime>>) {
        self.ai.set(ai);
    }

    pub fn ai_authorization(&self) -> AiAuthorization {
        self.ai_authorization.clone()
    }

    pub fn ai_authorization_epoch(&self) -> u64 {
        self.ai_authorization.current()
    }

    pub fn invalidate_ai_requests(&self) -> u64 {
        self.ai_authorization.invalidate()
    }

    /// 发布已落盘设置，并同步重置变化的久坐提醒开关周期。
    pub fn replace_settings(&self, next: AppSettings) {
        self.break_reminder.replace_settings(&self.settings, next, self.clock.elapsed_ms());
    }

    /// 读取当前双开关并原子领取本轮提醒，避免旧设置快照重新启用已关闭周期。
    pub fn break_reminder_due(&self, period_ms: u64) -> bool {
        self.break_reminder.due(|| {
            let settings = self.settings_now();
            settings.notifications_enabled && settings.break_reminder_enabled
        }, self.clock.elapsed_ms(), period_ms)
    }

    /// 用工厂重建运行时；构建成功（Some）才替换槽位，返回是否已可用。
    ///
    /// 失败/无配置 → 槽位置为 `None`（保持规则模式），而不是保留旧运行时：
    /// 用户删掉启用项后必须立即停用。
    pub fn rebuild_ai(&self) -> bool {
        let factory = self
            .ai_factory
            .read()
            .ok()
            .and_then(|guard| guard.clone());
        let next = factory.and_then(|f| f.build(self));
        let available = next.is_some();
        self.ai.set(next);
        available
    }

    /// 当前设置快照。
    pub fn settings_now(&self) -> AppSettings {
        self.settings.snapshot()
    }

    /// 今天的本地日期。
    pub fn today(&self) -> adhd_domain::Date {
        self.clock.today()
    }

    /// 今天的**本地时区**日期，AI 配额与「今日轮次」一律用它。
    ///
    /// [`Self::today`] 是 UTC 日期：UTC+8 用户要等到早上 8 点才翻篇，且本地
    /// 00:00–08:00 重启时 `ai_usage` 的查询日与写入日不一致，可反复刷新额度。
    pub fn today_local(&self) -> adhd_domain::Date {
        self.clock.today_local()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::NoopPlatform;
    use crate::test_support::fixture;

    #[test]
    fn settings_cache_roundtrip() {
        let mut s = AppSettings::default();
        s.notifications_enabled = true;
        let cache = SettingsCache::new(s.clone());
        assert!(cache.snapshot().notifications_enabled);

        let mut next = s;
        next.notifications_enabled = false;
        cache.replace(next);
        assert!(!cache.snapshot().notifications_enabled);
    }

    #[tokio::test]
    async fn timed_out_session_write_blocks_progress_even_if_writer_commits_late() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = crate::test_support::seed_ready_task(&f.ctx, "超时隔离");
        let session = crate::routes::session::start(&f.ctx, task, 0, 10).await.unwrap();
        clock.advance_secs(3);
        crate::scheduler::tick_once(&f.ctx).unwrap();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let now = f.ctx.clock.now();
        let mut timing = f.ctx.session_ops.lock().unwrap();
        let result = f.ctx.db.write_tx_with_timeout(move |tx| {
            release_rx.recv().unwrap();
            adhd_store::repo::sessions::apply_event_in_tx(
                tx, session.id, adhd_domain::session::SessionEvent::Pause, 3, now,
            ).map(|_| ())
        }, std::time::Duration::ZERO);
        assert!(matches!(timing.committed(result), Err(adhd_store::error::StoreError::Timeout(_))));
        drop(timing);
        clock.advance_secs(60);
        let mut events = f.ctx.bus.subscribe();
        assert_eq!(crate::scheduler::tick_once(&f.ctx).unwrap_err().code, adhd_domain::error::ErrorCode::E004);
        assert_eq!(crate::routes::session::resume(&f.ctx.clone(), session.id).await.unwrap_err().code,
            adhd_domain::error::ErrorCode::E004);
        assert!(events.try_recv().is_err(), "未知提交结果后不得广播旧计时或再采样");
        release_tx.send(()).unwrap();
        f.ctx.db.exec(|_| Ok(())).unwrap();
        let stored = f.ctx.db.read(move |conn| adhd_store::repo::sessions::get(conn, session.id)).unwrap();
        assert_eq!(stored.state, SessionState::Paused, "超时并不意味着回滚");
        assert_eq!(stored.actual_sec, 3);
        assert!(f.ctx.session_ops.lock().is_err(), "迟到提交后仍须重启冻结");
    }

    #[test]
    fn context_exposes_today_and_settings() {
        let f = fixture();
        let ctx = AppContext::new(
            f.db(),
            AppSettings::default(),
            Arc::new(NoopPlatform),
            Clock::real(),
            f.crypto(),
        );
        assert_eq!(ctx.today(), ctx.clock.now().date_naive());
        assert_eq!(ctx.today_local(), ctx.clock.now().with_timezone(&chrono::Local).date_naive());
        assert!(!ctx.settings_now().notifications_enabled, "通知默认关闭");
        assert!(ctx.ai_now().is_none(), "未注入时规则模式");
    }

    #[test]
    fn ai_slot_can_be_rebuilt_from_factory() {
        use crate::ai_runtime::{AiRuntime, EnhanceOutcome, EnhanceRequest};
        use adhd_domain::error::{AppError, ErrorCode};

        struct NoopRuntime;
        #[async_trait::async_trait]
        impl AiRuntime for NoopRuntime {
            fn available(&self) -> bool {
                true
            }
            async fn enhance(&self, _req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError> {
                Err(AppError::new(ErrorCode::E015))
            }
        }

        struct Factory {
            configured: std::sync::atomic::AtomicBool,
        }
        impl AiRuntimeFactory for Factory {
            fn build(&self, _ctx: &AppContext) -> Option<Arc<dyn AiRuntime>> {
                self.configured
                    .load(std::sync::atomic::Ordering::SeqCst)
                    .then(|| Arc::new(NoopRuntime) as Arc<dyn AiRuntime>)
            }
        }

        let f = fixture();
        let factory = Arc::new(Factory {
            configured: std::sync::atomic::AtomicBool::new(false),
        });
        let ctx = AppContext::new(
            f.db(),
            AppSettings::default(),
            Arc::new(NoopPlatform),
            Clock::real(),
            f.crypto(),
        )
        .with_ai_factory(factory.clone());

        assert!(!ctx.rebuild_ai(), "未配置时重建为 None");
        assert!(ctx.ai_now().is_none());

        factory
            .configured
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(ctx.rebuild_ai());
        assert!(ctx.ai_now().is_some(), "重建成功后槽位切换");

        factory
            .configured
            .store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(!ctx.rebuild_ai());
        assert!(ctx.ai_now().is_none(), "停用后必须立即置空");
    }
}

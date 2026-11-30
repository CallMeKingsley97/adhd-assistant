//! `AppContext`：命令层共享状态。
//!
//! 由 `src-tauri` 在启动时构造一次，注入 Tauri 的 managed state。
//! 单测可自行构造（`db` 用内存库、`platform` 用 `NoopPlatform`）。

use std::sync::{Arc, RwLock};

use adhd_domain::settings::AppSettings;
use adhd_store::DbClient;

use crate::clock::Clock;
use crate::events::EventBus;
use crate::platform::Platform;

/// 设置缓存：读多写少，`RwLock` 足够。
///
/// 写路径统一走 [`SettingsCache::replace`]，调用方负责同步落库并广播
/// `settings://changed`——缓存本身不做 IO。
#[derive(Clone)]
pub struct SettingsCache {
    inner: Arc<RwLock<AppSettings>>,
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
        Self {
            db,
            settings: SettingsCache::new(settings),
            bus: EventBus::new(),
            platform,
            clock,
            crypto,
            ai: AiSlot::new(),
            ai_factory: Arc::new(RwLock::new(None)),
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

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
    pub ai: Option<std::sync::Arc<dyn crate::ai_runtime::AiRuntime>>,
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
            ai: None,
        }
    }

    /// 注入 AI 增强运行时（未调用时保持规则模式）。
    pub fn with_ai(
        mut self,
        ai: std::sync::Arc<dyn crate::ai_runtime::AiRuntime>,
    ) -> Self {
        self.ai = Some(ai);
        self
    }

    /// 当前设置快照。
    pub fn settings_now(&self) -> AppSettings {
        self.settings.snapshot()
    }

    /// 今天的本地日期。
    pub fn today(&self) -> adhd_domain::Date {
        self.clock.today()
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
        assert!(!ctx.settings_now().notifications_enabled, "通知默认关闭");
    }
}

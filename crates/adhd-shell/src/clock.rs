//! 时钟：单调时钟 + 墙钟校正。
//!
//! 会话计时用单调时钟（`Instant`）防止系统改时间导致倒计时跳变；
//! 落库时间戳用墙钟（`Utc::now()`）。两者由本模块统一提供，测试可注入固定时钟。

use adhd_domain::Timestamp;
use std::sync::Arc;
use std::time::Instant;

/// 时间源。克隆成本低。
#[derive(Clone)]
pub struct Clock {
    inner: Arc<dyn ClockSource>,
}

/// 时钟源，便于测试替换。
pub trait ClockSource: Send + Sync {
    /// 墙钟时间（写入数据库、跨重启比较）。
    fn wall_now(&self) -> Timestamp;
    /// 单调已用时长（会话计时，不受系统改时间影响）。
    fn monotonic_elapsed_ms(&self) -> u64;
}

/// 真实时钟。
pub struct RealClock {
    origin: Instant,
}

impl RealClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for RealClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockSource for RealClock {
    fn wall_now(&self) -> Timestamp {
        adhd_domain::now()
    }
    fn monotonic_elapsed_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
}

impl Clock {
    /// 真实时钟。
    pub fn real() -> Self {
        Self {
            inner: Arc::new(RealClock::new()),
        }
    }

    /// 注入自定义时钟（测试）。
    pub fn with_source(source: Arc<dyn ClockSource>) -> Self {
        Self { inner: source }
    }

    /// 墙钟当前时间。
    pub fn now(&self) -> Timestamp {
        self.inner.wall_now()
    }

    /// 单调已用毫秒。
    pub fn elapsed_ms(&self) -> u64 {
        self.inner.monotonic_elapsed_ms()
    }

    /// 今天的本地日期。
    pub fn today(&self) -> adhd_domain::Date {
        self.now().date_naive()
    }

    /// 今天的**本地时区**日期（AI 日配额按它重置）。
    ///
    /// `today()` 是 UTC 日期，对 UTC+8 的用户来说配额会在早上 8 点才恢复，
    /// 与「当日」的产品语义不符。
    pub fn today_local(&self) -> adhd_domain::Date {
        self.now().with_timezone(&chrono::Local).date_naive()
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::real()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

    struct FixedClock {
        epoch_ms: AtomicI64,
        elapsed_ms: AtomicU64,
    }

    impl ClockSource for FixedClock {
        fn wall_now(&self) -> Timestamp {
            chrono::DateTime::from_timestamp_millis(self.epoch_ms.load(Ordering::SeqCst))
                .expect("valid timestamp")
        }
        fn monotonic_elapsed_ms(&self) -> u64 {
            self.elapsed_ms.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn injected_clock_is_deterministic() {
        let src = Arc::new(FixedClock {
            epoch_ms: AtomicI64::new(1_800_000_000_000),
            elapsed_ms: AtomicU64::new(0),
        });
        let clock = Clock::with_source(src.clone());
        let first = clock.now();
        assert_eq!(first.timestamp_millis(), 1_800_000_000_000);
        assert_eq!(clock.elapsed_ms(), 0, "单调时钟从 0 起算");

        src.epoch_ms.store(1_800_000_060_000, Ordering::SeqCst);
        assert_eq!(clock.elapsed_ms(), 0, "墙钟变化不能推进单调时钟");
        src.elapsed_ms.store(60_000, Ordering::SeqCst);
        assert_eq!(clock.elapsed_ms(), 60_000);
        assert_ne!(clock.now(), first);
        src.epoch_ms.store(1_799_996_400_000, Ordering::SeqCst);
        assert_eq!(clock.elapsed_ms(), 60_000, "墙钟回拨不能倒退单调累计");
    }

    #[test]
    fn real_clock_moves_forward() {
        let clock = Clock::real();
        let a = clock.elapsed_ms();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(clock.elapsed_ms() >= a);
    }
}

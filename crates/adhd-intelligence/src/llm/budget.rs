//! 配额与并发闸门。目标是「最贵的那条路径永远有上限」，而不是精确计费。
//!
//! 两点语义必须和产品承诺一致：
//! - **当日**配额按本地自然日重置，而不是「距上次重置 24 小时」；
//! - 并发超限**排队**（上限 [`QUEUE_CAP`]），不是立即拒绝——设计里捕获路径
//!   不允许因为并发而丢增强，排队满了才返回 E014。

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use adhd_domain::error::{AppError, ErrorCode};
use tokio::sync::{Semaphore, SemaphorePermit};

/// 订阅档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Free,
    Pro,
}

impl Plan {
    /// 每日 AI 调用配额。
    pub fn daily_quota(self) -> u32 {
        match self {
            Plan::Free => 40,
            Plan::Pro => 400,
        }
    }
}

/// 等待队列上限（技术方案 3.5.4：超并发排队，队列上限 4）。
pub const QUEUE_CAP: u32 = 4;

/// 并发与重试参数（技术方案 3.5.4）。
#[derive(Debug, Clone, Copy)]
pub struct BudgetPolicy {
    /// 全局同时进行中的请求上限
    pub max_concurrent: u32,
    /// 指数退避最大重试次数
    pub max_retries: u32,
    /// 连接超时
    pub connect_timeout: Duration,
    /// 首 token 超时
    pub first_token_timeout: Duration,
    /// 单次总超时
    pub total_timeout: Duration,
}

impl Default for BudgetPolicy {
    fn default() -> Self {
        Self {
            max_concurrent: 2,
            max_retries: 2,
            connect_timeout: Duration::from_millis(1_500),
            first_token_timeout: Duration::from_millis(3_000),
            total_timeout: Duration::from_millis(8_000),
        }
    }
}

impl BudgetPolicy {
    /// L3 拆解允许更长总时长。
    pub fn for_granularity(self, granularity: adhd_domain::task::Granularity) -> Self {
        let total = match granularity {
            adhd_domain::task::Granularity::L3 => Duration::from_millis(12_000),
            _ => self.total_timeout,
        };
        Self {
            total_timeout: total,
            ..self
        }
    }

    /// 第 n 次重试的退避时长（200ms 起，指数增长）。
    pub fn backoff(self, attempt: u32) -> Duration {
        Duration::from_millis(200u64.saturating_mul(1u64 << attempt.min(5)))
    }
}

fn local_today() -> String {
    chrono::Local::now().date_naive().to_string()
}

/// 进程内预算守卫。
///
/// `used_today` 只是内存镜像；启动时由持久化的 `ai_usage` 种子填充，
/// 每次放行后也写回 `ai_usage`（见 `adhd-shell::ai_runtime::UsageSink`），
/// 否则重启就会白送一整天的额度。
#[derive(Debug)]
pub struct Budget {
    plan: Plan,
    used_today: AtomicU32,
    semaphore: Semaphore,
    waiters: AtomicU32,
    policy: BudgetPolicy,
    /// 当前配额归属的本地日期（YYYY-MM-DD）。
    day_key: Mutex<String>,
}

impl Budget {
    pub fn new(plan: Plan) -> Self {
        Self::with_day(plan, 0, &local_today())
    }

    /// 用持久化的当日已用次数与日期初始化（启动恢复）。
    pub fn with_day(plan: Plan, used_today: u32, day: &str) -> Self {
        let policy = BudgetPolicy::default();
        Self {
            plan,
            used_today: AtomicU32::new(used_today),
            semaphore: Semaphore::new(policy.max_concurrent as usize),
            waiters: AtomicU32::new(0),
            policy,
            day_key: Mutex::new(day.to_string()),
        }
    }

    pub fn policy(&self) -> BudgetPolicy {
        self.policy
    }

    pub fn plan(&self) -> Plan {
        self.plan
    }

    pub fn used_today(&self) -> u32 {
        self.used_today.load(Ordering::Relaxed)
    }

    pub fn quota(&self) -> u32 {
        self.plan.daily_quota()
    }

    /// 当前配额归属的本地日期。
    pub fn day_key(&self) -> String {
        self.day_key.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 重新加载订阅档位（付费后立即可用）。
    pub fn set_plan(&mut self, plan: Plan) {
        self.plan = plan;
    }

    /// 按本地自然日重置。日期没变则无副作用，可以频繁调用。
    pub fn reset_if_new_day(&self, today: &str) {
        let mut day = self.day_key.lock().unwrap_or_else(|e| e.into_inner());
        if day.as_str() != today {
            self.used_today.store(0, Ordering::Relaxed);
            *day = today.to_string();
        }
    }

    /// 全部数据被删后清零当日用量（`ai_usage` 也已清空）。
    pub fn clear_used(&self) {
        self.used_today.store(0, Ordering::Relaxed);
    }

    /// 申请一次调用额度。
    ///
    /// - 超当日配额 → E009（联网之前返回）；
    /// - 并发已满但队列未满 → 等待，最长 `total_timeout`；
    /// - 队列也满 → E014。
    pub async fn acquire(&self) -> Result<BudgetGuard<'_>, AppError> {
        let previous = self.used_today.fetch_add(1, Ordering::Relaxed);
        if previous >= self.quota() {
            self.used_today.fetch_sub(1, Ordering::Relaxed);
            return Err(AppError::new(ErrorCode::E009));
        }

        let permit = match self.try_or_queue().await {
            Ok(permit) => permit,
            Err(err) => {
                // 没真正发出去，不能占用配额。
                self.used_today.fetch_sub(1, Ordering::Relaxed);
                return Err(err);
            }
        };
        Ok(BudgetGuard {
            budget: self,
            permit: Some(permit),
        })
    }

    async fn try_or_queue(&self) -> Result<SemaphorePermit<'_>, AppError> {
        if let Ok(permit) = self.semaphore.try_acquire() {
            return Ok(permit);
        }
        let waiting = self.waiters.fetch_add(1, Ordering::AcqRel) + 1;
        if waiting > QUEUE_CAP {
            self.waiters.fetch_sub(1, Ordering::AcqRel);
            return Err(AppError::new(ErrorCode::E014)
                .with_detail("并发队列已满，请稍后"));
        }
        let outcome = tokio::time::timeout(self.policy.total_timeout, self.semaphore.acquire()).await;
        self.waiters.fetch_sub(1, Ordering::AcqRel);
        match outcome {
            Ok(Ok(permit)) => Ok(permit),
            _ => Err(AppError::new(ErrorCode::E014).with_detail("等待并发额度超时")),
        }
    }

    fn refund_quota(&self) {
        self.used_today.fetch_sub(1, Ordering::Relaxed);
    }
}

/// RAII 守卫：drop 时自动归还并发位；配额只有在 [`BudgetGuard::refund`] 时退回。
#[derive(Debug)]
pub struct BudgetGuard<'a> {
    budget: &'a Budget,
    permit: Option<SemaphorePermit<'a>>,
}

impl BudgetGuard<'_> {
    /// 缓存命中时调用，把用掉的配额退回并释放并发位。
    pub fn refund(mut self) {
        if let Some(permit) = self.permit.take() {
            drop(permit);
        }
        self.budget.refund_quota();
        std::mem::forget(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_quota_is_40_pro_is_400() {
        assert_eq!(Plan::Free.daily_quota(), 40);
        assert_eq!(Plan::Pro.daily_quota(), 400);
    }

    #[tokio::test]
    async fn rejects_after_quota_exhausted() {
        let b = Budget::new(Plan::Free);
        for _ in 0..40 {
            let g = b.acquire().await.expect("前 40 次应成功");
            drop(g);
        }
        let err = b.acquire().await.expect_err("第 41 次必须被拒");
        assert_eq!(err.code, ErrorCode::E009);
    }

    #[tokio::test]
    async fn third_request_waits_instead_of_failing() {
        let b = std::sync::Arc::new(Budget::new(Plan::Pro));
        let g1 = b.acquire().await.unwrap();
        let g2 = b.acquire().await.unwrap();

        // 第 3 个请求应排队等待，而不是立即 E014。
        let waiting = std::sync::Arc::clone(&b);
        let third = tokio::spawn(async move { waiting.acquire().await.map(|g| g.used_snapshot()) });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!third.is_finished(), "并发满时第 3 个请求必须排队等待");

        drop(g1);
        let snapshot = tokio::time::timeout(Duration::from_secs(1), third)
            .await
            .expect("释放并发位后排队请求必须被放行")
            .unwrap()
            .unwrap();
        assert_eq!(snapshot, 3, "排队期间配额也已计入");
        drop(g2);
    }

    #[tokio::test]
    async fn queue_overflow_returns_e014() {
        let b = std::sync::Arc::new(Budget::new(Plan::Pro));
        let g1 = b.acquire().await.unwrap();
        let g2 = b.acquire().await.unwrap();

        let mut queued = Vec::new();
        for _ in 0..QUEUE_CAP {
            let waiting = std::sync::Arc::clone(&b);
            queued.push(tokio::spawn(async move {
                waiting.acquire().await.map(|g| g.used_snapshot())
            }));
        }
        // 给排队请求时间真正进入等待
        tokio::time::sleep(Duration::from_millis(50)).await;

        let err = b.acquire().await.expect_err("队列满后必须拒绝");
        assert_eq!(err.code, ErrorCode::E014);

        drop(g1);
        drop(g2);
        for task in queued {
            let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
        }
    }

    #[tokio::test]
    async fn refund_returns_quota() {
        let b = Budget::new(Plan::Free);
        let g = b.acquire().await.unwrap();
        assert_eq!(b.used_today(), 1);
        g.refund();
        assert_eq!(b.used_today(), 0, "缓存命中应退回额度");
    }

    #[tokio::test]
    async fn guard_drop_releases_concurrency_not_quota() {
        let b = Budget::new(Plan::Free);
        {
            let _g = b.acquire().await.unwrap();
        }
        assert_eq!(b.used_today(), 1, "正常完成不退还配额");
        let g1 = b.acquire().await.unwrap();
        let g2 = b.acquire().await.unwrap();
        drop(g1);
        drop(g2);
    }

    #[test]
    fn reset_is_by_local_day_not_24h() {
        let b = Budget::with_day(Plan::Free, 17, "2026-11-29");
        b.reset_if_new_day("2026-11-29");
        assert_eq!(b.used_today(), 17, "同一天不得清零");

        b.reset_if_new_day("2026-11-30");
        assert_eq!(b.used_today(), 0, "跨到新的一天必须清零");
        assert_eq!(b.day_key(), "2026-11-30");
    }

    #[test]
    fn seeded_usage_survives_restart() {
        // 模拟重启：用持久化的当日用量构造，额度不再是满的。
        let b = Budget::with_day(Plan::Free, 39, "2026-11-29");
        assert_eq!(b.used_today(), 39);
        assert_eq!(b.quota() - b.used_today(), 1);
    }

    #[test]
    fn backoff_grows_exponentially() {
        let p = BudgetPolicy::default();
        assert_eq!(p.backoff(0), Duration::from_millis(200));
        assert_eq!(p.backoff(1), Duration::from_millis(400));
        assert_eq!(p.backoff(2), Duration::from_millis(800));
    }

    #[test]
    fn l3_gets_longer_total_timeout() {
        let p = BudgetPolicy::default();
        let l3 = p.for_granularity(adhd_domain::task::Granularity::L3);
        assert_eq!(l3.total_timeout, Duration::from_millis(12_000));
        assert_eq!(l3.first_token_timeout, p.first_token_timeout, "首 token 不应放宽");
    }

    #[test]
    fn plan_upgrade_applies_immediately() {
        let mut b = Budget::new(Plan::Free);
        assert_eq!(b.quota(), 40);
        b.set_plan(Plan::Pro);
        assert_eq!(b.quota(), 400);
    }

    impl BudgetGuard<'_> {
        fn used_snapshot(&self) -> u32 {
            self.budget.used_today()
        }
    }
}

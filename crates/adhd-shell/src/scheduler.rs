//! 调度器：日终收尾、会话心跳、预算重置。
//!
//! 全部基于 `tokio::time::interval`，在 `src-tauri` 的 setup 阶段 spawn。
//! 单测可手动调用 [`tick_once`] 而不启动循环。

use std::time::Duration;

use adhd_domain::error::AppError;
use adhd_domain::session::SessionState;
use adhd_domain::task::{TaskFilter, TaskStatus};
use adhd_store::repo::{sessions, tasks};

use crate::app_context::AppContext;
use crate::events::topic;
use crate::platform::{BarMode, BarState};

/// 会话心跳周期（1Hz，技术方案 3.3.3）。
pub const TICK: Duration = Duration::from_secs(1);
/// 当前运行累计快照每 5 秒落盘；重启最多丢失尚未保存的尾段，不补计离线时间。
pub const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(5);
/// 日终检查周期（每分钟检查一次是否到了 `day_close_time`）。
pub const DAY_CLOSE_CHECK: Duration = Duration::from_secs(60);
/// 全屏检测周期。
///
/// 2 秒是体验与开销的折中：切到全屏视频/演示时悬浮条会在 2 秒内让位，
/// 而不是一直压在画面角上。
pub const FULLSCREEN_CHECK: Duration = Duration::from_secs(2);
/// AI 配额跨日重置检查周期。
///
/// 配额是「当日」语义，但 `Budget` 只在内存里，没有这个循环就只能靠重启恢复。
/// 每分钟检查一次足够：跨日本来就不需要秒级精度，而 24h 后的第一次调用必然会
/// 落在某个检查周期之内。
pub const QUOTA_RESET_CHECK: Duration = Duration::from_secs(60);
/// 久坐提醒周期（仅按应用运行中的单调时钟计算）。
pub const BREAK_REMINDER_PERIOD: Duration = Duration::from_secs(45 * 60);
pub const BREAK_REMINDER_TITLE: &str = "休息提醒";
pub const BREAK_REMINDER_BODY: &str = "已经专注一段时间了，起来活动一下吧。";

/// 一次心跳的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickOutcome {
    /// 是否有进行中的会话。
    pub has_session: bool,
    /// 剩余秒数（超时为 0）。
    pub remaining_sec: u32,
    /// 是否已超时（灰蓝「+」态，不是错误态）。
    pub overtime: bool,
    /// 会话状态（无会话时为 `None`）。
    pub state: Option<SessionState>,
}

impl TickOutcome {
    /// 空转（无会话）。
    pub fn idle() -> Self {
        Self {
            has_session: false,
            remaining_sec: 0,
            overtime: false,
            state: None,
        }
    }
}

/// 起始缓冲期：`Starting` 持续这么久后自动进入 `Running`。
pub const STARTING_GRACE: Duration = Duration::from_secs(3);

/// 执行一次心跳：读取 active 会话、推进状态机、广播 tick 与悬浮条状态。
pub fn tick_once(ctx: &AppContext) -> Result<TickOutcome, AppError> {
    let mut timing = ctx.session_ops.lock()?;
    let active = ctx.db.read(sessions::active)?;
    let Some(mut session) = active else {
        // 空闲心跳只声明「没有会话」；其余字段给 0 而不是省略，消费方不必写空值分支。
        ctx.bus.emit_topic(
            topic::SESSION_TICK,
            serde_json::json!({ "hasSession": false, "remainingSec": 0, "overtimeSec": 0,
                "plannedSec": 0, "actualSec": 0 }),
        );
        publish_bar_state(ctx, None)?;
        return Ok(TickOutcome::idle());
    };

    let now = ctx.clock.now();
    let mono_now = ctx.clock.elapsed_ms();
    let elapsed = timing.elapsed_sec(&session, mono_now);

    // 状态机推进：心跳是唯一负责「时间到了」的角色。
    // - Starting 满 3 秒 → Running（缓冲期结束，用户没取消就是开始做了）
    // - Running 达到计划时长 → Overtime（不是失败，只是换一种中性表达）
    let desired = match session.state {
        SessionState::Starting if elapsed >= STARTING_GRACE.as_secs() as u32 => {
            Some(adhd_domain::session::SessionEvent::Start)
        }
        SessionState::Running if elapsed >= session.planned_sec => {
            Some(adhd_domain::session::SessionEvent::TimeUp)
        }
        _ => None,
    };
    if let Some(event) = desired {
        let expected = session.clone();
        let result = ctx
            .db
            .write_tx_ret(move |tx| apply_tick_event_in_tx(tx, &expected, event, elapsed, now));
        match timing.committed(result) {
            Ok(updated) => session = updated,
            Err(err) => {
                // 不能静默吞掉：1Hz 循环会一直重试同一个非法迁移，
                // 既没有日志也没有告警，现场看不出「计时为什么卡住」。
                // 只记错误码与 id，不记任何用户内容。
                tracing::warn!(
                    target: "adhd_shell::scheduler",
                    session_id = %session.id,
                    state = session.state.as_str(),
                    code = err.code().as_str(),
                    "session state transition failed"
                );
                return Err(err.into());
            }
        }
    }

    let elapsed = timing.elapsed_sec(&session, mono_now);
    if matches!(session.state, SessionState::Running | SessionState::Overtime) {
        let expected = session.clone();
        let result = ctx.db.write_tx(move |tx| {
            sessions::checkpoint_in_tx(tx, &expected, elapsed, now, CHECKPOINT_INTERVAL.as_secs() as u32)
                .map(|_| ())
        });
        timing.committed(result)?;
    }
    let remaining = session.remaining_sec(elapsed);
    let overtime = elapsed >= session.planned_sec;

    let outcome = TickOutcome {
        has_session: true,
        remaining_sec: remaining,
        overtime,
        state: Some(session.state),
    };

    ctx.bus.emit_topic(
        topic::SESSION_TICK,
        serde_json::json!({
            "hasSession": true,
            "sessionId": session.id.to_string(),
            "plannedSec": session.planned_sec,
            "actualSec": elapsed,
            "remainingSec": remaining,
            "overtimeSec": session.overtime_sec(elapsed),
            "overtime": overtime,
            "state": session.state.as_str(),
        }),
    );

    publish_bar_state(ctx, Some((&session, elapsed)))?;

    Ok(outcome)
}

/// 状态推进也携带累计检查点，必须拒绝旧段或已被用户操作改变的心跳快照。
fn apply_tick_event_in_tx(
    tx: &rusqlite::Transaction<'_>,
    expected: &adhd_domain::session::Session,
    event: adhd_domain::session::SessionEvent,
    elapsed: u32,
    now: adhd_domain::Timestamp,
) -> Result<adhd_domain::session::Session, adhd_store::error::StoreError> {
    let current = sessions::get(tx, expected.id)?;
    if current != *expected {
        return Ok(current);
    }
    sessions::apply_event_in_tx(tx, expected.id, event, elapsed, now)
}

/// 计算并推送悬浮条状态。
///
/// 悬浮条窗口拿不到任务库与 `session_active`（capability 最小授权），所以
/// `sessionId` 必须随这条事件下发；否则「暂停/继续」无从下手。
pub fn publish_bar_state(
    ctx: &AppContext,
    active: Option<(&adhd_domain::session::Session, u32)>,
) -> Result<(), AppError> {
    // 今天还没动的任务：ready / scheduled。数量用于空闲态文案与「下一件」标题。
    // 1Hz 心跳里只做「取第一条 + 计数」两次轻量查询，不拉全表。
    let pending_statuses = [TaskStatus::Ready, TaskStatus::Scheduled];
    let (idle_count, next_title) = ctx.db.read(|conn| {
        let first = adhd_store::repo::tasks::list(
            conn,
            &TaskFilter {
                status: Some(TaskStatus::Ready),
                limit: Some(1),
                ..Default::default()
            },
        )?
        .into_iter()
        .next()
        .or_else(|| {
            adhd_store::repo::tasks::list(
                conn,
                &TaskFilter {
                    status: Some(TaskStatus::Scheduled),
                    limit: Some(1),
                    ..Default::default()
                },
            )
            .ok()
            .and_then(|v| v.into_iter().next())
        });
        let count = adhd_store::repo::tasks::count_by_statuses(conn, &pending_statuses)?;
        Ok((count, first.map(|t| t.title)))
    })?;

    let state = match active {
        None => {
            let mut s = BarState::idle(next_title, idle_count);
            if idle_count == 0 {
                s.mode = BarMode::CaptureHint;
            }
            s
        }
        Some((session, elapsed)) => {
            let title = ctx
                .db
                .read(|conn| tasks::get(conn, session.task_id).map(|t| t.title))
                .ok();
            let overtime_sec = session.overtime_sec(elapsed);
            BarState {
                mode: match session.state {
                    SessionState::Paused => BarMode::Paused,
                    SessionState::Overtime => BarMode::Overtime,
                    _ if overtime_sec > 0 => BarMode::Overtime,
                    _ => BarMode::Running,
                },
                title: title.or(next_title),
                remaining_sec: Some(session.remaining_sec(elapsed)),
                overtime_sec: (overtime_sec > 0).then_some(overtime_sec),
                idle_count,
                session_id: Some(session.id.to_string()),
            }
        }
    };

    ctx.bus.emit_topic(topic::BAR_STATE, &state);
    Ok(())
}

/// 启动调度循环（在 `src-tauri` setup 中 spawn）。
///
/// 返回一个 `JoinHandle`，进程退出时由运行时统一回收。
pub fn spawn_loops(ctx: AppContext) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut fullscreen = tokio::time::interval(FULLSCREEN_CHECK);
        fullscreen.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut quota = tokio::time::interval(QUOTA_RESET_CHECK);
        quota.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // 是否因为我们「躲全屏」而临时隐藏了悬浮条。
        let mut hidden_for_fullscreen = false;

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    if let Err(err) = tick_once(&ctx) {
                        tracing::warn!(target: "adhd_shell::scheduler", code = %err.code, "tick failed");
                    }
                    if let Err(err) = send_break_reminder(&ctx).await {
                        tracing::warn!(target: "adhd_shell::scheduler", code = %err.code, "break reminder failed");
                    }
                }
                _ = fullscreen.tick() => {
                    hidden_for_fullscreen =
                        reconcile_fullscreen(&ctx, hidden_for_fullscreen).await;
                }
                _ = quota.tick() => {
                    // 配额按本地自然日重置：跨过零点就清零，而不是满 24 小时。
                    let today = ctx.clock.today_local().to_string();
                    if let Some(ai) = ctx.ai_now() {
                        ai.reset_daily_budget(&today);
                    }
                }
            }
        }
    })
}

/// 到达 45 分钟时发送一次静态提醒。锚在 await 前推进，通知失败也不会在 1Hz 循环刷屏。
pub async fn send_break_reminder(ctx: &AppContext) -> Result<(), AppError> {
    let due = ctx.break_reminder_due(BREAK_REMINDER_PERIOD.as_millis() as u64);
    if !due {
        return Ok(());
    }
    ctx.platform.notify(BREAK_REMINDER_TITLE, BREAK_REMINDER_BODY).await.map_err(AppError::from)
}

/// 全屏应用在前台时临时隐藏悬浮条，退出全屏后恢复。
///
/// `hidden_by_us` 记录「这次隐藏是我们做的」，只有它为真时才会恢复显示——
/// 否则会把用户手动隐藏的悬浮条硬弹出来。返回更新后的该标志。
pub async fn reconcile_fullscreen(ctx: &AppContext, hidden_by_us: bool) -> bool {
    // 用户关掉了这个特性：把之前藏起来的还回去，之后不再干预。
    // 少了这一步，用户在「全屏中被藏起」时关掉开关，悬浮条会一直不回来。
    if !ctx.settings_now().hide_bar_on_fullscreen {
        if hidden_by_us {
            let _ = ctx.platform.set_bar_visible(true).await;
        }
        return false;
    }

    let fullscreen = ctx
        .platform
        .is_fullscreen_app_active()
        .await
        .unwrap_or(false);

    match (fullscreen, hidden_by_us) {
        // 进入全屏：藏起来（只在用户本来想让它可见时才动手）
        (true, false) => {
            if ctx.settings_now().bar_visible {
                let _ = ctx.platform.set_bar_visible(false).await;
                return true;
            }
            false
        }
        // 仍在全屏：保持隐藏
        (true, true) => true,
        // 退出全屏：只有是我们藏起来的时候才恢复
        (false, true) => {
            let _ = ctx.platform.set_bar_visible(true).await;
            false
        }
        (false, false) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    async fn enable_break_reminder(ctx: &AppContext) {
        crate::routes::settings::set(ctx, adhd_domain::settings::SettingsPatch {
            notifications_enabled: Some(true), break_reminder_enabled: Some(true), ..Default::default()
        }).await.unwrap();
    }

    #[tokio::test]
    async fn break_reminder_fires_at_45_minutes_and_repeats_without_burst() {
        use std::sync::atomic::Ordering;
        let (f, clock, platform) = crate::test_support::fixture_with_clock_and_platform();
        enable_break_reminder(&f.ctx).await;
        crate::test_support::seed_ready_task(&f.ctx, "不应进入通知的用户标题");
        clock.advance_secs(44 * 60 + 59);
        send_break_reminder(&f.ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 0);
        clock.advance_secs(1);
        send_break_reminder(&f.ctx).await.unwrap();
        send_break_reminder(&f.ctx.clone()).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1);
        clock.advance_secs(45 * 60);
        send_break_reminder(&f.ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 2);
        // 长时间没有调度后只尝试一次，然后从当前时刻重新起算。
        clock.advance_secs(4 * 45 * 60);
        for _ in 0..5 { send_break_reminder(&f.ctx).await.unwrap(); }
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 3);
        clock.advance_secs(45 * 60);
        send_break_reminder(&f.ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 4);
        let recorded = platform.notifications.lock().unwrap();
        assert!(recorded.iter().all(|(title, body)| title == BREAK_REMINDER_TITLE && body == BREAK_REMINDER_BODY));
        assert!(!recorded.iter().any(|(title, body)| title.contains("用户标题") || body.contains("用户标题")));
    }

    #[tokio::test]
    async fn break_reminder_each_gate_off_on_between_ticks_restarts_period() {
        use std::sync::atomic::Ordering;
        use adhd_domain::settings::SettingsPatch;
        for notification_gate in [true, false] {
            let (f, clock, platform) = crate::test_support::fixture_with_clock_and_platform();
            enable_break_reminder(&f.ctx).await;
            clock.advance_secs(44 * 60 + 59);
            let gate_patch = |enabled| if notification_gate {
                SettingsPatch { notifications_enabled: Some(enabled), ..Default::default() }
            } else {
                SettingsPatch { break_reminder_enabled: Some(enabled), ..Default::default() }
            };
            crate::routes::settings::set(&f.ctx, gate_patch(false)).await.unwrap();
            // 关闭与开启之间没有心跳，旧周期仍必须失效。
            crate::routes::settings::set(&f.ctx, gate_patch(true)).await.unwrap();
            clock.advance_secs(1);
            send_break_reminder(&f.ctx).await.unwrap();
            assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 0);
            clock.advance_secs(44 * 60 + 58);
            crate::routes::settings::set(&f.ctx, SettingsPatch {
                font_scale: Some(1.1), notifications_enabled: Some(true), ..Default::default()
            }).await.unwrap();
            send_break_reminder(&f.ctx).await.unwrap();
            assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 0);
            clock.advance_secs(1);
            send_break_reminder(&f.ctx).await.unwrap();
            assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1,
                "无关设置及同值通知开关不能重新延迟本轮");
            crate::routes::settings::set(&f.ctx, gate_patch(false)).await.unwrap();
            clock.advance_secs(5 * 45 * 60);
            send_break_reminder(&f.ctx).await.unwrap();
            assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1, "任一开关关闭时不提醒");
        }
    }

    #[tokio::test]
    async fn break_reminder_uses_independent_monotonic_clock_and_new_context_starts_fresh() {
        use std::sync::{Arc, atomic::{AtomicI64, AtomicU64, Ordering}};
        struct SplitClock { wall_ms: AtomicI64, mono_ms: AtomicU64 }
        impl crate::clock::ClockSource for SplitClock {
            fn wall_now(&self) -> adhd_domain::Timestamp {
                chrono::DateTime::from_timestamp_millis(self.wall_ms.load(Ordering::SeqCst)).unwrap()
            }
            fn monotonic_elapsed_ms(&self) -> u64 { self.mono_ms.load(Ordering::SeqCst) }
        }
        let (f, platform) = crate::test_support::fixture_with_platform();
        let source = Arc::new(SplitClock { wall_ms: AtomicI64::new(1_800_000_000_000), mono_ms: AtomicU64::new(0) });
        let mut settings = f.ctx.settings_now();
        settings.notifications_enabled = true;
        settings.break_reminder_enabled = true;
        let ctx = AppContext::new(f.db(), settings.clone(), platform.clone(), crate::Clock::with_source(source.clone()), f.crypto());
        source.wall_ms.fetch_add(100 * 86_400_000, Ordering::SeqCst);
        send_break_reminder(&ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 0, "墙钟前跳不能提醒");
        source.wall_ms.fetch_sub(200 * 86_400_000, Ordering::SeqCst);
        source.mono_ms.store(45 * 60 * 1000, Ordering::SeqCst);
        send_break_reminder(&ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1, "墙钟后跳不能阻止单调阈值提醒");
        source.wall_ms.fetch_add(400 * 86_400_000, Ordering::SeqCst);
        send_break_reminder(&ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1);
        let reopened = AppContext::new(f.db(), settings, platform.clone(), crate::Clock::with_source(source.clone()), f.crypto());
        send_break_reminder(&reopened).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1, "新上下文必须建立新周期");
        source.mono_ms.fetch_add(45 * 60 * 1000, Ordering::SeqCst);
        send_break_reminder(&reopened).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn break_reminder_failure_advances_period_without_one_hz_retry() {
        use std::sync::atomic::Ordering;
        let (f, clock, platform) = crate::test_support::fixture_with_clock_and_platform();
        enable_break_reminder(&f.ctx).await;
        platform.fail_notification.store(true, Ordering::SeqCst);
        clock.advance_secs(45 * 60);
        assert!(send_break_reminder(&f.ctx).await.is_err());
        for _ in 0..5 {
            clock.advance_secs(1);
            send_break_reminder(&f.ctx).await.unwrap();
        }
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1);
        clock.advance_secs(45 * 60 - 5);
        assert!(send_break_reminder(&f.ctx).await.is_err());
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 2);
        platform.fail_notification.store(false, Ordering::SeqCst);
        clock.advance_secs(45 * 60);
        send_break_reminder(&f.ctx).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 3);
        assert_eq!(platform.notifications.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn break_reminder_real_loop_claims_once_before_blocked_notify_await() {
        use std::sync::atomic::Ordering;
        let (f, clock, platform) = crate::test_support::fixture_with_clock_and_platform();
        enable_break_reminder(&f.ctx).await;
        platform.block_notification.store(true, Ordering::SeqCst);
        clock.advance_secs(45 * 60);
        let scheduler = spawn_loops(f.ctx.clone());
        tokio::time::timeout(Duration::from_secs(2), platform.notification_started.notified()).await.unwrap();
        // 平台future尚未完成，其他clone的同一轮提醒已被领取，不能重复发送。
        send_break_reminder(&f.ctx.clone()).await.unwrap();
        assert_eq!(platform.notification_attempts.load(Ordering::SeqCst), 1);
        platform.block_notification.store(false, Ordering::SeqCst);
        platform.notification_release.notify_one();
        tokio::time::timeout(Duration::from_secs(2), async {
            while platform.notifications.lock().unwrap().is_empty() { tokio::task::yield_now().await; }
        }).await.unwrap();
        scheduler.abort();
        let _ = scheduler.await;
        assert_eq!(platform.notifications.lock().unwrap().len(), 1);
    }

    /// 收集本 tick 广播出去的 bar 状态。
    fn bar_state_of(f: &crate::test_support::Fixture, tick: impl FnOnce()) -> serde_json::Value {
        let mut rx = f.ctx.bus.subscribe();
        tick();
        while let Ok(event) = rx.try_recv() {
            if event.topic == topic::BAR_STATE {
                return event.payload;
            }
        }
        panic!("没有广播 bar://state");
    }

    #[test]
    fn idle_when_no_session() {
        let f = fixture();
        let out = tick_once(&f.ctx).unwrap();
        assert!(!out.has_session);
        assert_eq!(out.state, None);
    }

    #[test]
    fn empty_day_prompts_capture_hint() {
        let f = fixture();
        let v = bar_state_of(&f, || {
            tick_once(&f.ctx).unwrap();
        });
        assert_eq!(v["mode"], "capture_hint", "今天没安排时引导记一条");
        assert_eq!(v["idleCount"], 0);
    }

    #[test]
    fn idle_bar_state_points_at_next_task() {
        let f = fixture();
        crate::test_support::seed_ready_task(&f.ctx, "整理报销单");
        let v = bar_state_of(&f, || {
            tick_once(&f.ctx).unwrap();
        });
        assert_eq!(v["mode"], "idle");
        assert_eq!(v["idleCount"], 1);
        assert_eq!(v["title"], "整理报销单");
        assert!(v.get("sessionId").is_none(), "无会话时不下发 sessionId");
    }

    #[tokio::test]
    async fn starting_turns_running_after_three_seconds() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task_id = crate::test_support::seed_ready_task(&f.ctx, "写开题");
        let session = crate::routes::session::start(&f.ctx, task_id, 0, 25)
            .await
            .unwrap();
        assert_eq!(
            session.state,
            SessionState::Starting,
            "启动后先进入 3 秒缓冲期"
        );

        // 缓冲期内不推进
        clock.advance_secs(2);
        assert_eq!(
            tick_once(&f.ctx).unwrap().state,
            Some(SessionState::Starting),
            "2 秒时仍在缓冲期"
        );

        // 满 3 秒 → Running
        clock.advance_secs(1);
        assert_eq!(
            tick_once(&f.ctx).unwrap().state,
            Some(SessionState::Running),
            "缓冲期结束应自动开始计时"
        );
    }

    #[tokio::test]
    async fn heartbeat_checkpoints_every_five_seconds_without_changing_segment_base() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = crate::test_support::seed_ready_task(&f.ctx, "隔离心跳");
        let id = crate::routes::session::start(&f.ctx, task, 0, 10).await.unwrap().id;
        let saved = || f.ctx.db.read(move |conn| Ok(conn.query_row(
            "SELECT actual_sec, checkpoint_sec, checkpoint_at, updated_at FROM sessions WHERE id = ?1",
            [id.to_string()], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, u32>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?)),
        )?)).unwrap();
        clock.advance_secs(3);
        tick_once(&f.ctx).unwrap();
        let first = saved();
        assert_eq!((first.0, first.1), (0, 3));
        clock.advance_secs(4);
        tick_once(&f.ctx).unwrap();
        assert_eq!(saved(), first, "检查点周期内不得改写快照或updated_at");
        clock.advance_secs(1);
        tick_once(&f.ctx).unwrap();
        let next = saved();
        assert_eq!((next.0, next.1), (0, 8));
        assert_ne!(next.2, first.2);
        assert_eq!(next.3, first.3, "心跳不能移动时间轴审计锚");
        f.ctx.db.exec(|conn| {
            conn.execute_batch("CREATE TRIGGER fail_checkpoint BEFORE UPDATE OF checkpoint_sec ON sessions
                                BEGIN SELECT RAISE(ABORT, 'injected checkpoint failure'); END;")?;
            Ok(())
        }).unwrap();
        clock.advance_secs(5);
        let error = tick_once(&f.ctx).expect_err("保存失败必须返回可记录的错误");
        assert_eq!(error.code, adhd_domain::error::ErrorCode::E004);
        assert_eq!(saved(), next, "失败检查点不能部分覆写");
    }

    #[tokio::test]
    async fn delayed_time_up_cannot_overwrite_paused_resumed_or_finished_checkpoint() {
        use adhd_domain::session::SessionEvent;
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task = crate::test_support::seed_ready_task(&f.ctx, "隔离迟到推进");
        let id = crate::routes::session::start(&f.ctx, task, 0, 10).await.unwrap().id;
        clock.advance_secs(3);
        tick_once(&f.ctx).unwrap();
        let old = crate::routes::session::active(&f.ctx).await.unwrap().unwrap();
        let late_time_up = || {
            let late = old.clone();
            let at = f.ctx.clock.now();
            f.ctx.db.write_tx_ret(move |tx| apply_tick_event_in_tx(tx, &late, SessionEvent::TimeUp, 600, at)).unwrap()
        };
        clock.advance_secs(20);
        let paused = crate::routes::session::pause(&f.ctx, id).await.unwrap();
        assert_eq!(late_time_up(), paused);
        clock.advance_secs(3600);
        let resumed = crate::routes::session::resume(&f.ctx, id).await.unwrap();
        assert_eq!(late_time_up(), resumed, "旧TimeUp不能重新覆盖恢复段的检查点");
        let finished = crate::routes::session::finish(&f.ctx, id, crate::routes::session::FinishOutcome {
            kind: crate::routes::session::FinishOutcomeKind::Partial, note: None,
        }).await.unwrap();
        assert_eq!(late_time_up(), finished);
        let checkpoint: u32 = f.ctx.db.read(move |conn| Ok(conn.query_row(
            "SELECT checkpoint_sec FROM sessions WHERE id = ?1", [id.to_string()], |row| row.get(0),
        )?)).unwrap();
        assert_eq!(checkpoint, 23, "迟到TimeUp携带的600秒不得写入检查点");
    }

    #[tokio::test]
    async fn running_turns_overtime_when_planned_time_is_up() {
        let (f, clock) = crate::test_support::fixture_with_clock();
        let task_id = crate::test_support::seed_ready_task(&f.ctx, "写开题");
        // 计划 1 分钟（下限），先越过缓冲期
        crate::routes::session::start(&f.ctx, task_id, 0, 1)
            .await
            .unwrap();
        clock.advance_secs(4);
        assert_eq!(tick_once(&f.ctx).unwrap().state, Some(SessionState::Running));

        // 越过计划时长 → Overtime，且 remaining 归零、不是错误态
        clock.advance_secs(120);
        let out = tick_once(&f.ctx).unwrap();
        assert_eq!(out.state, Some(SessionState::Overtime));
        assert_eq!(out.remaining_sec, 0);
        assert!(out.overtime);
    }

    #[tokio::test]
    async fn fullscreen_hides_then_restores_bar() {
        use std::sync::atomic::Ordering;
        let (f, platform) = crate::test_support::fixture_with_platform();
        // 默认设置里 bar_visible 与 hide_bar_on_fullscreen 都需要成立
        crate::routes::settings::set(
            &f.ctx,
            adhd_domain::settings::SettingsPatch {
                bar_visible: Some(true),
                hide_bar_on_fullscreen: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        // 进入全屏 → 隐藏，且记住是我们藏的
        platform.fullscreen.store(true, Ordering::SeqCst);
        let hidden = reconcile_fullscreen(&f.ctx, false).await;
        assert!(hidden, "进入全屏应临时隐藏并记账");
        assert!(!platform.bar_visible.load(Ordering::SeqCst), "悬浮条应被隐藏");

        // 仍在全屏 → 保持
        assert!(reconcile_fullscreen(&f.ctx, true).await);

        // 退出全屏 → 恢复
        platform.fullscreen.store(false, Ordering::SeqCst);
        let still_hidden = reconcile_fullscreen(&f.ctx, true).await;
        assert!(!still_hidden, "退出全屏后应清账");
        assert!(platform.bar_visible.load(Ordering::SeqCst), "悬浮条应被恢复");
    }

    #[tokio::test]
    async fn monotonic_time_up_and_checkpoints_continue_through_wall_rollback() {
        for wall_jump in [-3600, 3600] {
            let (f, clock) = crate::test_support::fixture_with_clock();
            let task = crate::test_support::seed_ready_task(&f.ctx, "单调超时");
            let session = crate::routes::session::start(&f.ctx, task, 0, 1).await.unwrap();
            clock.advance_monotonic_ms(3000);
            tick_once(&f.ctx).unwrap();
            clock.advance_wall_secs(wall_jump);
            clock.advance_monotonic_ms(5000);
            assert_eq!(tick_once(&f.ctx).unwrap().remaining_sec, 52);
            let checkpoint = || f.ctx.db.read(move |conn| Ok(conn.query_row(
                "SELECT checkpoint_sec, checkpoint_at, checkpoint_started_at FROM sessions WHERE id = ?1",
                [session.id.to_string()], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)),
            )?)).unwrap();
            let first = checkpoint();
            assert_eq!(first.0, 8);
            assert_eq!(first.2, adhd_store::codec::fmt_ts(&session.started_at));
            clock.advance_wall_secs(-3600);
            clock.advance_monotonic_ms(5000);
            tick_once(&f.ctx).unwrap();
            let second = checkpoint();
            assert_eq!(second.0, 13, "累计差每5秒采样，回拨不能停止保存");
            assert!(second.1 < first.1);
            clock.advance_monotonic_ms(47_000);
            let tick = tick_once(&f.ctx).unwrap();
            assert_eq!(tick.state, Some(SessionState::Overtime));
            assert_eq!(tick.remaining_sec, 0);
            assert!(tick.overtime);
            assert_eq!(crate::routes::session::pause(&f.ctx, session.id).await.unwrap().actual_sec, 60);
        }
    }

    #[tokio::test]
    async fn fullscreen_does_not_restore_user_hidden_bar() {
        use std::sync::atomic::Ordering;
        let (f, platform) = crate::test_support::fixture_with_platform();
        crate::routes::settings::set(
            &f.ctx,
            adhd_domain::settings::SettingsPatch {
                bar_visible: Some(false),
                hide_bar_on_fullscreen: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        platform.bar_visible.store(false, Ordering::SeqCst);

        // 用户本来就不想要悬浮条：进出全屏都不应把它弹出来
        platform.fullscreen.store(true, Ordering::SeqCst);
        assert!(!reconcile_fullscreen(&f.ctx, false).await, "用户已隐藏，不该记账");
        platform.fullscreen.store(false, Ordering::SeqCst);
        assert!(!reconcile_fullscreen(&f.ctx, false).await);
    }

    #[tokio::test]
    async fn disabling_the_switch_gives_the_bar_back() {
        use std::sync::atomic::Ordering;
        let (f, platform) = crate::test_support::fixture_with_platform();
        crate::routes::settings::set(
            &f.ctx,
            adhd_domain::settings::SettingsPatch {
                bar_visible: Some(true),
                hide_bar_on_fullscreen: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        // 在全屏中被藏起来
        platform.fullscreen.store(true, Ordering::SeqCst);
        assert!(reconcile_fullscreen(&f.ctx, false).await);
        assert!(!platform.bar_visible.load(Ordering::SeqCst));

        // 用户此时关掉「全屏时自动隐藏」：悬浮条必须回来，
        // 否则它会因为一个已经不生效的开关而永久消失
        crate::routes::settings::set(
            &f.ctx,
            adhd_domain::settings::SettingsPatch {
                hide_bar_on_fullscreen: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(
            !reconcile_fullscreen(&f.ctx, true).await,
            "开关关闭后不再接管悬浮条"
        );
        assert!(
            platform.bar_visible.load(Ordering::SeqCst),
            "关掉开关时必须把因全屏藏起来的悬浮条还回去"
        );
    }

    #[tokio::test]
    async fn running_session_publishes_id_for_the_bar() {
        let f = fixture();
        let task_id = crate::test_support::seed_ready_task(&f.ctx, "写开题");
        let session = crate::routes::session::start(&f.ctx, task_id, 0, 25)
            .await
            .unwrap();

        let v = bar_state_of(&f, || {
            tick_once(&f.ctx).unwrap();
        });
        assert_eq!(
            v["sessionId"],
            session.id.to_string(),
            "悬浮条只有拿到 id 才能暂停/继续"
        );
        assert_eq!(v["title"], "写开题");
        assert_eq!(v["mode"], "running");
        assert!(v["remainingSec"].as_u64().unwrap() > 0);
    }
}

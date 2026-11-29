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
    let active = ctx.db.read(sessions::active)?;
    let Some(mut session) = active else {
        // 空闲心跳只声明「没有会话」；其余字段给 0 而不是省略，消费方不必写空值分支。
        ctx.bus.emit_topic(
            topic::SESSION_TICK,
            serde_json::json!({ "hasSession": false, "remainingSec": 0, "overtimeSec": 0 }),
        );
        publish_bar_state(ctx, None)?;
        return Ok(TickOutcome::idle());
    };

    let now = ctx.clock.now();
    let elapsed = elapsed_sec(&session, now);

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
        let id = session.id;
        let result = ctx
            .db
            .write_tx_ret(move |tx| sessions::apply_event_in_tx(tx, id, event, elapsed, now));
        match result {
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
                    "session state transition failed; will retry next tick"
                );
            }
        }
    }

    let elapsed = elapsed_sec(&session, now);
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
            "remainingSec": remaining,
            "overtimeSec": session.overtime_sec(elapsed),
            "overtime": overtime,
            "state": session.state.as_str(),
        }),
    );

    publish_bar_state(ctx, Some((&session, elapsed)))?;

    Ok(outcome)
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

/// 已用秒数。
///
/// `actual_sec` 是**已完成区间**的累计，`started_at` 是当前这一段的起点：
/// 暂停时把已用量固化进 `actual_sec`，继续时把 `started_at` 重置为恢复时刻。
/// 因此暂停期间已用量冻结，恢复后也不会把暂停的时长算进去。
pub fn elapsed_sec(session: &adhd_domain::session::Session, now: adhd_domain::Timestamp) -> u32 {
    if session.ended_at.is_some() || session.state == SessionState::Finished {
        return session.actual_sec;
    }
    if session.state == SessionState::Paused {
        return session.actual_sec;
    }
    let delta = now.signed_duration_since(session.started_at);
    session
        .actual_sec
        .saturating_add(delta.num_seconds().clamp(0, u32::MAX as i64) as u32)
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
                }
                _ = fullscreen.tick() => {
                    hidden_for_fullscreen =
                        reconcile_fullscreen(&ctx, hidden_for_fullscreen).await;
                }
                _ = quota.tick() => {
                    // 配额按本地自然日重置：跨过零点就清零，而不是满 24 小时。
                    let today = ctx.clock.today_local().to_string();
                    if let Some(ai) = ctx.ai.as_ref() {
                        ai.reset_daily_budget(&today);
                    }
                }
            }
        }
    })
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

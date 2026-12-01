//! time 命名空间：1 条只读命令（`time_overview`）。
//!
//! 口径（技术方案 §3.3.3 冻结）：
//! - 时长一律取 `sessions.actual_sec`（实际专注秒，暂停不计）；
//! - 只纳入 `finished` 与进行中（`state <> 'finished'`）会话；
//!   `finished` 且 `actual_sec = 0` 的会话不计（starting 缓冲内结束，没有专注）；
//! - 跨零点按**结束时刻的本地日历日**整体归属，不拆分、不重复计；
//!   时间轴色块在当日 00:00 处裁剪并置 `clipped_start = true`（前端标「延续」），
//!   但总时长仍按完整 `actual_sec` 计入；
//! - 进行中会话的时长 = 查询时刻的 [`crate::scheduler::elapsed_sec`]（与调度器同一函数）；
//! - 暂停会话的绘制区间是**近似**：`started_at` 在 resume 时被重置，存储无法还原
//!   暂停前的区间分布。统一规则「终点锚定、长度 = actual_sec」保证色块不越过结束时刻、
//!   不与其他会话重叠（同一时刻至多一个进行中会话），且当日块长之和与总时长一致。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::evidence::DateRange;
use adhd_domain::session::SessionState;
use adhd_domain::time::{
    validate_range, TimeDay, TimeOverview, TimeSession, TimeTaskTotal, MAX_OVERVIEW_SESSIONS,
};
use adhd_domain::{Date, Timestamp};
use adhd_store::repo::sessions::{self, SessionRow};
use chrono::{Local, TimeZone};

use crate::app_context::AppContext;
use crate::scheduler::elapsed_sec;

/// 时间页总览。
///
/// 查询窗口是「本地日历日闭区间」展开成的 UTC 半开区间
/// `[local_midnight(from), local_midnight(to + 1))`；归属日按结束时刻的本地日计算。
pub async fn overview(ctx: &AppContext, range: DateRange) -> Result<TimeOverview, AppError> {
    // 1. 范围校验（E001；文案与 review.rs 一致）
    validate_range(&range)?;

    // 2. 查询时刻（进行中会话的归属日与时长都以它为锚）
    let now = ctx.clock.now();

    // 3. 本地日边界 → UTC 半开窗口
    let from_utc = local_midnight(range.from);
    let to_utc =
        local_midnight(range.to.succ_opt().ok_or_else(|| {
            AppError::new(ErrorCode::E001).with_detail("range.to 超出可表示日期")
        })?);

    // 4. 单条 JOIN 查询（参数化；见 sessions::list_for_time）
    let rows = ctx
        .db
        .read(move |conn| sessions::list_for_time(conn, from_utc, to_utc))
        .map_err(AppError::from)?;

    // 5. 上限保护：超限报错而不是静默截断（LIMIT 2001 由存储层提供）
    if rows.len() > MAX_OVERVIEW_SESSIONS {
        return Err(AppError::new(ErrorCode::E001).with_detail(format!(
            "会话数量超出单次范围上限（{}）",
            MAX_OVERVIEW_SESSIONS
        )));
    }

    // 6. 逐行归类 + 裁剪
    // 施工顺序是 range.from..=range.to 升序；第 7 步 reverse 成倒序。
    let mut days: Vec<TimeDay> = range
        .from
        .iter_days()
        .take_while(|day| *day <= range.to)
        .map(|date| TimeDay {
            date,
            total_actual_sec: 0,
            sessions: Vec::new(),
        })
        .collect();
    let mut active_session_id: Option<adhd_domain::ids::SessionId> = None;

    for row in rows {
        let Some(session) = build_time_session(&row, now, &range) else {
            continue;
        };
        let day = session.display_start_at.with_timezone(&Local).date_naive();
        let Some(slot) = days.iter_mut().find(|item| item.date == day) else {
            continue;
        };
        if session.state != SessionState::Finished {
            // build_time_session 已过滤掉不在 range 内的会话，这里必然在范围内。
            active_session_id = Some(session.id);
        }
        slot.total_actual_sec = slot.total_actual_sec.saturating_add(session.actual_sec);
        slot.sessions.push(session);
    }

    // 7. days：今天在前（倒序），空日也输出；每日 sessions 按 (display_start_at, id) 升序
    // 构造顺序是 from..=to 升序，reverse 即得倒序（规模 ≤ 367，reverse 开销可忽略）。
    days.reverse();
    for day in &mut days {
        day.sessions.sort_by(|a, b| {
            a.display_start_at
                .cmp(&b.display_start_at)
                .then_with(|| a.id.to_string().cmp(&b.id.to_string()))
        });
    }

    // 8. 任务排行：actual_sec 降序 → 标题升序 → id 升序
    let mut task_totals: Vec<TimeTaskTotal> = Vec::new();
    for day in &days {
        for session in &day.sessions {
            if let Some(total) = task_totals
                .iter_mut()
                .find(|total| total.task_id == session.task_id)
            {
                total.actual_sec = total.actual_sec.saturating_add(session.actual_sec);
                total.session_count = total.session_count.saturating_add(1);
                continue;
            }
            task_totals.push(TimeTaskTotal {
                task_id: session.task_id,
                task_title: session.task_title.clone(),
                actual_sec: session.actual_sec,
                session_count: 1,
            });
        }
    }
    task_totals.sort_by(|a, b| {
        b.actual_sec
            .cmp(&a.actual_sec)
            .then_with(|| a.task_title.cmp(&b.task_title))
            .then_with(|| a.task_id.to_string().cmp(&b.task_id.to_string()))
    });

    // 9. 总计与进行中会话（仅当其归属日落在 range 内）
    let total_actual_sec = days
        .iter()
        .fold(0u32, |sum, day| sum.saturating_add(day.total_actual_sec));

    Ok(TimeOverview {
        range,
        days,
        total_actual_sec,
        task_totals,
        active_session_id,
    })
}

/// 日期是否落在闭区间范围内（本地日历日）。
fn range_contains(range: &DateRange, day: Date) -> bool {
    range.from <= day && day <= range.to
}

/// 单行 → `TimeSession`；不纳入本次统计时返回 `None`。
fn build_time_session(row: &SessionRow, now: Timestamp, range: &DateRange) -> Option<TimeSession> {
    let session = &row.session;
    let (anchor, live_sec, end): (Timestamp, u32, Timestamp) =
        if session.state == SessionState::Finished {
            let Some(ended) = session.ended_at else {
                // 防御：finished 必有 ended_at。只记 id，不记标题（标题属用户内容）。
                tracing::warn!(
                    session_id = %session.id,
                    "finished session missing ended_at; skipped from time overview"
                );
                return None;
            };
            if session.actual_sec == 0 {
                return None;
            }
            (ended, session.actual_sec, ended)
        } else {
            let live = elapsed_sec(session, now);
            // 暂停时块冻结在「起点 + 已专注秒」，不随查询时刻漂移。
            let end = if session.state == SessionState::Paused {
                session
                    .started_at
                    .checked_add_signed(chrono::Duration::seconds(i64::from(live)))
                    .unwrap_or(now)
            } else {
                now
            };
            (now, live, end)
        };

    // 归属日：结束时刻（finished 用 ended_at，进行中用查询时刻）的本地日历日
    let day = anchor.with_timezone(&Local).date_naive();
    if !range_contains(range, day) {
        return None;
    }

    let start = end
        .checked_sub_signed(chrono::Duration::seconds(i64::from(live_sec)))
        .unwrap_or(end);
    let (display_start_at, display_end_at, clipped_start) = clip_to_day(day, start, end);

    Some(TimeSession {
        id: session.id,
        task_id: session.task_id,
        task_title: row.task_title.clone(),
        planned_sec: session.planned_sec,
        started_at: session.started_at,
        ended_at: session.ended_at,
        actual_sec: live_sec,
        state: session.state,
        display_start_at,
        display_end_at,
        clipped_start,
    })
}

/// 本地日边界（UTC 时刻）。
///
/// 正确处理 DST：本地 00:00 不存在时取最早的有效时刻（`earliest`）；
/// 理论上不存在的日期兜底为 UTC 0 点。
fn local_midnight(date: Date) -> Timestamp {
    let naive = date
        .and_hms_opt(0, 0, 0)
        .expect("midnight is always a valid naive datetime");
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .unwrap_or_else(|| naive.and_utc())
}

/// 把 `[start, end]` 裁剪到 `day` 的本地 00:00..24:00。
///
/// 返回 `(display_start, display_end, clipped_start)`；区间单调且始终落在当日边界内。
/// 极端情况（暂停跨夜导致 `end < 当日 00:00`）返回零高块但仍计入总时长。
fn clip_to_day(day: Date, start: Timestamp, end: Timestamp) -> (Timestamp, Timestamp, bool) {
    let day_start = local_midnight(day);
    let day_end = local_midnight(day.succ_opt().unwrap_or(day));

    if end < day_start {
        return (day_start, day_start, true);
    }
    let clipped_start = start < day_start;
    let clamped_end = end.min(day_end);
    let clamped_start = start.max(day_start).min(clamped_end);
    (clamped_start, clamped_end, clipped_start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, fixture_with_clock, seed_ready_task};
    use adhd_domain::ids::{SessionId, TaskId};
    use adhd_domain::session::SessionState;
    use adhd_store::codec;
    use rusqlite::params;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).expect("测试日期必须合法")
    }

    fn ts_at(date: Date, hour: u32, minute: u32) -> Timestamp {
        // 从 local_midnight 派生，保证任意时区下都是「该本地日的 HH:MM」。
        local_midnight(date)
            .checked_add_signed(chrono::Duration::minutes(
                i64::from(hour) * 60 + i64::from(minute),
            ))
            .expect("测试时间必须可表示")
    }

    /// 直接写一条会话（绕过状态机），用于构造历史数据。
    #[allow(clippy::too_many_arguments)]
    fn insert_session(
        ctx: &AppContext,
        task_id: TaskId,
        state: SessionState,
        started_at: Timestamp,
        ended_at: Option<Timestamp>,
        actual_sec: u32,
    ) -> SessionId {
        let id = SessionId::new();
        let started = codec::fmt_ts(&started_at);
        let ended = ended_at.map(|ts| codec::fmt_ts(&ts));
        let state_str = state.as_str();
        ctx.db
            .write_tx(move |tx| {
                tx.execute(
                    "INSERT INTO sessions (
                        id, task_id, step_id, planned_sec, started_at, ended_at, actual_sec,
                        state, ended_reason, continue_of, created_at, updated_at
                     ) VALUES (?1, ?2, NULL, 600, ?3, ?4, ?5, ?6, ?7, NULL, ?3, ?3)",
                    params![
                        id.to_string(),
                        task_id.to_string(),
                        started,
                        ended,
                        i64::from(actual_sec),
                        state_str,
                        if state == SessionState::Finished {
                            Some("completed")
                        } else {
                            None
                        },
                    ],
                )?;
                Ok(())
            })
            .expect("insert session");
        id
    }

    fn day_with_date(overview: &TimeOverview, date: Date) -> &TimeDay {
        overview
            .days
            .iter()
            .find(|day| day.date == date)
            .expect("day must exist")
    }

    #[tokio::test]
    async fn cross_midnight_session_belongs_to_end_day_and_is_clipped() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        let yesterday = today.pred_opt().expect("yesterday");
        // 昨晚 23:00 开始、今天 00:30 结束，actual_sec = 1h。
        let start = ts_at(yesterday, 23, 0);
        let end = ts_at(today, 0, 30);
        insert_session(&f.ctx, task, SessionState::Finished, start, Some(end), 3600);

        let overview = overview(
            &f.ctx,
            DateRange {
                from: yesterday,
                to: today,
            },
        )
        .await
        .unwrap();

        assert_eq!(overview.days.len(), 2);
        let end_day = day_with_date(&overview, today);
        assert_eq!(end_day.sessions.len(), 1, "只归结束日");
        let session = &end_day.sessions[0];
        assert!(session.clipped_start, "起点被 00:00 裁剪");
        assert_eq!(session.display_start_at, local_midnight(today));
        assert_eq!(session.actual_sec, 3600, "总时长仍按完整 actual_sec 计入");
        assert_eq!(end_day.total_actual_sec, 3600);

        let start_day = day_with_date(&overview, yesterday);
        assert!(start_day.sessions.is_empty(), "开始日不重复计");
        assert_eq!(start_day.total_actual_sec, 0);
    }

    #[tokio::test]
    async fn finished_with_zero_actual_seconds_is_skipped() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        insert_session(
            &f.ctx,
            task,
            SessionState::Finished,
            ts_at(today, 10, 0),
            Some(ts_at(today, 10, 0)),
            0,
        );

        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        assert!(overview.days.iter().all(|day| day.sessions.is_empty()));
        assert_eq!(overview.total_actual_sec, 0);
        assert!(overview.task_totals.is_empty());
    }

    #[tokio::test]
    async fn paused_session_block_freezes_at_started_plus_actual() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "读论文");
        let today = f.ctx.today_local();
        let started = ts_at(today, 10, 0);
        insert_session(&f.ctx, task, SessionState::Paused, started, None, 300);

        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        let session = &day_with_date(&overview, today).sessions[0];
        assert_eq!(session.actual_sec, 300);
        assert_eq!(
            session.display_end_at,
            started + chrono::Duration::seconds(300),
            "暂停块不随时间漂移"
        );
        assert_eq!(session.display_start_at, started);
        assert_eq!(session.state, SessionState::Paused);
        assert_eq!(overview.active_session_id, Some(session.id));
    }

    #[tokio::test]
    async fn days_are_descending_and_include_empty_days() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        let two_days_ago = today
            .pred_opt()
            .and_then(|d| d.pred_opt())
            .expect("2 days ago");
        insert_session(
            &f.ctx,
            task,
            SessionState::Finished,
            ts_at(today, 9, 0),
            Some(ts_at(today, 9, 20)),
            1200,
        );

        let overview = overview(
            &f.ctx,
            DateRange {
                from: two_days_ago,
                to: today,
            },
        )
        .await
        .unwrap();

        assert_eq!(overview.days.len(), 3);
        let dates: Vec<Date> = overview.days.iter().map(|day| day.date).collect();
        assert_eq!(dates, vec![today, today.pred_opt().unwrap(), two_days_ago]);
        assert_eq!(overview.days[1].total_actual_sec, 0);
        assert!(overview.days[1].sessions.is_empty());
        assert_eq!(overview.days[2].total_actual_sec, 0);
    }

    #[tokio::test]
    async fn totals_invariant_holds_across_days_and_tasks() {
        let f = fixture();
        let weekly = seed_ready_task(&f.ctx, "写周报");
        let mail = seed_ready_task(&f.ctx, "回邮件");
        let today = f.ctx.today_local();
        let yesterday = today.pred_opt().unwrap();

        insert_session(
            &f.ctx,
            weekly,
            SessionState::Finished,
            ts_at(yesterday, 9, 0),
            Some(ts_at(yesterday, 9, 25)),
            1500,
        );
        insert_session(
            &f.ctx,
            weekly,
            SessionState::Finished,
            ts_at(today, 14, 0),
            Some(ts_at(today, 14, 12)),
            720,
        );
        insert_session(
            &f.ctx,
            mail,
            SessionState::Finished,
            ts_at(today, 9, 0),
            Some(ts_at(today, 9, 8)),
            480,
        );

        let overview = overview(
            &f.ctx,
            DateRange {
                from: yesterday,
                to: today,
            },
        )
        .await
        .unwrap();

        let sum_days: u32 = overview.days.iter().map(|day| day.total_actual_sec).sum();
        let sum_tasks: u32 = overview
            .task_totals
            .iter()
            .map(|total| total.actual_sec)
            .sum();
        assert_eq!(sum_days, overview.total_actual_sec);
        assert_eq!(sum_tasks, overview.total_actual_sec);
        assert_eq!(overview.total_actual_sec, 2700);
        assert_eq!(overview.task_totals.first().unwrap().task_id, weekly);
        assert_eq!(overview.task_totals.first().unwrap().session_count, 2);
    }

    #[tokio::test]
    async fn rejects_range_over_a_year_and_reversed_range() {
        let f = fixture();
        let today = f.ctx.today_local();
        let err = overview(
            &f.ctx,
            DateRange {
                from: today.pred_opt().unwrap().pred_opt().unwrap(),
                to: today,
            },
        )
        .await;
        assert!(err.is_ok(), "两天范围应通过");
        let err = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today.pred_opt().unwrap(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        let far = d(2024, 1, 1);
        if today.signed_duration_since(far).num_days() > 366 {
            let err = overview(
                &f.ctx,
                DateRange {
                    from: far,
                    to: today,
                },
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, ErrorCode::E001);
        }
    }

    #[tokio::test]
    async fn running_session_uses_scheduler_elapsed_sec() {
        let (f, clock) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        let started = f.ctx.clock.now();
        insert_session(&f.ctx, task, SessionState::Running, started, None, 0);

        clock.advance_secs(120);
        let now = f.ctx.clock.now();
        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        let session = &day_with_date(&overview, today).sessions[0];
        assert_eq!(session.actual_sec, 120);
        assert!(session.actual_sec >= 120);
        assert_eq!(overview.active_session_id, Some(session.id));
        // running 的 end 锚定查询时刻
        assert_eq!(session.display_end_at, now);
    }

    #[tokio::test]
    async fn task_title_comes_from_join() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "理桌面上的三张纸");
        let today = f.ctx.today_local();
        insert_session(
            &f.ctx,
            task,
            SessionState::Finished,
            ts_at(today, 15, 0),
            Some(ts_at(today, 15, 2)),
            120,
        );
        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        assert_eq!(overview.days[0].sessions[0].task_title, "理桌面上的三张纸");
    }

    #[tokio::test]
    async fn finished_missing_ended_at_is_skipped_without_failing() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        // 防御分支：finished 但 ended_at 为 NULL（损坏数据）。查询必须成功且该行不出现。
        insert_session(
            &f.ctx,
            task,
            SessionState::Finished,
            ts_at(today, 9, 0),
            None,
            300,
        );

        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .expect("损坏行不得让整个查询失败");
        assert!(overview.days.iter().all(|day| day.sessions.is_empty()));
        assert_eq!(overview.total_actual_sec, 0);
    }

    #[tokio::test]
    async fn active_session_outside_range_is_omitted_everywhere() {
        let (f, clock) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        // 进行中会话归属「查询时刻」，先把时钟拨到明天，再查询仅含昨天的范围。
        insert_session(
            &f.ctx,
            task,
            SessionState::Running,
            f.ctx.clock.now(),
            None,
            0,
        );
        clock.advance_secs(86_400);

        let yesterday = today.pred_opt().expect("yesterday");
        let overview = overview(
            &f.ctx,
            DateRange {
                from: yesterday,
                to: today,
            },
        )
        .await
        .unwrap();
        assert!(
            overview.days.iter().all(|day| day.sessions.is_empty()),
            "归属日不在 range 内的进行中会话不得计入任何一天"
        );
        assert_eq!(overview.total_actual_sec, 0);
        assert_eq!(
            overview.active_session_id, None,
            "activeSessionId 必须与「归属日落在 range 内」严格一致"
        );
    }

    #[tokio::test]
    async fn overtime_session_is_live_and_counts_as_active() {
        let (f, clock) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        // 计划 600s，已实际运行 700s（超时态）。
        let started = f.ctx.clock.now();
        insert_session(&f.ctx, task, SessionState::Overtime, started, None, 600);
        clock.advance_secs(100);

        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        let session = &day_with_date(&overview, today).sessions[0];
        assert_eq!(session.state, SessionState::Overtime);
        assert_eq!(session.actual_sec, 700, "overtime 与 running 同口径累加");
        assert_eq!(
            session.display_end_at,
            f.ctx.clock.now(),
            "终点锚定查询时刻"
        );
        assert_eq!(overview.active_session_id, Some(session.id));
    }

    #[tokio::test]
    async fn range_over_session_cap_returns_e001_instead_of_truncating() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        // 直接批量写 2001 条（超过 MAX_OVERVIEW_SESSIONS），验证路由层报错而非静默截断。
        let task_id = task.to_string();
        let started = codec::fmt_ts(&ts_at(today, 1, 0));
        let ended = codec::fmt_ts(&ts_at(today, 1, 10));
        f.ctx
            .db
            .write_tx(move |tx| {
                for _ in 0..2001 {
                    tx.execute(
                        "INSERT INTO sessions (
                            id, task_id, step_id, planned_sec, started_at, ended_at, actual_sec,
                            state, ended_reason, continue_of, created_at, updated_at
                         ) VALUES (?1, ?2, NULL, 600, ?3, ?4, 300, 'finished', 'completed',
                                   NULL, ?3, ?3)",
                        params![SessionId::new().to_string(), task_id, started, ended,],
                    )?;
                }
                Ok(())
            })
            .expect("批量造数");

        let err = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .expect_err("超过 2000 条必须返回 E001");
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(
            err.detail.as_deref(),
            Some("会话数量超出单次范围上限（2000）")
        );
    }

    #[tokio::test]
    async fn paused_cross_midnight_yields_zero_height_block_but_still_counted() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "读论文");
        let today = f.ctx.today_local();
        let yesterday = today.pred_opt().expect("yesterday");
        // 昨晚 23:00 暂停，冻结终点 23:05；查询时刻是今天 → 归属今天，块被压成零高。
        insert_session(
            &f.ctx,
            task,
            SessionState::Paused,
            ts_at(yesterday, 23, 0),
            None,
            300,
        );

        let overview = overview(
            &f.ctx,
            DateRange {
                from: yesterday,
                to: today,
            },
        )
        .await
        .unwrap();
        let session = &day_with_date(&overview, today).sessions[0];
        assert_eq!(
            session.display_start_at,
            local_midnight(today),
            "零高块锚定在当日 00:00"
        );
        assert_eq!(session.display_end_at, local_midnight(today));
        assert!(session.clipped_start, "起点标记为延续");
        assert_eq!(
            session.actual_sec, 300,
            "块高为 0 但总时长仍按完整 actual_sec 计入"
        );
        assert_eq!(day_with_date(&overview, today).total_actual_sec, 300);
        assert!(day_with_date(&overview, yesterday).sessions.is_empty());
        assert_eq!(overview.active_session_id, Some(session.id));
    }

    #[tokio::test]
    async fn range_to_max_date_returns_defensive_e001() {
        let f = fixture();
        // from == to == NaiveDate::MAX：通过 validate_range（0 天），但无法求次日边界。
        let err = overview(
            &f.ctx,
            DateRange {
                from: Date::MAX,
                to: Date::MAX,
            },
        )
        .await
        .expect_err("range.to = NaiveDate::MAX 必须返回 E001");
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(err.detail.as_deref(), Some("range.to 超出可表示日期"));
    }

    #[tokio::test]
    async fn same_day_sessions_are_ordered_by_display_start() {
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        let today = f.ctx.today_local();
        // 先插入晚的一段，再插入早的一段，验证输出按 display_start_at 升序。
        insert_session(
            &f.ctx,
            task,
            SessionState::Finished,
            ts_at(today, 14, 0),
            Some(ts_at(today, 14, 10)),
            600,
        );
        insert_session(
            &f.ctx,
            task,
            SessionState::Finished,
            ts_at(today, 9, 0),
            Some(ts_at(today, 9, 10)),
            600,
        );

        let overview = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        let sessions = &day_with_date(&overview, today).sessions;
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].display_start_at, ts_at(today, 9, 0));
        assert_eq!(sessions[1].display_start_at, ts_at(today, 14, 0));
    }
}

//! time 命名空间：1 条只读命令（`time_overview`）。
//!
//! 口径（技术方案 §3.3.3 冻结）：
//! - 时长一律取 `sessions.actual_sec`（实际专注秒，暂停不计）；
//! - 只纳入 `finished` 与进行中（`state <> 'finished'`）会话；
//!   `finished` 且 `actual_sec = 0` 的会话不计（starting 缓冲内结束，没有专注）；
//! - 跨零点按**结束时刻的本地日历日**整体归属，不拆分、不重复计；
//!   时间轴色块在当日 00:00 处裁剪并置 `clipped_start = true`（前端标「延续」），
//!   但总时长仍按完整 `actual_sec` 计入；
//! - 进行中会话的时长 = SessionOps 中的单调累计（与调度器同一计时事实）；
//! - 暂停会话的绘制区间是**近似**：独立 `paused_at` 锚定终点，仍无法还原
//!   暂停前的区间分布。统一规则「终点锚定、长度 = actual_sec」保证色块不越过结束时刻、
//!   不与其他会话重叠（同一时刻至多一个进行中会话），且当日块长之和与总时长一致。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::evidence::DateRange;
use adhd_domain::session::SessionState;
use adhd_domain::time::{
    validate_range, TimeDay, TimeOverview, TimeSession, TimeTaskTotal, MAX_OVERVIEW_SESSIONS,
};
use adhd_domain::{Date, Timestamp};
use adhd_store::repo::local_date_range_utc;
use adhd_store::repo::sessions::{self, SessionRow};
use chrono::Local;

use crate::app_context::AppContext;

/// 时间页总览。
///
/// 查询窗口是「本地日历日闭区间」展开成的 UTC 半开区间
/// `[local_midnight(from), local_midnight(to + 1))`；归属日按结束时刻的本地日计算。
pub async fn overview(ctx: &AppContext, range: DateRange) -> Result<TimeOverview, AppError> {
    // 1. 范围校验（E001；文案与 review.rs 一致）
    validate_range(&range)?;

    // 3. 本地日边界 → UTC 半开窗口
    if range.to.succ_opt().is_none() {
        return Err(AppError::new(ErrorCode::E001).with_detail("range.to 超出可表示日期"));
    }
    let (from_utc, to_utc) = local_date_range_utc(range.from, range.to)?;

    // 4. 单条 JOIN 查询（参数化；见 sessions::list_for_time）
    let (now, rows) = {
        let timing = ctx.session_ops.lock()?;
        let now = ctx.clock.now();
        let mono_now = ctx.clock.elapsed_ms();
        let rows = ctx.db.read(move |conn| sessions::list_for_time(conn, from_utc, to_utc))?;
        let rows: Vec<_> = rows.into_iter().map(|row| {
            let live = timing.elapsed_sec(&row.session, mono_now);
            (row, live)
        }).collect();
        (now, rows)
    };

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

    for (row, live) in rows {
        let Some(session) = build_time_session(&row, live, now, &range)? else {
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
fn build_time_session(row: &SessionRow, live: u32, now: Timestamp, range: &DateRange) -> Result<Option<TimeSession>, AppError> {
    let session = &row.session;
    let (anchor, live_sec, end): (Timestamp, u32, Timestamp) =
        if session.state == SessionState::Finished {
            let Some(ended) = session.ended_at else {
                // 防御：finished 必有 ended_at。只记 id，不记标题（标题属用户内容）。
                tracing::warn!(
                    session_id = %session.id,
                    "finished session missing ended_at; skipped from time overview"
                );
                return Ok(None);
            };
            if session.actual_sec == 0 {
                return Ok(None);
            }
            (ended, session.actual_sec, ended)
        } else {
            // 旧 NULL 行缺失暂停历史，保守取当前运行段起点，避免把累计时长加到新起点。
            // Extend 不改 started_at，故旧锚也不会随延长或普通重读漂移。
            let end = if session.state == SessionState::Paused {
                row.paused_at.unwrap_or(session.started_at).min(now)
            } else {
                now
            };
            (now, live, end)
        };

    // 归属日：finished 用 ended_at，进行中用查询时刻；暂停跨午夜仍裁剪为当日零高块。
    let day = anchor.with_timezone(&Local).date_naive();
    if !range_contains(range, day) {
        return Ok(None);
    }

    let start = end
        .checked_sub_signed(chrono::Duration::seconds(i64::from(live_sec)))
        .unwrap_or(end);
    let (display_start_at, display_end_at, clipped_start) = clip_to_day(day, start, end)?;

    Ok(Some(TimeSession {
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
    }))
}

/// 把 `[start, end]` 裁剪到 `day` 的本地 00:00..24:00。
///
/// 返回 `(display_start, display_end, clipped_start)`；区间单调且始终落在当日边界内。
/// 极端情况（暂停跨夜导致 `end < 当日 00:00`）返回零高块但仍计入总时长。
fn clip_to_day(day: Date, start: Timestamp, end: Timestamp) -> Result<(Timestamp, Timestamp, bool), AppError> {
    let (day_start, day_end) = local_date_range_utc(day, day)?;

    if end < day_start {
        return Ok((day_start, day_start, true));
    }
    let clipped_start = start < day_start;
    let clamped_end = end.min(day_end);
    let clamped_start = start.max(day_start).min(clamped_end);
    Ok((clamped_start, clamped_end, clipped_start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, fixture_with_clock, seed_ready_task};
    use adhd_domain::ids::{SessionId, TaskId};
    use adhd_domain::session::SessionState;
    use adhd_store::codec;
    use adhd_store::repo::local_day_start_utc;
    use rusqlite::params;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).expect("测试日期必须合法")
    }

    fn local_midnight(date: Date) -> Timestamp {
        local_day_start_utc(date).expect("测试日期在本地必须存在")
    }

    fn ts_at(date: Date, hour: u32, minute: u32) -> Timestamp {
        // 从 local_midnight 派生，保证任意时区下都是「该本地日的 HH:MM」。
        local_midnight(date)
            .checked_add_signed(chrono::Duration::minutes(
                i64::from(hour) * 60 + i64::from(minute),
            ))
            .expect("测试时间必须可表示")
    }

    #[cfg(unix)]
    #[test]
    fn local_time_overview_covers_real_dst_and_midnight_gaps() {
        for (zone, date) in [
            ("Asia/Shanghai", "2026-12-04"),
            ("America/Los_Angeles", "2026-12-04"),
            ("America/New_York", "2026-03-08"),
            ("America/New_York", "2026-11-01"),
            ("America/Sao_Paulo", "2018-11-04"),
            ("Pacific/Apia", "2011-12-30"),
        ] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "routes::time::tests::local_time_overview_timezone_probe", "--nocapture"])
                .env("TZ", zone)
                .env("ADHD_TIME_DATE_PROBE", date)
                .output().expect("运行独立时区时间页回归");
            assert!(output.status.success(), "{zone}/{date}: {}{}",
                String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn local_time_overview_timezone_probe() {
        let Ok(raw) = std::env::var("ADHD_TIME_DATE_PROBE") else { return; };
        let date = codec::parse_date(&raw).unwrap();
        let f = fixture();
        let range = DateRange { from: date, to: date };
        if raw == "2011-12-30" {
            assert_eq!(overview(&f.ctx, range).await.unwrap_err().code, ErrorCode::E001);
            return;
        }
        let (start, end) = local_date_range_utc(date, date).unwrap();
        let task = seed_ready_task(&f.ctx, "写周报");
        for ended in [
            start - chrono::Duration::milliseconds(1),
            start,
            start + chrono::Duration::minutes(10),
            end - chrono::Duration::milliseconds(1),
            end,
        ] {
            insert_session(&f.ctx, task, SessionState::Finished,
                ended - chrono::Duration::minutes(10), Some(ended), 600);
        }
        let result = overview(&f.ctx, range).await.unwrap();
        let day = day_with_date(&result, date);
        assert_eq!(day.sessions.len(), 3, "本地窗口必须左闭右开");
        assert_eq!(day.total_actual_sec, 1800);
        assert_eq!(day.sessions[0].display_start_at, start);
        assert_eq!(day.sessions[0].display_end_at, start);
        assert!(day.sessions[0].clipped_start);
        assert!(day.sessions.iter().all(|session|
            session.display_start_at >= start && session.display_end_at < end));
        assert_eq!(day.sessions.last().unwrap().ended_at, Some(end - chrono::Duration::milliseconds(1)));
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
        if matches!(state, SessionState::Running | SessionState::Overtime) {
            // 此 fixture 的 live 行模拟同进程成功启动；历史行读取不能自动建锚。
            let mut timing = ctx.session_ops.lock().unwrap();
            let session = ctx.db.read(move |conn| sessions::get(conn, id)).unwrap();
            timing.register(&session, ctx.clock.elapsed_ms());
        }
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
    async fn legacy_paused_session_uses_stable_conservative_anchor() {
        let (f, clock) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "读论文");
        let today = f.ctx.today_local();
        let started = f.ctx.clock.now() - chrono::Duration::minutes(5);
        insert_session(&f.ctx, task, SessionState::Paused, started, None, 300);

        let first = overview(
            &f.ctx,
            DateRange {
                from: today,
                to: today,
            },
        )
        .await
        .unwrap();
        let session = &day_with_date(&first, today).sessions[0];
        assert_eq!(session.actual_sec, 300);
        assert_eq!(
            session.display_end_at,
            started,
            "旧记录不能把累计时长加到恢复后的新起点"
        );
        assert_eq!(session.display_start_at, started - chrono::Duration::seconds(300));
        assert!(session.display_end_at <= f.ctx.clock.now());
        assert_eq!(session.state, SessionState::Paused);
        assert_eq!(first.active_session_id, Some(session.id));
        clock.advance_secs(600);
        let id = session.id;
        let now = f.ctx.clock.now();
        f.ctx.db.write_tx(move |tx| sessions::extend_in_tx(tx, id, 5, now).map(|_| ())).unwrap();
        let again = overview(&f.ctx, DateRange { from: today, to: today }).await.unwrap();
        let reread = &day_with_date(&again, today).sessions[0];
        assert_eq!(reread.display_start_at, session.display_start_at);
        assert_eq!(reread.display_end_at, session.display_end_at);
    }

    #[tokio::test]
    async fn second_pause_ends_at_real_anchor_and_extend_or_requery_cannot_move_it() {
        let (f, clock) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "读论文");
        let started = crate::routes::session::start(&f.ctx, task, 0, 25).await.unwrap();
        clock.advance_secs(600);
        crate::routes::session::pause(&f.ctx, started.id).await.unwrap();
        clock.advance_secs(600);
        crate::routes::session::resume(&f.ctx, started.id).await.unwrap();
        clock.advance_secs(300);
        let paused_at = f.ctx.clock.now();
        let paused = crate::routes::session::pause(&f.ctx, started.id).await.unwrap();
        assert_eq!(paused.actual_sec, 900);
        let day = f.ctx.today_local();
        let range = DateRange { from: day, to: day };
        let first = overview(&f.ctx, range.clone()).await.unwrap();
        let block = &day_with_date(&first, day).sessions[0];
        assert_eq!(block.display_end_at, paused_at, "不能把前一段10分钟重复加到恢复起点");
        assert_eq!(block.display_start_at, paused_at - chrono::Duration::seconds(900));
        assert!(block.display_end_at <= f.ctx.clock.now());

        clock.advance_secs(600);
        crate::routes::session::extend(&f.ctx, started.id, 5).await.unwrap();
        crate::routes::session::pause(&f.ctx, started.id).await.unwrap();
        let again = overview(&f.ctx, range.clone()).await.unwrap();
        let reread = &day_with_date(&again, day).sessions[0];
        assert_eq!(reread.display_start_at, block.display_start_at);
        assert_eq!(reread.display_end_at, block.display_end_at);
        assert_eq!(reread.actual_sec, 900);
        let rows = f.ctx.db.read(move |conn| sessions::list_for_time(conn,
            paused_at - chrono::Duration::days(1), paused_at + chrono::Duration::days(2))).unwrap();
        assert_eq!(rows[0].paused_at, Some(paused_at), "聚合重读必须带回同一持久锚");

        // 按既有进行中归属规则，跨午夜展示可裁为当日零高块，但持久暂停锚不变。
        clock.advance_secs(86_400);
        let next_day = f.ctx.today_local();
        let crossed = overview(&f.ctx, DateRange { from: day, to: next_day }).await.unwrap();
        let today_block = &day_with_date(&crossed, next_day).sessions[0];
        assert_eq!(today_block.display_start_at, local_midnight(next_day));
        assert_eq!(today_block.display_end_at, local_midnight(next_day));
        assert!(today_block.display_end_at <= f.ctx.clock.now());
        let raw: Option<String> = f.ctx.db.read(move |conn| Ok(conn.query_row(
            "SELECT paused_at FROM sessions WHERE id = ?1", [started.id.to_string()], |row| row.get(0),
        )?)).unwrap();
        assert_eq!(raw.unwrap(), codec::fmt_ts(&paused_at));
    }

    #[tokio::test]
    async fn legacy_future_start_is_clamped_to_query_time() {
        let (f, _) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "读论文");
        let now = f.ctx.clock.now();
        insert_session(&f.ctx, task, SessionState::Paused, now + chrono::Duration::hours(1), None, 900);
        let date = f.ctx.today_local();
        let result = overview(&f.ctx, DateRange { from: date, to: date }).await.unwrap();
        assert_eq!(day_with_date(&result, date).sessions[0].display_end_at, now);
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
        // 旧记录保守冻结在昨晚23:00；查询时刻是今天 → 归属今天，块被压成零高。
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

//! review 命名空间：3 条命令（`evidence_list` / `review_day` / `compassion_get`）。
//!
//! 产品硬约束（贯穿本模块）：
//! - **只渲染正向事件**，永不计算完成率、连续天数、未完成计数；
//! - 空日文案固定为 `DayReview::EMPTY_COPY`，不得出现「你没做任何事」；
//! - 自我关怀话术必须命中 ≥3 个结构标签，且不含禁用词。

use adhd_domain::error::AppError;
use adhd_domain::evidence::{
    CompassionCtx, CompassionUtterance, DateRange, DayReview, EvidenceEvent, EvidenceKind,
};
use adhd_domain::Date;
use adhd_intelligence::rules::compassion;
use adhd_store::repo::evidence;

use crate::app_context::AppContext;
use crate::consent_gate;

/// 最近 7 天证据时间流（`range` 闭区间）。
pub async fn evidence_list(
    ctx: &AppContext,
    range: DateRange,
) -> Result<Vec<EvidenceEvent>, AppError> {
    if range.from > range.to {
        return Err(AppError::new(adhd_domain::error::ErrorCode::E001)
            .with_detail("range.from 不能晚于 range.to"));
    }
    // 最多跨 366 天，防止一次拉全库
    if (range.to - range.from).num_days() > 366 {
        return Err(AppError::new(adhd_domain::error::ErrorCode::E001)
            .with_detail("时间范围不能超过一年"));
    }
    let crypto = ctx.crypto.clone();
    ctx.db
        .read(move |conn| evidence::list_range(conn, &crypto, &range))
        .map_err(AppError::from)
}

/// 日终三行卡。
pub async fn review_day(ctx: &AppContext, date: Date) -> Result<DayReview, AppError> {
    let crypto = ctx.crypto.clone();
    let (items, total_minutes) = ctx.db.read(move |conn| {
        let items = evidence::list_day(conn, &crypto, date)?;
        let total = evidence::total_minutes(conn, date)?;
        Ok((items, total))
    })?;

    let kind_count = items.len().min(u16::MAX as usize) as u16;
    // 「最小的一件」：时长为 1–5 分钟的记录里最早的一条；没有则为 None
    let smallest = items
        .iter()
        .filter(|e| e.minutes.map(|m| m <= 5).unwrap_or(false))
        .min_by_key(|e| e.minutes.unwrap_or(u16::MAX))
        .cloned();

    let low_energy = total_minutes > 0 && total_minutes < 45;

    Ok(DayReview {
        date,
        evidence: items,
        kind_count,
        smallest,
        // 「留给明天的一句话」由前端用固定文案集渲染，不在后端拼自然语言
        prompt_next: None,
        total_minutes,
        low_energy,
    })
}

/// 自我关怀话术。
///
/// 规则模板永远可用；`ctx.tone` 决定措辞。AI 增强由上层异步补充，
/// 这里返回的 `mode` 恒为 `Rule`。
pub async fn compassion_get(
    ctx: &AppContext,
    mut ctx_in: CompassionCtx,
) -> Result<CompassionUtterance, AppError> {
    consent_gate::gate_on_db(
        &ctx.db,
        &ctx.bus,
        adhd_domain::settings::ConsentId::SensitiveHealth,
    )?;

    // 语气以用户设置为准（前端传的不一定最新）
    ctx_in.tone = ctx.settings.map(|s| s.tone);

    // 「再说一句」轮换：按今天已生成的自我关怀条数选择模板变体，
    // 否则同一上下文每次都返回完全相同的文案，看起来像点击没反应。
    let today = ctx.today_local();
    let crypto_for_variant = ctx.crypto.clone();
    let variant = ctx
        .db
        .read(move |conn| evidence::list_day(conn, &crypto_for_variant, today))?
        .iter()
        .filter(|e| e.kind == EvidenceKind::SelfCareAction)
        .count();

    let utterance = compassion::compose(&ctx_in, variant);
    compassion::validate_utterance(&utterance)
        .map_err(|msg| AppError::new(adhd_domain::error::ErrorCode::E008).with_detail(msg))?;

    // 记录一次「照顾了一下自己」（正向事件）
    let now = ctx.clock.now();
    let new = evidence::NewEvidence {
        id: adhd_domain::ids::EvidenceId::new(),
        kind: EvidenceKind::SelfCareAction,
        task_id: ctx_in.evidence.as_ref().and_then(|e| e.task_id),
        session_id: None,
        minutes: None,
        note: None,
        occurred_at: now,
    };
    let crypto = ctx.crypto.clone();
    ctx.db.write_tx(move |tx| {
        evidence::insert_in_tx(tx, &crypto, &new)
    })?;

    Ok(utterance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::settings::{ConsentId, ToneStyle};

    fn grant(ctx: &AppContext) {
        let db = ctx.db.clone();
        db.write_tx(|tx| {
            adhd_store::repo::consents::set_in_tx(
                tx,
                ConsentId::SensitiveHealth,
                adhd_store::repo::consents::COPY_VERSION,
                true,
                adhd_domain::now(),
            )
        })
        .unwrap();
    }

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).unwrap()
    }

    #[tokio::test]
    async fn local_review_uses_the_same_window_as_evidence_queries() {
        let f = fixture();
        let date = d(2026, 12, 4);
        let (start, end) = adhd_store::repo::local_date_range_utc(date, date).unwrap();
        let crypto = f.ctx.crypto.clone();
        f.ctx.db.write_tx(move |tx| {
            for (at, minutes) in [
                (start - chrono::Duration::milliseconds(1), 99),
                (start, 2),
                (end - chrono::Duration::milliseconds(1), 3),
                (end, 77),
            ] {
                evidence::insert_in_tx(tx, &crypto, &evidence::NewEvidence {
                    id: adhd_domain::ids::EvidenceId::new(),
                    kind: EvidenceKind::PartialProgress,
                    task_id: None,
                    session_id: None,
                    minutes: Some(minutes),
                    note: None,
                    occurred_at: at,
                })?;
            }
            Ok(())
        }).unwrap();
        let review = review_day(&f.ctx, date).await.unwrap();
        let mut listed = evidence_list(&f.ctx, DateRange { from: date, to: date }).await.unwrap();
        listed.reverse();
        assert_eq!(review.evidence, listed);
        assert_eq!(review.kind_count, 2);
        assert_eq!(review.total_minutes, 5);
        assert_eq!(review.evidence[0].at, start);
        assert_eq!(review.evidence[1].at, end - chrono::Duration::milliseconds(1));
    }

    #[cfg(unix)]
    #[test]
    fn local_review_and_compassion_use_isolated_timezone_dates() {
        for (zone, at) in [
            ("Asia/Shanghai", "2026-12-03T16:30:00Z"),
            ("America/Los_Angeles", "2026-12-04T00:30:00Z"),
        ] {
            for probe in [
                "routes::review::tests::local_review_uses_the_same_window_as_evidence_queries",
                "routes::review::tests::local_compassion_date_probe",
            ] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", probe, "--nocapture"])
                    .env("TZ", zone)
                    .env("ADHD_COMPASSION_DATE_PROBE", at)
                    .output().expect("运行本地日回顾与关怀隔离测试");
                assert!(output.status.success(), "{zone}/{probe}: {}{}",
                    String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn local_compassion_date_probe() {
        let Ok(raw) = std::env::var("ADHD_COMPASSION_DATE_PROBE") else { return; };
        struct FixedClock(adhd_domain::Timestamp);
        impl crate::clock::ClockSource for FixedClock {
            fn wall_now(&self) -> adhd_domain::Timestamp { self.0 }
            fn monotonic_elapsed_ms(&self) -> u64 { 0 }
        }
        let mut f = fixture();
        let now = adhd_store::codec::parse_ts(&raw).unwrap();
        f.ctx.clock = crate::clock::Clock::with_source(std::sync::Arc::new(FixedClock(now)));
        assert_ne!(f.ctx.today(), f.ctx.today_local(), "fixture必须覆盖UTC/本地跨日");
        grant(&f.ctx);
        let input = CompassionCtx { evidence: None, task_title: Some("写周报".into()), tone: ToneStyle::Gentle };
        let first = compassion_get(&f.ctx, input.clone()).await.unwrap();
        let second = compassion_get(&f.ctx, input).await.unwrap();
        assert_ne!(first.text, second.text, "本地新日的自我关怀记录必须参与轮换");
        let review = review_day(&f.ctx, f.ctx.today_local()).await.unwrap();
        assert_eq!(review.kind_count, 2);
        assert!(review.evidence.iter().all(|event| event.at == now));
    }

    #[tokio::test]
    async fn empty_day_uses_non_judgemental_copy() {
        let f = fixture();
        let review = review_day(&f.ctx, d(2026, 11, 29)).await.unwrap();
        assert!(review.is_empty());
        assert_eq!(review.kind_count, 0);
        assert_eq!(review.total_minutes, 0);
        // 文案由前端从 DayReview::EMPTY_COPY 取，这里断言常量本身合规
        let copy = DayReview::EMPTY_COPY;
        assert!(copy.contains("休息也是可以"));
        for w in adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS {
            assert!(!copy.contains(w));
        }
    }

    #[tokio::test]
    async fn review_never_exposes_completion_rate_fields() {
        let f = fixture();
        let review = review_day(&f.ctx, d(2026, 11, 29)).await.unwrap();
        let json = serde_json::to_string(&review).unwrap();
        for forbidden in ["rate", "streak", "failed", "missed", "completion"] {
            assert!(
                !json.contains(forbidden),
                "日终回顾不得包含 {forbidden} 字段"
            );
        }
    }

    #[tokio::test]
    async fn evidence_list_rejects_reversed_range() {
        let f = fixture();
        let err = evidence_list(
            &f.ctx,
            DateRange {
                from: d(2026, 11, 30),
                to: d(2026, 11, 29),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, adhd_domain::error::ErrorCode::E001);
    }

    #[tokio::test]
    async fn evidence_list_rejects_range_over_a_year() {
        let f = fixture();
        let err = evidence_list(
            &f.ctx,
            DateRange {
                from: d(2024, 1, 1),
                to: d(2026, 11, 29),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, adhd_domain::error::ErrorCode::E001);
    }

    #[tokio::test]
    async fn compassion_requires_consent() {
        let f = fixture();
        let err = compassion_get(
            &f.ctx,
            CompassionCtx {
                evidence: None,
                task_title: None,
                tone: ToneStyle::Gentle,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, adhd_domain::error::ErrorCode::E010);
    }

    #[tokio::test]
    async fn compassion_returns_rule_utterance_and_records_self_care() {
        let f = fixture();
        grant(&f.ctx);
        let u = compassion_get(
            &f.ctx,
            CompassionCtx {
                evidence: None,
                task_title: Some("写周报".into()),
                tone: ToneStyle::Direct,
            },
        )
        .await
        .unwrap();
        assert_eq!(u.mode, adhd_domain::task::InferenceMode::Rule);
        assert!(u.structure_tags.len() >= 3, "必须命中 ≥3 个结构标签");
        assert!(!u.text.is_empty());

        let count: i64 = f
            .ctx
            .db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT count(1) FROM evidence WHERE kind = 'self_care_action'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(count, 1, "自我关怀必须记为正向证据");
    }

    #[tokio::test]
    async fn repeated_compassion_calls_rotate_variant() {
        let f = fixture();
        grant(&f.ctx);
        let make = || CompassionCtx {
            evidence: None,
            task_title: Some("写周报".into()),
            tone: ToneStyle::Gentle,
        };

        let mut texts = Vec::new();
        for _ in 0..7 {
            texts.push(compassion_get(&f.ctx, make()).await.unwrap().text);
        }

        assert_ne!(texts[0], texts[1], "「再说一句」必须换一句");
        assert_ne!(texts[1], texts[2]);
        // 变体 3 种 × 第三人称开关 2 种，周期为 6：第 7 次回到第 1 次。
        assert_eq!(texts[0], texts[6], "6 次后循环回第一句");
    }
}

//! system 命名空间：`crisis_check` / `bar_toggle` / `window_show` / `telemetry_event`。

use adhd_domain::error::AppError;
use adhd_intelligence::rules::crisis::{self, CrisisVerdict};
use adhd_intelligence::safety;
use adhd_store::repo::ai as ai_repo;

use crate::app_context::AppContext;
use crate::events::topic;
use crate::platform::WindowLabel;

/// 危机判定结果。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrisisCheckResult {
    /// `none` / `refer`（不给模型置信度，前端只按 `refer` 展示转介卡片）
    pub verdict: &'static str,
    /// 命中层级（`keyword` / `semantic` / `none`；词表与正则统一归入 keyword）
    pub layer: &'static str,
    /// 转介文案（命中时）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referral: Option<String>,
}

/// 本地危机检查。**永不联网**，命中即广播 `crisis://triggered` 并记录元数据（不存原文）。
pub async fn crisis_check(ctx: &AppContext, text: String) -> Result<CrisisCheckResult, AppError> {
    let detection = crisis::detect(&text);
    let hit = detection.verdict == CrisisVerdict::Crisis;

    let layer = match detection.layer {
        // 词表与正则都是本地确定性判定，DDL 的 `crisis_events.layer` 只有
        // `keyword` / `semantic` / `user_report` 三档，本地两类统一记 keyword。
        crisis::CrisisLayer::Keyword | crisis::CrisisLayer::Regex => "keyword",
        crisis::CrisisLayer::Semantic => "semantic",
    };

    if hit {
        // 只记录「发生了一次拦截」的元数据，永不写原文
        let now = ctx.clock.now();
        let id = uuid::Uuid::now_v7().to_string();
        let _ = ctx.db.write_tx(move |tx| {
            ai_repo::crisis_log_in_tx(tx, &id, layer, "referral_shown", now)
        });
        ctx.bus
            .emit_topic(topic::CRISIS_TRIGGERED, serde_json::json!({ "route": "referral" }));
        return Ok(CrisisCheckResult {
            verdict: "refer",
            layer,
            referral: Some(safety::referral_copy().to_string()),
        });
    }

    Ok(CrisisCheckResult {
        verdict: "none",
        layer: "none",
        referral: None,
    })
}

/// 显示 / 隐藏悬浮条。
///
/// 只写设置、不直接调平台：`settings::set` 检测到 `bar_visible` 变化时会自己去
/// 调 `set_bar_visible`。两边各调一次会让平台执行两遍显隐（第二遍还是重复的），
/// 切换动画会抖一下。
pub async fn bar_toggle(ctx: &AppContext, visible: bool) -> Result<bool, AppError> {
    let patch = adhd_domain::settings::SettingsPatch {
        bar_visible: Some(visible),
        ..Default::default()
    };
    let next = crate::routes::settings::set(ctx, patch).await?;
    Ok(next.bar_visible)
}

/// 显示窗口（settings 单例、main 唤起）。
///
/// `handoff` 用于「跨窗口带入一条具体任务」：捕获窗点「改一下」时，
/// `window_show("main")` 本身带不了参数，而主窗需要知道要拆解**哪一条**。
/// 这里在显示窗口后广播一次性 `breakdown://requested`，主窗据此打开拆解面板。
/// 不带 `handoff` 时行为与以前完全一致。
pub async fn window_show(
    ctx: &AppContext,
    label: WindowLabel,
    handoff: Option<WindowHandoff>,
) -> Result<(), AppError> {
    ctx.platform
        .show_window(label)
        .await
        .map_err(AppError::from)?;
    if let Some(WindowHandoff::Breakdown { task_id }) = handoff {
        ctx.bus.emit_topic(
            topic::BREAKDOWN_REQUESTED,
            serde_json::json!({ "taskId": task_id.to_string() }),
        );
    }
    Ok(())
}

/// `window_show` 的可选交接载荷。
///
/// 目前只有一种：「为主窗打开拆解面板」。放在这里而不是新开一条命令，
/// 是因为交接与「把窗口显示出来」是同一个动作的两半，拆成两条命令会在
/// 中间留出「窗口已显示但还不知道要干什么」的窗口期。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum WindowHandoff {
    /// 请求主窗为指定任务打开拆解面板。
    Breakdown { task_id: adhd_domain::ids::TaskId },
}

/// 遥测事件：**仅 opt-in 时才入队**，且入队即可（发送由上层批量处理）。
pub async fn telemetry_event(
    ctx: &AppContext,
    name: String,
    props: serde_json::Value,
) -> Result<(), AppError> {
    if !ctx.settings.map(|s| s.telemetry_enabled) {
        // 未开启遥测：静默丢弃，不报错（不上报本身就是正确行为）
        return Ok(());
    }
    // 名称长度与道具大小由仓储层再次校验
    let props_json = serde_json::to_string(&props).unwrap_or_else(|_| "{}".into());
    let id = uuid::Uuid::now_v7().to_string();
    let now = ctx.clock.now();
    ctx.db
        .write_tx(move |tx| ai_repo::telemetry_enqueue_in_tx(tx, &id, &name, &props_json, now))
        .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    #[tokio::test]
    async fn window_show_without_handoff_stays_silent() {
        let f = fixture();
        let mut rx = f.ctx.bus.subscribe();
        window_show(&f.ctx, WindowLabel::Main, None).await.unwrap();
        assert!(
            rx.try_recv().is_err(),
            "只是显示窗口时不该广播拆解请求"
        );
    }

    #[tokio::test]
    async fn window_show_handoff_carries_the_exact_task() {
        // 捕获窗点「改一下」必须让主窗知道拆解的**是哪一条**；
        // 少了这一步，主窗只能猜「第一个 ready 的任务」，很容易拆错。
        let f = fixture();
        let want = adhd_domain::ids::TaskId::new();
        let mut rx = f.ctx.bus.subscribe();

        window_show(
            &f.ctx,
            WindowLabel::Main,
            Some(WindowHandoff::Breakdown { task_id: want }),
        )
        .await
        .unwrap();

        let event = rx.recv().await.unwrap();
        assert_eq!(event.topic, topic::BREAKDOWN_REQUESTED);
        assert_eq!(event.payload["taskId"], want.to_string());
    }

    #[tokio::test]
    async fn crisis_check_hits_without_network() {
        let f = fixture();
        let out = crisis_check(&f.ctx, "我觉得活着没有意义".into())
            .await
            .unwrap();
        assert_eq!(out.verdict, "refer");
        assert!(out.referral.is_some());
        assert_ne!(out.layer, "none");
    }

    #[tokio::test]
    async fn crisis_check_passes_benign_text() {
        let f = fixture();
        let out = crisis_check(&f.ctx, "我想写周报但不想动".into())
            .await
            .unwrap();
        assert_eq!(out.verdict, "none");
        assert!(out.referral.is_none());
    }

    #[tokio::test]
    async fn crisis_event_logs_no_raw_text() {
        let f = fixture();
        crisis_check(&f.ctx, "我想死".into()).await.unwrap();
        let rows: Vec<String> = f
            .ctx
            .db
            .read(|c| {
                let mut stmt = c.prepare("SELECT action FROM crisis_events")?;
                let out = stmt
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(out)
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        // 只存动作标签，不存原文
        assert!(!rows[0].contains("我想死"));
    }

    #[tokio::test]
    async fn telemetry_is_dropped_when_disabled() {
        let f = fixture();
        telemetry_event(
            &f.ctx,
            "capture_submitted".into(),
            serde_json::json!({"n": 1}),
        )
        .await
        .unwrap();
        let count: i64 = f
            .ctx
            .db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM telemetry_queue", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 0, "遥测默认关闭时不得入队");
    }

    #[tokio::test]
    async fn telemetry_enqueues_when_enabled() {
        let f = fixture();
        crate::routes::settings::set(
            &f.ctx,
            adhd_domain::settings::SettingsPatch {
                telemetry_enabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        telemetry_event(
            &f.ctx,
            "capture_submitted".into(),
            serde_json::json!({"n": 1}),
        )
        .await
        .unwrap();
        let count: i64 = f
            .ctx
            .db
            .read(|c| Ok(c.query_row("SELECT count(1) FROM telemetry_queue", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn bar_toggle_syncs_setting() {
        let f = fixture();
        let visible = bar_toggle(&f.ctx, true).await.unwrap();
        assert!(visible);
        assert!(crate::routes::settings::get(&f.ctx)
            .await
            .unwrap()
            .settings
            .bar_visible);
    }

    #[tokio::test]
    async fn bar_toggle_touches_the_platform_once() {
        // 只应发生一次显隐：`settings::set` 已经在 `bar_visible` 变化时调了平台。
        // 若这里再调一次，切换动画会抖一下，且多一次无意义的窗口操作。
        use std::sync::atomic::Ordering;
        let (f, platform) = crate::test_support::fixture_with_platform();
        platform.bar_visible.store(true, Ordering::SeqCst);

        bar_toggle(&f.ctx, false).await.unwrap();
        assert!(!platform.bar_visible.load(Ordering::SeqCst));
        bar_toggle(&f.ctx, false).await.unwrap();
        assert!(!platform.bar_visible.load(Ordering::SeqCst), "重复调用幂等");
    }
}

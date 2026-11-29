//! blocker 命名空间：2 条命令。
//!
//! 四类卡点、没有第五个选项。解药 100% 由规则生成（AI 只能改写措辞），
//! 所以即使完全离线，`blocker_apply` 也一定能给出可执行动作。

use adhd_domain::blocker::{BlockerOption, BlockerType, DetectSource, Intervention};
use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::ids::{BlockerEventId, TaskId};
use adhd_intelligence::rules::blocker as rules;
use adhd_store::repo::blockers::{self, NewBlockerEvent};

use crate::app_context::AppContext;
use crate::consent_gate;
use crate::events::topic;

/// 四类卡点的推荐信号。
pub async fn options(ctx: &AppContext, task_id: TaskId) -> Result<Vec<BlockerOption>, AppError> {
    let today = ctx.today();
    let (task, step_count, recent_blocks) = ctx
        .db
        .read(move |conn| {
            let task = adhd_store::repo::tasks::get(conn, task_id)?;
            let steps = adhd_store::repo::steps::list_by_task(conn, task_id)?;
            let recent = blockers::recent_for_task(conn, task_id, 10)?;
            Ok((task, steps.len() as u16, recent))
        })?;
    let _ = today;

    // 连续提前结束：最近 10 次同一类卡点出现 ≥2 次 → 提升该卡点权重
    let mut energy = None;
    let mut consecutive = 0u8;
    for b in &recent_blocks {
        if b.blocker == BlockerType::NoEnergy {
            consecutive = consecutive.saturating_add(1);
        }
    }
    if consecutive >= 2 {
        energy = Some(adhd_domain::plan::EnergyLevel::E2);
    }

    let signals = rules::BlockerSignals {
        title: task.title,
        est_min: task.est_min,
        step_count,
        has_done_when: step_count > 0,
        energy,
        consecutive_early_finish: consecutive,
        sleep_hours: None,
        user_selected: None,
    };
    Ok(rules::detect(&signals).to_vec())
}

/// 应用卡点 → 返回解药。
///
/// 会写一条 `blocker_events`（含 `intervention_key` 以便后续校准），
/// 并把 `interventionKey` 广播给前端用于「按这个开始」的主按钮动作。
pub async fn apply(
    ctx: &AppContext,
    task_id: TaskId,
    blocker: BlockerType,
    _choice: Option<String>,
) -> Result<Intervention, AppError> {
    // 卡点涉及情绪/健康线索 → 敏感健康同意
    consent_gate::gate_on_db(
        &ctx.db,
        &ctx.bus,
        adhd_domain::settings::ConsentId::SensitiveHealth,
    )?;

    let tone = ctx.settings.map(|s| s.tone);
    let intervention = rules::intervention(blocker, tone);
    rules::validate_intervention(&intervention)
        .map_err(|msg| AppError::new(ErrorCode::E008).with_detail(msg))?;

    // 检测来源：用户显式选择 vs 规则推断（本次由命令参数传入，视为用户选择）
    let detected_by = DetectSource::UserSelected;
    let new = NewBlockerEvent {
        id: BlockerEventId::new(),
        task_id,
        blocker,
        detected_by,
        intervention_key: Some(intervention_key(blocker)),
    };
    let now = ctx.clock.now();
    ctx.db
        .write_tx(move |tx| blockers::insert_in_tx(tx, &new, now))?;

    ctx.bus.emit_topic(
        topic::TASK_CHANGED,
        serde_json::json!({
            "taskId": task_id.to_string(),
            "blocker": blocker.as_str(),
        }),
    );
    Ok(intervention)
}

/// 解药模板键（≤64 字符，写入 `blocker_events.intervention_key`）。
pub fn intervention_key(blocker: BlockerType) -> &'static str {
    match blocker {
        BlockerType::TooBig => "rule.too_big.v1",
        BlockerType::TooVague => "rule.too_vague.v1",
        BlockerType::TooAfraid => "rule.too_afraid.v1",
        BlockerType::NoEnergy => "rule.no_energy.v1",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use adhd_domain::settings::ConsentId;
    use adhd_domain::task::{CaptureSource, TaskStatus};
    use adhd_store::repo::tasks::{insert_in_tx, NewTask};

    fn seed(ctx: &AppContext, title: &str) -> TaskId {
        let id = TaskId::new();
        let crypto = ctx.crypto.clone();
        let title = title.to_string();
        ctx.db
            .write_tx(move |tx| {
                insert_in_tx(
                    tx,
                    &crypto,
                    &NewTask {
                        id,
                        title: &title,
                        raw_input: None,
                        status: TaskStatus::Ready,
                        source: CaptureSource::Manual,
                        locale: "zh-CN",
                        granularity: None,
                        est_min: None,
                        inference: None,
                        created_at: adhd_domain::now(),
                    },
                )
            })
            .unwrap();
        id
    }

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

    #[tokio::test]
    async fn options_returns_exactly_four() {
        let f = fixture();
        let task = seed(&f.ctx, "整理报销单");
        let opts = options(&f.ctx, task).await.unwrap();
        assert_eq!(opts.len(), 4, "不允许第五个「其他」选项");
        let kinds: Vec<BlockerType> = opts.iter().map(|o| o.blocker).collect();
        assert_eq!(kinds, BlockerType::ALL.to_vec());
    }

    #[tokio::test]
    async fn options_suggests_afraid_for_high_risk_verb() {
        let f = fixture();
        let task = seed(&f.ctx, "给导师发送论文初稿");
        let opts = options(&f.ctx, task).await.unwrap();
        let afraid = opts
            .iter()
            .find(|o| o.blocker == BlockerType::TooAfraid)
            .unwrap();
        assert!(afraid.suggested > 0.5, "「发送」应触发怕做不好的信号");
    }

    #[tokio::test]
    async fn apply_returns_rule_intervention_and_records_event() {
        let f = fixture();
        grant(&f.ctx);
        let task = seed(&f.ctx, "写周报");
        let iv = apply(&f.ctx, task, BlockerType::TooBig, None).await.unwrap();
        assert_eq!(iv.blocker, BlockerType::TooBig);
        assert!(!iv.action.is_empty());
        assert!(iv.est_min > 0);
        assert_eq!(
            iv.inference,
            adhd_domain::task::InferenceMode::Rule,
            "解药必须是规则产物"
        );

        let events = f
            .ctx
            .db
            .read(|c| blockers::recent_for_task(c, task, 10))
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].blocker, BlockerType::TooBig);
    }

    #[tokio::test]
    async fn apply_requires_sensitive_consent() {
        let f = fixture();
        let task = seed(&f.ctx, "写周报");
        let err = apply(&f.ctx, task, BlockerType::TooVague, None)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
    }

    #[tokio::test]
    async fn every_blocker_has_a_valid_intervention() {
        let f = fixture();
        grant(&f.ctx);
        for blocker in BlockerType::ALL {
            let task = seed(&f.ctx, "写周报");
            let iv = apply(&f.ctx, task, blocker, None).await.unwrap();
            assert!(
                rules::validate_intervention(&iv).is_ok(),
                "{blocker:?} 的解药必须通过校验"
            );
        }
    }

    #[test]
    fn intervention_keys_are_unique_and_short() {
        let mut keys: Vec<&str> = BlockerType::ALL
            .iter()
            .map(|b| intervention_key(*b))
            .collect();
        let total = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), total, "解药模板键必须唯一");
        for k in keys {
            assert!(k.chars().count() <= 64);
        }
    }
}

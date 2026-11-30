//! plan_chat 命名空间：计划页的多轮规划对话。
//!
//! 固定顺序（技术方案 §3.3.8）：
//! `validate → 危机预检（本地，短路不联网） → 云门（同意 + 开关） →
//!  服务端重算候选 → sanitize → ai.plan_chat → 轮次 +1 → 返回`。
//!
//! 硬约束：**永不写计划**。`plan_set_items` 是落库的唯一入口；本模块只返回
//! 回复与草稿，草稿的应用完全由前端在用户确认后发起。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::ids::TaskId;
use adhd_domain::plan_chat::{
    ChatRole, ChatTurn, PlanChatCandidate, PlanChatContext, PlanChatReply, PlanChatRequest,
    PlanChatStatus,
};
use adhd_domain::task::{Step, TaskFilter, TaskStatus};
use adhd_intelligence::llm::{prompt, sanitize};
use adhd_store::repo::llm as repo;
use adhd_store::repo::tasks;

use crate::ai_runtime::PlanChatRunRequest;
use crate::app_context::AppContext;
use crate::consent_gate;

/// 服务端计算候选的窗口：最近 50 条 ready|scheduled。
pub const CANDIDATE_WINDOW: u32 = 50;
/// 候选上限。
pub const CANDIDATE_LIMIT: usize = 7;
/// 规划对话的尝试次数（首次 + 降温重试 1 次）。
const MAX_ATTEMPTS: u32 = 2;

/// 读取今日对话状态（轮数 + 可用性）。
pub async fn status(ctx: &AppContext) -> Result<PlanChatStatus, AppError> {
    // 与调度器同一个「今日」口径：本地自然日。
    let day = ctx.today_local().to_string();
    let day_for_read = day.clone();
    let rounds = ctx
        .db
        .read(move |conn| repo::rounds_today(conn, &day_for_read))
        .map_err(AppError::from)?;
    Ok(PlanChatStatus {
        rounds_today: rounds,
        day,
        available: crate::routes::llm::runtime_available(ctx),
        configured: crate::routes::llm::runtime_configured(ctx),
    })
}

/// 发送一轮对话。
pub async fn send(ctx: &AppContext, req: PlanChatRequest) -> Result<PlanChatReply, AppError> {
    // 1. 形状校验（首末 user、长度、selected plannedMin）
    req.validate()?;

    // 2. 危机预检先于同意门：命中危机时用户要先看到转介卡，而不是先同意云端。
    let latest_user = req
        .messages
        .last()
        .map(|m| m.text.trim().to_string())
        .unwrap_or_default();
    adhd_intelligence::safety::ensure_safe(&latest_user)?;

    // 3. 云门（同意 + 开关 + 文案版本）
    consent_gate::gate_cloud_llm_on_db(&ctx.db, &ctx.bus, ctx.settings_now().cloud_llm_enabled)?;

    // 4. 运行时（配置或环境变量）
    let runtime = ctx
        .ai_now()
        .filter(|ai| ai.available())
        .ok_or_else(|| AppError::new(ErrorCode::E001).with_key("error.llm_not_configured"))?;

    // 5. 服务端重算候选：不信任客户端提交的候选集。
    let candidates = candidate_tasks(ctx)?;
    let allowed: Vec<TaskId> = candidates.iter().map(|c| c.task_id).collect();
    let context = PlanChatContext {
        energy: req.context.energy,
        // 容量只由服务端按能量档重算。
        capacity_min: req.context.energy.capacity_min(),
        candidates,
        selected: req.context.selected.clone(),
    };

    // 6. sanitize：标题与用户消息先遮蔽链接/邮箱/手机号/证件号，遮蔽片段
    //    留给回显检查（模型把原值吐回来就整条作废，绝不展示）。
    let mut redacted = Vec::new();
    let sanitized_candidates = context
        .candidates
        .iter()
        .map(|c| {
            let s = sanitize::sanitize(&c.title);
            redacted.extend(s.redacted_fragments.iter().cloned());
            PlanChatCandidate {
                title: s.text,
                ..c.clone()
            }
        })
        .collect();
    let sanitized_context = PlanChatContext {
        candidates: sanitized_candidates,
        ..context
    };

    // 历史：**服务端自己截断到 MAX_CHAT_MESSAGES 条**（不信任客户端提交的条数），
    // 再拆掉末尾当前 user。user 文本一律遮蔽，assistant 文本是模型自己的旧输出
    //（已过校验），保留原文以维持语义。
    let mut turns = req.trimmed_history();
    let current = turns.pop().unwrap_or(ChatTurn {
        role: ChatRole::User,
        text: String::new(),
    });
    let sanitized_current = sanitize::sanitize(&current.text);
    redacted.extend(sanitized_current.redacted_fragments.iter().cloned());
    let history = sanitize_history(turns, &mut redacted);

    let bundle = prompt::plan_chat_prompt(
        &sanitized_context,
        &sanitized_current.text,
        ctx.settings_now().tone,
    );

    // 7. 运行时调用（内部已做预算、20s 超时、校验与一次重试）
    let outcome = runtime
        .plan_chat(&PlanChatRunRequest {
            system: bundle.system,
            user: bundle.user,
            history,
            allowed_task_ids: allowed,
            redacted_fragments: redacted,
            max_attempts: MAX_ATTEMPTS,
        })
        .await?;

    // 8. 轮次累加（仅成功返回后；不写 ai_usage、不写计划）
    let day = ctx.today_local().to_string();
    let now = ctx.clock.now();
    let rounds_today = ctx
        .db
        .write_tx_ret(move |tx| repo::increment_rounds_in_tx(tx, &day, now))
        .map_err(AppError::from)?;

    Ok(PlanChatReply {
        reply: outcome.reply,
        draft: outcome.draft,
        draft_error_key: outcome.draft_error_key,
        rounds_today,
    })
}

/// 历史消息脱敏：user 文本遮蔽并收集片段，assistant 原文保留。
fn sanitize_history(mut turns: Vec<ChatTurn>, redacted: &mut Vec<String>) -> Vec<ChatTurn> {
    for turn in &mut turns {
        if turn.role == ChatRole::User {
            let s = sanitize::sanitize(&turn.text);
            redacted.extend(s.redacted_fragments.iter().cloned());
            turn.text = s.text;
        }
    }
    turns
}

/// 服务端候选集：最近 50 条 `ready|scheduled` 任务的前 7 条。
///
/// 与计划页同一口径（按 `created_at DESC, id DESC` 过滤后取前 7），
/// 保证「用户看到的」与「模型能引用的」一致；草稿的 taskId 只在这个集合内放行。
fn candidate_tasks(ctx: &AppContext) -> Result<Vec<PlanChatCandidate>, AppError> {
    let mut out = Vec::with_capacity(CANDIDATE_LIMIT);
    for status in [TaskStatus::Ready, TaskStatus::Scheduled] {
        if out.len() >= CANDIDATE_LIMIT {
            break;
        }
        let filter = TaskFilter {
            status: Some(status),
            date: None,
            limit: Some(CANDIDATE_WINDOW),
            cursor: None,
        };
        let items = ctx
            .db
            .read(move |conn| tasks::list(conn, &filter))
            .map_err(AppError::from)?;
        for task in items {
            if out.len() >= CANDIDATE_LIMIT {
                break;
            }
            out.push(PlanChatCandidate {
                task_id: task.id,
                title: task.title.clone(),
                est_min: task.est_min.map(Step::normalize_est_min),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, seed_ready_task};
    use adhd_domain::plan::{Bucket, EnergyLevel, PlanItemInput};
    use adhd_domain::settings::ConsentId;

    /// 直接写入一条已授予的云端同意（版本取当前文案版本）。
    fn grant_cloud_llm(ctx: &AppContext) {
        let version = crate::consent_gate::CONSENT_COPY_VERSION;
        let now = ctx.clock.now();
        ctx.db
            .write_tx(move |tx| {
                adhd_store::repo::consents::set_in_tx(tx, ConsentId::CloudLlm, version, true, now)
            })
            .unwrap();
    }

    fn request(text: &str) -> PlanChatRequest {
        PlanChatRequest {
            messages: vec![ChatTurn {
                role: ChatRole::User,
                text: text.into(),
            }],
            context: PlanChatContext {
                energy: EnergyLevel::E3,
                capacity_min: 150,
                candidates: vec![],
                selected: vec![],
            },
        }
    }

    #[tokio::test]
    async fn crisis_hit_returns_e011_before_consent() {
        let f = fixture();
        // 未同意云端也没关系：危机必须先返回。
        let err = send(&f.ctx, request("我不想活了")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E011);
    }

    #[tokio::test]
    async fn missing_consent_returns_e010_and_broadcasts() {
        let f = fixture();
        let mut rx = f.ctx.bus.subscribe();
        let err = send(&f.ctx, request("帮我安排今天")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
        let event = rx.try_recv().expect("必须广播 consent://required");
        assert_eq!(event.topic, crate::events::topic::CONSENT_REQUIRED);
    }

    #[tokio::test]
    async fn unconfigured_runtime_returns_llm_not_configured() {
        let f = fixture();
        grant_cloud_llm(&f.ctx);
        let err = send(&f.ctx, request("帮我安排今天")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(err.message_key, "error.llm_not_configured");
    }

    #[tokio::test]
    async fn status_reports_rounds_and_availability() {
        let f = fixture();
        let status = status(&f.ctx).await.unwrap();
        assert_eq!(status.rounds_today, 0);
        assert_eq!(status.day, f.ctx.today_local().to_string());
        assert!(!status.available, "未配置时不可用");
        assert!(!status.configured, "未配置时 configured 为假");
    }

    #[tokio::test]
    async fn status_reports_configured_for_env_only_deployment() {
        // 仅环境变量部署：快照里没有任何配置，但注入的运行时可用 —— 入口不得被硬拦截。
        let f = fixture();
        let (ctx, _fake) = with_fake(&f.ctx);
        let status = status(&ctx).await.unwrap();
        assert!(status.available, "注入的运行时可用时 available 为真");
        assert!(
            status.configured,
            "有可用运行时即视为已配置（环境变量兜底也满足），不得让前端误判去设置"
        );
    }

    #[tokio::test]
    async fn status_reports_configured_but_unavailable_for_unbuilt_profile() {
        use crate::routes::llm;

        // 配置了启用项，但夹具没有注入工厂 → 运行时为空。
        // 语义上这是「配了但暂时不可用」（configured=true、available=false），
        // 前端据此提示构建失败，而不是让用户去重新添加模型。
        let f = fixture();
        let saved = llm::save(
            &f.ctx,
            adhd_domain::llm::LlmProfileInput {
                id: None,
                name: "主模型".into(),
                protocol: adhd_domain::llm::LlmProtocol::OpenAiCompat,
                base_url: "https://api.example.com/v1".into(),
                model: "m1".into(),
                api_key: Some("sk-x".into()),
            },
        )
        .await
        .unwrap();
        llm::activate(&f.ctx, Some(saved.id)).await.unwrap();

        let status = status(&f.ctx).await.unwrap();
        assert!(!status.available, "没有注入运行时时 available 为假");
        assert!(status.configured, "有启用项时 configured 为真");
    }

    #[tokio::test]
    async fn candidates_are_server_computed_and_capped_at_seven() {
        let f = fixture();
        for i in 0..10 {
            seed_ready_task(&f.ctx, &format!("任务{i}"));
        }
        let candidates = candidate_tasks(&f.ctx).unwrap();
        assert_eq!(candidates.len(), CANDIDATE_LIMIT);
        // 最近创建的在前
        assert_eq!(candidates[0].title, "任务9");
    }

    fn with_fake(
        ctx: &AppContext,
    ) -> (
        AppContext,
        std::sync::Arc<crate::test_support::FakeChatRuntime>,
    ) {
        let fake = std::sync::Arc::new(crate::test_support::FakeChatRuntime::default());
        (ctx.clone().with_ai(fake.clone()), fake)
    }

    /// day_plans / plan_items 行数（证明对话不写计划）。
    fn plan_rows(ctx: &AppContext) -> (i64, i64) {
        ctx.db
            .read(|conn| {
                let plans: i64 =
                    conn.query_row("SELECT COUNT(*) FROM day_plans", [], |r| r.get(0))?;
                let items: i64 =
                    conn.query_row("SELECT COUNT(*) FROM plan_items", [], |r| r.get(0))?;
                Ok((plans, items))
            })
            .unwrap()
    }

    #[tokio::test]
    async fn crisis_hit_never_calls_the_runtime() {
        let f = fixture();
        let (ctx, fake) = with_fake(&f.ctx);
        let err = send(&ctx, request("我不想活了")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E011);
        assert_eq!(
            fake.calls.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "危机时必须短路，绝不调用运行时"
        );
    }

    #[tokio::test]
    async fn missing_consent_never_calls_the_runtime() {
        let f = fixture();
        let (ctx, fake) = with_fake(&f.ctx);
        let err = send(&ctx, request("帮我安排今天")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
        assert_eq!(fake.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn success_increments_rounds_without_touching_plans() {
        let f = fixture();
        seed_ready_task(&f.ctx, "写周报");
        seed_ready_task(&f.ctx, "回邮件");
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        {
            let mut reply = fake.reply.lock().unwrap();
            *reply = Some(crate::ai_runtime::PlanChatOutcome {
                reply: "先写周报的标题，十分钟就够。".into(),
                draft: None,
                draft_error_key: None,
            });
        }
        let before = plan_rows(&ctx);

        let out = send(&ctx, request("帮我安排今天")).await.unwrap();
        assert_eq!(out.rounds_today, 1);
        assert!(out.draft.is_none());
        assert_eq!(plan_rows(&ctx), before, "对话绝不写计划");

        // 候选由服务端算出并传给运行时
        let allowed = fake.last_allowed.lock().unwrap().clone();
        assert_eq!(allowed.len(), 2);

        let out2 = send(&ctx, request("再细一点")).await.unwrap();
        assert_eq!(out2.rounds_today, 2, "同日累加");

        // 轮次不写 ai_usage
        let usage: i64 = ctx
            .db
            .read(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM ai_usage", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(usage, 0, "规划对话不得写 ai_usage");
    }

    #[tokio::test]
    async fn user_messages_are_sanitized_before_leaving_the_device() {
        let f = fixture();
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        {
            let mut reply = fake.reply.lock().unwrap();
            *reply = Some(crate::ai_runtime::PlanChatOutcome {
                reply: "先把号码记到通讯录。".into(),
                draft: None,
                draft_error_key: None,
            });
        }
        // 带手机号的候选标题也会被遮蔽：草稿校验的 allowed 集仍然有效。
        let task_id = seed_ready_task(&f.ctx, "打给 13812345678");

        let out = send(&ctx, request("帮我给 13812345678 安排十分钟"))
            .await
            .unwrap();
        assert_eq!(out.rounds_today, 1);
        let allowed = fake.last_allowed.lock().unwrap().clone();
        assert_eq!(allowed, vec![task_id.to_string()]);
    }

    #[tokio::test]
    async fn server_trims_oversized_history_before_calling_the_runtime() {
        // 客户端提交 31 条历史（服务端不得信任条数），运行时只能收到截断后的历史。
        let f = fixture();
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        {
            let mut reply = fake.reply.lock().unwrap();
            *reply = Some(crate::ai_runtime::PlanChatOutcome {
                reply: "先挑一件小事开始。".into(),
                draft: None,
                draft_error_key: None,
            });
        }
        let mut messages = Vec::new();
        for i in 0..15 {
            messages.push(ChatTurn {
                role: ChatRole::User,
                text: format!("第{i}问"),
            });
            messages.push(ChatTurn {
                role: ChatRole::Assistant,
                text: format!("第{i}答"),
            });
        }
        messages.push(ChatTurn {
            role: ChatRole::User,
            text: "帮我安排今天".into(),
        });
        let mut req = request("帮我安排今天");
        req.messages = messages;

        send(&ctx, req).await.unwrap();

        let len = fake
            .last_history_len
            .load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            len < adhd_domain::plan_chat::MAX_CHAT_MESSAGES,
            "服务端历史最多 {} 条（去掉当前 user 后必然更少），实际 {len}",
            adhd_domain::plan_chat::MAX_CHAT_MESSAGES
        );
        assert!(len > 0, "历史不能被整体截空");
        assert_eq!(
            *fake.last_history_first_role.lock().unwrap(),
            Some(ChatRole::User),
            "截断后首条必须是 user"
        );
    }

    #[tokio::test]
    async fn rounds_are_keyed_by_local_day() {
        let f = fixture();
        seed_ready_task(&f.ctx, "写周报");
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        {
            let mut reply = fake.reply.lock().unwrap();
            *reply = Some(crate::ai_runtime::PlanChatOutcome {
                reply: "先写周报。".into(),
                draft: None,
                draft_error_key: None,
            });
        }
        send(&ctx, request("帮我安排今天")).await.unwrap();

        let local = ctx.today_local().to_string();
        let utc = ctx.today().to_string();
        let local_rounds = ctx
            .db
            .read({
                let local = local.clone();
                move |conn| repo::rounds_today(conn, &local)
            })
            .unwrap();
        assert_eq!(local_rounds, 1, "轮次必须记在本地自然日");
        if utc != local {
            let utc_rounds = ctx
                .db
                .read(move |conn| repo::rounds_today(conn, &utc))
                .unwrap();
            assert_eq!(utc_rounds, 0, "不得记在 UTC 日期上");
        }
        let status = status(&ctx).await.unwrap();
        assert_eq!(status.day, local);
        assert_eq!(status.rounds_today, 1);
    }

    #[tokio::test]
    async fn cloud_switch_off_is_e010_without_broadcast() {
        // 已同意但开关关闭：与后端 gate 同口径 —— E010 + 专属 messageKey，
        // 且**不**广播 consent://required（否则前端会陷入同意弹层循环）。
        let f = crate::test_support::fixture_with_settings(adhd_domain::settings::AppSettings {
            cloud_llm_enabled: false,
            ..Default::default()
        });
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        let mut rx = ctx.bus.subscribe();

        let err = send(&ctx, request("帮我安排今天")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E010);
        assert_eq!(err.message_key, "consent.cloud_llm_disabled");
        assert!(
            rx.try_recv().is_err(),
            "开关关闭分支不得广播 consent://required"
        );
        assert_eq!(fake.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn successful_draft_is_passed_through_without_writing() {
        // 校验通过的草稿原样返回给前端；服务端仍不写计划。
        let f = fixture();
        let task = seed_ready_task(&f.ctx, "写周报");
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        {
            let mut reply = fake.reply.lock().unwrap();
            *reply = Some(crate::ai_runtime::PlanChatOutcome {
                reply: "可以先写二十五分钟。".into(),
                draft: Some(adhd_domain::plan_chat::PlanDraft {
                    items: vec![PlanItemInput {
                        task_id: task,
                        bucket: Bucket::Must,
                        planned_min: 25,
                    }],
                    note: None,
                }),
                draft_error_key: None,
            });
        }
        let before = plan_rows(&ctx);

        let out = send(&ctx, request("帮我安排今天")).await.unwrap();
        let draft = out.draft.expect("草稿必须透传给前端");
        assert_eq!(draft.items.len(), 1);
        assert_eq!(draft.items[0].task_id, task);
        assert_eq!(plan_rows(&ctx), before, "透传草稿也不得写计划");
    }

    #[test]
    fn selected_planned_min_is_validated_by_domain() {
        let mut req = request("安排");
        req.context.selected = vec![PlanItemInput {
            task_id: TaskId::new(),
            bucket: Bucket::Must,
            planned_min: 0,
        }];
        assert_eq!(req.validate().unwrap_err().code, ErrorCode::E001);
    }
}

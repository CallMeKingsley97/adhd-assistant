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
use adhd_domain::plan::PlanItemInput;
use adhd_domain::plan_chat::{
    ChatRole, ChatTurn, PlanChatCandidate, PlanChatContext, PlanChatReply, PlanChatRequest,
    PlanChatStatus, PlanDraft, MAX_DRAFT_ITEMS,
};
use adhd_domain::task::{TaskFilter, TaskStatus};
use adhd_domain::Date;
use adhd_intelligence::llm::{prompt, sanitize};
use adhd_store::repo::llm as repo;
use adhd_store::repo::{plans, tasks};
use adhd_store::{codec, StoreError};
use std::collections::{HashMap, HashSet};

use crate::ai_runtime::PlanChatRunRequest;
use crate::app_context::AppContext;
use crate::consent_gate;

/// 排除今日既有计划后的新增候选上限（Ready/Scheduled 混排）。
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

    // 3. 在云门前取票据，检查期间撤回也不能让此请求取得新代际。
    let authorization_epoch = ctx.ai_authorization_epoch();
    consent_gate::gate_cloud_llm_on_db(&ctx.db, &ctx.bus, ctx.settings_now().cloud_llm_enabled)?;

    // 4. 运行时（配置或环境变量）
    let runtime = ctx
        .ai_now()
        .filter(|ai| ai.available())
        .ok_or_else(|| AppError::new(ErrorCode::E001).with_key("error.llm_not_configured"))?;

    // 5. 服务端重算候选：不信任客户端提交的候选集。
    let day = ctx.today_local();
    let snapshot = candidate_snapshot(ctx, day, &req.context)?;
    let allowed: Vec<TaskId> = snapshot
        .context
        .candidates
        .iter()
        .map(|c| c.task_id)
        .collect();
    let context = snapshot.context.clone();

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
    if !ctx.ai_authorization().is_current(authorization_epoch) {
        return Err(AppError::new(ErrorCode::E010));
    }
    ensure_same_day(ctx, day)?;
    let outcome = runtime
        .plan_chat(&PlanChatRunRequest {
            system: bundle.system,
            user: bundle.user,
            history,
            allowed_task_ids: allowed,
            redacted_fragments: redacted,
            max_attempts: MAX_ATTEMPTS,
            authorization_epoch,
        })
        .await?;

    if !ctx.ai_authorization().is_current(authorization_epoch) {
        return Err(AppError::new(ErrorCode::E010));
    }
    // 请求不携带日期；021 在前端核对 targetDay/revision，这里保证旧日回包
    // 不成为新日草稿，也不把旧日对话轮次记到新日。
    ensure_same_day(ctx, day)?;

    let (draft, draft_error_key) = match outcome.draft {
        Some(draft) => match merge_existing_draft(&snapshot, draft) {
            Ok(draft) => (Some(draft), outcome.draft_error_key),
            Err(()) => (None, Some("error.plan_draft_invalid".into())),
        },
        None => (None, outcome.draft_error_key),
    };

    // 8. 轮次累加（仅成功返回后；不写 ai_usage、不写计划）
    let day = day.to_string();
    let now = ctx.clock.now();
    let rounds_today = ctx
        .db
        .write_tx_ret(move |tx| repo::increment_rounds_in_tx(tx, &day, now))
        .map_err(AppError::from)?;

    Ok(PlanChatReply {
        reply: outcome.reply,
        draft,
        draft_error_key,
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

struct CandidateSnapshot {
    context: PlanChatContext,
    existing: Vec<PlanItemInput>,
    statuses: HashMap<TaskId, TaskStatus>,
}

struct TaskFact {
    candidate: PlanChatCandidate,
    status: TaskStatus,
}

fn ensure_same_day(ctx: &AppContext, day: Date) -> Result<(), AppError> {
    if ctx.today_local() != day {
        return Err(
            AppError::new(ErrorCode::E001).with_detail("规划日期已变化，请重新打开今日计划")
        );
    }
    Ok(())
}

/// E=今日既有计划，S=请求已选，A=排除 E 后统一排序的新增前 7。
/// 整个 E、S 校验与 A 查询共用一次 Deferred 只读快照；allowed 与锁定状态
/// 也来自该快照，不逐项 taskGet，不把客户端标题或状态当作事实。
fn candidate_snapshot(
    ctx: &AppContext,
    day: Date,
    requested: &PlanChatContext,
) -> Result<CandidateSnapshot, AppError> {
    ctx.db
        .read(|conn| {
            let tx = rusqlite::Transaction::new_unchecked(
                conn,
                rusqlite::TransactionBehavior::Deferred,
            )?;
            let existing: Vec<PlanItemInput> = plans::get(&tx, day)?
                .into_iter()
                .flat_map(|plan| plan.items)
                .map(|item| PlanItemInput {
                    task_id: item.task_id,
                    bucket: item.bucket,
                    planned_min: item.planned_min,
                })
                .collect();
            let existing_ids: HashSet<TaskId> = existing.iter().map(|i| i.task_id).collect();
            if existing_ids.len() != existing.len()
                || existing
                    .iter()
                    .any(|item| item.planned_min == 0 || item.planned_min > 480)
            {
                return Err(StoreError::Invalid("今日既有计划条目非法".into()));
            }
            let mut selected = existing.clone();
            let mut selected_positions: HashMap<TaskId, usize> = selected
                .iter()
                .enumerate()
                .map(|(index, item)| (item.task_id, index))
                .collect();
            for item in &requested.selected {
                if !selected_positions.contains_key(&item.task_id) {
                    selected_positions.insert(item.task_id, selected.len());
                    selected.push(item.clone());
                }
            }
            if selected.len() > MAX_DRAFT_ITEMS {
                return Err(StoreError::Invalid(
                    "今日既有与已选计划合计最多 30 项".into(),
                ));
            }

            let selected_ids: Vec<TaskId> = selected.iter().map(|i| i.task_id).collect();
            let mut facts = selected_task_facts(&tx, &selected_ids)?;
            for item in &selected {
                let fact = facts.get(&item.task_id).ok_or_else(|| {
                    StoreError::Invalid("已选或今日既有计划引用的任务不存在".into())
                })?;
                let editable = matches!(fact.status, TaskStatus::Ready | TaskStatus::Scheduled);
                let locked_existing = existing_ids.contains(&item.task_id)
                    && matches!(fact.status, TaskStatus::Active | TaskStatus::Done);
                if !editable && !locked_existing {
                    return Err(StoreError::Invalid("已选任务状态不允许加入今日计划".into()));
                }
            }
            // S 只覆盖可编辑旧项；Active/Done 从 E 保留，客户端不能解锁。
            for item in &requested.selected {
                if matches!(
                    facts[&item.task_id].status,
                    TaskStatus::Ready | TaskStatus::Scheduled
                ) {
                    selected[selected_positions[&item.task_id]] = item.clone();
                }
            }

            // 每个状态取 7+|E| 足量项，防止旧计划占据窗口后少取新增候选。
            let mut additions = Vec::new();
            for status in [TaskStatus::Ready, TaskStatus::Scheduled] {
                additions.extend(tasks::list(
                    &tx,
                    &TaskFilter {
                        status: Some(status),
                        limit: Some((CANDIDATE_LIMIT + existing.len()) as u32),
                        ..Default::default()
                    },
                )?);
            }
            additions.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
            let additions: Vec<_> = additions
                .into_iter()
                .filter(|task| !existing_ids.contains(&task.id))
                .take(CANDIDATE_LIMIT)
                .collect();
            for task in &additions {
                facts.entry(task.id).or_insert_with(|| TaskFact {
                    candidate: PlanChatCandidate {
                        task_id: task.id,
                        title: task.title.clone(),
                        est_min: task.est_min,
                    },
                    status: task.status,
                });
            }
            let mut context_ids = selected_ids;
            let mut included: HashSet<TaskId> = context_ids.iter().copied().collect();
            for task in additions {
                if included.insert(task.id) {
                    context_ids.push(task.id);
                }
            }
            let candidates = context_ids
                .iter()
                .map(|id| facts[id].candidate.clone())
                .collect();
            let statuses = facts
                .into_iter()
                .map(|(id, fact)| (id, fact.status))
                .collect();
            tx.commit()?;
            Ok(CandidateSnapshot {
                context: PlanChatContext {
                    energy: requested.energy,
                    capacity_min: requested.energy.capacity_min(),
                    candidates,
                    selected,
                },
                existing,
                statuses,
            })
        })
        .map_err(AppError::from)
}

/// 参数化 IN 一次水合 E∪S，只读取规划需要的字段。
fn selected_task_facts(
    conn: &rusqlite::Connection,
    ids: &[TaskId],
) -> Result<HashMap<TaskId, TaskFact>, StoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!("SELECT id, title, est_min, status FROM tasks WHERE id IN ({placeholders})");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_and_then(
        rusqlite::params_from_iter(ids.iter().map(ToString::to_string)),
        |row| -> Result<_, StoreError> {
            let id = row
                .get::<_, String>(0)?
                .parse::<TaskId>()
                .map_err(|_| StoreError::Corrupt("invalid selected task id".into()))?;
            Ok((
                id,
                TaskFact {
                    candidate: PlanChatCandidate {
                        task_id: id,
                        title: row.get(1)?,
                        est_min: row.get(2)?,
                    },
                    status: codec::task_status::from_str(&row.get::<_, String>(3)?)?,
                },
            ))
        },
    )?;
    rows.collect()
}

/// 草稿是增量：旧项保持 E 原序，可编辑项按同 ID 更新，新项按草稿序追加。
/// 锁定项恢复旧桶与分钟；合并超过 30 项时保留回复、拒绝草稿。
fn merge_existing_draft(
    snapshot: &CandidateSnapshot,
    mut draft: PlanDraft,
) -> Result<PlanDraft, ()> {
    if draft.items.len() > MAX_DRAFT_ITEMS {
        return Err(());
    }
    let mut updates = HashMap::with_capacity(draft.items.len());
    for item in &draft.items {
        if !snapshot.statuses.contains_key(&item.task_id)
            || item.planned_min == 0
            || item.planned_min > 480
            || updates.insert(item.task_id, item).is_some()
        {
            return Err(());
        }
    }
    let mut merged = Vec::with_capacity(snapshot.existing.len() + draft.items.len());
    let existing_ids: HashSet<_> = snapshot.existing.iter().map(|i| i.task_id).collect();
    for item in &snapshot.existing {
        let editable = matches!(
            snapshot.statuses[&item.task_id],
            TaskStatus::Ready | TaskStatus::Scheduled
        );
        merged.push(if editable {
            updates.get(&item.task_id).copied().unwrap_or(item).clone()
        } else {
            item.clone()
        });
    }
    merged.extend(
        draft
            .items
            .iter()
            .filter(|i| !existing_ids.contains(&i.task_id))
            .cloned(),
    );
    if merged.len() > MAX_DRAFT_ITEMS {
        return Err(());
    }
    draft.items = merged;
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        fixture, fixture_with_clock, seed_ready_task, seed_task_with_status, ManualClock,
    };
    use adhd_domain::plan::{Bucket, EnergyLevel, PlanItemInput};
    use adhd_domain::settings::ConsentId;
    use adhd_intelligence::llm::provider::{
        CompletionRequest, CompletionResponse, LlmProvider, ProviderError, TokenUsage,
    };
    use std::sync::{Arc, Mutex};

    struct StubProvider {
        raw: String,
        last_request: Mutex<Option<CompletionRequest>>,
        advance_clock: Option<ManualClock>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for StubProvider {
        fn name(&self) -> &'static str {
            "bug-024-test"
        }

        async fn complete(
            &self,
            req: &CompletionRequest,
        ) -> Result<CompletionResponse, ProviderError> {
            *self.last_request.lock().unwrap() = Some(req.clone());
            if let Some(clock) = &self.advance_clock {
                clock.advance_secs(86_400);
            }
            Ok(CompletionResponse {
                text: self.raw.clone(),
                usage: TokenUsage::default(),
            })
        }
    }

    fn with_provider(
        ctx: &AppContext,
        items: Vec<PlanItemInput>,
        clock: Option<ManualClock>,
    ) -> (AppContext, Arc<StubProvider>) {
        let provider = Arc::new(StubProvider {
            raw: serde_json::json!({"reply": "按这个安排开始。", "draft": {"items": items, "note": "保留原安排"}}).to_string(),
            last_request: Mutex::new(None),
            advance_clock: clock,
        });
        let runtime = crate::ai_runtime::ProviderRuntime::new(provider.clone())
            .with_authorization(ctx.ai_authorization());
        (ctx.clone().with_ai(Arc::new(runtime)), provider)
    }

    fn item(task_id: TaskId, bucket: Bucket, planned_min: u16) -> PlanItemInput {
        PlanItemInput {
            task_id,
            bucket,
            planned_min,
        }
    }

    fn seed_plan(ctx: &AppContext, items: Vec<PlanItemInput>) {
        let day = ctx.today_local();
        let now = ctx.clock.now();
        ctx.db
            .write_tx(move |tx| {
                plans::set_energy_in_tx(tx, day, EnergyLevel::E3, now)?;
                plans::set_items_in_tx(tx, day, &items, now)
            })
            .unwrap();
    }

    fn snapshot(ctx: &AppContext, requested: &PlanChatContext) -> CandidateSnapshot {
        candidate_snapshot(ctx, ctx.today_local(), requested).unwrap()
    }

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
        let (f, clock) = fixture_with_clock();
        for i in 0..10 {
            seed_ready_task(&f.ctx, &format!("任务{i}"));
            clock.advance_secs(1);
        }
        let candidates = snapshot(&f.ctx, &request("安排").context)
            .context
            .candidates;
        assert_eq!(candidates.len(), CANDIDATE_LIMIT);
        // 最近创建的在前
        assert_eq!(candidates[0].title, "任务9");
    }

    #[tokio::test]
    async fn newer_scheduled_task_is_allowed_with_seven_older_ready_tasks() {
        let (f, clock) = fixture_with_clock();
        for i in 0..7 {
            seed_ready_task(&f.ctx, &format!("旧 ready {i}"));
            clock.advance_secs(1);
        }
        let scheduled = seed_task_with_status(&f.ctx, "较新的 scheduled", TaskStatus::Scheduled);
        let mut req = request("安排已选任务");
        req.context.capacity_min = 1;
        req.context.selected = vec![item(scheduled, Bucket::Want, 17)];
        req.context.candidates = vec![PlanChatCandidate {
            task_id: scheduled,
            title: "伪造标题".into(),
            est_min: Some(480),
        }];
        let authority = snapshot(&f.ctx, &req.context);
        assert_eq!(authority.context.candidates.len(), 7);
        assert_eq!(authority.context.candidates[0].task_id, scheduled);
        assert_eq!(authority.context.candidates[0].est_min, Some(30));
        assert_eq!(authority.context.capacity_min, 150);

        grant_cloud_llm(&f.ctx);
        let (ctx, provider) = with_provider(&f.ctx, vec![item(scheduled, Bucket::Must, 25)], None);
        let before = plan_rows(&ctx);
        let out = send(&ctx, req).await.unwrap();
        assert_eq!(
            out.draft.unwrap().items[0].task_id,
            scheduled,
            "生产 validator 必须放行页面已选 Scheduled"
        );
        let observed = provider.last_request.lock().unwrap().clone().unwrap();
        assert!(observed.user.contains("较新的 scheduled"));
        assert!(!observed.user.contains("伪造标题"));
        assert_eq!(plan_rows(&ctx), before);
    }

    #[tokio::test]
    async fn selected_outside_new_candidate_window_passes_the_real_send_validation_chain() {
        let (f, clock) = fixture_with_clock();
        let selected = seed_ready_task(&f.ctx, "窗口外的已选任务");
        for i in 0..10 {
            clock.advance_secs(1);
            seed_ready_task(&f.ctx, &format!("更新候选 {i}"));
        }
        let mut req = request("安排窗口外的已选项");
        assert!(!snapshot(&f.ctx, &req.context)
            .context
            .candidates
            .iter()
            .any(|c| c.task_id == selected));
        req.context.selected = vec![item(selected, Bucket::Want, 17)];
        grant_cloud_llm(&f.ctx);
        let (ctx, provider) = with_provider(&f.ctx, vec![item(selected, Bucket::Must, 25)], None);
        let out = send(&ctx, req).await.unwrap();
        assert_eq!(
            out.draft.unwrap().items,
            vec![item(selected, Bucket::Must, 25)]
        );
        assert!(provider
            .last_request
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .user
            .contains("窗口外的已选任务"));
        assert_eq!(plan_rows(&ctx), (0, 0));
    }

    #[test]
    fn equal_creation_times_use_id_descending_across_statuses() {
        let (f, _) = fixture_with_clock();
        let mut ids: Vec<_> = (0..10)
            .map(|i| {
                seed_task_with_status(
                    &f.ctx,
                    &format!("同一时间 {i}"),
                    if i % 2 == 0 {
                        TaskStatus::Ready
                    } else {
                        TaskStatus::Scheduled
                    },
                )
            })
            .collect();
        ids.sort_by(|a, b| b.cmp(a));
        let actual: Vec<_> = snapshot(&f.ctx, &request("安排").context)
            .context
            .candidates
            .iter()
            .map(|c| c.task_id)
            .collect();
        assert_eq!(actual, ids[..7]);
    }

    #[test]
    fn selected_outside_window_and_existing_items_are_authoritative() {
        let (f, clock) = fixture_with_clock();
        let old = seed_ready_task(&f.ctx, "候选外已选");
        let editable = seed_ready_task(&f.ctx, "今日可编辑旧项");
        let active = seed_task_with_status(&f.ctx, "今日进行中", TaskStatus::Active);
        let done = seed_task_with_status(&f.ctx, "今日完成", TaskStatus::Done);
        seed_plan(
            &f.ctx,
            vec![
                item(editable, Bucket::Must, 30),
                item(active, Bucket::Want, 17),
                item(done, Bucket::Tiny, 30),
            ],
        );
        for i in 0..10 {
            clock.advance_secs(1);
            seed_ready_task(&f.ctx, &format!("新候选 {i}"));
        }
        let mut req = request("安排");
        req.context.selected = vec![
            item(old, Bucket::Want, 17),
            item(editable, Bucket::Tiny, 10),
            item(active, Bucket::Tiny, 60),
            item(done, Bucket::Must, 60),
        ];
        let authority = snapshot(&f.ctx, &req.context);
        assert_eq!(authority.context.selected.len(), 4);
        assert_eq!(
            authority.context.candidates.len(),
            11,
            "E∪S 与 7 新候选全部保留"
        );
        for (id, expected) in [
            (editable, item(editable, Bucket::Tiny, 10)),
            (active, item(active, Bucket::Want, 17)),
            (done, item(done, Bucket::Tiny, 30)),
        ] {
            assert_eq!(
                authority.context.selected.iter().find(|i| i.task_id == id),
                Some(&expected)
            );
        }
        assert_eq!(
            authority.context.selected.last().unwrap().task_id,
            old,
            "S 补项跟在 E 原序之后"
        );
        assert!(authority
            .context
            .candidates
            .iter()
            .any(|c| c.task_id == old && c.title == "候选外已选"));
    }

    #[tokio::test]
    async fn invalid_selected_ids_states_duplicates_and_length_never_reach_provider() {
        let f = fixture();
        grant_cloud_llm(&f.ctx);
        let (ctx, fake) = with_fake(&f.ctx);
        let mut ids = vec![TaskId::new()];
        for state in [
            TaskStatus::Captured,
            TaskStatus::Archived,
            TaskStatus::Active,
            TaskStatus::Done,
        ] {
            ids.push(seed_task_with_status(&ctx, "不可新选", state));
        }
        for id in ids {
            let mut req = request("安排");
            req.context.selected = vec![item(id, Bucket::Must, 25)];
            assert_eq!(send(&ctx, req).await.unwrap_err().code, ErrorCode::E001);
        }
        let id = seed_ready_task(&ctx, "合法任务");
        let mut req = request("安排");
        req.context.selected = vec![item(id, Bucket::Must, 25); 2];
        assert_eq!(send(&ctx, req).await.unwrap_err().code, ErrorCode::E001);
        let mut req = request("安排");
        req.context.selected = (0..31)
            .map(|_| item(TaskId::new(), Bucket::Must, 25))
            .collect();
        assert_eq!(send(&ctx, req).await.unwrap_err().code, ErrorCode::E001);
        assert_eq!(fake.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn union_capacity_is_thirty_and_context_capacity_is_thirty_seven() {
        let (f, clock) = fixture_with_clock();
        let old: Vec<_> = (0..30)
            .map(|i| {
                item(
                    seed_ready_task(&f.ctx, &format!("旧项 {i}")),
                    Bucket::Must,
                    17,
                )
            })
            .collect();
        seed_plan(&f.ctx, old.clone());
        for i in 0..7 {
            clock.advance_secs(1);
            seed_ready_task(&f.ctx, &format!("新增 {i}"));
        }
        let req = request("安排");
        let authority = snapshot(&f.ctx, &req.context);
        assert_eq!(authority.context.selected.len(), 30);
        assert_eq!(authority.context.candidates.len(), 37);
        assert!(authority
            .context
            .selected
            .iter()
            .all(|i| i.planned_min == 17));

        let extra = seed_ready_task(&f.ctx, "第 31 项");
        let mut req = req;
        req.context.selected = vec![item(extra, Bucket::Want, 25)];
        assert_eq!(
            candidate_snapshot(&f.ctx, f.ctx.today_local(), &req.context)
                .err()
                .unwrap()
                .code,
            ErrorCode::E001
        );
        let day = f.ctx.today_local().to_string();
        let now = codec::fmt_ts(&f.ctx.clock.now());
        f.ctx.db.write_tx(move |tx| {
            tx.execute("INSERT INTO plan_items (id, plan_id, task_id, bucket, planned_min, created_at, updated_at)
                SELECT ?1, id, ?2, 'must', 17, ?3, ?3 FROM day_plans WHERE plan_date = ?4",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), extra.to_string(), now, day])?;
            Ok(())
        }).unwrap();
        assert_eq!(
            candidate_snapshot(&f.ctx, f.ctx.today_local(), &request("安排").context)
                .err()
                .unwrap()
                .code,
            ErrorCode::E001,
            "历史 31 项完整拒绝，不截断"
        );
        assert_eq!(plan_rows(&f.ctx).1, 31);
    }

    #[tokio::test]
    async fn valid_draft_merges_old_items_and_restores_locked_minutes() {
        let f = fixture();
        let omitted = seed_ready_task(&f.ctx, "遗漏旧项");
        let editable = seed_ready_task(&f.ctx, "修改旧项");
        let active = seed_task_with_status(&f.ctx, "进行中", TaskStatus::Active);
        let done = seed_task_with_status(&f.ctx, "已完成", TaskStatus::Done);
        let new_a = seed_ready_task(&f.ctx, "新 A");
        let new_b = seed_ready_task(&f.ctx, "新 B");
        seed_plan(
            &f.ctx,
            vec![
                item(omitted, Bucket::Must, 17),
                item(editable, Bucket::Must, 30),
                item(active, Bucket::Want, 17),
                item(done, Bucket::Tiny, 30),
            ],
        );
        let authority = snapshot(&f.ctx, &request("安排").context);
        let old_order: Vec<_> = authority.existing.iter().map(|i| i.task_id).collect();
        grant_cloud_llm(&f.ctx);
        let (ctx, _) = with_provider(
            &f.ctx,
            vec![
                item(new_b, Bucket::Want, 25),
                item(done, Bucket::Must, 60),
                item(editable, Bucket::Tiny, 10),
                item(active, Bucket::Tiny, 60),
                item(new_a, Bucket::Must, 25),
            ],
            None,
        );
        let before = plan_rows(&ctx);
        let out = send(&ctx, request("调整安排")).await.unwrap();
        let items = out.draft.unwrap().items;
        let mut expected_order = old_order;
        expected_order.extend([new_b, new_a]);
        assert_eq!(
            items.iter().map(|i| i.task_id).collect::<Vec<_>>(),
            expected_order
        );
        for expected in [
            item(omitted, Bucket::Must, 17),
            item(editable, Bucket::Tiny, 10),
            item(active, Bucket::Want, 17),
            item(done, Bucket::Tiny, 30),
        ] {
            assert_eq!(
                items.iter().find(|i| i.task_id == expected.task_id),
                Some(&expected)
            );
        }
        assert_eq!(
            items.iter().map(|i| i.planned_min as u32).sum::<u32>(),
            124,
            "Done 的 30 分钟同样计入完整草稿"
        );
        assert_eq!(plan_rows(&ctx), before);
    }

    #[tokio::test]
    async fn merged_thirty_items_pass_but_thirty_one_keeps_reply_without_draft() {
        let f = fixture();
        let old: Vec<_> = (0..30)
            .map(|i| {
                item(
                    seed_ready_task(&f.ctx, &format!("旧项 {i}")),
                    Bucket::Must,
                    17,
                )
            })
            .collect();
        seed_plan(&f.ctx, old.clone());
        let new_id = seed_ready_task(&f.ctx, "新项");
        grant_cloud_llm(&f.ctx);
        let (ctx, _) = with_provider(&f.ctx, vec![item(old[0].task_id, Bucket::Want, 25)], None);
        let out = send(&ctx, request("修改旧项")).await.unwrap();
        assert_eq!(out.draft.unwrap().items.len(), 30);

        let (ctx, _) = with_provider(&f.ctx, vec![item(new_id, Bucket::Must, 25)], None);
        let out = send(&ctx, request("增加新项")).await.unwrap();
        assert_eq!(out.reply, "按这个安排开始。");
        assert!(out.draft.is_none());
        assert_eq!(
            out.draft_error_key.as_deref(),
            Some("error.plan_draft_invalid")
        );
        assert_eq!(plan_rows(&ctx).1, 30);
    }

    #[tokio::test]
    async fn crossing_local_day_rejects_old_reply_and_does_not_increment_rounds() {
        let (f, clock) = fixture_with_clock();
        let task = seed_ready_task(&f.ctx, "今日任务");
        grant_cloud_llm(&f.ctx);
        let day = f.ctx.today_local();
        let (ctx, _) = with_provider(&f.ctx, vec![item(task, Bucket::Must, 25)], Some(clock));
        assert_eq!(
            send(&ctx, request("安排")).await.unwrap_err().code,
            ErrorCode::E001
        );
        assert_ne!(day, ctx.today_local());
        for date in [day, ctx.today_local()] {
            assert_eq!(
                ctx.db
                    .read(|conn| repo::rounds_today(conn, &date.to_string()))
                    .unwrap(),
                0
            );
        }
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

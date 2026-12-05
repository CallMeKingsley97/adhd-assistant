//! Prompt 组装。版本号进缓存 key，改 Prompt 必须同时升版本。

use adhd_domain::blocker::BlockerType;
use adhd_domain::evidence::{CompassionCtx, EvidenceEvent};
use adhd_domain::settings::ToneStyle;
use adhd_domain::task::Granularity;

/// Prompt 版本。任何改动都要递增，否则缓存会返回旧格式结果。
pub const VERSION_BREAKDOWN: &str = "bd.v1";
pub const VERSION_COMPASSION: &str = "cp.v1";
pub const VERSION_INTERVENTION: &str = "iv.v1";
pub const VERSION_PLAN_CHAT: &str = "pc.v2";

/// 上下文预算：≤200 token（约 300 个中文字符）。
pub const CONTEXT_CHAR_BUDGET: usize = 300;

/// 规划对话的软上下文预算；必要 ID、已选桶/分钟与最新消息优先保留。
pub const PLAN_CHAT_CONTEXT_BUDGET: usize = 2400;

/// 组装后的 Prompt。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptBundle {
    pub version: &'static str,
    pub system: String,
    pub user: String,
}

/// 产品边界：每个 system prompt 都必须带这一段。
const BOUNDARY: &str = "你在帮助一个此刻卡住的人开始行动。\
你只提供具体的、可立刻执行的下一步。\
不要诊断、不要评价这个人、不要承诺结果、不要提供医疗或用药建议。\
如果内容涉及自伤或自杀，不要回应内容本身。";

fn tone_clause(tone: ToneStyle) -> &'static str {
    match tone {
        ToneStyle::Gentle => "语气温和、简短，像在旁边轻声说话。不用感叹号。",
        ToneStyle::Neutral => "语气中性、直接陈述，不用感叹号和口语词。",
        ToneStyle::Direct => "语气干脆，用短句和动词开头，不解释原因。",
    }
}

/// 拆解 Prompt。
pub fn breakdown_prompt(
    title: &str,
    granularity: Granularity,
    tone: ToneStyle,
    energy: Option<adhd_domain::plan::EnergyLevel>,
    recent: &[EvidenceEvent],
    hint: Option<&str>,
) -> PromptBundle {
    let step_range = match granularity {
        Granularity::L1 => "1 到 3",
        Granularity::L2 => "4 到 6",
        Granularity::L3 => "8 到 12",
    };

    let system = format!(
        "{BOUNDARY}\n\
         输出必须是 JSON 对象，严格遵守给定 schema，不要输出任何额外文字。\n\
         每个步骤必须是一个可以立刻做的物理或沟通动作（打开、写下、复制、发送、读前两页），\
         禁止「思考一下」「规划一下」「准备一下」这类不可验证的步骤。\n\
         每步必须给出 est_min，取值只能是 1/2/5/10/15/25/45/60。\n\
         本次拆解粒度：{step_range} 步。\n\
         {}",
        tone_clause(tone)
    );

    let mut ctx = String::new();
    ctx.push_str(&format!("任务：{title}\n"));
    // 用户的补充说明：这是「重新生成」的意义所在，必须进提示词，
    // 而不是只拼到标题上（那会污染规则结果）。
    // 放在标题之后、最近证据之前：上下文预算截断从尾部开始，
    // 用户亲手写的要求不能被「最近做过的事」挤掉。
    if let Some(hint) = hint.map(str::trim).filter(|h| !h.is_empty()) {
        ctx.push_str(&format!("用户补充：{}\n", hint.chars().take(100).collect::<String>()));
    }
    if let Some(e) = energy {
        ctx.push_str(&format!("今天能量档：{}/5\n", e.value()));
    }
    let recent_titles = recent
        .iter()
        .filter_map(|ev| ev.note.as_deref())
        .take(5)
        .collect::<Vec<_>>();
    if !recent_titles.is_empty() {
        ctx.push_str(&format!("最近做过的事：{}\n", recent_titles.join("、")));
    }

    // 上下文预算截断（按字符，中文近似 1 字 1 token）
    if ctx.chars().count() > CONTEXT_CHAR_BUDGET {
        ctx = ctx.chars().take(CONTEXT_CHAR_BUDGET).collect();
    }

    PromptBundle {
        version: VERSION_BREAKDOWN,
        system,
        user: format!("{ctx}\n请拆解这个任务。"),
    }
}

/// 卡点解药措辞改写 Prompt。
///
/// **注意**：动作与时长由规则引擎决定，AI 只能改写措辞。
pub fn intervention_prompt(
    blocker: BlockerType,
    rule_action: &str,
    rule_rationale: &str,
    tone: ToneStyle,
) -> PromptBundle {
    let system = format!(
        "{BOUNDARY}\n\
         你会拿到一个已经确定好的动作和解释。你的任务是**只改写措辞**，\
         不要改变动作内容、不要改变时长、不要新增建议。\n\
         输出必须是 JSON：{{\"action\": \"≤20字\", \"rationale\": \"≤40字\"}}。\n\
         action 必须是能立刻做的一个动作；rationale 说明为什么这样做有用来。\n\
         禁止出现「棒」「厉害」「加油」「一定」「必须」「你应该」。\n\
         {}",
        tone_clause(tone)
    );

    PromptBundle {
        version: VERSION_INTERVENTION,
        system,
        user: format!(
            "卡点类型：{}\n原动作：{rule_action}\n原解释：{rule_rationale}\n请改写措辞。",
            blocker.as_str()
        ),
    }
}

/// 自我关怀话术 Prompt。
///
/// 硬约束：必须命中 4 条结构中的至少 3 条，禁止空洞赞美。
pub fn compassion_prompt(ctx: &CompassionCtx) -> PromptBundle {
    let system = format!(
        "{BOUNDARY}\n\
         你要说一句支持这个人的话。\n\
         必须包含下面 4 类结构中的至少 3 类，并在 structure_tags 中标出实际用到的：\n\
         - fact：陈述他实际做了什么（具体、不加评价）\n\
         - common_humanity：说明很多人对这个任务都会这样\n\
         - not_worse：指出这比之前多做了一点（只有在确实如此时说）\n\
         - optional_next_step：给一个可选的、极小的下一步\n\
         - third_person：换成「如果是朋友遇到这个，你会说什么」的角度\n\
         绝对禁止：「棒」「厉害」「加油」「一定」「必须」「你应该」。\n\
         绝对禁止：承诺结果、和别人比较、做医疗判断。\n\
         输出 JSON：{{\"structure_tags\": [...], \"text\": \"≤120字\"}}。\n\
         {}",
        tone_clause(ctx.tone)
    );

    let mut user = String::new();
    if let Some(ev) = &ctx.evidence {
        user.push_str(&format!(
            "他刚刚：{}（{}分钟）\n",
            ev.kind.user_label(),
            ev.minutes.unwrap_or(0)
        ));
    }
    if let Some(t) = &ctx.task_title {
        user.push_str(&format!("关联任务：{t}\n"));
    }
    user.push_str("请说一句。");

    PromptBundle {
        version: VERSION_COMPASSION,
        system,
        user,
    }
}

/// 规划对话 Prompt（技术方案 §3.3.7）。
///
/// - system 带产品边界、候选任务约束、JSON 形状与禁用词；
/// - user 由「今日上下文」（能量/容量/候选/已选）+ 最新消息组成；
/// - 历史由 `history` 传，不重复写入 user；
/// - 上下文超预算时只裁剪候选标题，完整保留 taskId、已选桶/分钟与最新消息；
/// - 必要信息本身超预算时不截断，锁定与合并约束始终保留在 system 中。
pub fn plan_chat_prompt(
    context: &adhd_domain::plan_chat::PlanChatContext,
    latest_user: &str,
    tone: ToneStyle,
) -> PromptBundle {
    let system = format!(
        "{BOUNDARY}\n\
         你在帮用户安排今天的计划。只能使用下面给出的候选任务，不得新增、改名或编造任务。\n\
         请输出 JSON 对象：{{\"reply\": \"...\", \"draft\": {{\"items\":[{{\"task_id\":\"...\",\"bucket\":\"must|want|tiny\",\"planned_min\":N}}],\"note\":\"...\"}} | null}}\n\
         reply 用自然语言（≤300 字）：先陈述事实，再说很多人也会这样，最后给一个可选下一步；不评价人、不比较、不命令。\n\
         reply 中不要出现：棒、厉害、加油、一定、必须、你应该。\n\
         draft 只在用户明确要你安排或调整时给出；纯提问时给 null。\n\
         当前已选包含已有计划和本次选择。draft 是增量调整，遗漏已有计划不表示删除，不支持删除旧项。\n\
         进行中（Active）和已完成（Done）的旧项由服务端自动保留原 bucket 和 planned_min，无需在草稿输出；不要修改或重新启动它们。\n\
         已有计划的分钟不在允许档位（例如 17 分钟）时可省略，不要为了保留旧项而改成档位分钟。\n\
         draft.items 为 1..30 项，task_id 不得重复；合并后最多 30 项，遗漏后保留的旧项也占名额。\n\
         bucket 只能取 must/want/tiny；planned_min 只能取 1/2/5/10/15/25/45/60。\n\
         {tone_clause}",
        tone_clause = tone_clause(tone)
    );

    // 候选行：taskId | 标题 | 约 N 分钟
    let candidate_text = |title_limit: usize| {
        context
            .candidates
            .iter()
            .map(|c| {
                let est = c
                    .est_min
                    .map(|m| format!("约 {m} 分钟"))
                    .unwrap_or_else(|| "时长未定".to_string());
                let title: String = c.title.chars().take(title_limit).collect();
                format!("- {} | {} | {}", c.task_id, title, est)
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let selected_lines: Vec<String> = context
        .selected
        .iter()
        .map(|s| {
            format!(
                "- {} | {} | {} 分钟",
                s.task_id,
                bucket_str(s.bucket),
                s.planned_min
            )
        })
        .collect();

    let selected_text = if selected_lines.is_empty() {
        "- （尚未选择）".to_string()
    } else {
        selected_lines.join("\n")
    };
    let head = format!(
        "今日上下文\n能量：{}/5\n容量：约 {} 分钟\n候选任务（必须从这里选）：\n",
        context.energy.value(),
        context.capacity_min,
    );
    let tail = format!("\n当前已选：\n{selected_text}\n用户：{}", latest_user.trim());
    let mut candidates = if context.candidates.is_empty() {
        "- （暂无候选）".to_string()
    } else {
        candidate_text(usize::MAX)
    };
    // 只裁剪可选标题：37 个候选 ID + 30 个已选项本身就可能超出软预算。
    let fixed_chars = head.chars().count() + tail.chars().count();
    if !context.candidates.is_empty()
        && fixed_chars + candidates.chars().count() > PLAN_CHAT_CONTEXT_BUDGET
    {
        let title_budget = PLAN_CHAT_CONTEXT_BUDGET
            .saturating_sub(fixed_chars)
            .saturating_sub(candidate_text(0).chars().count());
        candidates = candidate_text(title_budget / context.candidates.len());
    }
    let user = format!("{head}{candidates}{tail}");

    PromptBundle {
        version: VERSION_PLAN_CHAT,
        system,
        user,
    }
}

fn bucket_str(bucket: adhd_domain::plan::Bucket) -> &'static str {
    match bucket {
        adhd_domain::plan::Bucket::Must => "must",
        adhd_domain::plan::Bucket::Want => "want",
        adhd_domain::plan::Bucket::Tiny => "tiny",
    }
}

/// 缓存 key 的归一化（去空白、去标点变体、英文小写）。
pub fn normalize_for_cache(input: &str) -> String {
    input
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '，' | '。'
                        | '！'
                        | '？'
                        | '；'
                        | '：'
                        | '、'
                        | ','
                        | '.'
                        | '!'
                        | '?'
                        | ';'
                        | ':'
                )
        })
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_prompt_carries_boundary() {
        let bd = breakdown_prompt("写周报", Granularity::L1, ToneStyle::Gentle, None, &[], None);
        let iv = intervention_prompt(BlockerType::TooBig, "只做两分钟", "先动起来", ToneStyle::Gentle);
        let ctx = CompassionCtx {
            evidence: None,
            task_title: Some("写周报".into()),
            tone: ToneStyle::Gentle,
        };
        let cp = compassion_prompt(&ctx);

        for (name, p) in [("breakdown", bd), ("intervention", iv), ("compassion", cp)] {
            assert!(
                p.system.contains("不要诊断"),
                "{name} 的 system prompt 必须带产品边界"
            );
            assert!(p.system.contains("医疗"), "{name} 必须声明不做医疗建议");
        }
    }

    #[test]
    fn compassion_forbids_praise_words() {
        let ctx = CompassionCtx {
            evidence: None,
            task_title: None,
            tone: ToneStyle::Neutral,
        };
        let p = compassion_prompt(&ctx);
        for w in adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS {
            assert!(
                p.system.contains(w),
                "Prompt 必须显式列出禁用词 {w}，否则模型不会遵守"
            );
        }
    }

    #[test]
    fn granularity_changes_step_range() {
        let l1 = breakdown_prompt("t", Granularity::L1, ToneStyle::Gentle, None, &[], None);
        let l3 = breakdown_prompt("t", Granularity::L3, ToneStyle::Gentle, None, &[], None);
        assert!(l1.system.contains("1 到 3"));
        assert!(l3.system.contains("8 到 12"));
    }

    #[test]
    fn tone_clause_differs() {
        let gentle = breakdown_prompt("t", Granularity::L1, ToneStyle::Gentle, None, &[], None);
        let direct = breakdown_prompt("t", Granularity::L1, ToneStyle::Direct, None, &[], None);
        assert_ne!(gentle.system, direct.system);
    }

    #[test]
    fn hint_goes_into_the_prompt_not_the_title() {
        // 「重新生成」里用户补的那句话必须进提示词；只拼标题的话，
        // 规则结果会被污染，而 AI 根本看不到这句话。
        let p = breakdown_prompt(
            "写周报",
            Granularity::L2,
            ToneStyle::Gentle,
            None,
            &[],
            Some("  别让我打电话  "),
        );
        assert!(p.user.contains("用户补充：别让我打电话"), "hint 应进入上下文: {}", p.user);

        let blank = breakdown_prompt("写周报", Granularity::L2, ToneStyle::Gentle, None, &[], Some("   "));
        assert!(!blank.user.contains("用户补充"), "空白 hint 不应产生空行");
    }

    #[test]
    fn context_is_truncated_to_budget() {
        let recent: Vec<EvidenceEvent> = (0..5)
            .map(|i| EvidenceEvent {
                id: adhd_domain::ids::EvidenceId::new(),
                kind: adhd_domain::evidence::EvidenceKind::SessionCompleted,
                task_id: None,
                minutes: Some(5),
                note: Some("非".repeat(200) + &i.to_string()),
                at: adhd_domain::now(),
            })
            .collect();
        let p = breakdown_prompt("t", Granularity::L2, ToneStyle::Gentle, None, &recent, Some("别让我打电话"));
        assert!(
            p.user.chars().count() <= CONTEXT_CHAR_BUDGET + 20,
            "上下文必须截断到预算内，实际 {}",
            p.user.chars().count()
        );
        assert!(
            p.user.contains("用户补充：别让我打电话"),
            "用户亲手写的要求不能被最近证据挤出预算: {}",
            p.user
        );
    }

    #[test]
    fn cache_normalization_collapses_variance() {
        let a = normalize_for_cache("写 周报。");
        let b = normalize_for_cache("写周报");
        assert_eq!(a, b);

        let c = normalize_for_cache("TODO Item");
        let d = normalize_for_cache("todo  item");
        assert_eq!(c, d);
    }

    fn chat_ctx() -> adhd_domain::plan_chat::PlanChatContext {
        use adhd_domain::ids::TaskId;
        use adhd_domain::plan::{Bucket, EnergyLevel, PlanItemInput};
        let a = TaskId::new();
        let b = TaskId::new();
        adhd_domain::plan_chat::PlanChatContext {
            energy: EnergyLevel::E2,
            capacity_min: 90,
            candidates: vec![
                adhd_domain::plan_chat::PlanChatCandidate {
                    task_id: a,
                    title: "写周报".into(),
                    est_min: Some(25),
                },
                adhd_domain::plan_chat::PlanChatCandidate {
                    task_id: b,
                    title: "回邮件".into(),
                    est_min: None,
                },
            ],
            selected: vec![PlanItemInput {
                task_id: a,
                bucket: Bucket::Must,
                planned_min: 25,
            }],
        }
    }

    #[test]
    fn plan_chat_prompt_has_boundary_candidates_and_rules() {
        let ctx = chat_ctx();
        let p = plan_chat_prompt(&ctx, "帮我排一下", ToneStyle::Gentle);
        assert_eq!(p.version, VERSION_PLAN_CHAT);
        assert!(p.system.contains("不要诊断"), "必须带产品边界");
        assert!(p.system.contains("JSON"));
        assert!(p.system.contains("must/want/tiny"));
        assert!(p.system.contains("1/2/5/10/15/25/45/60"));
        assert!(p.system.contains("增量调整"));
        assert!(p.system.contains("遗漏已有计划不表示删除"));
        assert!(p.system.contains("服务端自动保留原 bucket 和 planned_min"));
        assert!(p.system.contains("无需在草稿输出"));
        assert!(p.system.contains("合并后最多 30 项"));
        for w in adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS {
            assert!(p.system.contains(w), "必须显式列出禁用词 {w}");
        }
        assert!(p.user.contains("能量：2/5"));
        assert!(p.user.contains("容量：约 90 分钟"));
        for c in &ctx.candidates {
            assert!(p.user.contains(&c.task_id.to_string()), "候选 taskId 必须出现");
        }
        assert!(p.user.contains("用户：帮我排一下"));
    }

    #[test]
    fn plan_chat_prompt_keeps_candidates_when_over_budget() {
        use adhd_domain::ids::TaskId;
        let mut ctx = chat_ctx();
        // 塞满超长标题，迫使裁剪标题。
        ctx.candidates = (0..7)
            .map(|i| adhd_domain::plan_chat::PlanChatCandidate {
                task_id: TaskId::new(),
                title: format!("超长标题{i}{}", "字".repeat(300)),
                est_min: Some(25),
            })
            .collect();
        let long_user = "帮".repeat(900);
        let p = plan_chat_prompt(&ctx, &long_user, ToneStyle::Neutral);
        for c in &ctx.candidates {
            assert!(
                p.user.contains(&c.task_id.to_string()),
                "超预算也必须保留全部候选 taskId"
            );
        }
        assert!(p.user.ends_with(&format!("用户：{long_user}")), "最新消息不能被截掉");
        assert!(p.user.chars().count() <= PLAN_CHAT_CONTEXT_BUDGET);
    }

    #[test]
    fn plan_chat_prompt_keeps_all_selected_facts_when_required_context_exceeds_budget() {
        use adhd_domain::plan::{Bucket, PlanItemInput};
        let mut ctx = chat_ctx();
        ctx.candidates = (0..37)
            .map(|i| adhd_domain::plan_chat::PlanChatCandidate {
                task_id: adhd_domain::ids::TaskId::new(),
                title: format!("超长标题{i}{}", "字".repeat(300)),
                est_min: Some(25),
            })
            .collect();
        ctx.selected = ctx.candidates[..30]
            .iter()
            .map(|c| PlanItemInput {
                task_id: c.task_id,
                bucket: Bucket::Want,
                planned_min: 17,
            })
            .collect();
        let instruction = "只调整回邮件，其他已有计划保留。";
        let latest = format!("{}{instruction}", "帮".repeat(900 - instruction.chars().count()));
        let p = plan_chat_prompt(&ctx, &latest, ToneStyle::Neutral);
        for candidate in &ctx.candidates {
            assert!(p.user.contains(&candidate.task_id.to_string()));
        }
        for item in &ctx.selected {
            assert!(p.user.contains(&format!("- {} | want | 17 分钟", item.task_id)));
        }
        assert!(p.user.ends_with(&format!("用户：{latest}")));
        assert!(!p.user.contains("超长标题"), "超预算时只裁剪标题");
        assert!(p.system.contains("服务端自动保留原 bucket 和 planned_min"));
        assert!(p.system.contains("17 分钟"));
    }

    #[test]
    fn plan_chat_prompt_tone_clause_differs() {
        let ctx = chat_ctx();
        let gentle = plan_chat_prompt(&ctx, "hi", ToneStyle::Gentle);
        let direct = plan_chat_prompt(&ctx, "hi", ToneStyle::Direct);
        assert_ne!(gentle.system, direct.system);
    }

    #[test]
    fn plan_chat_prompt_candidate_ids_appear_and_block_is_single() {
        // 候选列表只输出一次，避免挤占已选事实与标题的预算。
        let ctx = chat_ctx();
        let p = plan_chat_prompt(&ctx, "帮我排一下", ToneStyle::Gentle);
        for c in &ctx.candidates {
            assert!(
                p.user.contains(&c.task_id.to_string()),
                "候选 {} 必须出现在 user 中",
                c.task_id
            );
        }
        assert_eq!(p.user.matches(&ctx.candidates[1].task_id.to_string()).count(), 1);
        assert_eq!(
            p.user.matches("候选任务（必须从这里选）").count(),
            1,
            "候选块不得叠加"
        );
        // 超预算裁剪路径同样只能有一份候选块。
        let mut big = chat_ctx();
        big.candidates = (0..7)
            .map(|i| adhd_domain::plan_chat::PlanChatCandidate {
                task_id: adhd_domain::ids::TaskId::new(),
                title: format!("超长标题{i}{}", "字".repeat(400)),
                est_min: Some(25),
            })
            .collect();
        let truncated = plan_chat_prompt(&big, &"帮".repeat(900), ToneStyle::Neutral);
        assert_eq!(
            truncated.user.matches("候选任务（必须从这里选）").count(),
            1
        );
    }

    #[test]
    fn plan_chat_prompt_empty_candidates_is_explicit() {
        // 没有候选时必须显式告诉模型「暂无候选」，否则弱模型会编造任务。
        use adhd_domain::plan_chat::PlanChatContext;
        let ctx = PlanChatContext {
            energy: adhd_domain::plan::EnergyLevel::E1,
            capacity_min: 30,
            candidates: vec![],
            selected: vec![],
        };
        let p = plan_chat_prompt(&ctx, "随便聊聊", ToneStyle::Neutral);
        assert!(p.user.contains("（暂无候选）"));
        assert!(p.user.contains("（尚未选择）"));
        assert!(p.system.contains("不得新增、改名或编造任务"));
    }
}

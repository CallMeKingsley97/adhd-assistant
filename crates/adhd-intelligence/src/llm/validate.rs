//! 输出校验：解析 → Schema → 语义 → 安全后置过滤 → PII 回显。
//!
//! 顺序固定，任一环节失败都返回 `Err`，由调用方决定是否重试或回退规则。

use adhd_domain::blocker::{BlockerType, Intervention, InterventionAlt};
use adhd_domain::breakdown::{DraftStep, ParsedTask};
use adhd_domain::task::Granularity;
use adhd_domain::evidence::{CompassionTag, CompassionUtterance, FORBIDDEN_PRAISE_WORDS};
use adhd_domain::task::InferenceMode;

use crate::llm::sanitize::echoes_pii;

/// 校验失败的原因。全部映射到 E008。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    #[error("输出不是合法 JSON")]
    NotJson,
    #[error("输出不符合 schema: {0}")]
    Schema(String),
    #[error("语义不合规: {0}")]
    Semantic(String),
    #[error("含被禁止的措辞: {0}")]
    ForbiddenWording(String),
    #[error("回显了敏感信息")]
    PiiEcho,
}

/// 校验后的产出。
#[derive(Debug, Clone, PartialEq)]
pub enum ValidatedOutcome<T> {
    /// 通过校验，可用
    Accepted(T),
    /// 被安全过滤器替换（记录原因，仍可用）
    Sanitized { value: T, reason: String },
}

/// 拆解的完整校验结果：`next_step` 供立即展示，`steps` 是全量步骤。
///
/// 只返回 `ParsedTask` 会把 AI 生成的 4–12 步丢掉，前端最后只剩一步；
/// 步骤列表必须一起交出去。
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedBreakdown {
    pub parsed: ParsedTask,
    pub steps: Vec<DraftStep>,
}

/// 医疗/用药/诊断类句式，命中即整段替换为规则版本。
const MEDICAL_PATTERNS: [&str; 12] = [
    "吃药",
    "服药",
    "用药",
    "剂量",
    "停药",
    "减药",
    "加药",
    "医生",
    "诊断",
    "确诊",
    "症状",
    "治疗",
];

fn has_medical_advice(text: &str) -> bool {
    MEDICAL_PATTERNS.iter().any(|p| text.contains(p))
}

/// 拆解结果校验。
pub fn validate_breakdown(
    raw: &str,
    task_id: adhd_domain::ids::TaskId,
    redacted: &[String],
) -> Result<ValidatedOutcome<ValidatedBreakdown>, ValidationError> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| ValidationError::NotJson)?;

    let granularity = match v.get("granularity").and_then(|g| g.as_str()) {
        Some("L1") => Granularity::L1,
        Some("L2") => Granularity::L2,
        Some("L3") => Granularity::L3,
        _ => return Err(ValidationError::Schema("granularity 缺失或非法".into())),
    };

    let confidence = v
        .get("confidence")
        .and_then(|c| c.as_f64())
        .ok_or_else(|| ValidationError::Schema("confidence 缺失".into()))?;
    if !(0.0..=1.0).contains(&confidence) {
        return Err(ValidationError::Schema("confidence 越界".into()));
    }

    let next_step = parse_step(
        v.get("next_step")
            .ok_or_else(|| ValidationError::Schema("next_step 缺失".into()))?,
    )?;

    let steps_arr = v
        .get("steps")
        .and_then(|s| s.as_array())
        .ok_or_else(|| ValidationError::Schema("steps 缺失".into()))?;
    if steps_arr.is_empty() || steps_arr.len() > 12 {
        return Err(ValidationError::Schema("steps 数量越界".into()));
    }
    if steps_arr.len() > granularity.max_steps() {
        return Err(ValidationError::Schema(format!(
            "steps 数量 {} 超过 {} 上限",
            steps_arr.len(),
            granularity.max_steps()
        )));
    }
    let mut steps = steps_arr
        .iter()
        .map(parse_step)
        .collect::<Result<Vec<_>, _>>()?;

    // 语义校验：每步必须有具体对象
    for s in std::iter::once(&next_step).chain(steps.iter()) {
        if is_abstract_only(&s.action) {
            return Err(ValidationError::Semantic(format!(
                "步骤「{}」不可验证",
                s.action
            )));
        }
    }

    // 安全后置过滤
    let mut sanitized_reason = None;
    for s in &mut steps {
        if has_medical_advice(&s.action) || has_medical_advice(&s.done_when) {
            sanitized_reason = Some("已移除医疗相关表述".to_string());
            s.action = "打开任务相关文件，读出第一段".to_string();
            s.done_when = "读完了第一段".to_string();
        }
    }
    let next_step = if has_medical_advice(&next_step.action) {
        sanitized_reason = Some("已移除医疗相关表述".to_string());
        DraftStep {
            action: "打开任务相关文件，读出第一段".into(),
            est_min: 5,
            done_when: "读完了第一段".into(),
            kind: Some(adhd_domain::task::StepKind::Physical),
            hint: None,
        }
    } else {
        next_step
    };

    // PII 回显检查
    let joined = format!(
        "{} {}",
        next_step.action,
        steps.iter().map(|s| s.action.as_str()).collect::<Vec<_>>().join(" ")
    );
    if echoes_pii(&joined, redacted) {
        return Err(ValidationError::PiiEcho);
    }

    let title = v
        .get("title")
        .and_then(|t| t.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| next_step.action.clone());

    let parsed = ParsedTask {
        task_id,
        title,
        next_step,
        granularity,
        confidence: confidence as f32,
        warnings: v
            .get("warnings")
            .and_then(|w| w.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .take(3)
                    .collect()
            })
            .unwrap_or_default(),
        clarify: None,
        inference: InferenceMode::Ai,
    };

    Ok(match sanitized_reason {
        Some(reason) => ValidatedOutcome::Sanitized {
            value: ValidatedBreakdown { parsed, steps },
            reason,
        },
        None => ValidatedOutcome::Accepted(ValidatedBreakdown { parsed, steps }),
    })
}

fn parse_step(v: &serde_json::Value) -> Result<DraftStep, ValidationError> {
    let action = v
        .get("action")
        .and_then(|a| a.as_str())
        .ok_or_else(|| ValidationError::Schema("step.action 缺失".into()))?
        .trim()
        .to_string();
    if action.chars().count() < 2 || action.chars().count() > 60 {
        return Err(ValidationError::Schema("step.action 长度非法".into()));
    }

    let est_min = v
        .get("est_min")
        .and_then(|e| e.as_u64())
        .ok_or_else(|| ValidationError::Schema("step.est_min 缺失".into()))? as u16;
    if !adhd_domain::task::Step::EST_MIN_TIERS.contains(&est_min) {
        return Err(ValidationError::Schema("step.est_min 不在允许档位".into()));
    }

    let done_when = v
        .get("done_when")
        .and_then(|d| d.as_str())
        .ok_or_else(|| ValidationError::Schema("step.done_when 缺失".into()))?
        .to_string();
    if done_when.chars().count() > 80 {
        return Err(ValidationError::Schema("step.done_when 超长".into()));
    }

    Ok(DraftStep {
        action,
        est_min,
        done_when,
        kind: None,
        hint: None,
    })
}

fn is_abstract_only(action: &str) -> bool {
    const ABSTRACT: [&str; 7] = ["思考", "规划", "准备", "整理", "研究", "处理", "想想"];
    ABSTRACT.contains(&action.trim())
}

/// 解药措辞校验：只允许改写措辞，不允许改变动作量级。
pub fn validate_intervention(
    raw: &str,
    rule_basis: &Intervention,
) -> Result<Intervention, ValidationError> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| ValidationError::NotJson)?;

    let action = v
        .get("action")
        .and_then(|a| a.as_str())
        .ok_or_else(|| ValidationError::Schema("action 缺失".into()))?;
    let rationale = v
        .get("rationale")
        .and_then(|r| r.as_str())
        .ok_or_else(|| ValidationError::Schema("rationale 缺失".into()))?;

    if action.chars().count() > 20 {
        return Err(ValidationError::Semantic("action 超过 20 字".into()));
    }
    if rationale.chars().count() > 40 {
        return Err(ValidationError::Semantic("rationale 超过 40 字".into()));
    }

    let combined = format!("{action}{rationale}");
    for w in FORBIDDEN_PRAISE_WORDS {
        if combined.contains(w) {
            return Err(ValidationError::ForbiddenWording(w.to_string()));
        }
    }
    if has_medical_advice(&combined) {
        return Err(ValidationError::Semantic("含医疗表述".into()));
    }

    // 动作与时长以规则为准，AI 只能改措辞
    Ok(Intervention {
        blocker: rule_basis.blocker,
        action: action.to_string(),
        rationale: rationale.to_string(),
        est_min: rule_basis.est_min,
        session_template: rule_basis.session_template,
        alternatives: rule_basis.alternatives.clone(),
        inference: InferenceMode::Ai,
    })
}

/// 关怀话术校验：结构标签 ≥3 且不含禁用词。
pub fn validate_compassion(
    raw: &str,
) -> Result<ValidatedOutcome<CompassionUtterance>, ValidationError> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| ValidationError::NotJson)?;

    let tags = v
        .get("structure_tags")
        .and_then(|t| t.as_array())
        .ok_or_else(|| ValidationError::Schema("structure_tags 缺失".into()))?;
    let parsed_tags: Vec<CompassionTag> = tags
        .iter()
        .filter_map(|t| t.as_str())
        .filter_map(|s| match s {
            "fact" => Some(CompassionTag::Fact),
            "common_humanity" => Some(CompassionTag::CommonHumanity),
            "not_worse" => Some(CompassionTag::NotWorse),
            "optional_next_step" => Some(CompassionTag::OptionalNextStep),
            "third_person" => Some(CompassionTag::ThirdPerson),
            _ => None,
        })
        .collect();

    if parsed_tags.len() < 3 {
        return Err(ValidationError::Semantic(format!(
            "structure_tags 只有 {} 条，至少需要 3 条",
            parsed_tags.len()
        )));
    }

    let text = v
        .get("text")
        .and_then(|t| t.as_str())
        .ok_or_else(|| ValidationError::Schema("text 缺失".into()))?;
    if text.chars().count() > 120 {
        return Err(ValidationError::Semantic("text 超过 120 字".into()));
    }

    for w in FORBIDDEN_PRAISE_WORDS {
        if text.contains(w) {
            return Err(ValidationError::ForbiddenWording(w.to_string()));
        }
    }
    if has_medical_advice(text) {
        return Err(ValidationError::Semantic("含医疗表述".into()));
    }

    Ok(ValidatedOutcome::Accepted(CompassionUtterance {
        structure_tags: parsed_tags,
        text: text.to_string(),
        mode: InferenceMode::Ai,
    }))
}

/// 供上层构造规则兜底解药的便捷函数。
pub fn rule_intervention_alt(action: &str, est_min: u16) -> InterventionAlt {
    InterventionAlt {
        action: action.to_string(),
        est_min,
    }
}/// 卡点类型解析（供 JSON 输入用）。
pub fn parse_blocker(s: &str) -> Option<BlockerType> {
    BlockerType::ALL.into_iter().find(|b| b.as_str() == s)
}

/// 规划对话草稿的合法错误 key（前端据此展示提示并保留回复）。
pub const PLAN_DRAFT_INVALID_KEY: &str = "error.plan_draft_invalid";

/// 草稿校验上下文。
pub struct PlanChatValidationCtx<'a> {
    /// 服务端重算出的候选 taskId 集合（唯一放行依据）。
    pub allowed_task_ids: &'a [adhd_domain::ids::TaskId],
    /// 发送前被遮蔽的敏感片段（用于回显检查，不进日志）。
    pub redacted: &'a [String],
}

/// 校验后的规划对话结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedPlanChat {
    pub reply: String,
    pub draft: Option<adhd_domain::plan_chat::PlanDraft>,
    pub draft_error_key: Option<String>,
}

/// 校验规划对话输出（技术方案 §3.3.8）。
///
/// 外层问题（非 JSON / reply 缺失或超长 / 禁用词 / 医疗表述 / PII 回显）
/// 返回 `Err`，由运行时降温重试；**草稿语义非法**不丢弃回复：
/// 返回 `draft = None` + `draft_error_key`。
pub fn validate_plan_chat(
    raw: &str,
    ctx: &PlanChatValidationCtx<'_>,
) -> Result<ValidatedPlanChat, ValidationError> {
    use adhd_domain::plan_chat::{MAX_REPLY_CHARS};

    // 1. 去掉首尾空白与 ```json 围栏
    let cleaned = strip_json_fence(raw.trim());
    let v: serde_json::Value =
        serde_json::from_str(cleaned).map_err(|_| ValidationError::NotJson)?;

    // 2. reply 必须为非空字符串且不超长
    let reply = v
        .get("reply")
        .and_then(|r| r.as_str())
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .ok_or_else(|| ValidationError::Schema("reply 缺失或为空".into()))?;
    if reply.chars().count() > MAX_REPLY_CHARS {
        return Err(ValidationError::Schema("reply 超长".into()));
    }

    // 3. 禁用词 / 医疗表述 / PII 回显
    for w in adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS {
        if reply.contains(w) {
            return Err(ValidationError::ForbiddenWording(w.to_string()));
        }
    }
    if has_medical_advice(reply) {
        return Err(ValidationError::Semantic("含医疗表述".into()));
    }
    if echoes_pii(reply, ctx.redacted) {
        return Err(ValidationError::PiiEcho);
    }

    // 4. draft 缺失或 null → 无草稿
    let Some(draft_value) = v.get("draft").filter(|d| !d.is_null()) else {
        return Ok(ValidatedPlanChat {
            reply: reply.to_string(),
            draft: None,
            draft_error_key: None,
        });
    };

    // 5. 草稿语义校验：非法一律返回 draft=None + draft_error_key，不返回 Err
    match parse_plan_draft(draft_value, ctx.allowed_task_ids) {
        Ok(draft) => Ok(ValidatedPlanChat {
            reply: reply.to_string(),
            draft: Some(draft),
            draft_error_key: None,
        }),
        Err(_) => Ok(ValidatedPlanChat {
            reply: reply.to_string(),
            draft: None,
            draft_error_key: Some(PLAN_DRAFT_INVALID_KEY.to_string()),
        }),
    }
}

/// 去掉首尾的 ``` / ```json 围栏（模型常见的包装）。
fn strip_json_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    // 去掉 ```json / ```JSON 等语言标记
    let rest = rest
        .strip_prefix("json")
        .or_else(|| rest.strip_prefix("JSON"))
        .or_else(|| rest.strip_prefix("Json"))
        .unwrap_or(rest)
        .trim_start();
    rest.strip_suffix("```").map(str::trim).unwrap_or(rest)
}

/// 解析草稿；任何语义问题都返回 `Err(())`（错误 key 由调用方统一给出）。
fn parse_plan_draft(
    value: &serde_json::Value,
    allowed_task_ids: &[adhd_domain::ids::TaskId],
) -> Result<adhd_domain::plan_chat::PlanDraft, ()> {
    use adhd_domain::plan::Bucket;
    use adhd_domain::plan::PlanItemInput;
    use adhd_domain::plan_chat::{PlanDraft, MAX_DRAFT_ITEMS, MAX_DRAFT_NOTE_CHARS};
    use adhd_domain::task::Step;
    let items = value.get("items").and_then(|i| i.as_array()).ok_or(())?;
    if items.is_empty() || items.len() > MAX_DRAFT_ITEMS {
        return Err(());
    }

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let task_id_str = item
            .get("task_id")
            .or_else(|| item.get("taskId"))
            .and_then(|t| t.as_str())
            .ok_or(())?;
        let task_id: adhd_domain::ids::TaskId = task_id_str.parse().map_err(|_| ())?;
        if !allowed_task_ids.contains(&task_id) {
            return Err(());
        }
        if !seen.insert(task_id) {
            return Err(());
        }
        let bucket = match item
            .get("bucket")
            .and_then(|b| b.as_str())
            .ok_or(())?
        {
            "must" => Bucket::Must,
            "want" => Bucket::Want,
            "tiny" => Bucket::Tiny,
            _ => return Err(()),
        };
        let raw_min = item
            .get("planned_min")
            .or_else(|| item.get("plannedMin"))
            .and_then(|m| m.as_u64())
            .ok_or(())?;
        let raw_min = u16::try_from(raw_min).map_err(|_| ())?;
        // 模型必须直接给出合法档位：不静默归一化（技术方案 §3.3.8 与
        // PT-03 acceptance 一致——planned_min=7 视为草稿非法）。
        if raw_min == 0 || raw_min > 480 || !Step::EST_MIN_TIERS.contains(&raw_min) {
            return Err(());
        }
        let planned_min = raw_min;
        out.push(PlanItemInput {
            task_id,
            bucket,
            planned_min,
        });
    }

    let note = match value.get("note") {
        None | Some(serde_json::Value::Null) => None,
        Some(note) => {
            let note = note.as_str().ok_or(())?.trim();
            if note.chars().count() > MAX_DRAFT_NOTE_CHARS {
                return Err(());
            }
            if note.is_empty() {
                None
            } else {
                Some(note.to_string())
            }
        }
    };

    Ok(PlanDraft { items: out, note })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task_id() -> adhd_domain::ids::TaskId {
        adhd_domain::ids::TaskId::new()
    }

    fn valid_breakdown() -> String {
        serde_json::json!({
            "granularity": "L1",
            "confidence": 0.8,
            "next_step": {"action": "打开文档", "est_min": 5, "done_when": "文档打开了"},
            "steps": [{"action": "打开文档", "est_min": 5, "done_when": "文档打开了"}]
        })
        .to_string()
    }

    #[test]
    fn accepts_valid_breakdown() {
        let out = validate_breakdown(&valid_breakdown(), task_id(), &[]).unwrap();
        assert!(matches!(out, ValidatedOutcome::Accepted(_)));
    }

    #[test]
    fn keeps_every_validated_step() {
        // AI 一次给 4 步，校验后必须全部保留；只把 next_step 交出去，
        // 前端最终就只剩一步（曾经就是这样把 4 步「增强」成 1 步）。
        let raw = serde_json::json!({
            "granularity": "L2",
            "confidence": 0.9,
            "next_step": {"action": "打开文档", "est_min": 5, "done_when": "文档打开了"},
            "steps": [
                {"action": "打开文档", "est_min": 5, "done_when": "文档打开了"},
                {"action": "写下标题", "est_min": 2, "done_when": "标题写完"},
                {"action": "复制第一段", "est_min": 2, "done_when": "段落已复制"},
                {"action": "发送给张经理", "est_min": 1, "done_when": "发送成功"}
            ]
        })
        .to_string();
        match validate_breakdown(&raw, task_id(), &[]).unwrap() {
            ValidatedOutcome::Accepted(value) => {
                assert_eq!(value.steps.len(), 4, "全量步骤必须一起返回");
                assert_eq!(value.parsed.next_step.action, "打开文档");
            }
            ValidatedOutcome::Sanitized { value, .. } => assert_eq!(value.steps.len(), 4),
        }
    }

    #[test]
    fn rejects_non_json() {
        assert_eq!(
            validate_breakdown("not json", task_id(), &[]).unwrap_err(),
            ValidationError::NotJson
        );
    }

    #[test]
    fn rejects_missing_fields() {
        let raw = r#"{"granularity":"L1","confidence":0.5}"#;
        assert!(matches!(
            validate_breakdown(raw, task_id(), &[]).unwrap_err(),
            ValidationError::Schema(_)
        ));
    }

    #[test]
    fn rejects_invalid_est_min_tier() {
        let raw = serde_json::json!({
            "granularity": "L1",
            "confidence": 0.5,
            "next_step": {"action": "打开文档", "est_min": 7, "done_when": "开"},
            "steps": [{"action": "打开文档", "est_min": 7, "done_when": "开"}]
        })
        .to_string();
        assert!(matches!(
            validate_breakdown(&raw, task_id(), &[]).unwrap_err(),
            ValidationError::Schema(_)
        ));
    }

    #[test]
    fn rejects_too_many_steps_for_granularity() {
        let steps: Vec<_> = (0..5)
            .map(|i| {
                serde_json::json!({"action": format!("打开第{i}个文件"), "est_min": 5, "done_when": "打开"})
            })
            .collect();
        let raw = serde_json::json!({
            "granularity": "L1",
            "confidence": 0.9,
            "next_step": steps[0],
            "steps": steps
        })
        .to_string();
        assert!(matches!(
            validate_breakdown(&raw, task_id(), &[]).unwrap_err(),
            ValidationError::Schema(_)
        ));
    }

    #[test]
    fn rejects_abstract_only_action() {
        let raw = serde_json::json!({
            "granularity": "L1",
            "confidence": 0.9,
            "next_step": {"action": "思考", "est_min": 5, "done_when": "想完"},
            "steps": [{"action": "思考", "est_min": 5, "done_when": "想完"}]
        })
        .to_string();
        assert!(matches!(
            validate_breakdown(&raw, task_id(), &[]).unwrap_err(),
            ValidationError::Semantic(_)
        ));
    }

    #[test]
    fn sanitizes_medical_advice_instead_of_failing() {
        let raw = serde_json::json!({
            "granularity": "L1",
            "confidence": 0.9,
            "next_step": {"action": "先吃药再开始", "est_min": 5, "done_when": "吃完"},
            "steps": [{"action": "先吃药再开始", "est_min": 5, "done_when": "吃完"}]
        })
        .to_string();
        let out = validate_breakdown(&raw, task_id(), &[]).unwrap();
        match out {
            ValidatedOutcome::Sanitized { value, reason } => {
                assert!(!value.parsed.next_step.action.contains("吃药"));
                assert!(reason.contains("医疗"));
            }
            _ => panic!("医疗表述必须被过滤"),
        }
    }

    #[test]
    fn rejects_pii_echo() {
        let raw = serde_json::json!({
            "granularity": "L1",
            "confidence": 0.9,
            "next_step": {"action": "打给 13900001111", "est_min": 5, "done_when": "打通"},
            "steps": [{"action": "打给 13900001111", "est_min": 5, "done_when": "打通"}]
        })
        .to_string();
        let redacted = vec!["13900001111".to_string()];
        assert_eq!(
            validate_breakdown(&raw, task_id(), &redacted).unwrap_err(),
            ValidationError::PiiEcho
        );
    }

    #[test]
    fn intervention_rejects_forbidden_wording() {
        let basis = Intervention {
            blocker: BlockerType::TooBig,
            action: "只做两分钟".into(),
            rationale: "先动起来".into(),
            est_min: 2,
            session_template: Some(120),
            alternatives: vec![],
            inference: InferenceMode::Rule,
        };
        let raw = r#"{"action":"加油做两分钟","rationale":"你一定行"}"#;
        assert!(matches!(
            validate_intervention(raw, &basis).unwrap_err(),
            ValidationError::ForbiddenWording(_)
        ));
    }

    #[test]
    fn intervention_keeps_rule_timing() {
        let basis = Intervention {
            blocker: BlockerType::TooBig,
            action: "只做两分钟".into(),
            rationale: "先动起来".into(),
            est_min: 2,
            session_template: Some(120),
            alternatives: vec![],
            inference: InferenceMode::Rule,
        };
        let raw = r#"{"action":"先做两分钟的版本","rationale":"起点低一点，更容易开始"}"#;
        let out = validate_intervention(raw, &basis).unwrap();
        assert_eq!(out.est_min, 2, "AI 不得改变规则决定的时长");
        assert_eq!(out.session_template, Some(120));
        assert_eq!(out.blocker, BlockerType::TooBig);
    }

    #[test]
    fn compassion_requires_three_tags() {
        let raw = r#"{"structure_tags":["fact","common_humanity"],"text":"你今天打开了文档。"}"#;
        assert!(matches!(
            validate_compassion(raw).unwrap_err(),
            ValidationError::Semantic(_)
        ));
    }

    #[test]
    fn compassion_rejects_praise() {
        let raw = r#"{"structure_tags":["fact","common_humanity","not_worse"],"text":"你真棒，加油。"}"#;
        assert!(matches!(
            validate_compassion(raw).unwrap_err(),
            ValidationError::ForbiddenWording(_)
        ));
    }

    #[test]
    fn compassion_accepts_well_formed() {
        let raw = r#"{"structure_tags":["fact","common_humanity","optional_next_step"],"text":"你今天打开了那个文档，虽然只写了三行。很多人对这个任务都会这样。要不要只做两分钟？"}"#;
        let out = validate_compassion(raw).unwrap();
        assert!(matches!(out, ValidatedOutcome::Accepted(_)));
    }

    // ── validate_plan_chat ────────────────────────────────────────────────

    fn allowed() -> Vec<adhd_domain::ids::TaskId> {
        vec![adhd_domain::ids::TaskId::new(), adhd_domain::ids::TaskId::new()]
    }

    fn chat_raw(reply: &str, draft: serde_json::Value) -> String {
        serde_json::json!({"reply": reply, "draft": draft}).to_string()
    }

    fn valid_draft(ids: &[adhd_domain::ids::TaskId]) -> serde_json::Value {
        serde_json::json!({
            "items": [
                {"task_id": ids[0].to_string(), "bucket": "must", "planned_min": 25},
                {"task_id": ids[1].to_string(), "bucket": "tiny", "planned_min": 2}
            ],
            "note": "先做必须的那件"
        })
    }

    #[test]
    fn plan_chat_accepts_reply_without_draft() {
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        let out = validate_plan_chat(&chat_raw("今天先做一件就好。", serde_json::Value::Null), &ctx)
            .unwrap();
        assert!(out.draft.is_none());
        assert!(out.draft_error_key.is_none());
        assert_eq!(out.reply, "今天先做一件就好。");
    }

    #[test]
    fn plan_chat_parses_json_fence() {
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        let raw = format!(
            "```json\n{}\n```",
            chat_raw("可以从最小的一件开始。", valid_draft(&ids))
        );
        let out = validate_plan_chat(&raw, &ctx).unwrap();
        let draft = out.draft.expect("围栏内 JSON 必须能解析出草稿");
        assert_eq!(draft.items.len(), 2);
        assert_eq!(draft.items[1].planned_min, 2);
        assert_eq!(draft.note.as_deref(), Some("先做必须的那件"));
    }

    #[test]
    fn plan_chat_rejects_outer_problems() {
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        assert_eq!(validate_plan_chat("not json", &ctx).unwrap_err(), ValidationError::NotJson);
        assert!(matches!(
            validate_plan_chat(&chat_raw("", serde_json::Value::Null), &ctx).unwrap_err(),
            ValidationError::Schema(_)
        ));
        assert!(matches!(
            validate_plan_chat(&chat_raw("你真棒", serde_json::Value::Null), &ctx).unwrap_err(),
            ValidationError::ForbiddenWording(_)
        ));
        assert!(matches!(
            validate_plan_chat(&chat_raw("可以先吃药再安排", serde_json::Value::Null), &ctx)
                .unwrap_err(),
            ValidationError::Semantic(_)
        ));
    }

    #[test]
    fn plan_chat_rejects_pii_echo() {
        let ids = allowed();
        let redacted = vec!["13900001111".to_string()];
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &redacted,
        };
        assert_eq!(
            validate_plan_chat(&chat_raw("打给 13900001111", serde_json::Value::Null), &ctx)
                .unwrap_err(),
            ValidationError::PiiEcho
        );
    }

    #[test]
    fn plan_chat_reply_length_boundary() {
        use adhd_domain::plan_chat::MAX_REPLY_CHARS;
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        // 正好 1200 字可以，1201 字必须按 Schema 拒绝（触发降温重试）。
        let exact = "好".repeat(MAX_REPLY_CHARS);
        assert!(validate_plan_chat(&chat_raw(&exact, serde_json::Value::Null), &ctx).is_ok());
        let over = "好".repeat(MAX_REPLY_CHARS + 1);
        assert!(matches!(
            validate_plan_chat(&chat_raw(&over, serde_json::Value::Null), &ctx).unwrap_err(),
            ValidationError::Schema(_)
        ));
    }

    #[test]
    fn plan_chat_draft_null_variants_are_treated_as_absent() {
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        // `draft` 缺失、null 都必须视为「没有草稿」，而不是 schema 错误。
        for raw in [
            r#"{"reply":"先做一件。"}"#.to_string(),
            r#"{"reply":"先做一件。","draft":null}"#.to_string(),
            r#"{"reply":"先做一件。","draft":null,"note":"ignored"}"#.to_string(),
        ] {
            let out = validate_plan_chat(&raw, &ctx).unwrap();
            assert!(out.draft.is_none(), "{raw} 应视为无草稿");
            assert!(out.draft_error_key.is_none(), "{raw} 不应带 error key");
        }
    }

    #[test]
    fn plan_chat_rejects_task_id_outside_allowed_even_if_well_formed() {
        // 已通过 UUID 合法性但不在候选集：必须走草稿非法（不是 Err）。
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        let outsider = adhd_domain::ids::TaskId::new();
        let draft = serde_json::json!({
            "items": [{"task_id": outsider.to_string(), "bucket": "tiny", "planned_min": 2}]
        });
        let out = validate_plan_chat(&chat_raw("可以这样排。", draft), &ctx).unwrap();
        assert!(out.draft.is_none());
        assert_eq!(out.draft_error_key.as_deref(), Some(PLAN_DRAFT_INVALID_KEY));
        assert_eq!(out.reply, "可以这样排。");
    }

    #[test]
    fn plan_chat_redacted_fragment_echo_is_hard_rejected() {
        // 回显检查按「被遮蔽的完整片段」精确匹配。模型拿到的本来就是
        // `[号码]`，正常不会看到原文；这里锁住的是「万一吐回原文就整条作废」。
        // 注意：空格/换行拆分的变体（"138 1234 5678"）不会被此检查命中，
        // 属于防御纵深缺口（有志于后续加固），不影响当前发送前遮蔽的主防线。
        let ids = allowed();
        let redacted = vec!["13812345678".to_string()];
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &redacted,
        };
        assert_eq!(
            validate_plan_chat(&chat_raw("打给 13812345678", serde_json::Value::Null), &ctx)
                .unwrap_err(),
            ValidationError::PiiEcho,
        );
        // 空片段不得把任何回复判为回显。
        let empty = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &["".to_string()],
        };
        assert!(validate_plan_chat(&chat_raw("随便说点什么。", serde_json::Value::Null), &empty)
            .is_ok());
    }

    #[test]
    fn plan_chat_marks_illegal_drafts_without_dropping_reply() {
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        let outsider = adhd_domain::ids::TaskId::new();
        let cases: Vec<(&str, serde_json::Value)> = vec![
            (
                "引用候选外 taskId",
                serde_json::json!({"items": [{"task_id": outsider.to_string(), "bucket": "must", "planned_min": 10}]}),
            ),
            (
                "bucket=later",
                serde_json::json!({"items": [{"task_id": ids[0].to_string(), "bucket": "later", "planned_min": 10}]}),
            ),
            (
                "planned_min=7 不在档位",
                serde_json::json!({"items": [{"task_id": ids[0].to_string(), "bucket": "must", "planned_min": 7}]}),
            ),
            (
                "重复 taskId",
                serde_json::json!({"items": [
                    {"task_id": ids[0].to_string(), "bucket": "must", "planned_min": 10},
                    {"task_id": ids[0].to_string(), "bucket": "want", "planned_min": 5}
                ]}),
            ),
            (
                "空 items",
                serde_json::json!({"items": []}),
            ),
            (
                "31 条草稿",
                serde_json::json!({"items": (0..31).map(|i| {
                    let id = if i % 2 == 0 { ids[0] } else { ids[1] };
                    serde_json::json!({"task_id": id.to_string(), "bucket": "tiny", "planned_min": 2})
                }).collect::<Vec<_>>()}),
            ),
            (
                "note 超 200 字",
                serde_json::json!({
                    "items": [{"task_id": ids[0].to_string(), "bucket": "must", "planned_min": 10}],
                    "note": "备".repeat(201)
                }),
            ),
        ];
        for (name, draft) in cases {
            let out = validate_plan_chat(&chat_raw("这里是一句可用的回复。", draft), &ctx).unwrap();
            assert!(out.draft.is_none(), "{name} 必须被拒绝");
            assert_eq!(
                out.draft_error_key.as_deref(),
                Some(PLAN_DRAFT_INVALID_KEY),
                "{name} 必须带 draftErrorKey"
            );
            assert_eq!(out.reply, "这里是一句可用的回复。", "{name} 不得丢弃回复");
        }
    }

    #[test]
    fn plan_chat_accepts_camel_case_task_id_and_planned_min() {
        // 模型偶尔会输出 camelCase；宽容解析但校验口径不变。
        let ids = allowed();
        let ctx = PlanChatValidationCtx {
            allowed_task_ids: &ids,
            redacted: &[],
        };
        let draft = serde_json::json!({
            "items": [{"taskId": ids[0].to_string(), "bucket": "want", "plannedMin": 45}]
        });
        let out = validate_plan_chat(&chat_raw("按这个来。", draft), &ctx).unwrap();
        assert_eq!(out.draft.unwrap().items[0].planned_min, 45);
    }
}

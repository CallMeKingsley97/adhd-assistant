use crate::error::AppError;
use crate::ids::{StepId, TaskId};
use crate::task::{Granularity, InferenceMode, StepKind};
use serde::{Deserialize, Serialize};

/// 单个步骤的 AI/规则产出（与 JSON Schema `step` 定义一一对应）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftStep {
    /// 2..=60 字
    pub action: String,
    /// 必须命中 EST_MIN_TIERS
    pub est_min: u16,
    /// 最长 80 字
    pub done_when: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<StepKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// 需要澄清时的单问（只问一个问题，两个选项）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clarify {
    /// 最长 60 字
    pub question: String,
    /// 恰好 2 个选项，每个最长 40 字
    pub options: [String; 2],
}

/// 解析后的任务。这是前端主视图的唯一数据来源。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedTask {
    pub task_id: TaskId,
    pub title: String,
    /// 下一步（永远是 steps[0] 的语义镜像）
    pub next_step: DraftStep,
    pub granularity: Granularity,
    /// 0.0..=1.0
    pub confidence: f32,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clarify: Option<Clarify>,
    pub inference: InferenceMode,
}

/// AI 流式返回的部分结果（`breakdown://chunk` 载荷）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownChunk {
    pub request_id: String,
    pub partial: PartialParsedTask,
}

/// 流式中间态：next_step 先到，steps 逐步补齐。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialParsedTask {
    pub task_id: TaskId,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_step: Option<DraftStep>,
    pub steps_so_far: Vec<DraftStep>,
}

/// 落库后的步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownApplied {
    pub task_id: TaskId,
    pub steps: Vec<StepId>,
    pub updated_at: crate::Timestamp,
}

/// 校验拆解结果是否满足产品硬约束。
pub fn validate_parsed(parsed: &ParsedTask) -> Result<(), AppError> {
    use crate::error::ErrorCode;

    if parsed.confidence < 0.0 || parsed.confidence > 1.0 {
        return Err(AppError::new(ErrorCode::E008).with_detail("confidence 越界"));
    }
    // 每步必须是具体动作：至少 2 字，且不得是纯抽象动词
    const ABSTRACT_ONLY: [&str; 7] = ["思考", "规划", "准备", "整理", "研究", "处理", "想想"];
    for step in std::iter::once(&parsed.next_step) {
        let a = step.action.trim();
        if a.chars().count() < 2 {
            return Err(AppError::new(ErrorCode::E008).with_detail("步骤描述过短"));
        }
        if ABSTRACT_ONLY.contains(&a) {
            return Err(AppError::new(ErrorCode::E008)
                .with_detail(format!("步骤「{a}」不可验证，需要具体动作")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    fn parsed(action: &str, confidence: f32) -> ParsedTask {
        ParsedTask {
            task_id: TaskId::new(),
            title: "写周报".into(),
            next_step: DraftStep {
                action: action.into(),
                est_min: 10,
                done_when: "写了 3 个关键词".into(),
                kind: Some(StepKind::Physical),
                hint: None,
            },
            granularity: Granularity::L1,
            confidence,
            warnings: vec![],
            clarify: None,
            inference: InferenceMode::Rule,
        }
    }

    #[test]
    fn accepts_concrete_action() {
        assert!(validate_parsed(&parsed("打开文档", 0.7)).is_ok());
    }

    #[test]
    fn rejects_abstract_only_action() {
        let err = validate_parsed(&parsed("思考", 0.8)).expect_err("抽象动词不可执行");
        assert_eq!(err.code, ErrorCode::E008);
    }

    #[test]
    fn rejects_confidence_out_of_range() {
        assert!(validate_parsed(&parsed("打开文档", 1.5)).is_err());
        assert!(validate_parsed(&parsed("打开文档", -0.1)).is_err());
    }

    #[test]
    fn clarify_has_exactly_two_options() {
        let c = Clarify {
            question: "开题报告第一步要交什么？".into(),
            options: ["确认模板格式".into(), "先写大纲".into()],
        };
        assert_eq!(c.options.len(), 2);
    }
}

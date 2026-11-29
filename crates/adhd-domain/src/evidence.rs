use crate::ids::{EvidenceId, TaskId};
use crate::task::InferenceMode;
use crate::Timestamp;
use serde::{Deserialize, Serialize};

/// 证据事件类型。**只存在正向事件，没有 failed / missed / streak_broken。**
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    /// 会话完成
    SessionCompleted,
    /// 有部分进展但没做完
    PartialProgress,
    /// 只是停在这里（用户主动结束）
    StoppedHere,
    /// 捕获了一个念头
    CapturedThought,
    /// 做了自我关怀动作
    SelfCareAction,
}

impl EvidenceKind {
    pub const ALL: [EvidenceKind; 5] = [
        EvidenceKind::SessionCompleted,
        EvidenceKind::PartialProgress,
        EvidenceKind::StoppedHere,
        EvidenceKind::CapturedThought,
        EvidenceKind::SelfCareAction,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::SessionCompleted => "session_completed",
            EvidenceKind::PartialProgress => "partial_progress",
            EvidenceKind::StoppedHere => "stopped_here",
            EvidenceKind::CapturedThought => "captured_thought",
            EvidenceKind::SelfCareAction => "self_care_action",
        }
    }

    /// 用户可见的一句话描述。
    pub fn user_label(self) -> &'static str {
        match self {
            EvidenceKind::SessionCompleted => "完成了一次",
            EvidenceKind::PartialProgress => "往前推了一点",
            EvidenceKind::StoppedHere => "停在这里，也算数",
            EvidenceKind::CapturedThought => "记下了一个念头",
            EvidenceKind::SelfCareAction => "照顾了一下自己",
        }
    }
}

/// 一条证据记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceEvent {
    pub id: EvidenceId,
    pub kind: EvidenceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub at: Timestamp,
}

/// 日期范围（闭区间）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateRange {
    pub from: crate::Date,
    pub to: crate::Date,
}

/// 一天的回顾。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayReview {
    pub date: crate::Date,
    pub evidence: Vec<EvidenceEvent>,
    /// 当日事件总数
    pub kind_count: u16,
    /// 其中时长最短的一件（"最小的一件"）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smallest: Option<EvidenceEvent>,
    /// 留给明天的一句话（用户可跳过）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_next: Option<String>,
    /// 当日总分钟
    pub total_minutes: u16,
    /// 低能量日标记：此时顶部文案会变成"今天能记一条就够"
    pub low_energy: bool,
}

impl DayReview {
    /// 全天无记录时的固定文案（不得显示"你没做任何事"）。
    pub const EMPTY_COPY: &'static str = "今天没有记录。休息也是可以的一天。";
    /// 低能量日达成一条后的固定文案。
    pub const LOW_ENERGY_ENOUGH_COPY: &'static str = "今天已经够了。";

    pub fn is_empty(&self) -> bool {
        self.kind_count == 0
    }
}

/// 自我关怀话术的结构标签（必须命中 ≥3 条）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompassionTag {
    /// 陈述事实
    Fact,
    /// 共同人性（"很多人都会这样"）
    CommonHumanity,
    /// 不更糟的收尾（"比昨天多做了一点"）
    NotWorse,
    /// 一个可选下一步
    OptionalNextStep,
    /// 第三人称视角
    ThirdPerson,
}

impl CompassionTag {
    pub const ALL: [CompassionTag; 5] = [
        CompassionTag::Fact,
        CompassionTag::CommonHumanity,
        CompassionTag::NotWorse,
        CompassionTag::OptionalNextStep,
        CompassionTag::ThirdPerson,
    ];
}

/// 话术请求上下文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompassionCtx {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_title: Option<String>,
    pub tone: crate::settings::ToneStyle,
}

/// 生成的话术。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompassionUtterance {
    pub structure_tags: Vec<CompassionTag>,
    pub text: String,
    pub mode: InferenceMode,
}

/// 禁用词（话术校验器与规则模板共同遵守）。
pub const FORBIDDEN_PRAISE_WORDS: [&str; 6] = ["棒", "厉害", "加油", "一定", "必须", "你应该"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_positive_evidence_kinds_exist() {
        assert_eq!(EvidenceKind::ALL.len(), 5);
        for kind in EvidenceKind::ALL {
            let s = kind.as_str();
            assert!(!s.contains("failed"), "不得存在失败事件: {s}");
            assert!(!s.contains("missed"), "不得存在错过事件: {s}");
            assert!(!s.contains("streak"), "不得存在连续打卡事件: {s}");
        }
    }

    #[test]
    fn empty_copy_is_non_judgemental() {
        let copy = DayReview::EMPTY_COPY;
        for w in FORBIDDEN_PRAISE_WORDS {
            assert!(!copy.contains(w));
        }
        assert!(!copy.contains("没有做"));
        assert!(copy.contains("休息也是可以"));
    }

    #[test]
    fn forbidden_words_list_is_exact() {
        assert_eq!(FORBIDDEN_PRAISE_WORDS.len(), 6);
        assert!(FORBIDDEN_PRAISE_WORDS.contains(&"加油"));
        assert!(FORBIDDEN_PRAISE_WORDS.contains(&"你应该"));
    }

    #[test]
    fn compassion_tags_count() {
        assert_eq!(CompassionTag::ALL.len(), 5);
    }

    #[test]
    fn evidence_serde_camel_case() {
        let e = EvidenceEvent {
            id: EvidenceId::new(),
            kind: EvidenceKind::StoppedHere,
            task_id: Some(TaskId::new()),
            minutes: Some(3),
            note: None,
            at: crate::now(),
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "stopped_here");
        assert!(v.get("taskId").is_some());
        assert!(v.get("minutes").is_some());
    }
}

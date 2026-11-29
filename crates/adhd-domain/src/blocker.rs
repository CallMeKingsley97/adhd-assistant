use crate::ids::{BlockerEventId, TaskId};
use crate::Timestamp;
use serde::{Deserialize, Serialize};

/// 四类卡点。**没有第五个「其他」选项**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockerType {
    /// 它太大了
    TooBig,
    /// 不知道自己该做什么
    TooVague,
    /// 我怕做不好
    TooAfraid,
    /// 我一点力气都没有
    NoEnergy,
}

impl BlockerType {
    pub const ALL: [BlockerType; 4] = [
        BlockerType::TooBig,
        BlockerType::TooVague,
        BlockerType::TooAfraid,
        BlockerType::NoEnergy,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            BlockerType::TooBig => "too_big",
            BlockerType::TooVague => "too_vague",
            BlockerType::TooAfraid => "too_afraid",
            BlockerType::NoEnergy => "no_energy",
        }
    }

    /// 用户可见的一句话（非评判，不带术语）。
    pub fn user_label(self) -> &'static str {
        match self {
            BlockerType::TooBig => "它太大了",
            BlockerType::TooVague => "不知道自己该做什么",
            BlockerType::TooAfraid => "我怕做不好",
            BlockerType::NoEnergy => "我一点力气都没有",
        }
    }

    /// 用户可见的补充说明。
    pub fn user_hint(self) -> &'static str {
        match self {
            BlockerType::TooBig => "它看着像个无底洞",
            BlockerType::TooVague => "说不清下一步",
            BlockerType::TooAfraid => "担心被看见、被评价",
            BlockerType::NoEnergy => "今天身体不配合",
        }
    }
}

/// 卡点判定来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectSource {
    /// 用户自己选的
    UserSelected,
    /// 规则推断的
    RuleInferred,
}

/// 卡点事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockerEvent {
    pub id: BlockerEventId,
    pub task_id: TaskId,
    pub blocker: BlockerType,
    pub detected_by: DetectSource,
    pub at: Timestamp,
    pub resolved: bool,
}

/// 备选解药（最多 2 个）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterventionAlt {
    /// 最长 20 字
    pub action: String,
    pub est_min: u16,
}

/// 解药。**100% 由规则生成**，AI 只能改写措辞。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Intervention {
    pub blocker: BlockerType,
    /// 主按钮动作描述，≤20 字
    pub action: String,
    /// 为什么这样做，≤40 字
    pub rationale: String,
    pub est_min: u16,
    /// 触发的短会话时长（秒）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_template: Option<u32>,
    #[serde(default)]
    pub alternatives: Vec<InterventionAlt>,
    pub inference: crate::task::InferenceMode,
}

/// 四分之一的展示选项（`blocker_options` 返回值）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockerOption {
    pub blocker: BlockerType,
    pub label: String,
    pub hint: String,
    /// 规则推断出的推荐信号（0.0..=1.0），0 表示无信号
    pub suggested: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_four_blockers() {
        assert_eq!(BlockerType::ALL.len(), 4);
        let labels: Vec<&str> = BlockerType::ALL.iter().map(|b| b.user_label()).collect();
        assert_eq!(
            labels,
            vec![
                "它太大了",
                "不知道自己该做什么",
                "我怕做不好",
                "我一点力气都没有"
            ]
        );
    }

    #[test]
    fn labels_contain_no_judgement_words() {
        const FORBIDDEN: [&str; 5] = ["懒", "失败", "应该", "必须", "加油"];
        for b in BlockerType::ALL {
            for w in FORBIDDEN {
                assert!(!b.user_label().contains(w));
                assert!(!b.user_hint().contains(w));
            }
        }
    }

    #[test]
    fn serde_uses_snake_case_for_enum_and_camel_for_fields() {
        let json = serde_json::to_value(BlockerType::NoEnergy).unwrap();
        assert_eq!(json, "no_energy");

        let alt = InterventionAlt {
            action: "只做两分钟".into(),
            est_min: 2,
        };
        let v = serde_json::to_value(&alt).unwrap();
        assert!(v.get("estMin").is_some());
    }
}

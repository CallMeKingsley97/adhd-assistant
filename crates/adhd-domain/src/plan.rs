use crate::error::{AppError, ErrorCode};
use crate::ids::{PlanId, TaskId};
use crate::Date;
use serde::{Deserialize, Serialize};

/// 能量档位 1–5。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnergyLevel {
    E1,
    E2,
    E3,
    E4,
    E5,
}

impl EnergyLevel {
    pub const ALL: [EnergyLevel; 5] = [
        EnergyLevel::E1,
        EnergyLevel::E2,
        EnergyLevel::E3,
        EnergyLevel::E4,
        EnergyLevel::E5,
    ];

    /// 档位 → 每日有效专注容量（分钟）。技术方案 2.7 容量表。
    pub const CAPACITY_TABLE: [(EnergyLevel, u16, u16); 5] = [
        (EnergyLevel::E1, 45, 1),
        (EnergyLevel::E2, 90, 2),
        (EnergyLevel::E3, 150, 3),
        (EnergyLevel::E4, 210, 4),
        (EnergyLevel::E5, 270, 5),
    ];

    pub fn value(self) -> u8 {
        match self {
            EnergyLevel::E1 => 1,
            EnergyLevel::E2 => 2,
            EnergyLevel::E3 => 3,
            EnergyLevel::E4 => 4,
            EnergyLevel::E5 => 5,
        }
    }

    pub fn from_value(v: u8) -> Result<Self, AppError> {
        match v {
            1 => Ok(EnergyLevel::E1),
            2 => Ok(EnergyLevel::E2),
            3 => Ok(EnergyLevel::E3),
            4 => Ok(EnergyLevel::E4),
            5 => Ok(EnergyLevel::E5),
            _ => Err(AppError::new(ErrorCode::E001).with_detail("能量档位必须在 1..=5")),
        }
    }

    /// 有效专注容量（分钟）。
    pub fn capacity_min(self) -> u16 {
        Self::CAPACITY_TABLE
            .iter()
            .find(|(lvl, _, _)| *lvl == self)
            .map(|(_, cap, _)| *cap)
            .unwrap_or(150)
    }

    /// 最多重点任务数。
    pub fn max_focus_items(self) -> u16 {
        Self::CAPACITY_TABLE
            .iter()
            .find(|(lvl, _, _)| *lvl == self)
            .map(|(_, _, n)| *n)
            .unwrap_or(3)
    }

    /// 用户可见标签（5 档）。
    pub fn user_label(self) -> &'static str {
        match self {
            EnergyLevel::E1 => "今天很低",
            EnergyLevel::E2 => "勉强能动",
            EnergyLevel::E3 => "一般",
            EnergyLevel::E4 => "不错",
            EnergyLevel::E5 => "很能打",
        }
    }

    /// 低能量日判定：容量不足以完成一件 30 分钟任务。
    pub fn is_low(self) -> bool {
        self.value() <= 2
    }
}

/// 计划任务分桶。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    /// 必须做
    Must,
    /// 想做
    Want,
    /// 很小的一件
    Tiny,
}

/// 计划中的一项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub task_id: TaskId,
    pub bucket: Bucket,
    pub planned_min: u16,
    /// 从哪一天顺延过来的
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_from: Option<Date>,
    #[serde(default)]
    pub done: bool,
}

/// 计划输入项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItemInput {
    pub task_id: TaskId,
    pub bucket: Bucket,
    pub planned_min: u16,
}

/// 一天的轻计划。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayPlan {
    pub id: PlanId,
    pub date: Date,
    pub energy: EnergyLevel,
    pub capacity_min: u16,
    pub items: Vec<PlanItem>,
    pub done_count: u16,
    pub created_at: crate::Timestamp,
    pub updated_at: crate::Timestamp,
}

impl DayPlan {
    /// 计划总时长。
    pub fn planned_total_min(&self) -> u16 {
        self.items.iter().map(|i| i.planned_min).sum()
    }

    /// 是否超出容量 20% 以上（仅提示，不阻断）。
    pub fn is_over_capacity(&self) -> bool {
        let total = self.planned_total_min();
        (total as f32) > (self.capacity_min as f32) * 1.2
    }

    /// 超载时建议顺延的任务（按时长从大到小）。
    pub fn suggest_defer(&self) -> Option<TaskId> {
        if !self.is_over_capacity() {
            return None;
        }
        self.items
            .iter()
            .filter(|i| !i.done)
            .max_by_key(|i| i.planned_min)
            .map(|i| i.task_id)
    }
}

/// 重新规划的返回。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanSuggestion {
    pub date: Date,
    pub energy: EnergyLevel,
    pub capacity_min: u16,
    pub total_min: u16,
    pub over_capacity: bool,
    #[serde(default)]
    pub suggestions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defer_task_id: Option<TaskId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_table_matches_spec() {
        let expected = [
            (EnergyLevel::E1, 45, 1),
            (EnergyLevel::E2, 90, 2),
            (EnergyLevel::E3, 150, 3),
            (EnergyLevel::E4, 210, 4),
            (EnergyLevel::E5, 270, 5),
        ];
        for (lvl, cap, n) in expected {
            assert_eq!(lvl.capacity_min(), cap, "{:?} 容量不符", lvl);
            assert_eq!(lvl.max_focus_items(), n, "{:?} 重点任务数不符", lvl);
        }
    }

    #[test]
    fn energy_value_roundtrip() {
        for lvl in EnergyLevel::ALL {
            assert_eq!(EnergyLevel::from_value(lvl.value()).unwrap(), lvl);
        }
        assert!(EnergyLevel::from_value(0).is_err());
        assert!(EnergyLevel::from_value(6).is_err());
    }

    #[test]
    fn over_capacity_threshold_is_twenty_percent() {
        let t = crate::now();
        let mk = |planned: u16| DayPlan {
            id: PlanId::new(),
            date: crate::Date::from_ymd_opt(2026, 11, 29).unwrap(),
            energy: EnergyLevel::E2,
            capacity_min: 90,
            items: vec![PlanItem {
                task_id: TaskId::new(),
                bucket: Bucket::Must,
                planned_min: planned,
                moved_from: None,
                done: false,
            }],
            done_count: 0,
            created_at: t,
            updated_at: t,
        };
        assert!(!mk(90).is_over_capacity(), "正好等于容量不算超");
        assert!(!mk(108).is_over_capacity(), "+20% 边界不算超");
        assert!(mk(109).is_over_capacity(), "超过 20% 才提示");
    }

    #[test]
    fn low_energy_detection() {
        assert!(EnergyLevel::E1.is_low());
        assert!(EnergyLevel::E2.is_low());
        assert!(!EnergyLevel::E3.is_low());
    }

    #[test]
    fn suggest_defer_returns_longest_open_item() {
        let t = crate::now();
        let long_id = TaskId::new();
        let plan = DayPlan {
            id: PlanId::new(),
            date: crate::Date::from_ymd_opt(2026, 11, 29).unwrap(),
            energy: EnergyLevel::E1,
            capacity_min: 45,
            items: vec![
                PlanItem {
                    task_id: long_id,
                    bucket: Bucket::Must,
                    planned_min: 60,
                    moved_from: None,
                    done: false,
                },
                PlanItem {
                    task_id: TaskId::new(),
                    bucket: Bucket::Tiny,
                    planned_min: 10,
                    moved_from: None,
                    done: false,
                },
            ],
            done_count: 0,
            created_at: t,
            updated_at: t,
        };
        assert!(plan.is_over_capacity());
        assert_eq!(plan.suggest_defer(), Some(long_id));
    }
}

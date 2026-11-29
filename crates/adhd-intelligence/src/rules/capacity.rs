//! 能量 → 容量 → 重点任务数（技术方案 2.7）。
//!
//! 容量只做**预算提示**，不做硬拦截：超过容量 +20% 时给一句建议，用户可以坚持。

use adhd_domain::plan::EnergyLevel;

/// 能量档位对应的规划配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapacityBudget {
    /// 有效专注容量（分钟）
    pub capacity_min: u16,
    /// 最多重点任务数
    pub max_focus_items: u16,
    /// 默认分桶配方（必须 / 想做 / 很小）
    pub recipe: (u16, u16, u16),
    /// 规划默认说明
    pub default_plan: &'static str,
}

/// 按能量档位返回规划配置。数据源为 domain 的 `CAPACITY_TABLE`，不另立表。
pub fn budget(level: EnergyLevel) -> CapacityBudget {
    let recipe = match level {
        EnergyLevel::E1 => (0, 0, 1),
        EnergyLevel::E2 => (1, 0, 1),
        EnergyLevel::E3 => (1, 1, 1),
        EnergyLevel::E4 => (2, 1, 1),
        EnergyLevel::E5 => (2, 2, 1),
    };
    let default_plan = match level {
        EnergyLevel::E1 => "只选 1 件 ≤5 分钟任务",
        EnergyLevel::E2 => "1 必须 + 1 很小",
        EnergyLevel::E3 => "1 必须 + 1 想做 + 1 很小",
        EnergyLevel::E4 => "2 必须 + 1 想做 + 1 很小",
        EnergyLevel::E5 => "正常分配，不鼓励超载",
    };
    CapacityBudget {
        capacity_min: level.capacity_min(),
        max_focus_items: level.max_focus_items(),
        recipe,
        default_plan,
    }
}

/// 规划总时长是否超过容量 +20%（仅提示）。
pub fn is_over_capacity(level: EnergyLevel, planned_min: u16) -> bool {
    (planned_min as f32) > (level.capacity_min() as f32) * 1.2
}

/// 超容量时的中性提示文案；未超载返回 None。
pub fn capacity_hint(level: EnergyLevel, planned_min: u16) -> Option<String> {
    if is_over_capacity(level, planned_min) {
        Some(format!(
            "今天可能装不下（计划 {} 分钟，容量 {} 分钟），要不要留一件到明天？",
            planned_min,
            level.capacity_min()
        ))
    } else {
        None
    }
}

/// 低能量日是否应降低默认容量（连续没电时使用）。
pub fn suggest_low_energy_mode(consecutive_no_energy: u8) -> bool {
    consecutive_no_energy >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_matches_spec_table() {
        let expected = [
            (EnergyLevel::E1, 45, 1),
            (EnergyLevel::E2, 90, 2),
            (EnergyLevel::E3, 150, 3),
            (EnergyLevel::E4, 210, 4),
            (EnergyLevel::E5, 270, 5),
        ];
        for (level, cap, focus) in expected {
            let b = budget(level);
            assert_eq!(b.capacity_min, cap, "{:?} 容量不符", level);
            assert_eq!(b.max_focus_items, focus, "{:?} 重点任务数不符", level);
            assert_eq!(b.recipe.0 + b.recipe.1 + b.recipe.2, focus);
        }
    }

    #[test]
    fn over_capacity_uses_twenty_percent_threshold() {
        assert!(!is_over_capacity(EnergyLevel::E2, 90));
        assert!(!is_over_capacity(EnergyLevel::E2, 108));
        assert!(is_over_capacity(EnergyLevel::E2, 109));
        assert!(capacity_hint(EnergyLevel::E2, 109).is_some());
        assert!(capacity_hint(EnergyLevel::E2, 90).is_none());
    }

    #[test]
    fn low_energy_mode_after_two_consecutive_no_energy() {
        assert!(!suggest_low_energy_mode(1));
        assert!(suggest_low_energy_mode(2));
    }
}

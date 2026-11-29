//! 卡点诊断：四类识别信号 + 解药模板（技术方案 2.5）。
//!
//! 硬约束：解药 **100% 由规则生成**，AI 只能改措辞；每类卡点 3 套语气（温和 / 中性 / 直接）。

use adhd_domain::blocker::{
    BlockerOption, BlockerType, DetectSource, Intervention, InterventionAlt,
};
use adhd_domain::plan::EnergyLevel;
use adhd_domain::settings::ToneStyle;
use adhd_domain::task::InferenceMode;

use super::breaker;

/// 卡点判定所需的信号。字段全部可选，缺省表示「不知道」。
#[derive(Debug, Clone)]
pub struct BlockerSignals {
    /// 任务标题
    pub title: String,
    /// 预估时长（分钟）
    pub est_min: Option<u16>,
    /// 当前已有步骤数
    pub step_count: u16,
    /// 是否已有完成判据
    pub has_done_when: bool,
    /// 当前能量档
    pub energy: Option<EnergyLevel>,
    /// 连续提前结束次数
    pub consecutive_early_finish: u8,
    /// 睡眠时长（用户授权时）
    pub sleep_hours: Option<f32>,
    /// 用户自己选的卡点（优先级最高）
    pub user_selected: Option<BlockerType>,
}

impl BlockerSignals {
    /// 只用标题构造（最小可用信号集）。
    pub fn from_title(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            est_min: None,
            step_count: 0,
            has_done_when: true,
            energy: None,
            consecutive_early_finish: 0,
            sleep_hours: None,
            user_selected: None,
        }
    }
}

/// 虚词/含糊标题词表（判定「太糊」）。
const VAGUE_WORDS: &[&str] = &[
    "整理", "研究", "准备", "搞定", "处理", "弄一下", "搞一下", "看看", "想想", "推进",
    "优化", "完善", "跟一下", "梳理", "对齐",
];

/// 高风险动作词表（判定「太怕」）。
const HIGH_RISK_WORDS: &[&str] = &[
    "提交", "发送", "发给", "汇报", "面试", "交稿", "答辩", "发布", "申请", "联系", "打电话",
    "沟通", "请示", "反馈", "报名", "投稿", "演讲",
];

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// 规则推断四类卡点信号，返回固定 4 个选项（顺序与 `BlockerType::ALL` 一致）。
pub fn detect(signals: &BlockerSignals) -> [BlockerOption; 4] {
    let title = signals.title.trim();
    let verb_count = breaker::verb_hits(title).len();
    let has_vague_word = VAGUE_WORDS.iter().any(|w| title.contains(w));
    let has_high_risk = HIGH_RISK_WORDS.iter().any(|w| title.contains(w));

    let mut big = 0.0_f32;
    if signals.est_min.map(|m| m > 25).unwrap_or(false) {
        big = big.max(0.85);
    }
    if signals.step_count > 5 {
        big = big.max(0.6);
    }
    if verb_count >= 2 {
        big = big.max(0.45);
    }

    let mut vague = 0.0_f32;
    if has_vague_word {
        vague = vague.max(0.7);
    }
    if !signals.has_done_when {
        vague = vague.max(0.55);
    }
    if title.chars().count() <= 3 && verb_count == 0 {
        // 极短标题且识别不出任何动作 → 太糊（「写周报」这类含动词的不算）。
        vague = vague.max(0.4);
    }

    let afraid = if has_high_risk { 0.75 } else { 0.0 };

    let mut no_energy = 0.0_f32;
    if signals.energy.map(|e| e.is_low()).unwrap_or(false) {
        no_energy = no_energy.max(0.9);
    }
    if signals.sleep_hours.map(|h| h < 6.0).unwrap_or(false) {
        no_energy = no_energy.max(0.55);
    }
    if signals.consecutive_early_finish >= 2 {
        no_energy = no_energy.max(0.7);
    }

    let mut options = [
        BlockerOption {
            blocker: BlockerType::TooBig,
            label: BlockerType::TooBig.user_label().to_string(),
            hint: BlockerType::TooBig.user_hint().to_string(),
            suggested: clamp01(big),
        },
        BlockerOption {
            blocker: BlockerType::TooVague,
            label: BlockerType::TooVague.user_label().to_string(),
            hint: BlockerType::TooVague.user_hint().to_string(),
            suggested: clamp01(vague),
        },
        BlockerOption {
            blocker: BlockerType::TooAfraid,
            label: BlockerType::TooAfraid.user_label().to_string(),
            hint: BlockerType::TooAfraid.user_hint().to_string(),
            suggested: clamp01(afraid),
        },
        BlockerOption {
            blocker: BlockerType::NoEnergy,
            label: BlockerType::NoEnergy.user_label().to_string(),
            hint: BlockerType::NoEnergy.user_hint().to_string(),
            suggested: clamp01(no_energy),
        },
    ];

    // 用户自选永远优先：其余建议清零，避免前端把规则推断当成用户意图。
    if let Some(picked) = signals.user_selected {
        for option in options.iter_mut() {
            option.suggested = if option.blocker == picked { 1.0 } else { 0.0 };
        }
    }
    options
}

/// 规则推断的最高分卡点；无任何信号时返回 None。
pub fn detect_top(signals: &BlockerSignals) -> Option<BlockerType> {
    if let Some(picked) = signals.user_selected {
        return Some(picked);
    }
    let mut best: Option<(BlockerType, f32)> = None;
    for option in detect(signals) {
        if option.suggested <= 0.0 {
            continue;
        }
        match best {
            None => best = Some((option.blocker, option.suggested)),
            Some((_, score)) if option.suggested > score => {
                best = Some((option.blocker, option.suggested))
            }
            _ => {}
        }
    }
    best.map(|(b, _)| b)
}

/// 判定来源（用户选择 / 规则推断）。
pub fn detect_source(signals: &BlockerSignals) -> DetectSource {
    if signals.user_selected.is_some() {
        DetectSource::UserSelected
    } else {
        DetectSource::RuleInferred
    }
}

/// 某一类卡点的「主按钮动作 / 理由 / 备用动作」三套语气文案。
struct RemedyCopy {
    action: &'static str,
    rationale: &'static str,
    alts: [(&'static str, u16); 2],
    est_min: u16,
    session_sec: u32,
}

// 文案硬约束：不得含「棒/厉害/加油/一定/必须/你应该」，不得含医疗判断。
const TOO_BIG: [RemedyCopy; 3] = [
    RemedyCopy {
        action: "只做 2 分钟",
        rationale: "先迈一小步，就知道它没有看起来那么大",
        alts: [("只写开头一句", 2), ("把这一步再拆成两半", 5)],
        est_min: 2,
        session_sec: 120,
    },
    RemedyCopy {
        action: "只做前 2 分钟",
        rationale: "两分钟一到就可以停，进度会留在原地",
        alts: [("先做最小的一块", 5), ("把它拆成两条", 5)],
        est_min: 2,
        session_sec: 120,
    },
    RemedyCopy {
        action: "做 2 分钟就停",
        rationale: "不用做完，先让这件事动起来",
        alts: [("只打开文件", 1), ("只写第一句", 2)],
        est_min: 2,
        session_sec: 120,
    },
];

const TOO_VAGUE: [RemedyCopy; 3] = [
    RemedyCopy {
        action: "定一个完成的样子",
        rationale: "先确认终点长什么样，下一步就清楚了",
        alts: [("写下一句交付物", 2), ("问自己一个问题", 1)],
        est_min: 2,
        session_sec: 60,
    },
    RemedyCopy {
        action: "写下交付物一句话",
        rationale: "把模糊的目标变成能看见的结果",
        alts: [("列出 3 个关键词", 2), ("选一个起点", 1)],
        est_min: 2,
        session_sec: 60,
    },
    RemedyCopy {
        action: "先定完成判据",
        rationale: "知道什么时候算完成，才知道现在做什么",
        alts: [("写下第一小步", 2), ("找人问一句", 2)],
        est_min: 1,
        session_sec: 60,
    },
];

const TOO_AFRAID: [RemedyCopy; 3] = [
    RemedyCopy {
        action: "写一个糟糕版本",
        rationale: "先降低标准，把害怕的那一下跨过去",
        alts: [("只写开头 3 句", 5), ("先发给自己看", 2)],
        est_min: 5,
        session_sec: 300,
    },
    RemedyCopy {
        action: "只写开头 3 句",
        rationale: "不用完整，先让内容存在",
        alts: [("先给 1 个信任的人看", 5), ("列一个提纲", 5)],
        est_min: 5,
        session_sec: 300,
    },
    RemedyCopy {
        action: "先发给自己看",
        rationale: "把评价延后，先完成再考虑好坏",
        alts: [("写糟糕版本", 5), ("只改一处", 5)],
        est_min: 5,
        session_sec: 300,
    },
];

const NO_ENERGY: [RemedyCopy; 3] = [
    RemedyCopy {
        action: "只做 2 分钟",
        rationale: "今天只做这一件也够，力气少不是错",
        alts: [("先躺 10 分钟", 10), ("喝口水再决定", 2)],
        est_min: 2,
        session_sec: 120,
    },
    RemedyCopy {
        action: "做最小的一步",
        rationale: "低电量模式也有自己的进度",
        alts: [("先恢复 10 分钟", 10), ("只打开文件", 1)],
        est_min: 2,
        session_sec: 120,
    },
    RemedyCopy {
        action: "只打开文件",
        rationale: "今天先到这里也算数",
        alts: [("定 2 分钟计时", 2), ("做完就休息", 5)],
        est_min: 2,
        session_sec: 120,
    },
];

/// 四类卡点各自的 3 套语气文案。
fn copies(blocker: BlockerType) -> &'static [RemedyCopy; 3] {
    match blocker {
        BlockerType::TooBig => &TOO_BIG,
        BlockerType::TooVague => &TOO_VAGUE,
        BlockerType::TooAfraid => &TOO_AFRAID,
        BlockerType::NoEnergy => &NO_ENERGY,
    }
}

fn tone_index(tone: ToneStyle) -> usize {
    match tone {
        ToneStyle::Gentle => 0,
        ToneStyle::Neutral => 1,
        ToneStyle::Direct => 2,
    }
}

/// 生成解药（100% 规则、确定性）。
pub fn intervention(blocker: BlockerType, tone: ToneStyle) -> Intervention {
    let copy = &copies(blocker)[tone_index(tone)];
    Intervention {
        blocker,
        action: copy.action.to_string(),
        rationale: copy.rationale.to_string(),
        est_min: copy.est_min,
        session_template: Some(copy.session_sec),
        alternatives: copy
            .alts
            .iter()
            .map(|(action, est_min)| InterventionAlt {
                action: (*action).to_string(),
                est_min: *est_min,
            })
            .collect(),
        inference: InferenceMode::Rule,
    }
}

/// 解药是否合法（字段长度、时长档位、禁用词）。
pub fn validate_intervention(intervention: &Intervention) -> Result<(), String> {
    use adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS;
    use adhd_domain::task::Step;

    if intervention.action.chars().count() < 2 || intervention.action.chars().count() > 20 {
        return Err("解药动作需在 2–20 字".into());
    }
    if intervention.rationale.chars().count() > 40 {
        return Err("解药理由需 ≤40 字".into());
    }
    if !Step::EST_MIN_TIERS.contains(&intervention.est_min) {
        return Err("解药时长不在档位上".into());
    }
    if let Some(sec) = intervention.session_template {
        if !(60..=21600).contains(&sec) {
            return Err("短会话时长需在 60–21600 秒".into());
        }
    }
    if intervention.alternatives.len() > 2 {
        return Err("备选解药最多 2 个".into());
    }
    for alt in &intervention.alternatives {
        if alt.action.chars().count() > 20 {
            return Err("备选动作需 ≤20 字".into());
        }
        if !Step::EST_MIN_TIERS.contains(&alt.est_min) {
            return Err("备选时长不在档位上".into());
        }
    }
    let all_text = format!(
        "{} {} {}",
        intervention.action,
        intervention.rationale,
        intervention
            .alternatives
            .iter()
            .map(|a| a.action.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    );
    for word in FORBIDDEN_PRAISE_WORDS {
        if all_text.contains(word) {
            return Err(format!("解药文案含禁用词「{word}」"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS;

    #[test]
    fn exactly_four_options_in_stable_order() {
        let signals = BlockerSignals::from_title("写周报");
        let options = detect(&signals);
        let blockers: Vec<BlockerType> = options.iter().map(|o| o.blocker).collect();
        assert_eq!(blockers, BlockerType::ALL.to_vec());
    }

    #[test]
    fn duration_over_25_flags_too_big() {
        let mut s = BlockerSignals::from_title("写论文");
        s.est_min = Some(45);
        let top = detect_top(&s).unwrap();
        assert_eq!(top, BlockerType::TooBig);
    }

    #[test]
    fn multi_verbs_flag_too_big() {
        let s = BlockerSignals::from_title("整理并发送周报");
        let options = detect(&s);
        let big = options.iter().find(|o| o.blocker == BlockerType::TooBig).unwrap();
        assert!(big.suggested > 0.0);
    }

    #[test]
    fn vague_word_flags_too_vague() {
        let s = BlockerSignals::from_title("把资料整理一下");
        assert_eq!(detect_top(&s), Some(BlockerType::TooVague));
    }

    #[test]
    fn missing_done_when_flags_too_vague() {
        let mut s = BlockerSignals::from_title("推进项目");
        s.has_done_when = false;
        assert_eq!(detect_top(&s), Some(BlockerType::TooVague));
    }

    #[test]
    fn high_risk_action_flags_too_afraid() {
        let s = BlockerSignals::from_title("把稿子提交给导师");
        assert_eq!(detect_top(&s), Some(BlockerType::TooAfraid));
    }

    #[test]
    fn low_energy_and_early_finishes_flag_no_energy() {
        let mut s = BlockerSignals::from_title("写周报");
        s.energy = Some(EnergyLevel::E1);
        assert_eq!(detect_top(&s), Some(BlockerType::NoEnergy));

        let mut s2 = BlockerSignals::from_title("写周报");
        s2.consecutive_early_finish = 2;
        assert_eq!(detect_top(&s2), Some(BlockerType::NoEnergy));
    }

    #[test]
    fn user_selection_always_wins() {
        let mut s = BlockerSignals::from_title("提交论文");
        s.est_min = Some(60);
        s.user_selected = Some(BlockerType::NoEnergy);
        let options = detect(&s);
        assert_eq!(options[3].suggested, 1.0);
        assert_eq!(options[2].suggested, 0.0, "用户没选的必须清零");
        assert_eq!(detect_top(&s), Some(BlockerType::NoEnergy));
    }

    #[test]
    fn no_signal_returns_none() {
        let s = BlockerSignals::from_title("写周报");
        assert_eq!(detect_top(&s), None);
    }

    #[test]
    fn every_blocker_has_three_tones_and_valid_copy() {
        for blocker in BlockerType::ALL {
            let mut actions = std::collections::BTreeSet::new();
            for tone in [ToneStyle::Gentle, ToneStyle::Neutral, ToneStyle::Direct] {
                let iv = intervention(blocker, tone);
                validate_intervention(&iv).unwrap_or_else(|e| panic!("{:?} {:?}: {e}", blocker, tone));
                actions.insert(iv.action);
            }
            assert_eq!(actions.len(), 3, "{blocker:?} 三种语气的动作应不同");
        }
    }

    #[test]
    fn remediation_copy_never_contains_forbidden_words() {
        for blocker in BlockerType::ALL {
            for tone in [ToneStyle::Gentle, ToneStyle::Neutral, ToneStyle::Direct] {
                let iv = intervention(blocker, tone);
                let all = format!("{} {} {:?}", iv.action, iv.rationale, iv.alternatives);
                for w in FORBIDDEN_PRAISE_WORDS {
                    assert!(!all.contains(w), "{blocker:?} 文案含禁用词 {w}");
                }
            }
        }
    }

    #[test]
    fn intervention_is_pure_rule() {
        for blocker in BlockerType::ALL {
            assert_eq!(
                intervention(blocker, ToneStyle::Gentle).inference,
                InferenceMode::Rule
            );
        }
    }

    #[test]
    fn detect_source_tracks_user_selection() {
        let mut s = BlockerSignals::from_title("写周报");
        assert_eq!(detect_source(&s), DetectSource::RuleInferred);
        s.user_selected = Some(BlockerType::TooBig);
        assert_eq!(detect_source(&s), DetectSource::UserSelected);
    }
}

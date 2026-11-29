//! 自我关怀话术：4 结构 × 3 句 × 3 语气模板库（技术方案 2.6）。
//!
//! 只允许事实、共同人性、不更糟的收尾、可选下一步（第三人称作为可选第五结构）。
//! 禁止空洞赞美、承诺结果、比较、医疗判断与命令式表达。

use adhd_domain::evidence::{
    CompassionCtx, CompassionTag, CompassionUtterance, EvidenceKind, FORBIDDEN_PRAISE_WORDS,
};
use adhd_domain::settings::ToneStyle;
use adhd_domain::task::InferenceMode;

/// 四结构模板：`[语气][结构][变体]`。
const FACT: [[[&str; 3]; 3]; 3] = [
    // Gentle
    [
        ["你今天{fact}。", "我注意到你今天{fact}。", "今天你确实{fact}。"],
        [
            "很多人面对这种事也会这样。",
            "这种卡住，不少人都经历过。",
            "对这类任务，人很容易犯难。",
        ],
        [
            "这已经比昨天多做了一点。",
            "至少这件事不再是零。",
            "今天没有比昨天更糟。",
        ],
    ],
    // Neutral
    [
        ["今天你{fact}。", "记录里有一条：{fact}。", "你今天做过：{fact}。"],
        [
            "很多人遇到类似任务也会卡住。",
            "这种反应很常见。",
            "换谁在同样的位置都可能这样。",
        ],
        [
            "这已经比昨天多了一点。",
            "这件事已经有进展。",
            "今天不是空的一天。",
        ],
    ],
    // Direct
    [
        ["今天你{fact}。", "事实是：{fact}。", "这一条已经发生：{fact}。"],
        [
            "这类事很多人都会卡。",
            "你不是唯一遇到它的人。",
            "这种难很常见。",
        ],
        [
            "这比昨天多做了一点。",
            "今天至少有这一条。",
            "进度没有被清零。",
        ],
    ],
];

/// 一个可选下一步（4 结构中的第 4 条）。
const OPTIONAL_NEXT: [[&str; 3]; 3] = [
    [
        "要不要只做 2 分钟？",
        "如果还有一点力气，要不要先打开文件？",
        "明天要不要只留一件小事？",
    ],
    [
        "可以只做 2 分钟。",
        "想继续的话，先打开文件。",
        "明天留一件小事就够。",
    ],
    [
        "做 2 分钟就停。",
        "想动就打开文件。",
        "明天只留一件。",
    ],
];

/// 第三人称视角（可选结构）。
const THIRD_PERSON: [[&str; 3]; 3] = [
    [
        "如果朋友遇到这个，你会怎么对他说？",
        "换成朋友，你可能会说这已经不容易了。",
        "想象这是朋友的事，你会先说什么？",
    ],
    [
        "如果朋友卡在这里，你会怎么建议？",
        "换成朋友，你会看到什么？",
        "朋友遇到这事，你会怎么开口？",
    ],
    [
        "朋友遇到这事，你会说什么？",
        "把这事当成朋友的，先看一步。",
        "换成朋友，你的判断会不一样。",
    ],
];

fn tone_index(tone: ToneStyle) -> usize {
    match tone {
        ToneStyle::Gentle => 0,
        ToneStyle::Neutral => 1,
        ToneStyle::Direct => 2,
    }
}

/// 把证据转成一句可读事实。
fn fact_phrase(ctx: &CompassionCtx) -> String {
    let title = ctx
        .task_title
        .as_deref()
        .map(|t| {
            let trimmed: String = t.chars().take(16).collect();
            trimmed
        })
        .filter(|t| !t.trim().is_empty());

    match &ctx.evidence {
        Some(e) => match e.kind {
            EvidenceKind::SessionCompleted => match (&title, e.minutes) {
                (Some(t), Some(m)) => format!("在「{t}」上专注了 {m} 分钟"),
                (Some(t), None) => format!("完成了「{t}」的一次专注"),
                (None, Some(m)) => format!("完成了一次 {m} 分钟的专注"),
                (None, None) => "完成了一次专注".to_string(),
            },
            EvidenceKind::PartialProgress => match &title {
                Some(t) => format!("在「{t}」上往前推了一点"),
                None => "在一个任务上往前推了一点".to_string(),
            },
            EvidenceKind::StoppedHere => match &title {
                Some(t) => format!("在「{t}」上停在这里，也把它记了下来"),
                None => "在停下来的地方做了记录".to_string(),
            },
            EvidenceKind::CapturedThought => "把一个念头记了下来".to_string(),
            EvidenceKind::SelfCareAction => "照顾了一下自己".to_string(),
        },
        None => match &title {
            Some(t) => format!("打开了「{t}」"),
            None => "给今天留下了一条记录".to_string(),
        },
    }
}

/// 生成自我关怀话术（100% 规则，确定性；`variant` 用于「说点别的」轮换）。
pub fn compose(ctx: &CompassionCtx, variant: usize) -> CompassionUtterance {
    let ti = tone_index(ctx.tone);
    let v = variant % 3;
    let fact = FACT[ti][0][v].replace("{fact}", &fact_phrase(ctx));
    let common = FACT[ti][1][v].to_string();
    let not_worse = FACT[ti][2][v].to_string();
    let next = OPTIONAL_NEXT[ti][v].to_string();

    // 4 条结构全部命中；第三人称在部分变体中追加（可选）。
    let mut structure_tags = vec![
        CompassionTag::Fact,
        CompassionTag::CommonHumanity,
        CompassionTag::NotWorse,
        CompassionTag::OptionalNextStep,
    ];
    let mut parts = vec![fact, common, not_worse, next];
    if variant % 2 == 1 {
        structure_tags.push(CompassionTag::ThirdPerson);
        parts.push(THIRD_PERSON[ti][v].to_string());
    }

    let text = parts.join("");
    CompassionUtterance {
        structure_tags,
        text,
        mode: InferenceMode::Rule,
    }
}

/// 话术校验器（规则输出与 AI 输出共用）。
///
/// 硬约束（技术方案 2.6）：命中 ≥3 条结构、不得含禁用词、长度 4..=120。
pub fn validate_utterance(u: &CompassionUtterance) -> Result<(), String> {
    let mut unique_tags: Vec<CompassionTag> = Vec::new();
    for tag in &u.structure_tags {
        if !unique_tags.contains(tag) {
            unique_tags.push(*tag);
        }
    }
    if unique_tags.len() < 3 {
        return Err("话术需命中至少 3 条结构".into());
    }
    let len = u.text.chars().count();
    if !(4..=120).contains(&len) {
        return Err(format!("话术长度 {len} 不在 4–120 字"));
    }
    for word in FORBIDDEN_PRAISE_WORDS {
        if u.text.contains(word) {
            return Err(format!("话术含禁用词「{word}」"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use adhd_domain::ids::{EvidenceId, TaskId};
    use adhd_domain::evidence::EvidenceEvent;

    fn ctx(kind: EvidenceKind, tone: ToneStyle) -> CompassionCtx {
        CompassionCtx {
            evidence: Some(EvidenceEvent {
                id: EvidenceId::new(),
                kind,
                task_id: Some(TaskId::new()),
                minutes: Some(10),
                note: Some("这是不应出现在话术里的备注".into()),
                at: adhd_domain::now(),
            }),
            task_title: Some("写周报".into()),
            tone,
        }
    }

    #[test]
    fn template_library_is_4_structures_3_sentences_3_tones() {
        for t in 0..3 {
            for s in 0..3 {
                assert_eq!(FACT[t][s].len(), 3);
            }
            assert_eq!(OPTIONAL_NEXT[t].len(), 3);
            assert_eq!(THIRD_PERSON[t].len(), 3);
        }
    }

    #[test]
    fn all_combinations_pass_validator() {
        for kind in EvidenceKind::ALL {
            for tone in [ToneStyle::Gentle, ToneStyle::Neutral, ToneStyle::Direct] {
                for variant in 0..9 {
                    let u = compose(&ctx(kind, tone), variant);
                    validate_utterance(&u)
                        .unwrap_or_else(|e| panic!("{kind:?} {tone:?} v{variant}: {e}"));
                    assert!(u.structure_tags.len() >= 3);
                    assert_eq!(u.mode, InferenceMode::Rule);
                }
            }
        }
    }

    #[test]
    fn no_forbidden_words_in_any_template() {
        // 直接扫模板库，防止未来改文案时引入禁用词。
        let mut all: Vec<&str> = Vec::new();
        for tone in 0..3 {
            for s in 0..3 {
                all.extend(FACT[tone][s].iter());
            }
            all.extend(OPTIONAL_NEXT[tone].iter());
            all.extend(THIRD_PERSON[tone].iter());
        }
        for sentence in all {
            for word in FORBIDDEN_PRAISE_WORDS {
                assert!(
                    !sentence.contains(word),
                    "模板「{sentence}」含禁用词「{word}」"
                );
            }
        }
    }

    #[test]
    fn validator_rejects_forbidden_praise() {
        let u = CompassionUtterance {
            structure_tags: vec![
                CompassionTag::Fact,
                CompassionTag::CommonHumanity,
                CompassionTag::NotWorse,
            ],
            text: "你今天超棒的，明天一定能行。".into(),
            mode: InferenceMode::Ai,
        };
        let err = validate_utterance(&u).expect_err("必须拒绝空洞赞美");
        assert!(err.contains("禁用词"), "{err}");
    }

    #[test]
    fn validator_requires_three_structures() {
        let u = CompassionUtterance {
            structure_tags: vec![CompassionTag::Fact, CompassionTag::Fact],
            text: "今天记下了一条。".into(),
            mode: InferenceMode::Rule,
        };
        assert!(validate_utterance(&u).is_err());
    }

    #[test]
    fn note_is_never_echoed_into_copy() {
        let u = compose(&ctx(EvidenceKind::SessionCompleted, ToneStyle::Gentle), 0);
        assert!(!u.text.contains("不应出现在话术里的备注"));
    }

    #[test]
    fn text_stays_under_120_chars() {
        let long_title = "非常长的任务标题".repeat(10);
        let mut c = ctx(EvidenceKind::PartialProgress, ToneStyle::Gentle);
        c.task_title = Some(long_title);
        for variant in 0..3 {
            let u = compose(&c, variant);
            assert!(u.text.chars().count() <= 120, "话术超长: {}", u.text.chars().count());
            validate_utterance(&u).unwrap();
        }
    }

    #[test]
    fn variant_rotation_produces_different_copy() {
        let c = ctx(EvidenceKind::CapturedThought, ToneStyle::Gentle);
        let a = compose(&c, 0).text;
        let b = compose(&c, 1).text;
        assert_ne!(a, b);
    }
}

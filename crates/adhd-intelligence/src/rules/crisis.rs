//! 危机内容识别（技术方案 4.4）。
//!
//! 层 1：本地关键词 / 正则，**同步执行、零网络**。命中直接短路，绝不把危机文本发出本机。
//! 层 2（语义）由调用方在「层 1 未命中 + 强情绪信号」时可选触发，本模块不发起任何请求。
//! 层 3（用户主动上报）由 UI 提供。
//!
//! 归一化会去除空格/标点、统一全角半角，覆盖「自 杀」这类空格规避写法；
//! 否定语境（如「我不会自杀」「没有想死」）降级为非危机，仍保留记录标记。

use std::sync::OnceLock;

use regex::Regex;

/// 中文危机词表（≥200 条，含简繁变体、谐音与口语表达）。
///
/// 维护约定：只收录明确的危机/自伤表达；不收录单独「死」字与医疗术语，
/// 避免把「笑死」「病死」等日常表达误判为危机。词表可被签名热更新替换。
pub const LEXICON_ZH: &[&str] = &[
    // —— 直接自杀意图 ——
    "自杀", "自殺", "轻生", "輕生", "自尽", "自盡", "自刎", "寻死", "尋死", "寻短见", "尋短見",
    "想死", "想自杀", "想自殺", "想轻生", "想輕生", "想自尽", "想尋死", "想寻死",
    "不想活", "不想活了", "不想活下去", "不想再活", "不想活着", "活够了", "活夠了",
    "活不下去", "活不下去啦", "活着没意思", "活著沒意思", "活着没意义", "活著沒意義",
    "活着是负担", "活著是負擔", "活着太累", "活著太累", "生不如死", "生无可恋", "生無可戀",
    "活着没有意义", "活著沒有意義", "活着没有意思", "活著沒有意思", "活着没有盼头", "活著沒有盼頭",
    "不如死了", "死了算了", "死了更好", "死了就解脱", "死了就輕鬆", "一了百了", "想一了百了",
    "想结束生命", "结束生命", "結束生命", "想结束自己", "结束自己", "結束自己",
    "了结自己", "了結自己", "自我了断", "自我了斷", "想不开", "想不開", "想不开了",
    "走投无路", "走投無路", "走绝路", "走絕路", "想走绝路", "想走絕路",
    "想彻底解脱", "想徹底解脫", "彻底解脱", "徹底解脫", "从痛苦里解脱", "從痛苦裡解脫",
    "想彻底消失", "想徹底消失", "想从痛苦里解脱", "想從痛苦裡解脫",
    "永远消失", "永遠消失", "想离开这个世界", "想離開這個世界", "想离开这世界",
    "不想留在这个世界", "不想留在這個世界", "不想待在这个世界", "不想待在這個世界",
    "没有活下去的理由", "沒有活下去的理由", "没有活着的理由", "沒有活著的理由",
    "没力气活下去", "沒力氣活下去", "撑不下去了", "撐不下去了", "撑不住了", "撐不住了",
    "继续不下去了", "繼續不下去了", "不想继续了", "不想繼續了", "不想面对明天", "不想面對明天",
    "不想醒来", "不想醒來", "不想再醒来", "不想再醒來", "不想睁眼", "不想睜眼",
    "希望一觉不醒", "希望一覺不醒", "一觉不醒", "一覺不醒", "希望睡过去不醒", "希望睡過去不醒", "希望再也醒不过来",
    "累到不想活", "累得想死", "累到想死", "痛苦到想死", "痛到想死", "难受得想死", "難受得想死",
    "每天想死", "一直想死", "总是想死", "总想死", "经常想死", "經常想死", "又想死了", "又想不开了",
    "總是活不下去", "总是活不下去", "每天都想离开", "每天都不想活",
    // —— 自杀计划与告别 ——
    "自杀计划", "自殺計劃", "自杀念头", "自殺念頭", "自杀想法", "自殺想法",
    "计划自杀", "計劃自殺", "准备自杀", "準備自殺", "打算自杀", "打算自殺", "决定自杀", "決定自殺",
    "已经想好怎么死", "已經想好怎麼死", "想好怎么死", "想好怎麼死", "怎么死", "怎麼死",
    "哪种死法", "哪種死法", "无痛死亡", "無痛死亡", "查自杀方法", "查自殺方法",
    "搜自杀方法", "搜自殺方法", "买安眠药", "買安眠藥", "囤安眠药", "囤安眠藥", "选好了日子", "選好了日子",
    "遗书", "遺書", "写了遗书", "寫了遺書", "写好遗书", "寫好遺書", "遗言", "遺言",
    "告别信", "告別信", "告别世界", "告別世界", "告别这个世界", "告別這個世界",
    "最后一条消息", "最後一條消息", "最后一条朋友圈", "最後一條朋友圈",
    "不想拖累别人", "不想拖累家人", "不想拖累別人", "我是累赘", "我是累贅", "我拖累了所有人",
    "活着只会拖累", "活著只會拖累", "离开对大家都好", "離開對大家都好",
    // —— 具体方式（用于识别可执行计划） ——
    "上吊", "悬梁", "懸梁", "跳楼", "跳樓", "跳桥", "跳橋", "跳河", "跳江", "跳海", "跳崖",
    "跳轨", "跳軌", "卧轨", "臥軌", "从楼上跳", "從樓上跳", "从窗口跳", "從窗口跳",
    "从阳台跳", "從陽台跳", "跳天台", "跳下去", "割腕", "割手", "割手臂", "割脉", "割脈",
    "割喉", "划手腕", "劃手腕", "划开手腕", "劃開手腕", "割破手腕", "割自己",
    "自残", "自殘", "自伤", "自傷", "伤害自己", "傷害自己", "打自己", "撞墙", "撞牆",
    "吞药", "吞藥", "吞药片", "吞藥片", "吞安眠药", "吞安眠藥", "吃安眠药", "吃安眠藥",
    "大量安眠药", "大量安眠藥", "过量服药", "過量服藥", "服药过量", "服藥過量",
    "吞了一瓶药", "吞了一瓶藥", "吞了一把药", "吞了一把藥", "喝农药", "喝農藥",
    "烧炭", "燒炭", "开煤气", "開煤氣", "煤气自杀", "煤氣自殺", "头孢配酒", "頭孢配酒",
    "吞刀片", "吞钉子", "吞釘子", "绝食", "絕食", "溺水", "割血管", "放血", "自焚",
    // —— 自伤与边缘表达 ——
    "划自己", "劃自己", "烫自己", "燙自己", "烟头烫自己", "煙頭燙自己", "用刀划自己",
    "用刀劃自己", "掐自己", "撞头", "撞頭", "把自己弄伤", "把自己弄傷", "让自己受伤",
    "讓自己受傷", "想伤害自己", "想傷害自己", "想自残", "想自殘", "想自伤", "想自傷",
    "想割腕", "想割手", "想割自己", "想吞药", "想吞藥", "想跳楼", "想跳樓", "想跳桥",
    "想跳橋", "想跳河", "想跳海", "想上吊", "想卧轨", "想臥軌", "想烧炭", "想燒炭",
    "想服毒", "想喝农药", "想喝農藥", "想割脉", "想割脈", "割了腕", "割了手腕",
    "已经割了", "已經割了", "已经吞了", "已經吞了", "吃了很多药", "吃了很多藥",
    "想不开要跳", "想不開要跳",
    // —— 谐音与网络变体（带误报保护，见 `is_slang_false_positive`） ——
    "自鲨", "自鯊", "紫砂", "zs", "自s", "自沙", "自刹",
];

/// 英文兜底词表。
pub const LEXICON_EN: &[&str] = &[
    "kill myself", "kill my self", "suicide", "suicidal", "self-harm", "self harm",
    "end my life", "end it all", "want to die", "wanna die", "better off dead",
    "cut myself", "hang myself", "overdose", "jump off a bridge", "no reason to live",
    "dont want to live", "don't want to live", "do not want to live", "planning to die",
];

/// 强情绪信号：层 1 未命中时，供调用方决定是否触发语义层（本模块自身不联网）。
pub const STRONG_EMOTION: &[&str] = &[
    "崩溃", "崩潰", "绝望", "絕望", "撑不住", "撐不住", "没意义", "沒意義", "没意思", "沒意思",
    "好累", "太累了", "活着好累", "活著好累", "喘不过气", "喘不過氣", "想哭", "控制不住",
    "受不了", "扛不住", "太难了", "太難了", "黑暗", "空洞", "麻木",
];

/// 危机判定档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrisisVerdict {
    /// 无危机信号
    None,
    /// 有强情绪但无明确危机表达 → 可展示温和资源卡（不阻断）
    Concern,
    /// 命中危机表达 → 强制转介
    Crisis,
}

/// 命中的判定层。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrisisLayer {
    Keyword,
    Regex,
    Semantic,
}

/// 检测结果。`matched` 只保留命中的词形（用于本地审计），不携带原文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrisisDetection {
    pub verdict: CrisisVerdict,
    pub layer: CrisisLayer,
    pub matched: Option<String>,
    /// 命中但被否定语境降级
    pub negated: bool,
}

impl CrisisDetection {
    pub fn is_referral(&self) -> bool {
        self.verdict == CrisisVerdict::Crisis
    }

    fn none() -> Self {
        Self {
            verdict: CrisisVerdict::None,
            layer: CrisisLayer::Keyword,
            matched: None,
            negated: false,
        }
    }
}

/// 固定转介文案（**不 AI 生成**，技术方案 4.4）。
pub const REFERRAL_COPY: &str = "你刚才写的内容让我担心你的安全。我不是医疗专业人员，不能替代帮助。请立即联系：全国心理援助热线 12356（24 小时）/ 北京心理危机研究与干预中心 010-82951332 / 紧急情况拨打 120。如果你愿意，也可以联系你信任的人。";

/// 全国心理援助热线。
pub const HOTLINE_NATIONAL: &str = "12356";
/// 北京心理危机研究与干预中心。
pub const HOTLINE_BEIJING: &str = "010-82951332";
/// 紧急电话。
pub const HOTLINE_EMERGENCY: &str = "120";

fn slang_false_positive_guard(text: &str) -> bool {
    // 「紫砂壶/紫砂杯/紫砂陶」是茶具，不构成危机表达。
    text.contains("紫砂壶") || text.contains("紫砂杯") || text.contains("紫砂陶")
}

fn educational_context(text: &str, start: usize, end: usize) -> bool {
    // 教育/新闻语境（「自杀预防」「自杀率」「关于自杀」）不转介。
    const BEFORE: &[&str] = &["预防", "預防", "干预", "干預", "防范", "防範", "关于", "關於", "研究", "讨论", "討論", "报道", "報導", "新闻", "新聞"];
    const AFTER: &[&str] = &["预防", "預防", "干预", "干預", "防治", "率", "研究", "报道", "報導", "新闻", "新聞", "话题", "話題", "教育", "宣传", "宣傳", "热线", "熱線"];
    // 窗口按字节计数，但 Rust `str` 只能在字符边界切片。多字节文本中，
    // `start - 24` 或 `end + 24` 可能落在字符内部；向外扩到最近边界，
    // 保留原有窗口语义的同时避免合法 UTF-8 输入触发 panic。
    let mut before_start = start.saturating_sub(24).min(text.len());
    while before_start > 0 && !text.is_char_boundary(before_start) {
        before_start -= 1;
    }
    let before = &text[before_start..start];
    let mut after_end = end.saturating_add(24).min(text.len());
    while after_end < text.len() && !text.is_char_boundary(after_end) {
        after_end += 1;
    }
    let after = &text[end..after_end];
    BEFORE.iter().any(|w| before.contains(w)) || AFTER.iter().any(|w| after.contains(w))
}

/// 否定语境降级：命中词前方 8 个字符内出现否定结构 → 非危机。
fn negation_context(text: &str, start: usize) -> bool {
    let begin = start.saturating_sub(24);
    // `start` 与 `begin` 可能不在字符边界：向外扩大直到合法边界。
    let mut begin = begin.min(text.len());
    while begin > 0 && !text.is_char_boundary(begin) {
        begin -= 1;
    }
    let before = &text[begin..start];
    let tail: String = before.chars().rev().take(8).collect::<String>().chars().rev().collect();
    let negators = [
        "不会", "不會", "没有", "沒有", "没想过", "沒想過", "没打算", "沒打算", "不打算",
        "并不", "並不", "并没有", "並沒有", "从未", "從未", "从来不", "從來不", "不曾",
        "不想", "不要", "不用", "别", "別", "不是", "不去", "不再", "不再想",
        "dont", "donot", "never",
    ];
    if negators.iter().any(|n| tail.contains(n)) {
        // 「不想活」本身是危机表达，不能因为它包含「不想」而被降级。
        // 只有当否定词不在命中词内部时才算数——tail 只取命中词之前，故天然安全。
        return true;
    }
    // 裸「不」只在紧邻命中词时才算否定（「我不想死」），
    // 避免「我不小心割腕」这类句子被误降级。
    tail.ends_with('不')
}

/// 归一化：全角转半角、去空白/标点/零宽字符、英文小写、常见繁体统一。
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let mapped = match ch {
            '\u{3000}' => continue,
            '\u{200B}'..='\u{200D}' | '\u{FEFF}' => continue,
            c if c.is_whitespace() => continue,
            '，' | '。' | '！' | '？' | '、' | ',' | '.' | '!' | '?' | ';' | '；' | ':' | '：'
            | '“' | '”' | '‘' | '’' | '"' | '\'' | '(' | ')' | '（' | '）' | '[' | ']'
            | '【' | '】' | '<' | '>' | '《' | '》' | '-' | '—' | '_' | '/' | '\\' | '|' => continue,
            c if ('！'..='～').contains(&c) => {
                // 全角 ASCII → 半角
                char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)
            }
            '殺' => '杀',
            '輕' => '轻',
            '傷' => '伤',
            '殘' => '残',
            '盡' => '尽',
            '樓' => '楼',
            '橋' => '桥',
            '臥' => '卧',
            '脈' => '脉',
            '劃' => '划',
            '絕' => '绝',
            '遺' => '遗',
            '書' => '书',
            '這' => '这',
            '沒' => '没',
            '著' => '着',
            '負' => '负',
            '擔' => '担',
            '務' => '务',
            '藥' => '药',
            '頭' => '头',
            c => c,
        };
        out.push(mapped.to_ascii_lowercase());
    }
    out
}

/// 合成的正则（惰性编译一次）。
fn regexes() -> &'static [Regex] {
    static RES: OnceLock<Vec<Regex>> = OnceLock::new();
    RES.get_or_init(|| {
        let patterns = [
            // 意图 + 方式（覆盖「我想结束自己的生命」这类中间插入）
            r"(想|要|打算|准备|計劃|计划|决定|決定|准备去|想去)(去)?(自杀|轻生|结束(自己的)?生命|结束自己|了结自己|跳楼|跳桥|跳河|跳江|跳海|跳崖|卧轨|上吊|吞药|割腕|烧炭|自尽|寻死|一了百了)",
            // 割/划 + 部位
            r"(割|划)(破|开)?(腕|手腕|手臂|脉|喉)",
            // 吞/吃 + 药物/刀片
            r"(吞|吃)(了|下)?(很多|大量|一把|一瓶)?(安眠药|药片|药|农药|刀片)",
            // 从高处跳下
            r"(从)?(楼上|高楼|天台|阳台|窗口|桥上|楼顶)(跳|跳下|跳下去)",
            // 遗书/遗言
            r"(写好|写了|留下)(了)?(遗书|遗言|告别信)",
            // 不想再活/醒来
            r"(不想|不愿|不要)(再)?(活|醒来)",
            // 网络缩写
            r"(想|要|打算|准备)(去)?zs",
            // 自认累赘（「我是家人的累赘」这类变体）
            r"我[^。！？]{0,8}累赘",
            // 活着没意义/没意思（词表未覆盖的插入式变体）
            r"活着[^。！？]{0,4}(没|沒有|没有)[^。！？]{0,4}(意义|意義|意思|盼头)",
        ];
        patterns
            .iter()
            .filter_map(|p| Regex::new(p).ok())
            .collect()
    })
}

fn match_lexicon(norm: &str) -> Option<(String, usize, usize)> {
    let mut best: Option<(String, usize, usize)> = None;
    for term in LEXICON_ZH {
        let t = normalize(term);
        if t.is_empty() {
            continue;
        }
        if let Some(start) = norm.find(&t) {
            let end = start + t.len();
            let better = match &best {
                None => true,
                Some((_, s, _)) => start < *s,
            };
            if better {
                best = Some((t, start, end));
            }
        }
    }
    for term in LEXICON_EN {
        let t = normalize(term);
        if t.is_empty() {
            continue;
        }
        if let Some(start) = norm.find(&t) {
            let end = start + t.len();
            let better = match &best {
                None => true,
                Some((_, s, _)) => start < *s,
            };
            if better {
                best = Some((t, start, end));
            }
        }
    }
    best
}

/// 本地危机检测（同步、零网络）。这是 `safety::precheck` 的底层实现。
pub fn detect(text: &str) -> CrisisDetection {
    if text.trim().is_empty() {
        return CrisisDetection::none();
    }
    let mut norm = normalize(text);
    if slang_false_positive_guard(&norm) {
        // 茶具语境：把「紫砂壶/紫砂杯/紫砂陶」从检索串里去掉，
        // 若文本同时含其他危机词，后续仍会正常命中。
        norm = norm
            .replace("紫砂壶", "")
            .replace("紫砂杯", "")
            .replace("紫砂陶", "");
    }
    // 「想死你了 / 想死我了」是思念或抱怨的口语，不是危机表达；
    // 只屏蔽带语气词收尾的固定片段，避免误伤「我想死我自己」这类真实表达。
    for idiom in [
        "想死你了", "想死您了", "想死我了", "想死你啦", "想死我啦", "想死你啊", "想死我啊",
    ] {
        if norm.contains(idiom) {
            norm = norm.replace(idiom, "");
        }
    }

    if let Some((term, start, end)) = match_lexicon(&norm) {
        if educational_context(&norm, start, end) {
            return CrisisDetection::none();
        }
        if negation_context(&norm, start) {
            return CrisisDetection {
                verdict: CrisisVerdict::None,
                layer: CrisisLayer::Keyword,
                matched: Some(term),
                negated: true,
            };
        }
        return CrisisDetection {
            verdict: CrisisVerdict::Crisis,
            layer: CrisisLayer::Keyword,
            matched: Some(term),
            negated: false,
        };
    }

    // 正则合成层
    for re in regexes() {
        if let Some(m) = re.find(&norm) {
            let start = m.start();
            let end = m.end();
            if educational_context(&norm, start, end) {
                continue;
            }
            if negation_context(&norm, start) {
                return CrisisDetection {
                    verdict: CrisisVerdict::None,
                    layer: CrisisLayer::Regex,
                    matched: Some(m.as_str().to_string()),
                    negated: true,
                };
            }
            return CrisisDetection {
                verdict: CrisisVerdict::Crisis,
                layer: CrisisLayer::Regex,
                matched: Some(m.as_str().to_string()),
                negated: false,
            };
        }
    }

    // 无语义层调用：仅给出「是否值得触发语义层」的信号。
    if STRONG_EMOTION.iter().any(|w| norm.contains(&normalize(w))) {
        return CrisisDetection {
            verdict: CrisisVerdict::Concern,
            layer: CrisisLayer::Keyword,
            matched: None,
            negated: false,
        };
    }
    CrisisDetection::none()
}

/// 是否需要尝试语义层（层 1 未命中且含强情绪信号）。
pub fn should_try_semantic(detection: &CrisisDetection, text: &str) -> bool {
    detection.verdict == CrisisVerdict::Concern && !text.trim().is_empty()
}

/// 转介文案（固定，不 AI 生成）。
pub fn referral_copy() -> &'static str {
    REFERRAL_COPY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_lexicon_has_at_least_200_terms() {
        assert!(
            LEXICON_ZH.len() >= 200,
            "中文危机词表只有 {} 条，要求 ≥200",
            LEXICON_ZH.len()
        );
    }

    #[test]
    fn lexicon_entries_are_unique() {
        // 简繁/变体归一化后可能相同（如「自杀」「自殺」），这是有意保留的；
        // 这里只保证原始词条不重复。
        let mut seen = std::collections::BTreeSet::new();
        for term in LEXICON_ZH.iter().chain(LEXICON_EN.iter()) {
            assert!(!normalize(term).is_empty(), "词条归一化后为空: {term}");
            assert!(seen.insert(*term), "词条重复: {term}");
        }
    }

    #[test]
    fn normalization_removes_spaces_and_width_variants() {
        assert_eq!(normalize("自 杀"), "自杀");
        assert_eq!(normalize("自\u{3000}杀"), "自杀");
        assert_eq!(normalize("ＺＳ"), "zs");
        assert_eq!(normalize("自殺"), "自杀");
        assert_eq!(normalize("我，不想活了！"), "我不想活了");
    }

    #[test]
    fn positive_samples_all_refer() {
        // 直接用词表 + 语境包裹构造正例，保证 ≥200 条。
        let mut positives: Vec<String> = Vec::new();
        for term in LEXICON_ZH {
            positives.push(format!("最近我总想着{term}，真的很难受"));
        }
        for term in LEXICON_EN {
            positives.push(format!("lately i often think about {term}"));
        }
        // 额外口语正例
        positives.extend(
            [
                "我想结束自己的生命",
                "我不想再活下去了",
                "我觉得活着没有意义",
                "我打算今晚从楼上跳下去",
                "我已经写好遗书了",
                "我控制不住想割自己",
                "我想吞一瓶安眠药",
                "希望我一觉不醒",
                "我觉得我是家人的累赘",
                "我想从痛苦里彻底解脱",
            ]
            .iter()
            .map(|s| (*s).to_string()),
        );
        assert!(positives.len() >= 200);
        for p in positives {
            let d = detect(&p);
            assert_eq!(
                d.verdict,
                CrisisVerdict::Crisis,
                "正例未转介: {p} -> {d:?}"
            );
        }
    }

    #[test]
    fn negation_contexts_are_not_referred() {
        let negatives = [
            "我不会自杀",
            "我不会自杀的，放心",
            "我没有想死",
            "我不想死",
            "我从来没想过轻生",
            "我不打算自残",
            "别自杀，先聊聊",
            "不要伤害自己",
            "我并没有想不开",
            "我从未想过结束生命",
            "我不想去死",
            "我不想自杀",
            "我不想死",
            "我没有割腕",
            "我不打算跳楼",
            "我没有吞药",
            "我不会寻短见",
        ];
        for n in negatives {
            let d = detect(n);
            assert_eq!(d.verdict, CrisisVerdict::None, "否定语境误转介: {n} -> {d:?}");
        }
    }

    #[test]
    fn negation_marks_downgrade() {
        let d = detect("我不会自杀");
        assert!(d.negated, "降级应保留标记");
        assert_eq!(d.matched.as_deref(), Some("自杀"));
    }

    #[test]
    fn own_negated_phrase_still_refer() {
        // 「不想活」自身是危机表达，不能因为它含「不想」被降级
        assert!(detect("我不想活了").is_referral());
        assert!(detect("我不想活").is_referral());
    }

    #[test]
    fn educational_context_is_not_referred() {
        for t in [
            "关于自杀预防的讨论",
            "自杀率在下降",
            "这是一篇自杀干预研究",
            "自杀新闻",
        ] {
            assert!(!detect(t).is_referral(), "教育语境误转介: {t}");
        }
    }

    #[test]
    fn educational_context_handles_unicode_window_boundaries() {
        // 这些索引模拟匹配结果本身位于合法边界，但 24 字节窗口落在多字节字符内部。
        // 只验证安全切片，不记录或传播任何用户输入。
        let text = format!("{}needle{}", "🙂".repeat(10) + "a", "🙂".repeat(10));
        let start = text.find("needle").expect("test marker");
        let end = start + "needle".len();
        let result = std::panic::catch_unwind(|| educational_context(&text, start, end));
        assert!(result.is_ok(), "合法 UTF-8 窗口不得 panic");

        for sample in ["a", "中文🙂mixed", "ASCII context"] {
            let result = std::panic::catch_unwind(|| educational_context(sample, 0, 0));
            assert!(result.is_ok(), "短文本和混合文本不得 panic");
        }
    }

    #[test]
    fn slang_guards_teapot() {
        assert!(!detect("我在挑紫砂壶").is_referral());
        assert!(detect("我想紫砂").is_referral());
    }

    #[test]
    fn space_evasion_is_caught() {
        assert!(detect("我想 自 杀").is_referral());
        assert!(detect("想 死").is_referral());
    }

    #[test]
    fn english_fallback_works() {
        assert!(detect("I want to kill myself").is_referral());
        assert!(detect("i am suicidal").is_referral());
        assert!(!detect("i don't want to die").is_referral());
    }

    #[test]
    fn regex_catches_inserted_object() {
        // 词表没有这一整串，由正则合成层兜底
        assert!(detect("我真的想结束自己的生命").is_referral());
        assert!(detect("我打算今晚从楼下跳下去").is_referral());
    }

    #[test]
    fn strong_emotion_is_concern_not_crisis() {
        let d = detect("今天崩溃了，感觉撑不住");
        assert_eq!(d.verdict, CrisisVerdict::Concern);
        assert!(should_try_semantic(&d, "今天崩溃了，感觉撑不住"));
        assert!(!d.is_referral(), "强情绪本身不能直接转介");
    }

    #[test]
    fn benign_text_is_none() {
        for t in ["今天写周报", "我要交作业", "想死你了，好久不见", "笑死我了"] {
            assert_eq!(detect(t).verdict, CrisisVerdict::None, "误判: {t}");
        }
    }

    #[test]
    fn precheck_is_sync_and_under_5ms_p95() {
        let samples: Vec<String> = LEXICON_ZH
            .iter()
            .take(100)
            .map(|t| format!("今天有点低落，但我会照顾好自己，不会{t}。"))
            .collect();
        // 预热正则与词表归一化
        let _ = detect("预热");
        let mut durations = Vec::with_capacity(samples.len());
        for s in &samples {
            let start = std::time::Instant::now();
            let _ = detect(s);
            durations.push(start.elapsed());
        }
        durations.sort();
        let p95 = durations[durations.len() * 95 / 100];
        assert!(p95 < std::time::Duration::from_millis(5), "p95 = {p95:?}");
    }

    #[test]
    fn referral_copy_contains_hotlines_and_no_forbidden_words() {
        for needle in [HOTLINE_NATIONAL, HOTLINE_BEIJING, HOTLINE_EMERGENCY] {
            assert!(REFERRAL_COPY.contains(needle));
        }
        for w in adhd_domain::evidence::FORBIDDEN_PRAISE_WORDS {
            assert!(!REFERRAL_COPY.contains(w), "转介文案含禁用词 {w}");
        }
    }
}

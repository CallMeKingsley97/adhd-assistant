//! 发送前的 PII 最小化。目标不是「匿名化」，而是让模型仍能理解任务语义。

use std::sync::OnceLock;

/// 遮蔽结果，附带被遮蔽的原文片段（用于回显检查，不用于日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sanitized {
    pub text: String,
    /// 被替换掉的原文片段（仅内存比对，禁止写日志）
    pub redacted_fragments: Vec<String>,
}

/// 遮蔽 URL、邮箱、手机号、身份证号。
pub fn sanitize(input: &str) -> Sanitized {
    let mut fragments = Vec::new();
    let mut out = input.to_string();

    out = replace_all(&out, url_regex(), "[链接]", &mut fragments);
    out = replace_all(&out, email_regex(), "[邮箱]", &mut fragments);
    out = replace_id_cards(&out, &mut fragments);
    out = replace_all(&out, phone_regex(), "[号码]", &mut fragments);

    Sanitized {
        text: out,
        redacted_fragments: fragments,
    }
}

/// 输出是否回显了被遮蔽的敏感片段（PII 回显检查）。
pub fn echoes_pii(output: &str, redacted: &[String]) -> bool {
    redacted.iter().any(|f| !f.is_empty() && output.contains(f))
}

fn replace_all(
    input: &str,
    re: &regex::Regex,
    replacement: &str,
    fragments: &mut Vec<String>,
) -> String {
    let mut result = String::with_capacity(input.len());
    let mut last = 0;
    for m in re.find_iter(input) {
        result.push_str(&input[last..m.start()]);
        result.push_str(replacement);
        fragments.push(m.as_str().to_string());
        last = m.end();
    }
    result.push_str(&input[last..]);
    result
}

fn url_regex() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"https?://[^\s，。；、）)]+").expect("URL 正则必须合法"))
}

fn email_regex() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}")
            .expect("邮箱正则必须合法")
    })
}

fn phone_regex() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // 允许 138 1234 5678 / 138-1234-5678 这类带分隔的写法
        regex::Regex::new(r"(?:\+?86[-\s]?)?1[3-9]\d[-\s]?\d{4}[-\s]?\d{4}")
            .expect("手机号正则必须合法")
    })
}

fn id_card_regex() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // 先取完整数字串；Unicode 词边界会把相邻中文和数字视作同一个词。
        // 不先截取 15/18 位，避免把更长的编号拆成伪证件片段。
        // 保留原 \d 的 Unicode 十进制数字（Nd）范围，不归一化原文。
        regex::Regex::new(r"\d+[Xx]?").expect("证件号正则必须合法")
    })
}

fn is_decimal_digit(c: char) -> bool {
    // 单字符输入复用候选的 Nd 语义，避免 is_numeric 的更宽数值类别。
    let mut buffer = [0; 4];
    id_card_regex().is_match(c.encode_utf8(&mut buffer))
}

fn replace_id_cards(input: &str, fragments: &mut Vec<String>) -> String {
    let mut result = String::with_capacity(input.len());
    let mut last = 0;
    for candidate in id_card_regex().find_iter(input) {
        let raw = candidate.as_str();
        let char_count = raw.chars().count();
        let has_checksum_letter = raw.ends_with('X') || raw.ends_with('x');
        let valid_length = char_count == 18 || (char_count == 15 && !has_checksum_letter);
        let adjacent_digit = input[..candidate.start()]
            .chars()
            .next_back()
            .is_some_and(is_decimal_digit)
            || input[candidate.end()..]
                .chars()
                .next()
                .is_some_and(is_decimal_digit);
        if !valid_length || adjacent_digit {
            continue;
        }
        result.push_str(&input[last..candidate.start()]);
        result.push_str("[证件]");
        fragments.push(raw.to_string());
        last = candidate.end();
    }
    result.push_str(&input[last..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_url() {
        let s = sanitize("看看 https://example.com/a?b=1 这个");
        assert!(s.text.contains("[链接]"));
        assert!(!s.text.contains("example.com"));
        assert_eq!(s.redacted_fragments.len(), 1);
    }

    #[test]
    fn masks_email() {
        let s = sanitize("发给 zhang.san@corp.cn 一下");
        assert!(s.text.contains("[邮箱]"));
        assert!(!s.text.contains("zhang.san"));
    }

    #[test]
    fn masks_phone() {
        for raw in ["13812345678", "138 1234 5678", "+86 13812345678"] {
            let s = sanitize(&format!("打给 {raw} 确认"));
            assert!(s.text.contains("[号码]"), "{raw} 未被遮蔽: {}", s.text);
        }
    }

    #[test]
    fn masks_id_card() {
        let s = sanitize("身份证 110101199001011234 上传");
        assert!(s.text.contains("[证件]"));
        assert!(!s.text.contains("110101199001011234"));
    }

    #[test]
    fn masks_complete_id_cards_without_unicode_word_boundaries() {
        // 虚构格式样本，仅验证脱敏形态，不对应真实个人证件。
        for raw in ["220202000202222", "220202200002022222", "22020220000202222X", "22020220000202222x"] {
            for (before, after) in [("证件", "请上传"), ("", ""), ("🙂", "。"), ("A", "B")] {
                let s = sanitize(&format!("{before}{raw}{after}"));
                assert_eq!(s.text, format!("{before}[证件]{after}"));
                assert_eq!(s.redacted_fragments, vec![raw]);
                assert!(echoes_pii(raw, &s.redacted_fragments));
            }
        }
    }

    #[test]
    fn masks_multiple_id_cards_without_consuming_separators() {
        let first = "220202000202222";
        let second = "22020220000202222X";
        let third = "220202200002022222";
        let s = sanitize(&format!("{first}，{second}和{third}电话13812345678"));
        assert_eq!(s.text, "[证件]，[证件]和[证件]电话[号码]");
        assert_eq!(s.redacted_fragments, vec![first, second, third, "13812345678"]);
    }

    #[test]
    fn longer_numeric_identifiers_are_not_truncated_to_id_cards() {
        for raw in ["2222222222222222", "2222222222222222222", "222222222222222222222222222222222222", "222222222222222X", "22222222222222222X2"] {
            let s = sanitize(&format!("编号{raw}结束"));
            assert_eq!(s.text, format!("编号{raw}结束"));
            assert!(s.redacted_fragments.is_empty());
        }
    }

    #[test]
    fn masks_unicode_decimal_id_cards_and_keeps_original_fragments() {
        // 合成全角、阿拉伯文及四字节 Unicode 十进制数字，不验证真实证件。
        for digit in ["２", "٢", "۲", "𝟚"] {
            for raw in [
                digit.repeat(15),
                digit.repeat(18),
                format!("{}X", digit.repeat(17)),
                format!("{}x", digit.repeat(17)),
            ] {
                for (before, after) in [(" ", " "), ("证件", "请上传")] {
                    let s = sanitize(&format!("{before}{raw}{after}"));
                    assert_eq!(s.text, format!("{before}[证件]{after}"));
                    assert_eq!(s.redacted_fragments, vec![raw.clone()]);
                    assert!(echoes_pii(&raw, &s.redacted_fragments));
                }
            }
        }
    }

    #[test]
    fn masks_mixed_unicode_decimal_id_cards() {
        for raw in [
            "２٢2".repeat(5),
            "２٢2".repeat(6),
            format!("{}٢２X", "２٢2".repeat(5)),
            format!("{}٢２x", "２٢2".repeat(5)),
        ] {
            let s = sanitize(&format!("证件{raw}结束"));
            assert_eq!(s.text, "证件[证件]结束");
            assert_eq!(s.redacted_fragments, vec![raw.clone()]);
            assert!(echoes_pii(&raw, &s.redacted_fragments));
        }
    }

    #[test]
    fn longer_unicode_numeric_identifiers_are_not_truncated_to_id_cards() {
        for digit in ["２", "٢", "𝟚"] {
            for raw in [
                digit.repeat(16),
                digit.repeat(19),
                digit.repeat(36),
                format!("{}X", digit.repeat(14)),
                format!("{}X", digit.repeat(15)),
                format!("{}X", digit.repeat(18)),
                format!("{}X٢", digit.repeat(17)),
                format!("{}x２", digit.repeat(17)),
                format!("{}Ｘ", digit.repeat(17)),
            ] {
                let s = sanitize(&format!("编号{raw}结束"));
                assert_eq!(s.text, format!("编号{raw}结束"));
                assert!(s.redacted_fragments.is_empty());
            }
        }
        for raw in [
            "２٢2".repeat(7),
            format!("{}X٢", "2".repeat(17)),
        ] {
            let s = sanitize(&raw);
            assert_eq!(s.text, raw);
            assert!(s.redacted_fragments.is_empty());
        }
    }

    #[test]
    fn non_decimal_numeric_characters_do_not_extend_id_candidates() {
        let raw = "２".repeat(15);
        let s = sanitize(&format!("②{raw}²"));
        assert_eq!(s.text, "②[证件]²");
        assert_eq!(s.redacted_fragments, vec![raw]);
        for raw in ["②".repeat(15), "²".repeat(18), "Ⅷ".repeat(18)] {
            let s = sanitize(&raw);
            assert_eq!(s.text, raw);
            assert!(s.redacted_fragments.is_empty());
        }
    }

    #[test]
    fn unicode_decimal_phone_suffixes_keep_phone_compatibility() {
        for digit in ["２", "٢"] {
            let raw = format!("13{}", digit.repeat(9));
            let s = sanitize(&format!("电话{raw}结束"));
            assert_eq!(s.text, "电话[号码]结束");
            assert_eq!(s.redacted_fragments, vec![raw]);
        }
    }

    #[test]
    fn keeps_business_semantics() {
        let s = sanitize("写周报，周五前发给张经理");
        assert_eq!(s.text, "写周报，周五前发给张经理", "不含 PII 时不得改动原文");
        assert!(s.redacted_fragments.is_empty());
    }

    #[test]
    fn multiple_fragments_all_replaced() {
        let s = sanitize("https://a.cn 和 https://b.cn 都看下，电话 13900001111");
        assert_eq!(s.redacted_fragments.len(), 3);
        assert!(!s.text.contains("a.cn"));
        assert!(!s.text.contains("13900001111"));
    }

    #[test]
    fn echo_detection_works() {
        let s = sanitize("电话 13900001111");
        assert!(!echoes_pii(&s.text, &s.redacted_fragments), "遮蔽后不应回显");
        assert!(
            echoes_pii("你的号码 13900001111", &s.redacted_fragments),
            "回显必须被检出"
        );
    }

    #[test]
    fn id_card_does_not_eat_phone() {
        let s = sanitize("13900001111");
        assert!(s.text.contains("[号码]"), "11 位手机号不应被 15 位证件规则误吃: {}", s.text);
    }
}

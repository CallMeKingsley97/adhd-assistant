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
    out = replace_all(&out, id_card_regex(), "[证件]", &mut fragments);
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
        regex::Regex::new(r"\b\d{17}[\dXx]\b|\b\d{15}\b").expect("证件号正则必须合法")
    })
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

//! 规则拆解：动词库 + 宾语模板 + 时长归一。
//!
//! 设计要点（技术方案 2.2 / 3.5.5）：
//! - 纯本地、零网络：云端不可用时仍有 100% 可用产出。
//! - 每步必须是可观察的物理/沟通动作，禁止「思考一下」这类不可验证步骤。
//! - 步数受 [`Granularity`] 约束：L1 ≤3、L2 ≤6、L3 ≤12。
//! - 时长只取 [`adhd_domain::task::Step::EST_MIN_TIERS`] 中的档位。

use adhd_domain::breakdown::{Clarify, DraftStep, ParsedTask, PartialParsedTask};
use adhd_domain::ids::TaskId;
use adhd_domain::task::{Granularity, InferenceMode, Step, StepKind};

/// 中文动词条目：动词本身 + 其后接宾语的默认动作模板。
#[derive(Debug, Clone, Copy)]
pub struct VerbEntry {
    /// 动词原型（用于匹配标题子串）
    pub verb: &'static str,
    /// 该动词的默认动作模板，`{}` 是宾语占位符
    pub template: &'static str,
    /// 完成判据模板
    pub done_when: &'static str,
    /// 时长档位（必须命中 EST_MIN_TIERS）
    pub est_min: u16,
    /// 步骤类型
    pub kind: StepKind,
}

// 生成中文动词库的宏，减少重复样板；每行一个 `(动词, 动作模板, 完成判据, 分钟档, 类型)`。
macro_rules! verb_table {
    ($($verb:literal => ($act:literal, $done:literal, $min:literal, $kind:ident)),+ $(,)?) => {
        &[
            $(VerbEntry { verb: $verb, template: $act, done_when: $done, est_min: $min, kind: StepKind::$kind }),+
        ]
    };
}

/// 中文动词库（≥100 条），覆盖办公、学习、创作、生活、沟通、技术六类常见任务动词。
///
/// 排序约定：越靠前优先匹配（同一标题里多个动词时取最早的匹配）。
pub const VERBS: &[VerbEntry] = verb_table![
    // —— 阅读与信息收集 ——
    "读"      => ("打开《{}》读前两页", "读完前两页并标记一处", 5, Physical),
    "看"      => ("打开{}，只看第一段", "看完第一段", 5, Physical),
    "浏览"    => ("打开{}，扫一眼标题", "看到 3 个小标题", 5, Physical),
    "查阅"    => ("打开{}，搜关键词", "找到 1 条相关信息", 10, Physical),
    "搜集"    => ("打开{}，复制 3 条素材", "复制到 3 条素材", 15, Physical),
    "调研"    => ("先查{}的两个关键词", "记下两条结论", 15, Physical),
    "搜"      => ("搜「{}」，复制第一条链接", "复制 1 条链接", 5, Physical),
    "整理"    => ("建一个「{}」清单，先加 3 条", "清单里有 3 条", 10, Physical),
    "总结"    => ("打开{}，写下 3 个要点", "写满 3 行", 15, Physical),
    "抄"      => ("打开{}，抄第一句", "抄完一句", 5, Physical),
    // —— 写作与创作 ——
    "写"      => ("打开文档写{}的第一句", "写出一句完整的话", 10, Physical),
    "起草"    => ("打开{}文档写第一段", "写出第一段", 15, Physical),
    "写稿"    => ("新建{}文档，写下标题", "标题写在文档里", 5, Physical),
    "改"      => ("打开{}，先改第一处", "改完一处", 10, Physical),
    "修订"    => ("打开{}，只改前 3 行", "改完 3 行", 10, Physical),
    "润色"    => ("读{}一遍，标出 3 处不顺", "标出 3 处", 10, Physical),
    "翻译"    => ("打开{}，先翻第一句", "翻完一句", 15, Physical),
    "记录"    => ("打开备忘录写{}的第一条", "写到第一条", 5, Physical),
    "标注"    => ("打开{}，标出 2 处重点", "标出 2 处", 5, Physical),
    "填"      => ("打开{}表单，先填第一栏", "第一栏填完", 5, Physical),
    "填表"    => ("打开{}表格，填第一行", "第一行填完", 10, Physical),
    "设计"    => ("打开设计工具，画{}的草图", "草图出来一版", 25, Physical),
    "画"      => ("打开画布，画{}的第一笔", "画出第一笔", 15, Physical),
    "做"      => ("打开{}，先做最小的一块", "做出最小一块", 25, Physical),
    "制作"    => ("打开工具，做{}的首版", "首版能看见", 25, Physical),
    "剪辑"    => ("打开剪辑软件，导入{}素材", "素材导入完成", 10, Physical),
    "录音"    => ("打开录音，录{}的第一段", "录完第一段", 10, Physical),
    "背诵"    => ("打开{}，读第一段三遍", "能复述第一段", 15, Physical),
    "抄写"    => ("打开{}，抄第一行", "抄完第一行", 5, Physical),
    "列"      => ("新建「{}」清单，写 3 条", "清单 3 条", 5, Physical),
    // —— 沟通与提交 ——
    "发"      => ("打开微信，发给{}一句话", "消息发出", 2, Communicate),
    "发给"    => ("打开聊天窗口，发给{}一句话", "消息发出", 2, Communicate),
    "发送"    => ("打开邮箱，给{}写主题", "主题写好了", 5, Communicate),
    "邮件"    => ("打开邮箱，写{}的主题行", "主题行写好", 5, Communicate),
    "回复"    => ("打开{}，回第一句", "回复发出", 5, Communicate),
    "联系"    => ("找到{}的联系方式，先发一句问候", "消息发出", 5, Communicate),
    "沟通"    => ("给{}发一条想确认的问题", "问题发出", 5, Communicate),
    "确认"    => ("给{}发一条确认消息", "消息发出", 5, Communicate),
    "约"      => ("给{}发一句约时间", "消息发出", 2, Communicate),
    "预约"    => ("打开{}预约页，选第一个时段", "时段选中", 5, Communicate),
    "打电话"  => ("拨给{}，只说一句开场", "电话接通", 5, Communicate),
    "汇报"    => ("打开{}，写汇报第一句", "第一句写完", 10, Communicate),
    "提交"    => ("打开{}的提交页，先填第一个栏", "第一栏填好", 10, Communicate),
    "交稿"    => ("打开{}，检查标题再交", "点击提交", 10, Communicate),
    "上传"    => ("打开上传页，拖入{}文件", "文件出现进度条", 5, Physical),
    "下载"    => ("打开下载页，下载{}", "文件出现在下载目录", 5, Physical),
    "报名"    => ("打开{}的报名页，填姓名栏", "姓名填好", 5, Physical),
    "申请"    => ("打开{}的申请页，填第一项", "第一项填好", 10, Physical),
    "请示"    => ("给{}发一条询问消息", "消息发出", 5, Communicate),
    "反馈"    => ("给{}写一条反馈", "反馈发出", 10, Communicate),
    "邀请"    => ("给{}发一条邀请", "邀请发出", 2, Communicate),
    "分享"    => ("把{}链接复制给 1 个人", "链接发出", 2, Communicate),
    "面试"    => ("打开{}面试资料，读第一条", "读完第一条", 10, Physical),
    // —— 工作与项目管理 ——
    "开会"    => ("打开日历，写下{}议题", "议题写好", 5, Physical),
    "议程"    => ("写下{}会议的 3 个议题", "3 个议题写好", 10, Physical),
    "计划"    => ("写下{}的今日最小目标", "写出一句目标", 5, Physical),
    "规划"    => ("写下{}的第一件事", "第一件事写好", 5, Physical),
    "排期"    => ("打开日历，先排{}的第一段时间", "时段排好", 10, Physical),
    "拆解"    => ("把{}拆成 3 条", "写出 3 条", 10, Physical),
    "验收"    => ("打开{}，按第一条核对", "核对完第一条", 10, Physical),
    "测试"    => ("打开{}，跑第一个用例", "用例跑完", 10, Physical),
    "调试"    => ("打开{}，看第一行报错", "定位到第一行", 10, Physical),
    "部署"    => ("打开{}的部署页，检查配置项", "配置检查完", 15, Physical),
    "上线"    => ("打开{}的发布清单，勾第一项", "第一项勾上", 5, Physical),
    "配置"    => ("打开{}设置页，改第一项", "第一项改好", 5, Physical),
    "安装"    => ("打开{}的安装页，点开始", "安装进度出现", 5, Physical),
    "更新"    => ("打开{}，点检查更新", "检查完成", 2, Physical),
    "备份"    => ("打开{}的备份页，点第一次备份", "备份开始", 5, Physical),
    "迁移"    => ("列出{}的迁移范围第一条", "第一条写好", 10, Physical),
    "重构"    => ("打开{}，先改最小一处", "改完一处", 15, Physical),
    "评审"    => ("打开{}，读第一条评论", "读完第一条", 10, Physical),
    "审查"    => ("打开{}，看第一处变更", "看完一处", 10, Physical),
    "对账"    => ("打开{}账单，核对第一笔", "核对完一笔", 10, Physical),
    "报销"    => ("打开{}的报销页，填第一栏", "第一栏填好", 5, Physical),
    "采购"    => ("打开购物页，加{}到购物车", "购物车里有它", 5, Physical),
    "下单"    => ("打开{}链接，加入购物车", "购物车里有它", 2, Physical),
    "付款"    => ("打开{}的支付页，检查金额", "金额确认", 2, Physical),
    "缴费"    => ("打开{}的缴费页，选默认方式", "方式选中", 5, Physical),
    // —— 学习与考试 ——
    "学"      => ("打开{}课程，看第一节", "看完第一节", 15, Physical),
    "复习"    => ("打开{}，复习第一页", "复习完一页", 15, Physical),
    "练习"    => ("打开{}，做第一题", "做完第一题", 10, Physical),
    "刷题"    => ("打开{}的题库，做前 5 题", "做完 5 题", 15, Physical),
    "听课"    => ("打开{}第一节课，听 5 分钟", "听满 5 分钟", 15, Physical),
    "网课"    => ("打开{}，听第一集前 5 分钟", "听满 5 分钟", 15, Physical),
    "笔记"    => ("打开笔记，写{}的第一行", "第一行写好", 5, Physical),
    "摘"      => ("打开笔记，摘{}的 3 条要点", "摘满 3 条", 10, Physical),
    "做题"    => ("打开{}，做第一道", "做完一道", 10, Physical),
    "考试"    => ("打开{}复习资料，看第一页", "看完一页", 15, Physical),
    "预习"    => ("打开{}，看目录", "看完目录", 5, Physical),
    "课程"    => ("打开{}课程页，看第一节", "看完第一节", 15, Physical),
    // —— 生活与家务 ——
    "洗"      => ("把{}放进水槽，先冲一把", "冲完一把", 2, Physical),
    "收拾"    => ("把{}里的第一件拿走", "拿走一件", 5, Physical),
    "打扫"    => ("拿起扫帚扫{}的一角", "扫完一角", 10, Physical),
    "扔"      => ("把{}里的第一件丢进垃圾桶", "丢进一件", 1, Physical),
    "清理"    => ("把{}表面第一层清掉", "清掉第一层", 10, Physical),
    "擦"      => ("拿抹布擦{}的桌面一角", "擦完一角", 5, Physical),
    "倒"      => ("把{}拿去倒掉", "倒掉完成", 2, Physical),
    "拖地"    => ("拿出拖把拖{}的一小块", "拖完一小块", 10, Physical),
    "叠"      => ("把{}叠第一件", "叠完一件", 5, Physical),
    "晒"      => ("把{}挂上晾衣杆", "挂好一件", 2, Physical),
    "买菜"    => ("打开买菜 App，加 3 样", "加满 3 样", 10, Physical),
    "做饭"    => ("打开{}菜谱，看第一步", "看完第一步", 10, Physical),
    "吃"      => ("把{}端到桌上，吃一口", "吃了一口", 5, Physical),
    "喝水"    => ("倒一杯水，喝一口", "喝了一口", 1, Physical),
    "睡觉"    => ("关掉灯，躺下 5 分钟", "躺满 5 分钟", 5, Physical),
    "起床"    => ("坐起来，双脚落地", "双脚落地", 1, Physical),
    "锻炼"    => ("换上运动鞋，走 2 分钟", "走了 2 分钟", 5, Physical),
    "运动"    => ("站起来伸一个懒腰", "伸完一个", 1, Physical),
    "跑步"    => ("换上鞋，出门走 5 分钟", "走满 5 分钟", 10, Physical),
    "散步"    => ("出门走 5 分钟", "走满 5 分钟", 10, Physical),
    "冥想"    => ("闭上眼睛呼吸 1 分钟", "呼吸满 1 分钟", 2, Physical),
    "体检"    => ("打开{}的预约页，查第一个时段", "看到时段", 5, Physical),
    "挂号"    => ("打开{}的挂号页，选第一个科室", "科室选中", 5, Physical),
    // —— 技术开发 ——
    "修"      => ("打开{}，先定位第一个问题", "定位到第一个", 15, Physical),
    "排查"    => ("打开{}的日志，搜第一个关键词", "搜到 1 条", 10, Physical),
    "定位"    => ("打开{}，先复现问题", "问题复现", 10, Physical),
    "修复"    => ("打开{}，先改最上面一处", "改完一处", 15, Physical),
    "对接"    => ("打开{}文档，读第一个接口", "读完第一个", 10, Physical),
    "接入"    => ("打开{}文档，读第一段", "读完第一段", 10, Physical),
    "联调"    => ("打开{}的接口页，发第一个请求", "请求返回 200", 15, Physical),
    "压测"    => ("打开{}脚本，跑第一条", "跑完一条", 15, Physical),
    "埋点"    => ("打开{}，加第一个事件", "事件加上", 10, Physical),
    "合并"    => ("打开{}，看冲突第一处", "看完一处", 10, Physical),
    "回滚"    => ("打开{}，核对要回滚的版本", "版本号确认", 5, Physical),
    // —— 收尾与切换 ——
    "归档"    => ("把{}拖进归档文件夹", "拖进去了", 2, Physical),
    "分类"    => ("把{}分成两组", "分成两组", 5, Physical),
    "打印"    => ("打开{}，点打印预览", "预览出现", 5, Physical),
    "扫描"    => ("打开扫描 App，放好{}", "预览出现", 5, Physical),
    "保存"    => ("按保存键，确认{}的文件名", "文件保存", 1, Physical),
    "导出"    => ("把{}导出为默认格式", "导出开始", 5, Physical),
    "导入"    => ("打开导入页，选{}文件", "文件已导入", 5, Physical),
    "删"      => ("删除{}里的第一项", "删掉一项", 2, Physical),
    "取消"    => ("打开{}，找到第一个可取消项", "找到一项", 5, Physical),
    "退订"    => ("打开{}订阅页，点第一个退订", "退订成功", 2, Physical),
];

/// 不及物动词：动作本身即完整步骤，没有可填的宾语。
///
/// 这些动词的模板不需要 `{}`（「倒一杯水，喝一口」比「倒一杯喝水的水」更自然）。
pub const NO_OBJECT_VERBS: &[&str] = &[
    "买菜", "喝水", "睡觉", "起床", "锻炼", "运动", "跑步", "散步", "冥想",
];

/// 抽象动词（不可作为唯一动作）。与 domain `validate_parsed` 的 `ABSTRACT_ONLY` 对齐并扩展。
pub const ABSTRACT_VERBS: &[&str] = &[
    "思考", "规划", "准备", "整理", "研究", "处理", "想想", "琢磨", "考虑",
];

/// 常用中文停用词/虚词，用于剪掉宾语前后的噪声。
const ORNAMENT_PREFIXES: &[&str] = &[
    "关于", "有关", "帮我", "帮忙", "我今天要", "我准备", "我要", "我得", "需要", "打算",
    "今天", "明天", "下周", "那个", "这个", "一些", "一下", "把", "将", "给", "和", "跟",
];

/// 匹配到的动词及其在标题中的位置。
#[derive(Debug, Clone, Copy)]
struct VerbHit<'a> {
    entry: &'a VerbEntry,
    pos: usize,
}

/// 在标题中找最早的动词命中（长动词优先于其子串，如「提交」优先于「交」）。
fn find_verb(title: &str) -> Option<VerbHit<'_>> {
    let mut best: Option<VerbHit<'_>> = None;
    for entry in VERBS {
        if let Some(pos) = title.find(entry.verb) {
            let better = match best {
                None => true,
                Some(curr) => {
                    // 位置更早优先；同位置时词更长优先（避免「交」抢走「提交」）。
                    pos < curr.pos
                        || (pos == curr.pos
                            && entry.verb.chars().count() > curr.entry.verb.chars().count())
                }
            };
            if better {
                best = Some(VerbHit { entry, pos });
            }
        }
    }
    best
}

/// 标题中命中的所有动词（用于「多个动作 = 太大」信号）。
///
/// 被更长命中覆盖的短词会被剔除，例如「提交」命中时不再计入其中的「交」。
pub fn verb_hits(title: &str) -> Vec<&'static str> {
    let mut raw: Vec<(usize, &'static str)> = Vec::new();
    for entry in VERBS {
        let mut start = 0;
        while let Some(rel) = title[start..].find(entry.verb) {
            let pos = start + rel;
            raw.push((pos, entry.verb));
            start = pos + entry.verb.len();
            if start >= title.len() {
                break;
            }
        }
    }
    let mut filtered: Vec<(usize, &'static str)> = Vec::new();
    for (pos, verb) in raw {
        let end = pos + verb.len();
        let covered = filtered.iter().any(|(p, v)| {
            let vend = p + v.len();
            *p <= pos && end <= vend && v.chars().count() >= verb.chars().count()
        });
        if !covered {
            // 新命中的长词可能覆盖先前记录的短词，先清掉被覆盖项。
            filtered.retain(|(p, v)| {
                let vend = p + v.len();
                !(pos <= *p && vend <= end && verb.chars().count() > v.chars().count())
            });
            filtered.push((pos, verb));
        }
    }
    filtered.sort();
    filtered.into_iter().map(|(_, v)| v).collect()
}

/// 抽取宾语：动词之后的部分，剪掉常见虚词与标点，兜底用原标题。
pub fn extract_object(title: &str) -> String {
    let trimmed = title.trim();
    let core = match find_verb(trimmed) {
        Some(hit) => {
            let rest: String = trimmed[hit.pos + hit.entry.verb.len()..].to_string();
            let rest = rest.trim_matches(|c: char| c.is_whitespace() || "：:，,。.、-—".contains(c));
            if rest.is_empty() {
                // 动词后无宾语（如「整理」），占用动词自身作宾语描述
                hit.entry.verb.to_string()
            } else {
                rest.to_string()
            }
        }
        None => trimmed.to_string(),
    };
    let mut core = core;
    loop {
        let before = core.clone();
        for p in ORNAMENT_PREFIXES {
            if let Some(stripped) = core.strip_prefix(p) {
                core = stripped
                    .trim_start_matches(|c: char| c.is_whitespace() || "的".contains(c))
                    .to_string();
            }
        }
        if core == before {
            break;
        }
    }
    if core.is_empty() {
        trimmed.to_string()
    } else {
        core
    }
}

/// 用模板渲染一步动作。
fn render(template: &str, object: &str) -> String {
    template.replace("{}", object)
}

/// 标题过短/过于模糊（如「那个东西」）时返回澄清单问。
fn vague_clarify(title: &str) -> Option<Clarify> {
    let t = title.trim();
    let vague_markers = ["那个东西", "那个", "这个", "事情", "搞一下", "弄一下", "随便"];
    let is_too_short = t.chars().count() <= 3 && !t.is_empty();
    let has_vague = vague_markers
        .iter()
        .any(|m| t == *m || (t.contains(m) && t.chars().count() <= 6));
    if is_too_short || has_vague {
        let object = if t.is_empty() {
            "这件事".to_string()
        } else {
            t.to_string()
        };
        return Some(Clarify {
            question: format!("「{object}」更接近下面哪一个？"),
            options: [
                format!("打开电脑处理{object}"),
                format!("找个人聊聊{object}"),
            ],
        });
    }
    None
}

/// 从动词库未命中时使用的通用三步模板（保证任何输入都有非空步骤）。
const GENERIC: &[(&str, &str, u16, StepKind)] = &[
    ("找出「{}」要用到的一个文件或网页，打开它", "打开完成", 5, StepKind::Physical),
    ("在「{}」里写下你要交的最终结果长什么样（一句话）", "写出一句话", 5, StepKind::Physical),
    ("把「{}」最小的一步先做 2 分钟", "做满 2 分钟", 2, StepKind::Physical),
];

/// 规则拆解的完整产物：冻结契约 `ParsedTask` + 全部步骤。
///
/// 为什么不改 `ParsedTask`：它是 PT-01 冻结的契约，不能新增字段；
/// 上层用本结构把全部步骤落库，同时把 `parsed` 直接回给前端。
#[derive(Debug, Clone, PartialEq)]
pub struct RuleBreakdown {
    pub parsed: ParsedTask,
    pub steps: Vec<DraftStep>,
}

/// 构造全部步骤（内部统一实现，L1/L2/L3 共用）。
fn build_steps(title: &str, granularity: Granularity) -> (Vec<DraftStep>, bool) {
    let object = extract_object(title);
    let hit = find_verb(title);
    let limit = granularity.max_steps();
    let mut steps: Vec<DraftStep> = Vec::new();

    if let Some(hit) = hit {
        steps.push(DraftStep {
            action: render(hit.entry.template, &object),
            est_min: Step::normalize_est_min(hit.entry.est_min),
            done_when: hit.entry.done_when.to_string(),
            kind: Some(hit.entry.kind),
            hint: None,
        });
        // 第二步：收尾/检查（按动词类型互换沟通/物理）
        if granularity != Granularity::L1 {
            let follow_kind = if hit.entry.kind == StepKind::Communicate {
                StepKind::Physical
            } else {
                StepKind::Communicate
            };
            steps.push(DraftStep {
                action: format!("把「{}」的第一步结果保存或发给相关的人", object),
                est_min: 5,
                done_when: "保存或发出".to_string(),
                kind: Some(follow_kind),
                hint: None,
            });
        }
    }

    // 补齐到 L2/L3 所需步数（L1 不补；动词未命中时也用通用模板兜底）
    if granularity != Granularity::L1 {
        let target_min = if granularity == Granularity::L2 { 4 } else { 8 };
        let mut g = 0;
        while steps.len() < target_min && g < GENERIC.len() {
            let (tpl, done, min, kind) = GENERIC[g];
            steps.push(DraftStep {
                action: render(tpl, &object),
                est_min: Step::normalize_est_min(min),
                done_when: done.to_string(),
                kind: Some(kind),
                hint: None,
            });
            g += 1;
        }
    }

    // 极短标题/空标题也必须有非空步骤：兜底加一条「写一句话」
    if steps.is_empty() {
        steps.push(DraftStep {
            action: format!("写下「{}」的一句话描述", object),
            est_min: 2,
            done_when: "写出一句话".to_string(),
            kind: Some(StepKind::Physical),
            hint: None,
        });
    }

    steps.truncate(limit);
    (steps, hit.is_some())
}

/// 规则拆解（全步骤版本），供 shell/store 落库。
///
/// 入参 `title` 为用户输入的任务标题（≤500 字），`granularity` 决定步数上限。
/// 无论输入多么模棱两可，返回值都保证 `steps` 非空（云端不可用时产品仍可用）。
pub fn breakdown_rule(title: &str, granularity: Granularity, task_id: TaskId) -> RuleBreakdown {
    let title = title.trim();
    let (steps, verb_hit) = build_steps(title, granularity);
    let clarify = vague_clarify(title);
    let confidence = if clarify.is_some() {
        0.35
    } else if verb_hit {
        0.75
    } else {
        0.5
    };
    let warnings = if confidence < 0.5 {
        vec!["先按这个试试，随时可改".to_string()]
    } else {
        Vec::new()
    };

    let parsed = ParsedTask {
        task_id,
        title: title.to_string(),
        next_step: steps[0].clone(),
        granularity,
        confidence,
        warnings,
        clarify,
        inference: InferenceMode::Rule,
    };
    RuleBreakdown { parsed, steps }
}

/// 规则拆解的流式分片视图（用于 capture_submit 先返回 next_step）。
pub fn partial_view(breakdown: &RuleBreakdown, steps_so_far: usize) -> PartialParsedTask {
    PartialParsedTask {
        task_id: breakdown.parsed.task_id,
        title: breakdown.parsed.title.clone(),
        next_step: Some(breakdown.parsed.next_step.clone()),
        steps_so_far: breakdown
            .steps
            .iter()
            .take(steps_so_far)
            .cloned()
            .collect(),
    }
}

/// 时长归一：任何规则产出都必须经过这里，确保只落在档位上。
pub fn normalize_all(steps: &mut [DraftStep]) {
    for s in steps.iter_mut() {
        s.est_min = Step::normalize_est_min(s.est_min);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verb_library_has_at_least_100_entries() {
        assert!(VERBS.len() >= 100, "动词库只有 {} 条，要求 ≥100", VERBS.len());
    }

    #[test]
    fn verb_library_entries_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for e in VERBS {
            assert!(seen.insert(e.verb), "动词重复: {}", e.verb);
        }
    }

    #[test]
    fn every_verb_template_has_object_placeholder() {
        for e in VERBS {
            if NO_OBJECT_VERBS.contains(&e.verb) {
                continue;
            }
            assert!(e.template.contains("{}"), "动词 {} 的模板缺少宾语占位符", e.verb);
        }
    }

    #[test]
    fn est_min_always_on_tier() {
        for e in VERBS {
            assert!(
                Step::EST_MIN_TIERS.contains(&e.est_min),
                "动词 {} 的时长 {} 不在档位上",
                e.verb,
                e.est_min
            );
        }
        for g in GENERIC {
            assert!(Step::EST_MIN_TIERS.contains(&g.2), "通用模板时长不在档位");
        }
    }

    #[test]
    fn templates_with_abstract_verb_also_have_concrete_action() {
        // 模板里含抽象动词的，必须同时含具象操作（如「打开/写下/复制」），否则拒绝
        let concrete = ["打开", "写下", "复制", "新建", "拖进", "点击", "填", "抄", "读", "发", "按", "列", "建"];
        for e in VERBS {
            if ABSTRACT_VERBS.iter().any(|a| e.template.contains(a)) {
                assert!(
                    concrete.iter().any(|c| e.template.contains(c)),
                    "动词 {} 的模板只有抽象动作: {}",
                    e.verb,
                    e.template
                );
            }
        }
    }

    #[test]
    fn empty_title_still_returns_steps() {
        let r = breakdown_rule("", Granularity::L1, TaskId::new());
        assert!(!r.steps.is_empty(), "空标题也必须返回步骤");
    }

    #[test]
    fn unknown_title_returns_generic_steps() {
        let r = breakdown_rule("zzz qqq", Granularity::L1, TaskId::new());
        assert!(!r.steps.is_empty());
        assert_eq!(r.parsed.confidence, 0.5);
    }

    #[test]
    fn vague_title_returns_single_clarify_with_two_options() {
        let r = breakdown_rule("那个东西", Granularity::L1, TaskId::new());
        let c = r.parsed.clarify.expect("模糊标题必须澄清");
        assert_eq!(c.options.len(), 2);
        assert!(c.question.chars().count() <= 60);
        assert!(r.parsed.confidence < 0.5, "低置信度需提示先按这个试试");
        assert!(!r.parsed.warnings.is_empty());
    }

    #[test]
    fn granularity_limits_step_count() {
        let samples = ["写论文开题报告", "整理房间", "提交报销单"];
        for s in samples {
            let l1 = breakdown_rule(s, Granularity::L1, TaskId::new());
            assert!(l1.steps.len() <= 3, "L1 超过 3 步");
            let l2 = breakdown_rule(s, Granularity::L2, TaskId::new());
            assert!(l2.steps.len() <= 6, "L2 超过 6 步");
            let l3 = breakdown_rule(s, Granularity::L3, TaskId::new());
            assert!(l3.steps.len() <= 12, "L3 超过 12 步");
        }
    }

    #[test]
    fn every_step_has_done_when_and_tier() {
        let r = breakdown_rule("提交论文开题报告", Granularity::L3, TaskId::new());
        for s in &r.steps {
            assert!(!s.done_when.is_empty(), "步骤必须带 done_when");
            assert!(
                Step::EST_MIN_TIERS.contains(&s.est_min),
                "时长 {} 不在档位",
                s.est_min
            );
            assert!(!s.action.trim().is_empty());
        }
    }

    #[test]
    fn next_step_mirrors_first_step() {
        let r = breakdown_rule("写周报", Granularity::L2, TaskId::new());
        assert_eq!(r.parsed.next_step, r.steps[0]);
    }

    #[test]
    fn longer_verb_wins_over_shorter_substring() {
        let hit = find_verb("提交报销单").expect("应识别子串");
        assert_eq!(hit.entry.verb, "提交");
        let hit2 = find_verb("发给导师一份草稿").expect("应识别");
        assert_eq!(hit2.entry.verb, "发给");
    }

    #[test]
    fn object_extraction_strips_fillers() {
        assert_eq!(extract_object("帮我整理一下房间"), "房间");
        assert_eq!(extract_object("写论文开题报告"), "论文开题报告");
    }

    #[test]
    fn l2_and_l3_produce_more_steps_than_l1() {
        let l1 = breakdown_rule("写周报", Granularity::L1, TaskId::new());
        let l2 = breakdown_rule("写周报", Granularity::L2, TaskId::new());
        let l3 = breakdown_rule("写周报", Granularity::L3, TaskId::new());
        assert!(l1.steps.len() < l2.steps.len());
        assert!(l2.steps.len() < l3.steps.len());
    }

    #[test]
    fn partial_view_starts_with_next_step() {
        let r = breakdown_rule("写周报", Granularity::L2, TaskId::new());
        let p = partial_view(&r, 2);
        assert_eq!(p.next_step.as_ref(), Some(&r.steps[0]));
        assert_eq!(p.steps_so_far.len(), 2);
    }

    #[test]
    fn rule_breakdown_perf_p95_under_80ms() {
        // 100 条混合样本（含长标题与未命中标题），断言 p95 < 80ms。
        let mut samples: Vec<String> = Vec::with_capacity(100);
        let seeds = ["写论文开题", "整理房间", "提交报销单", "发给导师邮件", "那个东西", "zzz qqq"];
        for i in 0..100 {
            samples.push(format!("{}{}", seeds[i % seeds.len()], i));
        }
        let mut durations: Vec<std::time::Duration> = Vec::with_capacity(samples.len());
        for s in &samples {
            let start = std::time::Instant::now();
            let r = breakdown_rule(s, Granularity::L3, TaskId::new());
            assert!(!r.steps.is_empty(), "无网络时规则必须 100% 非空");
            durations.push(start.elapsed());
        }
        durations.sort();
        let p95 = durations[durations.len() * 95 / 100];
        assert!(p95 < std::time::Duration::from_millis(80), "p95 = {p95:?} 超过 80ms");
    }
}

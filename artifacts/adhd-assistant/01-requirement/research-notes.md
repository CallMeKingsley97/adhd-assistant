---
task_id: TASK-ADHD-ASSISTANT-20261128
stage: TASK-01
author: 主线程（外部资料调研）
date: 2026-11-28
run_mode: auto
---

# 外部调研资料汇编（供 TASK-02 方案引用）

> 本文件为 requirement-report 的证据附录。所有数据均来自公开资料，方案中引用时请保留来源名。

## 1. 机制与循证干预

| 结论 | 依据 |
|------|------|
| ADHD 的核心困难在"意图→行动"的断桥，而非知识缺失；干预应发生在**行动发生的现场**（point of performance） | Barkley 执行功能模型（externalize information / externalize time） |
| 成人 ADHD 持续型患病率 2.58%，症状型 6.76%（2020 全球约 1.4 亿 / 3.66 亿人） | Song et al., 2021, *Global prevalence of adult ADHD*, PMC7916320 |
| 中国成人 ADHD 患病率约 3% | 《中国成人 ADHD 诊断和治疗专家共识（2023 版）》 |
| CBT 对成人 ADHD 核心症状有效，效应量中等偏大（vs 等待名单 SMD 0.76；vs 主动对照 SMD 0.43）；药物+CBT 优于单药 | Young et al., 2020 元分析；Cochrane CD010840 (2018)；Cherkasova 2017 RCT |
| CBT 中常用的技能包括：时间管理、任务拆解、问题解决、认知重构、行为实验 | Ramsay, *Turning Intentions Into Actions*（CBT for adult ADHD） |
| Implementation intentions（"如果…就…"）可提升执行意图到行动的转化 | Gollwitzer & Gawrilow, 2008 |
| 任务拆解本身是 CBT 教学内容，且有 RCT 支撑 | Cochrane CD010840；Cherkasova 2017 |
| 时间知觉差异是 ADHD 最一致的研究发现之一；具象化时间（精确数字、收缩式倒计时）有效 | NoRush 研究综述（引 Barkley/时间知觉研究） |
| 选择过多会降低选择率；工作记忆负荷在 ADHD 成人平均更低 → 减少选项 | 经典选择过载实验；ADHD 工作记忆研究 |
| 身体加倍（body doubling）可提升任务启动与坚持，但应为可选而非强制 | dubbii（Gravitywell 设计研究，3 万 ADHD 用户调研）；Chalmers 论文设计需求 5 |
| 每周一次的通用短信提醒对模块完成率无显著提升，但可加快登录；提醒需个性化+用户自选时机 | Nordby et al., 2022, PMC9149073 |
| 对低自尊人群，重复空洞积极自我陈述可能使情绪**变差**；自我关怀（self-compassion）与价值观锚定更可靠 | Wood, Perunovic & Lee, 2009, *Positive Self-Statements*；Neff, 2022, *Self-Compassion* 综述；SPSP 2024 |
| 第三人称自我对话（"XX 现在很烦躁，但他处理过更糟的"）有助于情绪调节 | The Conversation, 2026 综述（ distancing 机制） |
| 游戏化对 ADHD 用户是双刃剑：9/15 用户偏好有游戏化，6/15 认为干扰任务；组间差异不显著 | 2025 硕士论文（女性 ADHD 游戏化待办 App 用户测试） |
| 含提醒、人际接触、**不含游戏化**的试验流失率更低 | Liu et al., 2025, *JAMA Psychiatry* 元分析 |

## 2. 竞品地图（截至 2026-11）

| 产品 | 核心能力 | 定价 | 已知短板/用户抱怨 |
|------|----------|------|-------------------|
| **Goblin Tools**（Magic ToDo） | 单一任务拆解、时间估算、"辣度"滑块、Compiler 乱念转列表、Judge/Formalizer | Web 免费；iOS $0.99；Pro $3.99/月或 $39.99/年 | 不是规划器：无日历、无提醒、无计时；Web 关闭即丢；官方声明 AI 结果仅供参考 |
| **Tiimo** | 视觉时间轴、AI 共同规划、任务拆解+时长、专注计时、小组件/Live Activity | 免费档；Pro 按地区定价（美区约 $54/年档） | 日历只能导入不能双向同步；Android 功能落后；Pro 才有 Web |
| **Structured** | 单条视觉时间轴、收件箱、子任务、Replan | 免费；Pro $6.99/月、$29.99/年、$99.99 买断 | 循环任务/Replan/AI 均 Pro；Android/Web 功能不全 |
| **Routinery** | 固定流程逐步执行，每步计时+语音播报下一步 | 免费 2 条流程；Pro 约 $5.49/月、$39.99/年 | 不能自动拆解新任务；无 Web |
| **Llama Life** | 每任务独立倒计时、整表预计完成时间、音景 | 无免费档；$6/月或 $39/年（7 天试用） | 是列表不是日历；无日计划与重排；仅英文 |
| **Focusmate** | 真人 1:1 身体加倍视频房间 | 免费 3 次/周；$12/月或 $8/月（年付） | 需与人约时间；无 App；社交压力对部分人反效果 |
| **Inflow** | CBT 取向的成人 ADHD 自助课程 + 工具 | 订阅制 | 有 PLOS Digital Health 可行性研究；偏课程化，非即时救援 |
| **Sunsama / Motion / Amazing Marvin / TickTick** | 日程规划、自动排程、任务管理 | $10–$35/月不等 | 假设用户有稳定规划能力；对 ADHD 用户过重、配置成本高 |
| **dubbii** | 视频身体加倍（家务场景），"follow the blue"极简单路径 | 订阅 | 场景局限家务；需内容生产 |
| **NoRush（Chrome 扩展）** | 单任务胶囊、收缩盘计时、每标签页常驻当前任务、拆解三档 | 未公开 | 仅浏览器内，脱离桌面全局 |

### 市场空白判断

1. **"卡点时刻"没有产品专门承接**：现有产品要么是"规划层"（Tiimo/Structured），要么是"单点工具"（Goblin Tools）。从"我卡住了"到"我动了"这一段交付是断的。
2. **桌面全局常驻层缺失**：绝大多数 ADHD 工具是移动 App 或浏览器内，无法在用户实际工作的桌面环境（IDE、Office、浏览器）中"在行动现场"介入。
3. **非评判式反馈设计普遍不到位**：streak 机制仍广泛存在，与 ADHD 用户的高波动现实冲突；少有产品把"低能量日"当作合法输入。

## 3. 可直接落地为需求的设计原则

1. 首页只呈现**一个**下一步行动 + 一句理由（预计耗时、为何现在做）。
2. 捕获入口必须在**任何应用的任何位置**可用（全局热键），且默认零分类。
3. 捕获后 1 次确认即可完成（默认解析结果，一键接受）。
4. 计时必须**具象**：显示"14:27 结束"，倒计时以收缩环形/数字呈现，不用"稍后"。
5. 不做连续打卡；奖励行动，不惩罚缺席；完成数只累积不清零。
6. 提醒必须出现在**任务发生的位置**（悬浮条/菜单栏），不用弹窗打断。
7. 首启不做配置向导，3 步内产生第一条可用结果。
8. AI 生成内容必须可编辑、可重生成、有粒度档位（3 / 4-6 / 8-12 步）。
9. 任何失败状态（网络、AI、同步）不得阻塞主流程，静默降级到本地规则。
10. 低能量日提供"只做一件小事"路径，而非要求补做昨日未完成。

## 4. 合规与伦理风险

| 风险 | 具体要求 |
|------|----------|
| 医疗宣称边界 | 产品定位须为"效率与自我管理辅助工具"。避免"诊断/治疗/改善 ADHD 症状/疗效"表述（FDA 以 intended use 判定医疗器械；中国同理）。参考 FDA 2025-11 DHAC 与 2026-01 General Wellness 指南口径 |
| 敏感个人信息 | 用户输入的卡点描述、情绪/能量状态属《个人信息保护法》第 28 条敏感个人信息（医疗健康）；需**单独同意**、告知必要性及影响，并事前做个人信息保护影响评估（PIA），记录至少保存 3 年 |
| AI 生成内容标识 | 依《生成式人工智能服务管理暂行办法》与 TC260-003，需对 AI 生成内容做标识；并提供关闭"输入用于训练"的便捷开关 |
| 危机内容 | 出现自伤/自杀表达时，必须具备识别与转介机制（参考 FDA 对 GenAI 心理健康产品的风险控制要求、美国多州 chatbot 法规的 crisis referral 要求）。不得由 AI 进行长对话安抚 |
| 未成年人 | 首版不面向未成年人；须有技术措施防止未成年人使用（TC260-003 第 7 条 a 项 4） |
| 数据出境 | 若使用境外 LLM API，需评估是否构成个人信息出境；建议首版采用境内可用的模型服务或本地推理 |

## 5. 关键来源

- Song et al., 2021 — https://pmc.ncbi.nlm.nih.gov/articles/PMC7916320/
- Cochrane CD010840 — https://www.cochrane.org/evidence/CD010840
- Young et al., 2020 元分析 — https://journals.sagepub.com/doi/10.1177/1087054716664413
- Chalmers 用户研究（ADHD 生产力工具设计需求） — https://odr.chalmers.se/server/api/core/bitstreams/d60ef9bd-44e6-4ed5-b574-ec99dee1fd3d/content
- Gravitywell / dubbii 设计原则 — https://www.gravitywell.co.uk/insights/how-we-designed-an-adhd-friendly-mobile-app/
- NoRush 设计研究综述 — https://www.getnorush.com/research/
- Wood et al., 2009 积极自我陈述 — https://journals.sagepub.com/doi/10.1111/j.1467-9280.2009.02370.x
- Neff, 2022 自我关怀综述 — https://www.annualreviews.org/content/journals/10.1146/annurev-psych-032420-031047/
- Nordby et al., 2022 短信提醒 RCT — https://pmc.ncbi.nlm.nih.gov/articles/PMC9149073/
- Liu et al., 2025 流失率元分析 — https://doi.org/10.1001/jamapsychiatry.2025.3439
- FDA 数字心理健康监管材料 — https://www.fda.gov/media/189835/download
- 中国《个人信息保护法》 — https://sdca.miit.gov.cn/zwgk/fgbz/art/2026/art_3e2ad39014b743d58bab7a6815640aee.html
- Grand View Research ADHD Apps 市场 — https://www.grandviewresearch.com/industry-analysis/adhd-apps-market-report
- 竞品横向对比（SensoryGift / FocusBite / NotchOwl / Yoodoo / Routinery blog） — 见上文表格

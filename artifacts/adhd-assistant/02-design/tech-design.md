---
task_id: TASK-ADHD-ASSISTANT-20261128
stage: TASK-02
author: 架构师
date: 2026-11-28
run_mode: auto
---

# ADHD 卡点救援桌面应用 · 技术方案

> 文档版本 v1.0 ｜ 状态：待评审 ｜ 关联：`01-requirement/requirement-report.md`、`01-requirement/research-notes.md`
> 适用范围：产品立项、对外宣讲、工程排期与招聘、MVP 验收。本方案覆盖产品定义、功能模块、技术架构、数据合规、路线图与风险，工程实现以本文件为唯一设计基线。

## 摘要（给决策者看的 10 行）

- **做什么**：桌面常驻的 ADHD「卡点救援」工具。用户在任何应用按一个全局热键 → 捕获乱念 → 3 秒内得到「一个最小下一步 + 预计时长」→ 一键开始计时 → 卡住时四选一诊断拿解药 → 结束后只记「做了什么」，累积证据账本。
- **不做什么**：不做日历/规划器正面竞争，不做诊断与治疗宣称，不做真人身体加倍、社区、移动端、青少年家长端、用药提醒。
- **为什么是空位**：现有产品要么在「行动之前」（Tiimo/Structured 的规划层），要么是「单点工具」（Goblin Tools 的拆解），**从「我卡住了」到「我动了」这段交付是断的**；且几乎都在移动端/浏览器内，无法在用户真实工作的桌面现场介入（R01、R16）。
- **技术路线**：Tauri 2 + React 19 + TypeScript，Rust 内核（4 个 crate），SQLite 本地优先，LLM 编排 + 确定性规则引擎双轨兜底，macOS/Windows 双端。
- **商业模式**：Freemium 订阅，AI 配额与高级回顾为付费点，核心救援链路免费可用（含离线规则模式）。
- **首版验收**：从启动到「开始做第一件事」≤ 3 步、≤ 10 秒；热键到捕获窗可见 p95 ≤ 120ms；AI 首 token p50 ≤ 1.2s（p95 ≤ 3s，超时即规则兜底）；无 streak、无失败统计、无医疗宣称。
- **合规底线**：敏感个人信息单独同意 + PIA；AI 内容标识；危机内容三层识别 + 强制转介、不做对话安抚；未成年人技术阻断；默认境内模型、数据出境需单独开关。
- **投入估算**：M0 原型 8 周 / 4.5 人月；M1 MVP 商业化 12 周 / 11 人月；M2 增强 16 周 / 10 人月。
- **最大的三个风险**：AI 拆解质量不稳定、合规成本、桌面端留存；对应缓解与回退方案见第六章。
- **本轮交付**：完整方案文档，不写代码；`execution-plan.md` 作为未来可执行的并行拆解（不进入 TASK-03）。

---

## 0. 文档概述

### 0.1 背景与目标

**背景**。全球成人 ADHD 持续型患病率约 2.58%（约 1.4 亿人），症状型约 6.76%（约 3.66 亿人）（R02）；中国成人患病率约 3%，诊断率与认知度显著低于欧美（R03）。中国 ADHD App 市场 2025 年约 8830 万美元、CAGR 19.7%，全球 2025 年 19 亿美元、CAGR 17.5%（R18）。市场增速最快的品类是处方数字疗法，但**「工具型」是当下可进入的现实路径**，「医疗型」是未来天花板——本方案严格落在工具型。

ADHD 的核心困难不是「不知道做什么」，而是**从意图到行动的断桥**（Barkley 执行功能模型，R01）：启动困难、时间盲、工作记忆缺口、决策瘫痪、切换困难、情绪失调与羞耻、能量波动。现有工具多数只解决其中一段。

**核心目标**：

1. 交付一个**桌面常驻、在行动现场介入**的卡点救援工具，覆盖「捕获 → 拆解 → 启动 → 计时 → 诊断解药 → 证据回顾 → 能量规划」完整闭环。
2. 方案精细到**文件级与接口级**，可直接用于立项、招聘、估算与实施。
3. 合规设计前置：敏感信息、AI 标识、危机转介、未成年人、数据出境全部有明确落地路径，不做事后补丁。

**非目标（Out of Scope，与需求报告一致且不扩充）**：

- 任何形式的 ADHD 诊断、筛查量表结论、治疗建议、疗效承诺。
- 真人身体加倍匹配、专注房间、社区与社交。
- 日历双向同步（首版仅手动录入/单向导入）。
- 移动端 App（架构预留，不实现）。
- 青少年模式、家长协同视图。
- 药物提醒与用药管理。
- 医院 HIS / 电子病历对接。

### 0.2 名词解释

| 术语 | 含义 |
|------|------|
| 卡点（Blocker） | 用户明确知道要做但无法推进的状态，分四类：太大 / 太糊 / 太怕 / 没电 |
| 解药（Intervention） | 对应四类卡点的确定性干预动作，规则引擎生成，AI 仅做措辞改写 |
| 下一步（Next Step） | 系统当前只呈现的一个可立即执行的物理动作，含预计时长与结束时间 |
| 会话（Session） | 一次聚焦计时，从「开始」到「完成/提前结束/切换」 |
| 证据账本（Evidence Ledger） | 只追加「做了什么」的事件流，不记录失败、不做连续打卡 |
| 能量档位 | 用户自评 1–5 的当日可用精力，映射为当日有效专注容量（分钟） |
| 规则模式 | 不调用云端 LLM、由确定性规则引擎提供全部智能的降级运行模式 |
| 捕获条 | 全局热键唤出的极简输入浮窗（560×64） |
| 悬浮条 | 常驻桌面的迷你状态条（320×44），显示当前任务与剩余时间 |
| PIA | 个人信息保护影响评估（《个人信息保护法》第 55 条要求） |

### 0.3 关键决策记录（ADR 摘要）

| 编号 | 决策 | 选择 | 放弃项与理由 |
|------|------|------|--------------|
| AD-01 | 桌面框架 | Tauri 2（Rust 内核 + 系统 WebView） | 放弃 Electron：常驻应用对内存/安装包敏感，Electron 空闲 150–300MB、包体 80MB+；Tauri 空闲可压到 130MB 内、包体 ≤18MB |
| AD-02 | 前端 | React 19 + TypeScript + Vite 多入口 + Zustand + Tailwind/Radix | 放弃 Next.js（无需 SSR）；放弃 Redux（多窗口独立 store 更轻）；多入口保证捕获窗只加载最小 JS |
| AD-03 | 数据库 | SQLite（rusqlite bundled）+ WAL + 单写线程 actor | 放弃 sqlx：避免构建期 `DATABASE_URL` 依赖；放弃多连接池：SQLite 单写者，actor 消除 SQLITE_BUSY |
| AD-04 | 敏感字段加密 | 字段级 AES-256-GCM，主密钥存 OS Keychain/Credential Manager | 放弃 SQLCipher 全库加密（MVP 阶段迁移与调试成本高）；列为 M2 可选项 |
| AD-05 | 智能层 | LLM 编排 + 确定性规则引擎双轨，规则永远是兜底与校验者 | 放弃纯 AI：幻觉、断网、成本、合规均不可控；规则引擎保证「最差也有可用输出」 |
| AD-06 | AI 供应商 | Provider 抽象 + 默认境内 OpenAI 兼容端点（通义/豆包/智谱/DeepSeek 国内站任选），本地模型为 M2 选项 | 放弃默认 OpenAI/Anthropic 海外端点：构成个人信息出境，需单独同意与评估；区域开关后置 |
| AD-07 | 窗口模型 | 4 个窗口（main / capture / bar / settings），capture 与 bar 预创建隐藏预热 | 放弃单窗口切换：热键响应需 ≤120ms，冷建窗口必超；放弃每个功能独立窗口：窗口管理成本高 |
| AD-08 | 窗口层级 | macOS 用 NSPanel（non-activating + fullScreenAuxiliary），Windows 用 WS_EX_NOACTIVATE + TopMost | 放弃普通置顶窗口：会抢焦点、打断用户当前输入；全屏应用下不可见 |
| AD-09 | 付费 | 许可证密钥 + 官网收银台（M1 微信/支付宝扫码），Paddle 出海后置 | 放弃 App 内购：桌面直发不受商店抽成，且国内首发无 Mac App Store 必要 |
| AD-10 | 遥测 | 默认关闭，显式 opt-in，仅结构化事件、无自由文本 | 放弃默认开启：敏感业务，默认收集会放大合规与信任风险 |

### 0.4 变更点清单（greenfield：全部为新增）

| 编号 | 模块 | 类型 | 归属 crate | 对应功能 | 对应 PT |
|------|------|------|-----------|----------|---------|
| N01 | 领域契约层（类型/状态机/错误码/JSON Schema） | 新增 | `adhd-domain` | 全模块 | PT-01 |
| N02 | 工程骨架（workspace、tauri.conf、capabilities、图标/构建） | 新增 | 根工程 | 基础设施 | PT-01 |
| N03 | 存储层（SQLite、迁移、加密、仓储、导出/删除） | 新增 | `adhd-store` | 全模块 | PT-02 |
| N04 | 规则引擎（拆解/估时/卡点映射/容量/危机词库/文案模板） | 新增 | `adhd-intelligence::rules` | F2/F5/F6/F7 | PT-03 |
| N05 | AI 编排层（Provider、Prompt、Schema 校验、缓存、预算、降级） | 新增 | `adhd-intelligence::llm` | F2/F5/F6/F7 | PT-03 |
| N06 | 平台适配层（热键/托盘/通知/自启/窗口层级/空闲检测） | 新增 | `adhd-shell::platform` | F1/F4/F8 | PT-04 |
| N07 | 命令层与窗口管理（36 个 Tauri command、事件总线、生命周期） | 新增 | `adhd-shell` | 全模块 | PT-04 |
| N08 | 前端四窗口（main / capture / bar / settings） | 新增 | `src/` | 全模块 | PT-05 |
| N09 | 前端功能模块（捕获/下一步/计时/卡点/回顾/规划/设置） | 新增 | `src/features` | F1–F9 | PT-05 |
| N10 | 设计系统与无障碍基线 | 新增 | `src/components`、`src/styles` | 全模块 | PT-05 |
| N11 | 合规层（同意、AI 标识、危机转介、导出删除、未成年人阻断） | 新增 | 跨层 | F1/F5/F6/F9 | PT-01/03/04/05 |
| N12 | Tauri command 契约文档 | 新增 | `03-code/api-docs.md` | 接口交付 | PT-06 |

> 本仓库无既有代码（见 `phase0-scan.md`），不存在兼容性包袱；风险集中在产品定义与合规，而非技术迁移。

### 0.5 研究依据编号表

> `research-notes.md` 的结论在本方案中统一编号引用，下表为唯一映射。

| 编号 | 结论（简写） | 本方案落点 |
|------|--------------|-----------|
| R01 | 干预应发生在行动现场（point of performance），外部化信息与时间 | 悬浮条、全局捕获、计时器 |
| R02 | 全球成人 ADHD 持续型 2.58% / 症状型 6.76% | 市场与用户规模 |
| R03 | 中国成人 ADHD 约 3%，诊断率低 | 市场策略、非诊断定位 |
| R04 | CBT 对成人 ADHD 核心症状有效（SMD 0.76/0.43），药物+CBT 更优 | 拆解、问题解决、认知重构模块 |
| R05 | CBT 技能含时间管理、任务拆解、问题解决、认知重构 | F2、F5、F6 |
| R06 | Implementation intentions（如果…就…）提升意图到行动转化 | 卡点解药文案、启动仪式 |
| R07 | 时间知觉差异是最一致发现；具象时间（精确数字、收缩倒计时）有效 | 计时器设计、结束时间显示 |
| R08 | 选择过多降低选择率；ADHD 工作记忆更弱 → 减少选项 | 单一下一步、卡点四选一、规划 ≤3 项 |
| R09 | 身体加倍有效但应可选而非强制 | 明确不做真人加倍；M2 阶段可选「陪跑音景」 |
| R10 | 通用短信提醒无效，提醒需个性化 + 用户自选时机 | 无推送轰炸；通知仅会话结束/用户自选 |
| R11 | 对低自尊人群空洞积极自我陈述可能适得其反 | 自我关怀模块的约束来源 |
| R12 | 自我关怀与价值观锚定更可靠 | F6 证据回顾、低能量日路径 |
| R13 | 第三人称自我对话有助情绪调节 | F6「如果是朋友」提示 |
| R14 | 游戏化对 ADHD 双刃剑，组间差异不显著 | 不做积分/徽章/streak |
| R15 | 含提醒与人际接触、不含游戏化的试验流失率更低 | 留存设计、M1 阶段验收指标 |
| R16 | 竞品地图（Goblin/Tiimo/Structured/Llama Life/Focusmate 等） | 第一章差异化 |
| R17 | 合规要求（PIPL 第 28/55 条、生成式 AI 标识、危机转介、未成年人、出境） | 第四章 |
| R18 | 市场规模与增速 | 立项依据 |

---

## 一、产品定义与差异化（对应交付要求 A）

### 1.1 一句话定位

**一个常驻桌面的「卡点救援」工具：在你卡住的那一秒，把下一步小到你能立刻开始，并陪你做完，再把「你做到了」存成证据。**

价值公式：`卡点救援 = 零摩擦捕获 × 单一下一步 × 具象时间 × 非评判反馈 × 能量自适应`

### 1.2 用户画像与三类典型场景

用户范围：泛神经多样性人群——确诊者、疑似未确诊者、有 ADHD 特质或共病（焦虑/抑郁）者。共同特征：**意图与行动之间存在断桥，且伴随长期羞耻感**。不做年龄分型、不做家长端。

#### 人物 A：职场人「林澈」，29 岁，上海，互联网产品经理

- 确诊 ADHD 两年，服药，但下午 3 点后状态崩塌；工位 Windows 笔记本 + 公司 Mac。
- 典型场景：14:05 要交周报。打开文档 40 分钟，写了又删，反复切到微信。知道「该写」，但每次坐下就逃。
- 产品路径：`⌥⇧Space` 捕获「写周报」→ AI 返回「打开周报文档，在标题下写 3 个本周关键词（2 分钟）」→ 开始 10 分钟计时，显示「14:27 结束」→ 5 分钟后点「我卡住了」选「太怕」→ 解药「先写糟糕版本，不许改」→ 完成后证据账本记一条「写了周报初稿」。
- 关键诉求：**不要先规划，先让我动起来**；会议多，任务必须能塞进 10–25 分钟碎片。

#### 人物 B：学生「陈一」，21 岁，大三，毕业论文开题拖延 3 周

- 未确诊但典型特质（自述「大概率是」），Windows 轻薄本，宿舍/图书馆切换。
- 典型场景：一想到论文就焦虑，打开文档就关；不知道第一步是什么，越拖越怕。
- 产品路径：捕获「论文开题」→ 选「太糊」→ 系统只问一个问题：「开题报告第一步要交什么？先确认模板与格式」→ 拆成 8–12 步 → 下一步「下载学校模板，只读标题与章节（5 分钟）」→ 计时 15 分钟 → 低能量日只做 1 件小事。
- 关键诉求：**把模糊变成具体**；长时间线任务需要「今天只推进一步」的许可。

#### 人物 C：自由职业者「阿岚」，34 岁，居家插画师，项目切换困难

- 同时 3 个项目，能量波动大；周一自评能量 2/5，但待办有 12 条。
- 典型场景：排满日程 → 一件事没做完 → 愧疚 → 全天放弃。
- 产品路径：2 分钟晨间对齐，能量 2 → 容量 90 分钟 → 只选 1 件「必须」+1 件「想做」+1 件「很小」→ 悬浮条常驻显示当前项目剩余 → 切换项目时提示「当前还在 A，先收尾还是直接切换？」→ 日终收尾：完成 2 件，自动把其余顺延，不显示「未完成」。
- 关键诉求：**低能量日是合法输入，不是失败的高能量日**。

### 1.3 竞品差异化对照

| 维度 | **本产品** | Goblin Tools | Tiimo | Structured | Llama Life | Focusmate |
|------|-----------|--------------|-------|------------|------------|-----------|
| 核心入口 | 全局热键，任意应用内 | 网页输入框 | 打开 App 看时间轴 | 打开 App 看时间轴 | 打开网页/App | 预约视频房间 |
| 桌面常驻层 | 悬浮条 + 捕获条 | 无 | 小组件（移动端） | 无 | 无 | 无 |
| 卡点承接 | 四类卡点 → 四类解药 | 无 | 无 | 无（Replan 偏重排） | 无 | 有人陪，但需预约 |
| 从卡点到启动闭环 | 捕获→拆解→启动→计时→诊断→回顾 | 仅拆解 | 规划+计时，缺诊断 | 规划+计时，缺诊断 | 计时，缺拆解与诊断 | 仅陪伴 |
| 时间可视化 | 收缩环 + 精确结束时间 + 悬浮条 | 无 | 强（时间轴） | 强（时间轴） | 强（每任务倒计时） | 弱 |
| 非评判设计 | 无 streak/无积分/无失败统计 | 中性 | 较轻 | 较轻 | 中性 | 社交压力 |
| 低能量日 | 显式容量模型 + 只做一件小事 | 无 | 无 | 无 | 无 | 无 |
| AI 可编辑/可重生成 | 强制可编辑 + 三档粒度 + 规则兜底 | 可调辣度 | 可编辑 | 无 AI | 无 | 无 |
| 价格 | Freemium（核心链路免费） | 免费/$3.99 月 | 免费/约 $54 年 | 免费/$6.99 月 | $6 月 | 免费 3 次/周，$12 月 |

**核心价值主张：为什么「卡点救援」是空位**

1. **时间位置空位**：竞品集中在「行动之前」（规划）或「行动之中」（计时/陪伴），但用户真正求助的时刻是**行动卡住的那一秒**。现有产品没有一个把「我卡住了」当作一等入口（R16）。
2. **空间位置空位**：ADHD 用户实际工作发生在 IDE、Office、浏览器、设计软件里；移动 App 与浏览器扩展都无法覆盖桌面全局。桌面常驻层是未被占领的阵地（R01）。
3. **设计哲学空位**：streak/积分仍是主流；研究显示游戏化对 ADHD 用户是双刃剑（R14），含提醒与人际接触、不含游戏化的方案流失率更低（R15）。「不惩罚」不是文案技巧，是产品结构——本产品**从数据模型上就不存失败统计**。
4. **能力组合空位**：Goblin Tools 有拆解无执行，Llama Life 有计时无拆解，Tiimo 有规划无救援。本产品把四段拼成闭环，且用规则引擎保证「最差也能用」。

### 1.4 产品边界与宣称纪律

| 允许说 | 禁止说 |
|--------|--------|
| 「帮助你开始做想做的事」 | 「治疗/改善/缓解 ADHD 症状」 |
| 「自我管理辅助工具」 | 「诊断」「筛查」「评估你的 ADHD 程度」 |
| 「基于执行功能研究的设计」 | 「临床验证」「疗效」「康复」 |
| 「卡住时给你一个更小的下一步」 | 「治愈拖延症」 |

- 全产品文案进入**文案门禁词表**（`治疗|诊断|疗效|治愈|康复|症状改善|临床有效`），CI 中对 `src/i18n` 与营销文案做静态扫描，命中即阻断构建。
- 首次启动与「关于」页固定呈现：`本产品是效率与自我管理辅助工具，不提供医疗诊断或治疗建议。如有需要请咨询专业医生。`

### 1.5 设计原则（硬约束，直接约束实现）

| 原则 | 实现约束 | 依据 |
|------|----------|------|
| 单一下一步 | 主视图只渲染 1 个任务卡；其他任务折叠为「还有 N 件」入口 | R08 |
| 捕获优先，分类后置 | 捕获默认零字段（只有文本框），解析结果一键接受/忽略 | R01、R08 |
| 不羞辱 | 无 streak、无失败计数、无积分；数据结构不存「未完成」为负向事件 | R11、R14、R15 |
| 提醒在行动发生处 | 仅悬浮条/托盘，不用系统弹窗打断；通知默认关闭，用户自选 | R01、R10 |
| 时间具象 | 永远显示「几点结束」+ 收缩环；禁止「稍后」「一会儿」 | R07 |
| 低启动成本 | 首启 3 步内产出第一条可用结果，不做配置向导长流程 | R01 |
| 能量是合法输入 | 规划容量由能量档位计算；低能量日只做一件小事 | R12 |
| AI 是起草者 | 所有 AI 输出可编辑、可重生成、带「AI 生成」标识；规则兜底 | R05、R11 |

---

## 二、功能模块设计（对应交付要求 B）

> 阅读方式：每个模块给出 ① 用户故事 ② 交互流程（正常 / 卡住 / 失败降级三条路径）③ 字段级输入输出契约 ④ 状态机 ⑤ 边界与异常 ⑥ 研究依据。所有契约中的 Rust 结构与 `adhd-domain` crate 一一对应，见 3.3.1。

### 2.1 F1 · 全局捕获与乱念收纳

**用户故事**

- 作为林澈，我在任何应用里按一次热键，就能把脑子里冒出来的半句话扔进去，不打断当前工作。
- 作为阿岚，我在捕捉到 8 条乱念后，能一键把它们收进「待处理箱」，不被迫立刻分类。

**交互流程**

1. 用户按全局热键 `⌥⇧Space`（macOS）/ `Ctrl+Alt+Space`（Windows，可在设置中改键）。
2. 若 capture 窗口已预热（默认是），≤120ms 内在鼠标所在屏幕顶部中央显示捕获条（560×64，不抢焦点：不激活当前应用）。
3. 用户输入一句话（≥2 字可提交；≤500 字上限），`Enter` 提交，`Esc` 关闭且内容保留在草稿。
4. 提交后捕获条原地进入 `Parsing`：显示「正在整理…」，同时**立即**在本地落一条 `Captured` 任务（先落库再解析，杜绝丢失——工作记忆缺口场景）。
5. 解析结果返回：一行标题 + 「预计 5 分钟」+ 按钮 `[开始] [拆细一点] [先放着]`；四项操作均可用方向键/数字键完成。
6. `开始` → 直接进入 2.3 下一步视图并启动计时（一步到行动）；`拆细一点` → 进入 F2 拆解面板；`先放着` → 关闭浮窗，任务留在待处理箱，悬浮条计数 +1，无红点、无催促。
7. 语音输入（F1 可选功能，P1 优先级）：按住热键说话，本地 Whisper.cpp 转写（默认），转写结果进入同一输入框，仍可编辑后提交。

**卡住路径**：解析超时（>3s）→ 显示本地规则结果，底部小字「网络慢，先用简化版」，可用「重新整理」异步重试；用户无输入直接 Esc → 草稿自动保存，下次热键唤起恢复。

**失败降级路径**：AI 不可用 → 规则引擎拆解（动词识别 + 模板：动作词 + 宾语 + 5 分钟包裹），必然返回可执行结果；本地写库失败 → 捕获条保留文本并在关闭前写崩溃恢复草稿（`~/.local/share/adhd-assistant/draft.json`），下次启动恢复。

**输入/输出契约**

```rust
// adhd-domain::capture
struct CaptureRequest {
    text: String,            // 1..=500 chars
    source: CaptureSource,   // Hotkey | Voice | Manual | Import
    locale: String,          // "zh-CN"
}

struct CaptureResult {
    task_id: TaskId,
    parsed: ParsedTask,      // 见 2.2
    mode: InferenceMode,     // Ai | Rule | Cached
    latency_ms: u32,
}

enum InferenceMode { Ai, Rule, Cached }

struct DraftStore { task_slug: String, text: String, updated_at: DateTime<Utc> } // 崩溃恢复
```

**状态机（捕获窗）**

```mermaid
stateDiagram-v2
    Closed --> Open: hotkey
    Open --> Submitting: Enter (len>=2)
    Submitting --> Parsing: 落库成功
    Parsing --> ResultReady: AI/规则返回 <=3s
    Parsing --> RuleFallback: AI 超时/失败
    ResultReady --> Closed: Esc / 失焦 5s
    RuleFallback --> ResultReady: 重试成功
    ResultReady --> Closed: 开始 / 拆细 / 先放着
    Submitting --> Open: 落库失败(保留文本)
```

**边界与异常**

| 情况 | 处理 |
|------|------|
| 空输入/纯空白 | `Enter` 无效，不提交 |
| 超长文本 >500 字 | 截断提示「先记重点，剩下的可以再捕」，不丢原文（存 notes） |
| 1 秒内重复热键 | 幂等：窗口已开则聚焦输入框，不重复开窗 |
| 全局热键被系统占用 | 设置页给出冲突检测与 3 个备选组合键，首启默认检测一次 |
| 输入法组合态 | macOS 使用 NSPanel 非激活属性 + `overlay` 层，确保中文候选栏不被遮挡；Windows 用 `WS_EX_NOACTIVATE` 并显式 `SetForegroundWindow` 到输入框 |
| 捕获期间全屏应用中 | macOS `fullScreenAuxiliary` 集合可见；Windows 全屏独占（DirectX 独占）下回退为托盘气泡 + 声音提示「已捕获」 |

**研究依据**：R01（现场干预）、R08（零分类降低决策负荷）、R07（不打断但可见）。设计需求见 `research-notes.md` §3 第 2–3 条。

---

### 2.2 F2 · AI 拆解引擎

**用户故事**

- 作为陈一，我输入「论文开题」，希望能先给我 3 个能立刻动的小步，而不是 20 条要我做一周的清单。
- 作为林澈，AI 给的步骤我可以随手改一个字再接受，不需要重新生成整份。

**设计要点（三档粒度 + 结构化输出）**

| 档位 | 步数 | 适配场景 | 何时默认 |
|------|------|----------|----------|
| L1 急救 | 1–3 步 | 启动困难、时间碎片 | 捕获默认返回 |
| L2 常规 | 4–6 步 | 单个 1–2 小时任务 | 用户点「拆细一点」 |
| L3 项目 | 8–12 步 | 跨多日的模糊任务 | 从 L2 再点「再拆一层」 |

- 每一步必须是**可观察的物理/沟通动作**（打开、写下、复制、发送、读前两页），禁止生成「思考一下」「规划一下」这类不可验证步骤。
- 每步带 `done_when`（完成判据）与 `est_min`（1/2/5/10/15/25/45/60 分档，由规则引擎归一）。
- 拆解最长 12 步；超出则返回「先做第一层」并建议建项目。

**交互流程**

1. 用户提交捕获 → 本地先落 `Captured` → 并行发起 L1 请求（带本地上下文：最近完成 5 条、当前能量档、时间段）。
2. 流式返回（SSE 风格事件，Tauri event `breakdown://chunk`）：先出 `next_step` 再出 `steps`，用户可立即「开始」而无需等全部生成。
3. 展示层：每步一行，可点击改文案、改时长、上移/下移、删除、加一步；改动即写入 `Task`。
4. 「重新生成」按钮：携带「用户修改差异」作为偏好提示（user_edit_hint），并递增 `regen_count`；3 次后降级为规则 + 模板组合。
5. 全部确认后任务状态 `Ready`，首步成为「下一步」。

**卡住路径**：输入过于模糊（如「那个东西」）→ 返回 `needs_clarify`，只问**一个**二选一问题（不追问链）；用户答后重生成。低置信度（`confidence < 0.5`）→ 首屏提示「先按这个试试，随时可改」。

**失败降级路径**：AI 超时 3s → 规则拆解（动词库 → 模板）先返回，AI 结果到达后以「有更细的版本」提示替换（不自动覆盖用户已编辑内容）；AI 返回非法 JSON → 校验失败重试 1 次（temperature 降 0.2 + 精简 schema）→ 二次失败走规则；用户拒绝联网 → 全部走规则（`InferenceMode::Rule`），界面显示「简化模式」，无贬义。

**输入/输出契约（JSON Schema，v1）**

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "BreakdownV1",
  "type": "object",
  "required": ["granularity", "confidence", "next_step", "steps"],
  "additionalProperties": false,
  "properties": {
    "granularity": {"enum": ["L1", "L2", "L3"]},
    "confidence": {"type": "number", "minimum": 0, "maximum": 1},
    "needs_clarify": {
      "type": ["object", "null"],
      "properties": {
        "question": {"type": "string", "maxLength": 60},
        "options": {"type": "array", "items": {"type": "string", "maxLength": 40}, "minItems": 2, "maxItems": 2}
      },
      "required": ["question", "options"]
    },
    "next_step": {"$ref": "#/$defs/step"},
    "steps": {"type": "array", "items": {"$ref": "#/$defs/step"}, "minItems": 1, "maxItems": 12},
    "warnings": {"type": "array", "items": {"type": "string", "maxLength": 80}, "maxItems": 3}
  },
  "$defs": {
    "step": {
      "type": "object",
      "required": ["action", "est_min", "done_when"],
      "additionalProperties": false,
      "properties": {
        "action": {"type": "string", "minLength": 2, "maxLength": 60},
        "est_min": {"enum": [1, 2, 5, 10, 15, 25, 45, 60]},
        "done_when": {"type": "string", "maxLength": 80},
        "kind": {"enum": ["physical", "think", "communicate", "switch"]},
        "hint": {"type": ["string", "null"], "maxLength": 120}
      }
    }
  }
}
```

```rust
// adhd-domain::breakdown
enum Granularity { L1, L2, L3 }
struct ParsedTask { task_id: TaskId, title: String, next_step: Step, granularity: Granularity, confidence: f32, warnings: Vec<String>, clarify: Option<Clarify> }
```

**状态机（拆解面板）**

`Idle → Requesting(stream) → Preview → {Editing* → Confirmed → Ready} | {Regenerating → Preview} | {RuleFallback → Preview}`；`Requesting` 期间 `Esc` 可取消，已收到部分保留。

**边界与异常**

| 情况 | 处理 |
|------|------|
| AI 输出含医疗建议（「你应该去吃药」） | 后置过滤器：医疗/用药/诊断类句式命中即整段替换为规则版本，并记录 `safety_filter` 事件（脱敏） |
| 步骤含不可执行抽象动词 | 校验器要求 `action` 含具体对象；否定则重试一次，仍失败则追加一个规则生成的首步 |
| 用户连续 3 次「重新生成」 | 停用 AI 重试，改用规则组合，避免无底洞等待与 token 浪费 |
| 输入含危机表达 | 见 4.4 危机拦截，不走正常拆解 |
| 超长输入 | 同样 500 字上限；否则拒绝并提示拆分 |

**研究依据**：R04/R05（任务拆解为 CBT 有效技能）、R08（三档粒度即「减少选项」的按需呈现）、R11（AI 是起草者）。成本与缓存设计见 3.5.4。

---

### 2.3 F3 · 下一步视图与启动

**用户故事**

- 作为林澈，我打开主窗口时只想看到一件事和一个按钮，不想看到 12 条待办。
- 作为陈一，我能 1 次点击就从「看到任务」变成「正在计时」。

**交互流程**

1. 主窗口默认进入 `NextStep` 视图：一张大卡片——任务标题、首步动作、`预计 10 分钟 · 预计 14:32 完成`、主按钮 `开始`、次按钮 `我卡住了`、文字链接 `换一件 / 看今天`。
2. 3 秒后若用户未操作，页面不闪烁、不催促，仅悬浮条同步显示同一任务。
3. 点 `开始` → 进入 `Starting`（3 秒可取消倒计时，显示「3…2…1」）→ `Running` 会话；计时器接管主视图（见 2.4），主窗口可最小化，悬浮条承担常驻显示。
4. 任务完成后自动推进到下一件（若有今日计划），若无则显示「今天的重点做完了」并给出 3 个非强制选项：`再来一件小事` / `留在今天` / `结束今天`。
5. `换一件` → 打开「今天」列表，只列 ≤3 个重点任务（来自 F7 规划），其余折叠在「全部」。

**卡住路径**：用户点 `我卡住了` → 直接进入 F5 四选一诊断（不要求先说明原因）；诊断后解药卡片同样只有 1 个主按钮 `按这个开始`。

**失败降级路径**：今日无规划 → 从待处理箱取最早捕获的一条自动成为下一步（不要求用户做规划）；无任何任务 → 显示「想到什么就按 ⌥⇧Space 扔进来」，附一次性 3 秒动效演示。

**输入/输出契约**

```rust
struct NextStepView {
    task: Task,                 // 单任务
    step: Step,
    start_at: Option<DateTime<Utc>>, // 预计结束时间 = now + est_min
    alternatives: u16,          // 「还有 N 件」计数，不列出
}
// command
start_session(task_id: TaskId, step_index: u16) -> Session
```

**状态机（全局任务状态）**

```mermaid
stateDiagram-v2
    [*] --> Captured
    Captured --> Ready: 解析/拆解完成
    Captured --> Archived: 用户丢弃
    Ready --> Scheduled: 进入今日计划
    Scheduled --> Ready: 被移出计划(不视为失败)
    Ready --> Active: start_session
    Active --> Ready: 提前结束(保留已完成累计)
    Active --> Done: 完成
    Done --> Archived: 30天后归档
    Ready --> Done: 直接标记完成(不计失败路径)
```

> 关键：**不存在 `Failed` 状态**。提前结束统一记为 `Ready` + `actual_min` 累加 + `ended_reason`（`user_stop`/`switch`/`time_up`），这是「不羞辱」的结构性保证（R11、R15）。

**边界与异常**

| 情况 | 处理 |
|------|------|
| 同一任务重复点开始 | 幂等，返回已存在会话 |
| 已有一个 Active 会话时启动新任务 | 弹轻量确认「当前还在 A，收尾还是切换？」（两按钮），选择后写 `ended_reason` |
| 任务无 `next_step`（规则拆解失败） | 自动生成兜底步「打开这个任务相关文件/页面，读 2 分钟」（规则模板） |
| 主窗口关闭 | 应用不退出（托盘常驻），会话继续，悬浮条显示 |

**研究依据**：R08（单一下一步）、R06（启动仪式 = implementation intention 的简化形式）、R01（行动现场）。

---

### 2.4 F4 · 时间可视化计时器

**用户故事**

- 作为阿岚，我看到的不是一个抽象进度条，而是「15:42 结束」和一个正在收缩的环。
- 作为林澈，倒计时只剩 2 分钟时，我能知道「该收尾了」，而不是被突然打断。

**设计规格**

| 元素 | 规格 |
|------|------|
| 收缩环 | 直径 160px（主窗）/ 14px（悬浮条），从满环线性收缩；每秒 1 帧，不追求 60fps（省电） |
| 结束时间 | `HH:MM 结束`，始终使用**绝对时间**，禁用「还有 10 分钟」作为唯一信息 |
| 剩余数字 | 大字 `08:32`，≥60 分钟显示 `1:05` 格式 |
| 墙钟拉伸提示 | 会话第 1 分钟与每 5 分钟各一次微提示（文字 + 无声音）：「已经过了 X 分钟」，用于对抗时间盲（R07） |
| 结束前 2 分钟 | 环变琥珀色 + 副文案「准备收尾：把光标停在能停的地方」 |
| 结束 | 不弹窗：环收满 → 主窗显示「到 15:00 了。要停、要续 5 分钟、还是换个任务？」（三按钮，默认高亮「停」） |
| 超时 | `Overtime` 状态：数字变为 `+02:15` 灰蓝色，不红色告警（避免情绪惩罚） |
| 切换提示 | 悬浮条与主窗同时出现一行「要不要先记一句：做到哪了？」，提供 1 行「进展快记」输入（可跳过） |

**交互流程**

1. `开始` → `Starting` 3 秒倒计时（`Esc` 取消）→ `Running`。
2. `Running` 中：`暂停`（累计 actual_min，暂停超 5 分钟自动提示「还在吗？」三次后保留状态不强退）、`完成`（弹 1 题「做到了什么程度？」三档：都完成/部分/只是停在这里 —— 三档均记入证据账本，不等价于成败）。
3. 到点 → `Overtime` 询问三选一；选「续 5 分钟」→ 新一段 session 链接到同一 parent（`--continue` 语义），不视为两次失败。
4. `提前结束` → `ended_reason=user_stop`，记 actual_min，不追问原因。

**卡住路径**：用户在 Running 中完全停滞（无键盘/鼠标活动 8 分钟且窗口前台）→ 悬浮条轻提示「要不要点一下『我卡住了』？」，不自动弹诊断（尊重沉浸，R09）。

**失败降级路径**：系统休眠/睡眠唤醒 → 计时器按**墙钟时间**校正（不依赖 tick 计数），若已超时则直接进 `Overtime` 询问；应用崩溃重启 → 从 SQLite 的 `session.started_at` 恢复，显示「计时在重启前还在跑」+ 继续/结束两选。

**输入/输出契约**

```rust
struct Session {
    id: SessionId, task_id: TaskId, step_index: u16,
    planned_min: u16, started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>, actual_min: u16,
    state: SessionState, ended_reason: Option<EndReason>,
    continue_of: Option<SessionId>,
}
enum SessionState { Starting, Running, Paused, Overtime, Finished }
enum EndReason { Completed, UserStop, Switch, TimeUp }
```

**状态机**

```mermaid
stateDiagram-v2
    [*] --> Starting
    Starting --> Running: 3s 未取消
    Starting --> [*]: Esc
    Running --> Paused: pause
    Paused --> Running: resume
    Running --> Overtime: now >= ended_at
    Overtime --> Finished: 停
    Overtime --> Running: 续 5 分钟(continue_of)
    Running --> Finished: 完成/提前结束/切换
```

**边界与异常**

| 情况 | 处理 |
|------|------|
| 系统时间被手动修改 | 以单调时钟（`Instant`）为基准做校正，墙钟仅用于展示 |
| 跨午夜会话 | 结束时间显示跨日标记（`+1d`），账本按 started_at 归属当日 |
| 多屏切换 | 悬浮条跟随「有前台窗口的屏幕」，主窗不强制移动 |
| 休眠 30 分钟以上 | 唤醒后判定超时，不自动完成，进 `Overtime` |
| 用户连续 20 分钟在 Overtime 不选择 | 不催促；悬浮条保持「已超时 X 分钟」，状态持久化 |

**研究依据**：R07（时间知觉/具象时间）、R01（外部化时间）、R11（超时不惩罚、不用红色）。

---

### 2.5 F5 · 卡点诊断与解药

**用户故事**

- 作为陈一，我卡住时最怕被问「为什么卡住」，我只想选一个按钮就能得到下一步。
- 作为林澈，我选「太怕」时，希望得到的是「先写糟糕版本」这种能立刻做的动作，而不是「加油你可以的」。

**四类卡点 → 四类干预（核心映射表）**

| 卡点 | 用户可见标签（不评判） | 识别信号（规则） | 解药（确定性动作） | 时长配置 | 依据 |
|------|------------------------|----------------|-------------------|----------|------|
| 太大 | 「它太大了」 | 预估 >25 分钟 / 步骤 >5 / 任务含多个动词 | 从现在这一步再拆：只做「前 2 分钟版本」；主按钮 `只做 2 分钟` | 120s | R04、R07 |
| 太糊 | 「不知道自己该做什么」 | 任务无 `done_when` / 标题含「整理/研究/准备/搞定」等虚词 | 只问 1 个二选一澄清问题或给出「完成判据」候选；主按钮 `定一个完成的样子` | 60s 内 | R08 |
| 太怕 | 「我怕做不好」 | 任务含「提交/发送/汇报/面试/交稿」等高风险动作 / 用户自选 | 降低失败成本：`写糟糕版本`、`只写开头 3 句`、`先发给 1 个信任的人看`；附第三人称自问提示（可选） | 300s | R11、R13 |
| 没电 | 「我一点力气都没有」 | 当日能量 ≤2 / 睡眠<6h（若用户授权）/ 连续 2 次提前结束 | 2 分钟版本 + `允许今天只做这一件`；提供「先恢复 10 分钟」路径（不计入任务） | 120s | R12、R15 |

**交互流程**

1. 主窗/悬浮条点 `我卡住了` → 浮层出现 4 个大按钮（单行 2×2，超大热区，键盘 1–4），无第 5 个「其他」选项（减少选择，R08）。
2. 选择后 300ms 内出解药卡：一句为什么要这样做（≤20 字）+ 一个主按钮 `按这个开始` + 次按钮 `换一个解药`。
3. `按这个开始` → 直接启动一个短会话（时长按上表），任务与其关联。
4. 解药执行完若仍卡住 → 允许再选一次卡点，最多 3 轮；3 轮后展示「可能需要先休息」+ 休息路径（不判定用户失败）。

**卡住路径**：用户不选任何按钮直接关闭 → 记录 `blocker_dismissed`（仅本地、不用于任何负向统计），悬浮条不变。

**失败降级路径**：AI 改写不可用 → 解药文案使用内置模板（每类卡点 3 套文案，语气风格按设置选 1 套）；云端关闭时行为一致（解药本身 100% 规则生成，AI 只负责措辞可选改写）。

**输入/输出契约**

```rust
enum BlockerType { TooBig, TooVague, TooAfraid, NoEnergy }
struct BlockerEvent { id, task_id, blocker: BlockerType, detected_by: DetectSource, at: DateTime<Utc>, resolved: bool }
enum DetectSource { UserSelected, RuleInferred }
struct Intervention {
    blocker: BlockerType,
    action: String,        // 主按钮动作描述 <=20 字
    rationale: String,     // <=40 字
    est_min: u16,
    session_template: Option<u16>, // 触发的短会话时长(秒)
    alternatives: Vec<InterventionAlt>, // 最多 2 个
}
```

**状态机**：`Hidden → Choosing(4选1) → InterventionShown → Acting(短会话) → Resolved | Rechoose(≤3) → RestFallback`。

**边界与异常**

| 情况 | 处理 |
|------|------|
| 规则误判（用户选了和推断不同的卡点） | 以用户选择为准，记录 `detect_source=RuleInferred` 与最终选择用于后续阈值校准（仅本地） |
| 连续多次「没电」 | 浮现「要不要今天改成低电量模式」，切换后 F7 容量自动下调，不追问原因 |
| 解药文案含医疗暗示 | 文案模板由规则维护并纳入文案扫描，AI 改写也走后置过滤器 |
| 用户在诊断中选择但任务已完成 | 幂等：若 task 已 Done，提示「这件已经完成了」并返回流 |

**研究依据**：R04/R05（问题解决训练与认知重构）、R06（「如果卡住，就做 2 分钟」的 implementation intention）、R11/R13（避免空洞积极暗示，提供第三人称与降低失败成本）、R15（低能量路径不惩罚）。

---

### 2.6 F6 · 自我关怀与证据回顾（替代「积极暗示导师」）

**用户故事**

- 作为阿岚，一天结束时我不想看到「完成 2/12」这种分数；我想看到「你今天实际做了什么」。
- 作为陈一，我很怕连续 3 天没进展时被系统「提醒」，我希望系统说的是「这三天你在别的事上花了力气」。

**核心设计：只记「做了什么」，不记「没做什么」**

| 数据结构层 | 规则 |
|------------|------|
| 证据账本 | 只追加正向事件：`session_completed`、`partial_progress`、`stopped_here`、`captured_thought`、`self_care_action`。不存在 `missed` / `failed` / `streak_broken` |
| 统计呈现 | 只显示「本周完成 7 次」「本周开始过 12 次」；**永不显示** 完成率、连续天数、0/12 |
| 顺延 | 未完成计划任务自动移到「今天未做完的」区域以外的「明天再说」箱，无红标 |

**交互流程**

1. 主窗口「账本」页：默认「最近 7 天」时间流，每条 = 一张小卡（做了什么 + 什么时候 + 关联任务），可点「这是小事吗？」折叠。
2. 日终收尾（21:00 或用户设定时间，可关）：出现 3 行卡片——「今天做了 N 件」「其中最小的一件是…」「明天想留一件什么」，最后一题为可跳过。
3. 「自我关怀话术」生成：仅在用户主动点「说点有用的」时出现，且**按固定结构生成**（见下），不允许自由发挥。
4. 低能量日路径：能量 ≤2 时账本顶部显示「今天能记一条就够」，完成任意一件即触发「今天已经够了」提示。

**自我关怀话术生成约束（硬约束，进 Prompt 与后置校验）**

| 允许结构 | 禁止 |
|----------|------|
| 事实（「你今天打开了那个文档，虽然只写了三行」） | 空洞赞美（「你超棒」「你一定行」） |
| 共同人性（「很多人对这个任务都会这样」） | 承诺结果（「明天你肯定能写完」） |
| 不可能更糟的收尾（「这已经比昨天多做了一点」） | 比较（「别人都能做到」） |
| 一个可选下一步（「要不要只做 2 分钟」） | 医疗/诊断判断 |
| 第三人称选项（「如果朋友遇到这个，你会说什么？」） | 命令式（「你必须」「你应该」） |

校验器：输出必须命中 4 条结构中的 ≥3 条，且不得含「棒/厉害/加油/一定/必须/你应该」；否则回退到规则模板。

**输入/输出契约**

```rust
enum EvidenceKind { SessionCompleted, PartialProgress, StoppedHere, CapturedThought, SelfCareAction }
struct EvidenceEvent { id, kind: EvidenceKind, task_id: Option<TaskId>, minutes: Option<u16>, note: Option<String>, at: DateTime<Utc> }
struct DayReview { date: Date, evidence: Vec<EvidenceEvent>, kind_count: u16, smallest: Option<EvidenceEvent>, prompt_next: Option<String> }
struct CompassionUtterance { structure_tags: Vec<CompassionTag>, text: String, mode: InferenceMode }
```

**状态机（账本）**：`Empty → HasEvidence → DayClosed(可 reopen) → Archived`。无「失败日」状态。

**边界与异常**

| 情况 | 处理 |
|------|------|
| 全天无任何事件 | 显示「今天没有记录。休息也是可以的一天。」不显示「你没做任何事」 |
| 用户在完成对话框选「只是停在这里」 | 记 `StoppedHere` + actual_min，同样计入账本 |
| 用户删除某条证据 | 允许删除单条（隐私权），不可恢复但可随时新增 |
| AI 关闭 | 全部文案用规则模板（每结构标签 2–3 句） |
| 用户情绪表达过强 | 若命中危机判定 → 转 4.4，不在此模块对话 |

**研究依据**：R11（空洞积极陈述的反效果）、R12（自我关怀与价值观锚定）、R13（第三人称）、R15（不惩罚不流失）。

---

### 2.7 F7 · 能量自适应每日规划

**用户故事**

- 作为阿岚，早上 2 分钟告诉我「今天最多做 90 分钟正事」，而不是让我把 12 件都排进去。
- 作为林澈，我下午能量掉到 1 时，系统不催我补完上午没做的，而是给我「一件小事」。

**能量档位 → 容量模型（规则，非 AI）**

| 档位 | 标签 | 有效专注容量 | 最多重点任务 | 规划默认 |
|------|------|--------------|--------------|----------|
| 1 | 「今天很低」 | 45 分钟 | 1（一件小事） | 只选 1 件 ≤5 分钟任务 |
| 2 | 「勉强能动」 | 90 分钟 | 2 | 1 必须 + 1 很小 |
| 3 | 「一般」 | 150 分钟 | 3 | 1 必须 + 1 想做 + 1 很小 |
| 4 | 「不错」 | 210 分钟 | 4 | 2 必须 + 1 想做 + 1 很小 |
| 5 | 「很能打」 | 270 分钟 | 5 | 正常分配，不鼓励超载 |

- 容量只做**预算提示**，不做硬拦截：排进去总时长超过容量 +20% 时提示「今天可能装不下，要不要留一件到明天？」，用户可坚持（不阻止）。
- 2 分钟轻规划流程（≤4 步）：① 选能量 ② 从待处理箱/昨日未做完里挑出「必须」 ③ 系统建议「想做 / 很小」各一 ④ 确认。不做项目分类、不做时间块拖拽。
- 日终收尾：把所有未开始的任务自动移入翌日候选（不标红、不累计「拖延天数」）。

**交互流程**

1. 首次打开（当日未规划）→ 直接进入能量选择（5 个大按钮，一句话说明「没有正确答案」）。
2. 选择后进入候选列表：默认按「最久未动 / 与昨日相关 / 预估短」排序，可用一屏完成挑选（只露 5–7 条，超出折叠）。
3. 确认后展示「今天：3 件 · 约 150 分钟 · 预计 22:00 前可完成」+ `开始第一件`。
4. 中午/下午能量再评：悬浮条提供「能量变了？」入口，重新评估会触发重新计算容量并给出「把 X 留到明天」建议（可拒绝）。
5. 用户跳过规划直接捕获 → 允许，系统在捕获后自动把该任务加入「今天」的候选，不强制回到规划页。

**卡住路径**：用户不想选能量 → 默认按昨日档位（首日默认 3），显示「先按一般来，随时可改」。用户选 5 档但实际只有 30 分钟 → 无冲突，容量只是上限。

**失败降级路径**：无待处理任务 → 提供 3 个空白卡片「把一件事写进来」；数据加载失败 → 显示缓存快照 + 「重试」。

**输入/输出契约**

```rust
enum EnergyLevel { E1=1, E2=2, E3=3, E4=4, E5=5 }
struct DayPlan { date: Date, energy: EnergyLevel, capacity_min: u16, items: Vec<PlanItem>, done_count: u16 }
struct PlanItem { task_id: TaskId, bucket: Bucket /*Must|Want|Tiny*/, planned_min: u16, moved_from: Option<Date> }
```

**状态机**：`Unplanned → EnergySelected → Picked → Planned → {Replanned(能量变化) | Closed}`。

**边界与异常**

| 情况 | 处理 |
|------|------|
| 跨日 0 点后仍在用 | 询问「继续算今天的，还是开始新的一天？」（默认新一天，不归档旧会话） |
| 任务预估未知 | 用 `est_min` 默认 10；步进选择 5/10/25 |
| 腕表/日历导入（M2） | 只做单向读（ICS 解析），不双向同步（Out of Scope） |
| 用户连续 5 天不规划 | 不催；启动时默认使用「上次计划 + 待处理箱」直接给下一步 |

**研究依据**：R08（≤5 个重点）、R12（低能量合法）、R15（不含游戏化、含提醒但由用户自选时机）。

---

### 2.8 F8 · 桌面常驻悬浮条

**用户故事**

- 作为林澈，我不需要切回 App 就能看到「当前任务 · 还剩 12 分钟」。
- 作为阿岚，悬浮条不会挡住我的画布，也不会抢走焦点。

**形态规格**

| 项 | 规格 |
|----|------|
| 尺寸 | 紧凑 320×44（默认）/ 展开 360×72（显示步骤与按钮） |
| 位置 | macOS：菜单栏下方居中（默认）/ 拖拽吸附 4 角；Windows：任务栏上方右下（默认）/ 可拖拽到任意边 |
| 内容 | 左：当前任务短标题（≤12 字，超出省略号）；中：收缩环 14px + 剩余 `08:32`；右：`⋯` 菜单（暂停/卡住了/换一件/隐藏） |
| 空闲态 | 显示「今天：2 件 · 下一件：写周报」，点击即回到下一步视图；无红色/角标 |
| 不打断 | 永不抢焦点；点击 `⋯` 才进交互；hover 才展开 |
| 多显示器 | 记住用户放置的屏幕与坐标；显示器断开后回主屏默认位 |
| 全屏应用 | macOS：`NSWindowCollectionBehaviorFullScreenAuxiliary` + `level=.statusBar`；Windows：`TOPMOST` + 每 2s 检查 `GetForegroundWindow` 是否全屏独占，命中则自动隐藏并在退出全屏后恢复 |
| 隐藏策略 | 用户可设「运行全屏应用时隐藏」「投屏时隐藏」；提供 `⌘⇧B` 显示/隐藏 |
| DND 集成 | macOS 专注模式/Windows 勿扰开启时，悬浮条自动降到 60% 不透明度，不弹任何东西 |

**交互流程**：空闲 → hover 显示「开始下一件」→ 点击进入主窗下一步视图；运行中 → 点击环形打开迷你面板（剩余、暂停、我卡住了）；超时 → 数字变灰蓝并加 `+` 前缀；无任务 → 显示捕获提示 5 秒后淡出为迷你图标。

**卡住路径**：悬浮条自身被用户拖出屏幕外 → 启动时校验几何坐标，超界则回默认位（每端独立持久化）。

**失败降级路径**：透明/置顶窗口在某些 GPU 驱动下异常 → 提供「兼容模式」设置（不透明纯色条 + 普通置顶），macOS 关闭 vibrancy。窗口渲染崩溃 → 主进程捕获 webview crash 事件，重建 bar 窗口（150ms 内）。

**输入/输出契约**：悬浮条不持有业务状态，只订阅 `bar://state` 事件：

```rust
struct BarState { mode: BarMode, title: Option<String>, remaining_sec: Option<u32>, overtime_sec: Option<u32>, idle_count: u16 }
enum BarMode { Hidden, Idle, Running, Paused, Overtime, CaptureHint }
```

**状态机**：`Hidden ↔ Idle ↔ Running ↔ Paused ↔ Overtime`（与 Session 状态映射，单向派发）。

**研究依据**：R01（行动现场的外部化提示）、R10（无推送轰炸）、R07（时间可见）。

---

### 2.9 F9 · 设置与个性化

| 分组 | 设置项 | 默认 | 约束 |
|------|--------|------|------|
| 语气风格 | 温和 / 中性 / 直接 | 温和 | 影响规则文案集与 AI system prompt；不改变事实内容 |
| 提醒节奏 | 通知总开关 / 日终收尾时间 / 休息提醒（每 45 分钟可选） | 全通知关闭；收尾 21:00；休息提醒关 | 通知默认关（R10）；休息提醒在计时中也不打断，仅悬浮条点缀 |
| 热键 | 捕获热键、悬浮条显隐 | `⌥⇧Space` / `⌘⇧B` | 冲突检测 |
| 语音 | 本地转写（默认）/ 云端转写（需单独同意） | 本地 | 云端需二次确认 + 每次请求前提示 |
| AI | 云端 AI 开关 / 供应商选择（境内列表）/ 本地模型（M2） | 开关开（境内默认端点） | 关闭后全部规则模式，界面不贬义 |
| 隐私 | 遥测 opt-in / 敏感内容加密确认 / 导出数据 / 删除全部数据 | 遥测关 | 删除需二次确认，且提供导出先行选项 |
| 无障碍 | 减少动效 / 高对比 / 字号（0.9–1.3x）/ 色弱友好 | 跟随系统 | 与设计系统 token 联动 |
| 关于 | 版本、许可、免责声明、危机热线入口 | — | 免责声明不可关闭 |

设置独立窗口（单例，720×640），从托盘菜单或主窗「设置」入口打开；主窗打开时若设置窗已存在则聚焦复用，不重复创建。设置窗使用独立的 `settings` WebView 入口，避免主窗加载全部设置组件拖慢首屏，也便于把隐私/同意流程与业务界面隔离。

---

## 三、技术架构（对应交付要求 C）

### 3.1 架构总览

```mermaid
flowchart TB
    subgraph Shell["Tauri Shell（src-tauri，薄封装）"]
        S1[main.rs / lib.rs 入口]
        S2[tauri.conf.json · capabilities · 图标 · 更新签名]
    end
    subgraph UI["React UI（src/，多入口 WebView）"]
        U1[main 主窗]
        U2[capture 捕获条]
        U3[bar 悬浮条]
        U4[settings 设置窗]
    end
    subgraph Core["Rust Core"]
        C1[adhd-shell<br/>窗口/热键/托盘/命令层/调度]
        C2[adhd-intelligence<br/>规则引擎 + LLM 编排]
        C3[adhd-store<br/>SQLite actor/迁移/加密/仓储]
        C4[adhd-domain<br/>类型/状态机/错误码/Schema]
    end
    subgraph Ext["外部与系统"]
        E1[LLM Provider<br/>境内 OpenAI 兼容端点]
        E2[OS Keychain / Credential Manager]
        E3[系统能力：热键/托盘/通知/自启/窗口层级]
        E4[本地文件：导出、草稿恢复]
    end
    U1 & U2 & U3 & U4 -->|invoke command| C1
    C1 -->|event 广播| U1 & U2 & U3 & U4
    C1 --> C2
    C1 --> C3
    C2 --> C3
    C2 --> C4
    C3 --> C4
    C1 --> E3
    C2 -->|HTTPS/TLS，仅境内默认| E1
    C3 --> E2
    C3 --> E4
```

**分层职责与依赖方向（严格单向）**

| 层 | 职责 | 禁止 |
|----|------|------|
| `adhd-domain` | 纯类型、状态机、错误码、JSON Schema、文案键 | 依赖任何 IO crate（不得依赖 tauri/sqlite/reqwest） |
| `adhd-store` | SQLite 连接、迁移、加密、仓储、批量查询 | 不实现业务规则、不发网络请求 |
| `adhd-intelligence` | 规则引擎、LLM Provider、Prompt、校验、缓存、预算 | 不直接操作窗口、不直接写库（通过 store trait） |
| `adhd-shell` | 命令层、窗口、事件、托盘、热键、调度、平台适配 | 不包含业务规则细节（调用 intelligence） |
| `src-tauri` | Tauri 运行时装配、配置、权限、打包 | 不写业务逻辑 |
| `src/` | 渲染与交互，所有业务状态以 Rust 为准 | 不做本地持久化（除 UI 偏好临时态） |

**关键设计决策：Rust 是单一事实源**。UI 不维护业务状态副本，所有任务/会话/计划变更经 command 写入 Rust，再由 Rust 通过事件广播到各窗口。这样捕获窗、主窗、悬浮条三处状态天然一致，避免多 WebView 各自 JSON 的竞态（这是多窗口桌面应用最常见的坑）。

**数据流（一次完整救援链路）**

```mermaid
sequenceDiagram
    participant U as 用户
    participant Cap as capture 窗口
    participant Sh as adhd-shell
    participant In as intelligence
    participant St as store(SQLite)
    participant Bar as bar 窗口
    participant Main as main 窗口
    U->>Cap: ⌥⇧Space + 输入「写周报」+ Enter
    Cap->>Sh: capture_submit(text)
    Sh->>St: INSERT tasks(status=captured)  ← 先落库
    Sh->>In: breakdown(L1)
    In-->>Sh: 规则结果（≤50ms，先返回）
    Sh-->>Cap: CaptureResult(rule)
    In-->>Sh: AI 结果到达（≤3s，若可用）
    Sh->>St: UPDATE steps/est_min(inference=ai)
    Sh-->>Cap: event breakdown://refined
    U->>Cap: 点「开始」
    Cap->>Sh: session_start(task, step, planned_min)
    Sh->>St: INSERT sessions + UPDATE task=active
    Sh-->>Bar: event bar://state(Running)
    Sh-->>Main: event session://tick（1s）
```

> 注意：规则结果**先于** AI 返回并立即可用，AI 只做「更细版本」的增强。这保证了网络异常时核心链路不受影响（R15 的静默降级要求）。

### 3.2 进程与窗口模型

**单进程多窗口**（Tauri 2 标准模型）：一个 Rust 主进程 + 4 个 WebView 窗口；无独立后台服务进程。理由：常驻应用必须把内存与进程数控制到最低，且跨窗口状态共享走 Rust 内存即可。

| 窗口 | label | 尺寸（逻辑 px） | 装饰 | 置顶 | 任务栏 | 显示时机 | 职责 | IPC 边界（允许的命令） |
|------|-------|----------------|------|------|--------|----------|------|------------------------|
| 主窗口 | `main` | 900×700（min 720×560，可缩放） | 有 | 否 | 显示 | 启动即显示（可设「仅托盘启动」） | 下一步视图、拆解面板、账本、规划、设置入口 | 业务命令全集：`task_*`、`breakdown_*`、`capture_submit`、`session_*`、`blocker_*`、`plan_*`、`review_*`、`evidence_list`、`compassion_get`、`crisis_check`、`window_show` |
| 捕获窗 | `capture` | 560×64 | 无边框透明 | 是（statusBar 级） | 隐藏 | 热键触发，默认预热隐藏 | 单行输入、解析结果三按钮 | 仅 `capture_submit`、`capture_draft_get/save`、`crisis_check`、`window_show` |
| 悬浮条 | `bar` | 320×44（展开 360×72） | 无边框透明 | 是 | 隐藏 | 随应用常驻，可隐藏 | 当前任务/剩余/迷你菜单 | 仅 `session_pause/resume/finish/extend`、`blocker_options`、`bar_toggle`、`window_show` |
| 设置窗 | `settings` | 720×640（min 640×560） | 有 | 否 | 显示 | 用户从托盘或主窗打开（单例） | 全部设置、隐私、关于、免责声明 | 仅 `settings_get/set`、`consent_set`、`privacy_export/delete_all`、`telemetry_event`、`crisis_check`、`window_show` |

**窗口生命周期**

- 启动顺序：`main` 先建（可见）→ `bar` 延迟 300ms 建（隐藏）→ `capture` 延迟 600ms 建（隐藏，预热）→ 完成后再加载托盘与热键。为压缩冷启动感知，托盘图标先于主窗就绪。
- 关闭行为：`main` 关闭 = 隐藏到托盘（不退出），首次关闭时弹一次性说明「已最小化到托盘」；`bar` 无关闭按钮（仅隐藏）；退出仅经托盘菜单「退出」或 `⌘Q`。
- 单实例：`tauri-plugin-single-instance`，第二次启动唤醒已有实例并聚焦 `main`。
- 崩溃隔离：单 WebView 崩溃（`webview://crash` 事件）只重建该窗口；Rust 主进程 panic 由 `catch_unwind` 包裹命令入口，写 `crashlog` 后提示重启（不静默丢数据）。

**事件总线命名规范**（Rust → UI，全部 `emit` 到指定窗口或 `emit_all`）：

| 事件 | 载荷 | 广播对象 |
|------|------|----------|
| `bar://state` | `BarState` | bar |
| `session://tick` | `SessionTick{remaining_sec, overtime_sec, state}`（1Hz，仅 Running/Paused 时发） | main、bar |
| `breakdown://chunk` | `{request_id, partial: ParsedTask}` | capture、main |
| `breakdown://done` | `{request_id, ParsedTask, inference}` | capture、main |
| `breakdown://failed` | `{request_id, code, fallback: bool}` | capture、main |
| `task://changed` | `{task_id, status}` | main、bar、settings |
| `plan://changed` | `DayPlan` | main、bar |
| `consent://required` | `{consent_id, version}` | main、settings |
| `crisis://triggered` | `{route: "referral"}`（不含原文） | 触发来源窗口 |
| `settings://changed` | `{keys}` | 全部 |
| `app://update-available` | `{version}` | settings |

**IPC 契约原则**

1. 命令一律 `async`，禁止在 UI 线程做超过 16ms 的阻塞；SQLite 写入经 actor。
2. 所有错误返回统一 `AppError { code, message_key, retryable, detail? }`，UI 按 `message_key` 本地化，不解析字符串。
3. UI 不得直接传 SQL、不得传文件路径除导出/导入白名单；所有路径经 Rust 侧校验。
4. capability 按窗口最小化授权（见 3.10.1），capture 窗即使被 XSS 也无法读全库。

### 3.3 Rust 内核模块划分

#### 3.3.1 `adhd-domain`（纯契约层，约 1200 行）

```text
crates/adhd-domain/src/
├── lib.rs                 // re-export
├── ids.rs                 // TaskId/SessionId/PlanId（UUIDv7 newtype，serde 透明）
├── task.rs                // Task, Step, TaskStatus, Granularity, InferenceMode
├── session.rs             // Session, SessionState, EndReason, SessionTick
├── capture.rs             // CaptureRequest/Result, CaptureSource, Draft
├── breakdown.rs           // ParsedTask, Step, Clarify, BreakdownV1 校验类型
├── blocker.rs             // BlockerType, Intervention, DetectSource
├── plan.rs                // EnergyLevel, DayPlan, PlanItem, Bucket, capacity table
├── evidence.rs            // EvidenceKind, EvidenceEvent, DayReview, CompassionUtterance
├── settings.rs            // AppSettings（全部字段 + 默认值）, ToneStyle, ConsentId
├── error.rs               // AppError, ErrorCode(E001..E015), 重试语义
└── schema/                // JSON Schema 常量（include_str!）
    ├── breakdown_v1.json
    ├── compassion_v1.json
    └── intervention_v1.json
```

关键职责：**状态迁移合法性只能在这里判定**（`TaskStatus::can_transition_to`、`SessionState::apply(event)`），上层不得散落 if-else。这样 PT-01 可独立测试状态机（property test），后续 PT 只消费。

**错误码表（全链路共用，api-docs 的基石）**

| Code | 含义 | 可重试 | UI 处理 |
|------|------|--------|---------|
| E001 | 参数校验失败 | 否 | 内联提示 |
| E002 | 资源不存在 | 否 | 刷新列表 |
| E003 | 状态冲突（已有 Active 会话） | 是（用户选择后） | 弹二选一 |
| E004 | 存储失败（磁盘满/损坏） | 是 | 提示 + 导出备份 |
| E005 | 加解密失败 | 否 | 引导重新授权钥匙串 |
| E006 | 网络不可达 | 是 | 静默降级规则 |
| E007 | AI 超时 | 是 | 先用规则结果 + 「重新整理」 |
| E008 | AI 输出不符合 Schema | 是（自动 1 次） | 规则兜底 |
| E009 | 当日 AI 配额用尽 | 否 | 规则模式提示（不催促付费） |
| E010 | 缺少必要同意 | 否 | 唤起同意流程 |
| E011 | 危机内容拦截（业务性终止） | 否 | 显示转介卡片 |
| E012 | 热键冲突 | 否 | 设置页改键 |
| E013 | 系统权限缺失（通知/无障碍） | 是 | 引导系统设置 |
| E014 | Provider 限流 | 是（指数退避 ≤2 次） | 规则兜底 |
| E015 | 内部错误 | 是 | 上报 crashlog |

#### 3.3.2 `adhd-store`（持久化层，约 2600 行）

```text
crates/adhd-store/src/
├── lib.rs                 // DbClient（actor handle）
├── actor.rs               // 单写线程：mpsc 请求队列，读并发经 WAL
├── migrate.rs             // 版本化迁移（embedded SQL）
├── migrations/
│   ├── 0001_init.sql
│   └── 0002_ai_cache.sql
├── crypto.rs              // AES-256-GCM 字段级加解密（keyring 取主密钥）
├── repo/
│   ├── tasks.rs
│   ├── steps.rs
│   ├── sessions.rs
│   ├── blockers.rs
│   ├── evidence.rs
│   ├── plans.rs
│   ├── consents.rs
│   ├── settings.rs
│   └── ai.rs              // ai_cache / ai_usage
├── export.rs              // JSON + Markdown 导出（脱敏/明文可选）
└── purge.rs               // 删除全部数据（VACUUM + secure_delete）
```

**设计要求**

- 单写 actor：所有写请求序列化执行，读请求可走独立读连接池（2 条）；`PRAGMA busy_timeout=5000`。
- 全部 SQL 参数化（`rusqlite` 的 `params![]` / `query_map`），禁止字符串拼接；动态排序字段用白名单枚举。
- 查询显式列字段，禁止 `SELECT *`；列表查询 `LIMIT` 上限 200，超出走游标。
- 批量写：会话结束一次性写 `sessions + evidence + tasks.updated_at`，在同一事务中（事务 ≤5s，无网络调用）。
- 加密字段：`raw_input_enc`、`note_enc`、`settings.value_enc`（含语音转写草稿）；密钥在首次启动时生成并写入 OS Keychain（`keyring` crate），丢失时提供「无法解密则丢弃敏感字段并重建」的恢复路径（不阻塞使用）。

#### 3.3.3 `adhd-shell`（应用层）

```text
crates/adhd-shell/src/
├── lib.rs                 // AppContext（DbHandle, SettingsCache, AiRuntime, WindowHub）
├── commands/
│   ├── mod.rs
│   ├── capture.rs         // capture_submit, capture_draft_get/save
│   ├── tasks.rs           // task_list/get/update/archive/delete
│   ├── breakdown.rs       // breakdown_begin/regenerate/apply/cancel
│   ├── session.rs         // session_start/pause/resume/finish/extend/active
│   ├── blocker.rs         // blocker_options/apply
│   ├── plan.rs            // plan_get/set_energy/set_items/replan
│   ├── review.rs          // evidence_list/review_day/compassion_get
│   ├── settings.rs        // settings_get/set, consent_set
│   ├── privacy.rs         // privacy_export/delete_all
│   └── system.rs          // bar_toggle, window_show, telemetry_event, crisis_check
├── windows/
│   ├── mod.rs             // WindowHub：创建/显示/几何持久化
│   ├── capture_win.rs     // 非激活、定位到光标屏
│   ├── bar_win.rs         // 层级、全屏检测、吸附
│   ├── main_win.rs
│   └── settings_win.rs    // 单例、聚焦复用、免责声明不可关闭
├── platform/
│   ├── mod.rs             // trait Platform: 热键/托盘/通知/自启/空闲/全屏/层级
│   ├── macos.rs
│   ├── windows.rs
│   └── unsupported.rs     // Linux 仅编译占位，M2 不承诺
├── scheduler.rs           // 日终收尾、会话超时、预算重置（tokio interval）
├── events.rs              // 事件定义与广播
├── consent_gate.rs        // 命令前置同意检查（E010）
└── crash.rs               // panic hook、崩溃日志、草稿恢复
```

**核心服务对象（由 `AppContext` 持有）**

```rust
pub struct AppContext {
    pub db: DbHandle,              // adhd-store actor
    pub settings: SettingsCache,   // Arc<RwLock<AppSettings>>，变更即广播
    pub ai: AiRuntime,             // 预算、缓存、Provider 热切换
    pub hub: WindowHub,            // 窗口句柄与几何
    pub clock: Clock,              // 单调时钟 + 墙钟校正
}
```

**命令层统一包装**

```rust
async fn capture_submit(ctx: State<'_, AppContext>, req: CaptureRequest) -> Result<CaptureResult, AppError>;
// 内部顺序固定：consent_gate → crisis_precheck(local) → validate → store insert → rule result → spawn AI enhance
```

#### 3.3.4 命令目录（36 条，10 个命名空间）

> 全部命令以 `#[tauri::command]` 注册，经 `tauri-specta` 生成 TypeScript 绑定，前端不手写类型。返回统一 `Result<T, AppError>`。

| # | 命令 | 签名要点 | 幂等 | 涉及表 |
|---|------|----------|------|--------|
| 1 | `capture_submit` | `(req: CaptureRequest) -> CaptureResult` | 否（每次新任务） | tasks, steps |
| 2 | `capture_draft_get` | `() -> Option<Draft>` | 是 | settings(draft) |
| 3 | `capture_draft_save` | `(draft: Draft) -> ()` | 是 | settings(draft) |
| 4 | `task_list` | `(filter: TaskFilter{status?, date?, limit<=200}) -> Vec<Task>` | 是 | tasks |
| 5 | `task_get` | `(id: TaskId) -> Task` | 是 | tasks, steps |
| 6 | `task_update` | `(id, patch: TaskPatch{title?, est_min?, status?}) -> Task` | 否 | tasks, steps |
| 7 | `task_archive` | `(id) -> ()` | 是 | tasks |
| 8 | `task_delete` | `(id) -> ()` | 是 | tasks（级联 steps） |
| 9 | `breakdown_begin` | `(task_id, granularity, opts{allow_cloud}) -> request_id: String` | 否 | tasks, ai_usage |
| 10 | `breakdown_regenerate` | `(task_id, hint: Option<String>) -> request_id` | 否 | ai_usage |
| 11 | `breakdown_apply` | `(task_id, steps: Vec<Step>) -> Task` | 否 | steps, tasks |
| 12 | `breakdown_cancel` | `(request_id) -> ()` | 是 | —（取消 in-flight） |
| 13 | `session_start` | `(task_id, step_index: u16, planned_min: u16) -> Session` | 是（返回已存在） | sessions, tasks |
| 14 | `session_pause` | `(id) -> Session` | 是 | sessions |
| 15 | `session_resume` | `(id) -> Session` | 是 | sessions |
| 16 | `session_finish` | `(id, outcome: FinishOutcome) -> Session` | 是 | sessions, evidence, tasks |
| 17 | `session_extend` | `(id, add_min: u16 /*5|10*/) -> Session` | 否 | sessions |
| 18 | `session_active` | `() -> Option<Session>` | 是 | sessions |
| 19 | `blocker_options` | `(task_id) -> Vec<BlockerOption>`（人类可读标签 + 推荐信号） | 是 | tasks, blocker_events |
| 20 | `blocker_apply` | `(task_id, blocker: BlockerType, choice: Option<String>) -> Intervention` | 否 | blocker_events, evidence |
| 21 | `plan_get` | `(date: Date) -> DayPlan` | 是 | day_plans, plan_items |
| 22 | `plan_set_energy` | `(date, level: EnergyLevel) -> DayPlan` | 否 | day_plans |
| 23 | `plan_set_items` | `(date, items: Vec<PlanItemInput>) -> DayPlan` | 否 | plan_items |
| 24 | `plan_replan` | `(date, new_energy) -> PlanSuggestion` | 否 | day_plans, plan_items |
| 25 | `evidence_list` | `(range: DateRange) -> Vec<EvidenceEvent>` | 是 | evidence |
| 26 | `review_day` | `(date) -> DayReview` | 是 | evidence |
| 27 | `compassion_get` | `(ctx: CompassionCtx) -> CompassionUtterance` | 否 | ai_usage |
| 28 | `settings_get` | `() -> AppSettings` | 是 | settings |
| 29 | `settings_set` | `(patch: SettingsPatch) -> AppSettings` | 否 | settings |
| 30 | `consent_set` | `(consent_id, version, granted: bool) -> ConsentState` | 是 | consents |
| 31 | `privacy_export` | `(dest: ExportPath, include_sensitive: bool) -> ExportResult` | 否 | 全表只读 |
| 32 | `privacy_delete_all` | `(confirm: DeleteConfirm{token, scope}) -> ()` | 是 | 全表 |
| 33 | `crisis_check` | `(text) -> CrisisVerdict`（本地同步，永不联网前调用） | 是 | 无（不落原文） |
| 34 | `bar_toggle` | `(visible: bool) -> bool` | 是 | settings(bar) |
| 35 | `window_show` | `(label: WindowLabel) -> ()` | 是 | — |
| 36 | `telemetry_event` | `(name: EventName, props: Map<String, Scalar>) -> ()`（opt-in 才发） | 否 | telemetry_queue |

**命令实现约定**

- 所有写命令在事务内完成「业务写 + 事件广播」；广播失败不影响写成功（事件是通知，不是事实源）。
- `breakdown_begin` 立即返回 `request_id` 与**规则结果**，AI 增强通过事件异步到达——这正是「3 秒内可用」的实现方式（规则 <50ms，AI 3s 预算）。
- 任何涉及 AI 的命令必须先过 `crisis_check`；命中则直接返回 `E011` 并广播 `crisis://triggered`，**不发起网络请求**（避免危机文本出境，见 4.4）。

### 3.4 数据模型（SQLite DDL）

> 遵守 `sql-standard.md`：显式字段、参数化查询、索引覆盖常用查询、`created_at/updated_at` 必带、字符串长度约束、单表索引 ≤5、事务最小化。SQLite 无 `VARCHAR`，以 `TEXT + CHECK(length())` 表达。

```sql
-- 迁移 0001_init
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
PRAGMA secure_delete = ON;

CREATE TABLE schema_migrations (
  version    INTEGER PRIMARY KEY,
  applied_at TEXT    NOT NULL
);

CREATE TABLE tasks (
  id            TEXT    PRIMARY KEY,                 -- UUIDv7（时间有序，利于游标分页）
  title         TEXT    NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
  raw_input_enc BLOB,                                -- AES-256-GCM 密文；原始乱念属敏感个人信息
  status        TEXT    NOT NULL DEFAULT 'captured'
                        CHECK (status IN ('captured','ready','scheduled','active','done','archived')),
  source        TEXT    NOT NULL DEFAULT 'manual'
                        CHECK (source IN ('hotkey','voice','manual','import')),
  locale        TEXT    NOT NULL DEFAULT 'zh-CN' CHECK (length(locale) <= 16),
  granularity   TEXT    CHECK (granularity IS NULL OR granularity IN ('L1','L2','L3')),
  est_min       INTEGER CHECK (est_min IS NULL OR est_min BETWEEN 1 AND 480),
  inference     TEXT    CHECK (inference IS NULL OR inference IN ('ai','rule','cached')),
  created_at    TEXT    NOT NULL,                    -- RFC3339 UTC
  updated_at    TEXT    NOT NULL,
  archived_at   TEXT
);
CREATE INDEX idx_tasks_status_created ON tasks (status, created_at DESC);
CREATE INDEX idx_tasks_archived       ON tasks (archived_at) WHERE archived_at IS NOT NULL;

CREATE TABLE steps (
  id           TEXT    PRIMARY KEY,
  task_id      TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  seq          INTEGER NOT NULL CHECK (seq BETWEEN 0 AND 63),
  action       TEXT    NOT NULL CHECK (length(action) BETWEEN 1 AND 120),
  done_when    TEXT    CHECK (done_when IS NULL OR length(done_when) <= 160),
  est_min      INTEGER NOT NULL CHECK (est_min IN (1,2,5,10,15,25,45,60)),
  kind         TEXT    NOT NULL DEFAULT 'physical'
                       CHECK (kind IN ('physical','think','communicate','switch')),
  hint         TEXT    CHECK (hint IS NULL OR length(hint) <= 240),
  completed_at TEXT,
  created_at   TEXT    NOT NULL,
  updated_at   TEXT    NOT NULL,
  UNIQUE (task_id, seq)
);
CREATE INDEX idx_steps_task_open ON steps (task_id, completed_at);

CREATE TABLE sessions (
  id           TEXT    PRIMARY KEY,
  task_id      TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  step_id      TEXT    REFERENCES steps(id) ON DELETE SET NULL,
  planned_sec  INTEGER NOT NULL CHECK (planned_sec BETWEEN 60 AND 21600),
  started_at   TEXT    NOT NULL,
  ended_at     TEXT,
  actual_sec   INTEGER NOT NULL DEFAULT 0 CHECK (actual_sec >= 0),
  state        TEXT    NOT NULL DEFAULT 'starting'
                       CHECK (state IN ('starting','running','paused','overtime','finished')),
  ended_reason TEXT    CHECK (ended_reason IS NULL OR ended_reason IN ('completed','user_stop','switch','time_up')),
  continue_of  TEXT    REFERENCES sessions(id) ON DELETE SET NULL,
  created_at   TEXT    NOT NULL,
  updated_at   TEXT    NOT NULL
);
CREATE INDEX idx_sessions_task_started ON sessions (task_id, started_at DESC);
CREATE INDEX idx_sessions_state        ON sessions (state) WHERE state <> 'finished';
CREATE INDEX idx_sessions_started      ON sessions (started_at DESC);

CREATE TABLE blocker_events (
  id               TEXT    PRIMARY KEY,
  task_id          TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  blocker          TEXT    NOT NULL CHECK (blocker IN ('too_big','too_vague','too_afraid','no_energy')),
  detected_by      TEXT    NOT NULL CHECK (detected_by IN ('user_selected','rule_inferred')),
  intervention_key TEXT    CHECK (intervention_key IS NULL OR length(intervention_key) <= 64),
  resolved         INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0,1)),
  created_at       TEXT    NOT NULL,
  updated_at       TEXT    NOT NULL
);
CREATE INDEX idx_blocker_task_created ON blocker_events (task_id, created_at DESC);

CREATE TABLE evidence (
  id         TEXT    PRIMARY KEY,
  kind       TEXT    NOT NULL CHECK (kind IN ('session_completed','partial_progress','stopped_here','captured_thought','self_care_action')),
  task_id    TEXT    REFERENCES tasks(id) ON DELETE SET NULL,
  session_id TEXT    REFERENCES sessions(id) ON DELETE SET NULL,
  minutes    INTEGER CHECK (minutes IS NULL OR minutes BETWEEN 0 AND 1440),
  note_enc   BLOB,                                   -- 加密
  occurred_at TEXT   NOT NULL,                       -- 事件归属日以本地时区计算
  created_at TEXT    NOT NULL,
  updated_at TEXT    NOT NULL
);
CREATE INDEX idx_evidence_occurred ON evidence (occurred_at DESC);
CREATE INDEX idx_evidence_kind     ON evidence (kind, occurred_at DESC);

CREATE TABLE day_plans (
  id             TEXT    PRIMARY KEY,
  plan_date      TEXT    NOT NULL UNIQUE,            -- 'YYYY-MM-DD'（本地日期）
  energy         INTEGER NOT NULL CHECK (energy BETWEEN 1 AND 5),
  capacity_min   INTEGER NOT NULL CHECK (capacity_min BETWEEN 0 AND 600),
  replanned_cnt  INTEGER NOT NULL DEFAULT 0 CHECK (replanned_cnt >= 0),
  created_at     TEXT    NOT NULL,
  updated_at     TEXT    NOT NULL
);

CREATE TABLE plan_items (
  id          TEXT    PRIMARY KEY,
  plan_id     TEXT    NOT NULL REFERENCES day_plans(id) ON DELETE CASCADE,
  task_id     TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bucket      TEXT    NOT NULL CHECK (bucket IN ('must','want','tiny')),
  planned_min INTEGER NOT NULL CHECK (planned_min BETWEEN 1 AND 480),
  moved_from  TEXT,
  created_at  TEXT    NOT NULL,
  updated_at  TEXT    NOT NULL,
  UNIQUE (plan_id, task_id)
);
CREATE INDEX idx_plan_items_plan ON plan_items (plan_id, bucket);

CREATE TABLE consents (
  consent_id   TEXT    PRIMARY KEY,                  -- 'sensitive_health','cloud_llm','cloud_asr','telemetry'
  version      TEXT    NOT NULL,
  granted      INTEGER NOT NULL CHECK (granted IN (0,1)),
  granted_at   TEXT,
  revoked_at   TEXT,
  copy_version TEXT    NOT NULL,                     -- 用户同意时的文案版本（合规证据）
  updated_at   TEXT    NOT NULL
);

CREATE TABLE settings (
  key          TEXT    PRIMARY KEY CHECK (length(key) <= 64),
  value_plain  TEXT,                                 -- 非敏感
  value_enc    BLOB,                                 -- 敏感（如云端 ASR 授权令牌）
  updated_at   TEXT    NOT NULL,
  CHECK (value_plain IS NOT NULL OR value_enc IS NOT NULL)
);

CREATE TABLE ai_cache (
  cache_key   TEXT    PRIMARY KEY,                   -- sha256(model|prompt_ver|temp|normalized_input|granularity)
  response_enc BLOB   NOT NULL,                      -- 含用户文本，必须加密
  mode        TEXT    NOT NULL CHECK (mode IN ('ai','rule')),
  created_at  TEXT    NOT NULL,
  last_hit_at TEXT    NOT NULL,
  hit_count   INTEGER NOT NULL DEFAULT 0,
  ttl_sec     INTEGER NOT NULL DEFAULT 604800       -- 7 天
);
CREATE INDEX idx_ai_cache_hit ON ai_cache (last_hit_at);

CREATE TABLE ai_usage (
  day        TEXT    NOT NULL,
  provider   TEXT    NOT NULL CHECK (length(provider) <= 32),
  requests   INTEGER NOT NULL DEFAULT 0,
  tokens_in  INTEGER NOT NULL DEFAULT 0,
  tokens_out INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT    NOT NULL,
  PRIMARY KEY (day, provider)
);

CREATE TABLE crisis_events (
  id        TEXT    PRIMARY KEY,
  layer     TEXT    NOT NULL CHECK (layer IN ('keyword','semantic','user_report')),
  action    TEXT    NOT NULL CHECK (action IN ('referral_shown','session_blocked')),
  created_at TEXT   NOT NULL
);                                                   -- 仅存判定元数据，不存原文
CREATE INDEX idx_crisis_created ON crisis_events (created_at DESC);

CREATE TABLE telemetry_queue (
  id         TEXT    PRIMARY KEY,
  name       TEXT    NOT NULL CHECK (length(name) <= 48),
  props_json TEXT    NOT NULL CHECK (length(props_json) <= 512),  -- 仅枚举/数值，禁自由文本
  created_at TEXT    NOT NULL
);
```

**索引与查询约束**

| 查询场景 | 使用索引 | 约束 |
|----------|----------|------|
| 待处理箱列表（status=captured/ready，倒序） | `idx_tasks_status_created` | `LIMIT 200` |
| 今日计划任务 | `plan_items(plan_id)` | 单次 JOIN ≤2 表 |
| 最近 7 天证据 | `idx_evidence_occurred` | 游标分页（`occurred_at < ?`） |
| 检查是否有 Active 会话 | `idx_sessions_state` 部分索引 | 单行查询 |
| 卡点历史校准 | `idx_blocker_task_created` | 取最近 20 条 |

**禁止清单（审查项）**：`SELECT *`、循环内单条 SQL（须 `query_map` 批量）、在 `occurred_at` 上用函数（日期归属在写入时已计算）、全表 UPDATE/DELETE（除 `privacy_delete_all` 的一次性清库）。

### 3.5 AI 编排层设计

#### 3.5.1 分层结构

```text
adhd-intelligence/src/
├── lib.rs
├── rules/
│   ├── mod.rs
│   ├── breaker.rs        // 规则拆解：动词库 + 模板 + 时长映射
│   ├── estimator.rs      // 时长归一（1/2/5/10/15/25/45/60）
│   ├── blocker.rs        // 四类卡点识别信号 + 解药模板（每类 3 套语气）
│   ├── capacity.rs       // 能量→容量→任务数
│   ├── compassion.rs     // 自我关怀结构模板（4 结构 × 3 句）
│   ├── crisis.rs         // 三层危机判定（词表 + 语义路由）
│   └── copy/             // 规则文案（zh-CN，预留 en-US）
├── llm/
│   ├── mod.rs            // AiRuntime：预算、缓存、降级、并发闸门
│   ├── provider.rs       // trait LlmProvider（stream + non-stream）
│   ├── providers/openai_compat.rs
│   ├── providers/local_sidecar.rs     // M2
│   ├── prompt.rs         // 版本化 Prompt 组装（bd.v1 / cp.v1 / iv.v1）
│   ├── validate.rs       // Schema 校验 + 语义后置过滤（医疗/空洞赞美）
│   ├── cache.rs          // 归一化 key + TTL + 命中统计
│   └── budget.rs         // 日配额、并发 ≤2、指数退避
├── sanitize.rs           // 发送前的 PII 最小化（URL/手机号/邮箱遮蔽）
└── safety.rs             // 危机 + 医疗宣称 + 未成年人 的统一预检入口
```

#### 3.5.2 Prompt 组装

| 组成 | 内容 | 约束 |
|------|------|------|
| System | 角色定义（「你在帮助一个此刻卡住的人开始行动」）+ 产品边界（不诊断/不承诺/不评价人）+ 输出语言 + 语气档（来自设置） | 固定模板，版本号 `bd.v1`，可回滚 |
| Context | 当前时间、能量档、最近 5 条证据**摘要**（仅标题与时长，不含 note）、当前任务标题 | 最小化；总 token ≤200 |
| User | 用户输入（经 PII 遮蔽后） | ≤500 字 |
| Schema | 附录 JSON Schema（见 2.2），要求 `response_format=json_object` 或 provider 等价能力 | 不支持的 provider 自动加 `输出仅 JSON` 指令 + 严格解析 |

**PII 最小化**（`sanitize.rs`）：URL → `[链接]`、邮箱 → `[邮箱]`、11 位手机号 → `[号码]`、身份证模式 → `[证件]`；保留业务语义所需文本。设置中可选「完全不发送原文」（此时云端拆解不可用，仅规则）。

#### 3.5.3 校验、重试与后置过滤（顺序固定）

```text
1. 本地危机预检（crisis::precheck，同步，<5ms）→ 命中：不联网，返回 E011 + 转介
2. 输出解析：严格 JSON（serde_json）；失败 → 重试 1 次（temperature-0.2，附带错误提示的修复指令）
3. Schema 校验（jsonschema crate，Draft 2020-12）；失败 → 同上重试；二次失败 → 规则结果
4. 语义校验：步数/时长/动作具体性（动词+宾语）/禁止抽象动词
5. 安全后置过滤：医疗/用药/诊断句式 → 整段替换为规则版本，记录 `safety_filter` 计数
6. 敏感内容回显检查：输出不得包含输入中的 PII 原样
7. 落库（加密）+ 回填 task/steps，inference 标记真实来源
```

#### 3.5.4 缓存与成本控制

| 项 | 设计 |
|----|------|
| 缓存 key | `sha256(model | prompt_version | temperature | normalized(input) | granularity | tone)`；归一化 = 去空白、去标点变体、小写化英文 |
| TTL | 7 天；LRU 淘汰（`last_hit_at`）保留 2000 条上限 |
| 命中收益 | 不计配额；UI 不显示「缓存」，避免用户感知到「被敷衍」 |
| 日配额 | Free：40 次/天；Pro：400 次/天；超出 → `E009` + 规则模式（文案中性：「今天的智能次数用完了，简化模式也能用」） |
| 并发 | 全局最多 2 个 in-flight 请求；超出发排队（上限 4），捕获路径永不排队失败 |
| 超时 | 连接 1.5s；首 token 3s；总 8s（L3 拆解 12s）；超时即规则兜底，AI 结果若晚到且用户未编辑则静默替换 |
| 成本测算 | 单次拆解 ≈ 输入 600 + 输出 450 token；按境内单价 0.002–0.008 元/千 token，单次 ≈ 0.003–0.008 元；Pro 用户日活 30% × 10 次 ≈ 0.1–0.24 元/日，远低于订阅定价 |

#### 3.5.5 离线降级矩阵

| 能力 | 云端可用 | 云端不可用/关闭 | 本地模型（M2） |
|------|----------|----------------|----------------|
| 拆解 | AI 结果（快返回规则，AI 增强） | 规则拆解（动词库 300+ 词条 + 模板） | 可选，效果介于两者 |
| 时长估算 | AI + 规则归一 | 规则归一（按动作类别平均值） | 同左 |
| 卡点诊断 | 规则四选一 + AI 措辞 | 规则解药模板 | 同左 |
| 自我关怀话术 | AI（严格结构） | 规则模板库（4 结构 × 3 句 × 3 语气） | 同左 |
| 危机识别 | 本地关键词层始终开启；语义层可选 | 关键词层 + 正则模式 | 关键词层 |
| 语音转写 | 默认本地 Whisper.cpp；云端需单独同意 | 本地 | — |

> 原则：**云端只做「更细、更自然」，不做「唯一可用」**。任何一个 AI 能力失效时，产品仍满足 MVP 验收标准。

### 3.6 系统集成

| 能力 | 技术方案 | 权限/依赖 | 失败处理 |
|------|----------|-----------|----------|
| 全局热键 | `tauri-plugin-global-shortcut`（底层 Carbon RegisterEventHotKey / RegisterHotKey） | 无需可访问性权限 | 注册失败（被占用）→ 托盘提示 + 设置页冲突检测（尝试 3 组备选） |
| 托盘 | Tauri 内置 `TrayIcon`（模板图标 + 动态菜单：显示主窗/暂停/今日/设置/退出） | macOS 菜单栏图标可隐藏 | 图标加载失败 → 用默认占位并记录日志 |
| 开机自启 | `tauri-plugin-autostart`（macOS LaunchAgent / Windows 注册表 Run） | 用户设置项，默认关 | 注册失败 → 设置页显示原因（如企业策略） |
| 通知 | `tauri-plugin-notification` | macOS 需授权；Windows 无 | 默认关闭；授权拒绝 → 只用悬浮条 |
| 窗口层级 | macOS：`objc2-app-kit` 设 `NSWindow.level = .statusBar`、`collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`、`styleMask` 加 `nonactivatingPanel`（NSPanel）；Windows：`windows` crate 设 `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `SetWindowPos(HWND_TOPMOST)` | macOS 13+ / Windows 10 1809+ | 加固失败（沙箱/驱动）→ 兼容模式（普通置顶 + 不透明） |
| 全屏检测 | macOS：`NSWorkspace.shared.frontmostApplication` + `NSScreen.visibleFrame` 与 `CGWindowListCopyWindowInfo` 判断；Windows：`GetForegroundWindow` + 窗口矩形与显示器矩形比较 | 无 | 检测失败 → 不隐藏（宁可见不误藏），用户可手动 `⌘⇧B` |
| 多显示器 | `Window::available_monitors`；捕获窗定位到「鼠标所在显示器」顶部居中；bar 记住 `(display_uuid, x, y)` | 无 | 显示器移除 → 回主屏默认位 |
| 空闲检测 | macOS `CGEventSourceSecondsSinceLastEventType`；Windows `GetLastInputInfo` | 无 | 用于「会话停滞轻提示」，失败则关闭该提示 |
| 睡眠/唤醒 | Tauri `RunEvent::Resumed` / 平台电源通知 | 无 | 计时按墙钟校正 |
| 文件导出 | Rust 侧生成 JSON/Markdown → 保存对话框（`tauri-plugin-dialog`） | 用户选择路径 | 磁盘满 → E004 + 提示 |
| 自动更新 | `tauri-plugin-updater`（M1 起启用） | 签名密钥 | 校验失败 → 静默跳过并记录 |

**无障碍与输入**

- 全键盘可达：主窗所有操作可 Tab + Enter；捕获窗单输入框自动聚焦；悬浮条 `⋯` 菜单可用快捷键打开。
- VoiceOver / Narrator 基础支持：所有图标按钮有 `aria-label`，状态变化用 `aria-live=polite`（避免打断）。
- 减少动效：跟随系统 `prefers-reduced-motion`，收缩环改数字刷新（仍每秒）。
- 高对比/色弱：不使用红绿作为唯一状态区分；超时用「+」与灰蓝，不用红色。

### 3.7 跨平台差异（macOS vs Windows）

| 维度 | macOS | Windows | 统一策略 |
|------|-------|---------|----------|
| 最低版本 | 12 Monterey+（Universal：aarch64 + x86_64） | 10 1809+（需 WebView2 Runtime，安装器自动引导） | CI 双平台矩阵构建 |
| 窗口层级 | NSPanel + `.statusBar` + nonactivating | `WS_EX_NOACTIVATE` + TOPMOST | 抽象为 `PlatformWindow::apply_overlay_style()` |
| 全屏应用 | 原生全屏（独立 Space）下 `.fullScreenAuxiliary` 可见 | 全屏独占检测 + 自动隐藏 | 统一「全屏时默认隐藏，可设置强制显示」 |
| 热键 | `⌥⇧Space`；系统快捷键冲突检测 | `Ctrl+Alt+Space`；`RegisterHotKey` 冲突返回 false | 设置页提供备选 3 组 |
| 默认热键修饰 | Option+Shift | Ctrl+Alt | 首启按平台显示 |
| 通知授权 | 首次请求系统授权，拒绝后不可再弹 | 无显式授权（可被专注助手拦截） | 默认关；引导去系统设置 |
| 开机自启 | LaunchAgent plist（Tauri 插件封装） | HKCU Run 注册表 | 同一设置项 |
| 托盘 | 菜单栏图标（模板渲染，深色/浅色自适应） | 任务栏通知区域图标（需 ICO 多尺寸） | 图标资产分开提供 |
| DND/专注 | 读取系统专注状态（`NSUserNotificationCenter`/Focus API 受限 → 用不透明度降级） | 专注助手 API 受限 → 同上 | 检测不可靠时不做强行为 |
| 输入法 | 中文候选窗需不遮挡：捕获窗使用非激活面板，候选由系统绘制 | IME 组合态由 WebView2 处理，避免 `keydown` 拦截 | 都不处理 composition 文本，只用 `input` 事件 |
| 字体 | 系统 SF / PingFang | 微软雅黑 | 前端字体栈：`-apple-system, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif` |
| 签名分发 | Developer ID + notarization + DMG | Authenticode 签名 + NSIS | 未签名版本仅内测，不对外 |

### 3.8 前端目录结构

```text
src/
├── main.tsx                 // 主窗入口（Router: NextStep / Breakdown / Ledger / Plan）
├── capture.tsx              // 捕获窗入口（仅 ~40KB 依赖）
├── bar.tsx                  // 悬浮条入口
├── settings.tsx             // 设置窗入口
├── app/
│   ├── providers.tsx        // IPC、i18n、theme、reduced-motion
│   └── error-boundary.tsx
├── lib/
│   ├── ipc.ts               // tauri-specta 生成的 commands + 类型（只读生成物）
│   ├── events.ts            // 事件订阅封装（带窗口过滤）
│   ├── time.ts              // 墙钟/单调时钟、结束时间格式化
│   ├── errors.ts            // AppError → 本地化 message_key 映射
│   ├── i18n.ts
│   └── format.ts
├── store/
│   ├── session.store.ts     // Zustand（只读镜像 Rust 状态）
│   ├── plan.store.ts
│   └── settings.store.ts
├── components/
│   ├── ui/                  // Button, Card, Sheet, Toggle, Ring, Field, Toast(无声音)
│   ├── ring-timer.tsx       // 收缩环（SVG，1Hz）
│   ├── step-list.tsx
│   ├── blocker-grid.tsx     // 2×2 大按钮
│   ├── evidence-card.tsx
│   ├── ai-badge.tsx         // 「AI 生成」标识
│   ├── crisis-card.tsx      // 转介卡片
│   └── privacy-notice.tsx
├── features/
│   ├── capture/CaptureBar.tsx
│   ├── next-step/NextStepView.tsx
│   ├── breakdown/BreakdownPanel.tsx
│   ├── timer/TimerView.tsx
│   ├── blocker/BlockerFlow.tsx
│   ├── ledger/LedgerView.tsx + DayReview.tsx
│   ├── plan/EnergyPicker.tsx + PlanView.tsx
│   └── settings/SettingsView.tsx + ConsentFlow.tsx + PrivacyView.tsx
├── styles/
│   ├── tokens.css           // 颜色/间距/字号/动效（含高对比与色弱变体）
│   └── base.css
└── locales/
    ├── zh-CN.json
    └── en-US.json           // 预留，M2 启用
```

**前端约束**

- 四入口独立构建（Vite `rollupOptions.input`），capture 入口不得 import 任何 features（打包体积 ≤120KB gzip）。
- 组件层不直接调用 `invoke`，只通过 `features/*` 的 hook；错误统一渲染 `message_key`。
- 不使用前端持久化库（无 localStorage 业务数据）；窗口几何、主题缓存走 Rust settings。
- 所有 AI 文本渲染旁必须有 `AiBadge` 或「简化模式」标识（合规要求，见 4.5）。
- 状态更新以事件驱动：`useBarState()` 订阅 `bar://state`，不轮询。
- Tailwind 4 + Radix primitives；不自建设计系统组件库（MVP 阶段）。

### 3.9 性能预算

| 指标 | 目标（p50） | 上限（p95） | 测量方式 | 说明 |
|------|-------------|-------------|----------|------|
| 冷启动到主窗可见 | 800ms | 1.5s | `main` 首次 `pageshow` 打点 | 预热顺序：托盘 → main → bar/capture 延迟 |
| 托盘 + 热键就绪 | 1.0s | 1.8s | Rust 侧 `Instant` 打点 | 热键未就绪前的按键走「待注册」缓冲 |
| 热键按下 → 捕获窗可见 | 60ms | 120ms | 按下到 window `show()` 返回 | 依赖预创建隐藏窗口 |
| 输入回显延迟 | ≤16ms/键 | ≤33ms | WebView 帧间隔 | 捕获窗只用受控输入，无重渲染 |
| 规则拆解返回 | 30ms | 80ms | command 打点 | 纯本地 |
| AI 首 token | 1.2s | 3.0s | provider 流式首块 | 3s 后必返回规则结果 |
| 会话 tick 精度 | ±1s | ±2s | 单调时钟校正 | 1Hz，不 60Hz |
| 空闲内存（全应用） | 90MB | 130MB | Activity Monitor / 任务管理器 | Rust ≈35MB + 4 个 WebView ≈50–95MB |
| 安装包体积 | 12MB | 18MB（mac universal 25MB） | 构建产物 | 不含本地模型；模型作为可选下载（M2） |
| DB 写延迟 | 2ms | 5ms | actor 队列打点 | 单事务批量写 |
| 电量影响 | 后台仅 1 个 2s 定时器（全屏检测） | — | 能耗日志 | 无轮询、无高频动画 |

### 3.10 构建、发布与可观测性

- **Workspace**：根 `Cargo.toml`（`members = ["crates/*", "src-tauri"]`），`rust-toolchain.toml` 固定版本，`cargo fmt` + `clippy -D warnings`，SQL 扫描由 reviewer 人工 + `sqlx` 未使用（无迁移检查工具）。
- **CI（GitHub Actions）**：`lint`（fmt/clippy/eslint/tsc）→ `test`（Rust 单测 + Vitest）→ `build`（macOS universal / Windows x64）→ `sign`（按 tag 触发）；文案门禁词扫描在 lint 阶段。
- **版本与更新**：语义化版本 + `tauri-plugin-updater` 签名清单；更新通道 `stable` / `beta`。
- **可观测性**：本地结构化日志（`tracing`，滚动 7 天，默认不含用户文本，敏感字段只记长度/哈希）；崩溃日志脱敏；遥测默认关（opt-in 后仅事件名 + 枚举/数值）。
- **数据目录**：macOS `~/Library/Application Support/com.adhdrescue.app/`；Windows `%APPDATA%\ADHDRescue\`；含 `db.sqlite3`（WAL）、`logs/`、`draft.json`。

#### 3.10.1 Tauri capability 最小授权

| capability 文件 | 授予窗口 | 允许的命令集合 | 允许的插件权限 |
|-----------------|----------|----------------|----------------|
| `capabilities/capture.json` | `capture` | `capture_submit`、`capture_draft_get/save`、`crisis_check`、`window_show(self)` | 无（不使用 dialog/fs/http） |
| `capabilities/bar.json` | `bar` | `session_pause/resume/finish/extend`、`blocker_options`、`bar_toggle`、`window_show(self)` | 无 |
| `capabilities/main.json` | `main` | `task_*`、`breakdown_*`、`capture_submit`、`session_*`、`blocker_*`、`plan_*`、`review_*`、`evidence_list`、`compassion_get`、`crisis_check`、`window_show` | clipboard（进展快记） |
| `capabilities/settings.json` | `settings` | `settings_get/set`、`consent_set`、`privacy_export/delete_all`、`telemetry_event`、`crisis_check`、`window_show(self)` | dialog、fs（仅导出目标）、updater |
| `capabilities/global.json` | 主进程 | — | global-shortcut、autostart、notification、single-instance、tray（进程级，不暴露给 WebView） |

原则：每个 WebView 只能调用自己的命令集合；命令内部仍需二次校验调用方窗口 label（`window.label()`），防止能力文件被绕过。

---

## 四、数据与合规设计（对应交付要求 D）

> 合规是本产品能否上线的**前置条件**，不是收尾工作。本章每项均给出落地机制与对应的代码/界面落点，可直接作为法务与安全评审的输入。

### 4.1 数据分类分级

| 级别 | 数据 | 示例 | 存储位置 | 保护措施 |
|------|------|------|----------|----------|
| L1 公开 | 应用配置、版本号、主题 | 字号、热键 | SQLite `settings`（明文） | 无 |
| L2 内部 | 任务标题、步骤、时长、计划结构 | 「写周报」 | SQLite 明文 | 设备级文件权限（0600），不随备份上传 |
| L3 敏感个人信息 | 用户原始乱念（含情绪/健康线索）、卡点描述、证据备注、语音转写稿 | 「我今天焦虑得不行」 | SQLite 加密字段（`raw_input_enc` / `note_enc`） | AES-256-GCM 字段级加密，主密钥存 OS Keychain |
| L4 高危 | 危机事件内容、自伤表述原文 | 具体自伤表述 | **不持久化原文** | 仅存 `crisis_events` 元数据（层级 + 动作 + 时间） |
| L5 凭证 | LLM API Key、云 ASR 令牌 | — | OS Keychain / Credential Manager | 不落盘明文，不写日志 |

**判定依据**：卡点描述与情绪/能量状态可推断健康状况，落入《个人信息保护法》第 28 条的敏感个人信息（医疗健康类）（R17）。因此 L3 字段一律加密，且**默认不出设备**。

**数据处理清单（PIA 输入）**

| 处理活动 | 目的 | 数据类别 | 是否出境 | 保留期 | 用户控制 |
|----------|------|----------|----------|--------|----------|
| 本地任务管理 | 核心功能 | L2/L3 | 否 | 用户删除前 | 单条删除、全量删除 |
| 云端 AI 拆解 | 更细的步骤 | 输入经 PII 遮蔽后的任务标题（L3 部分） | 否（境内端点） | Provider 侧不保留（选型要求） | 可关闭（切规则模式） |
| 云端语音转写 | 语音输入 | 音频 + 转写（L3） | 否（M2 才开） | 请求即弃 | 单独同意 + 每次提示 |
| 遥测 | 产品改进 | 事件名 + 枚举/数值 | 否 | 90 天 | 默认关，可随时撤回 |
| 崩溃日志 | 稳定性 | 堆栈、版本、设备型号（无用户文本） | 否 | 30 天 | 默认关（与遥测共用开关） |
| 导出 | 用户自取 | L2/L3 | 用户自行决定 | — | 用户主动操作，含明文风险提示 |

### 4.2 本地优先存储策略 + PIA 要点

- **本地优先**：全部业务数据默认只存本机 SQLite；无账号体系、无强制登录、无云同步（M1 不做）。这直接减少出境与第三方共享风险。
- **最小化收集**：不采集通讯录、位置、设备标识；不申请无障碍权限（不使用输入监控，热键走系统 API）。
- **PIA 要点（提交法务评审的骨架）**：
  1. 处理目的特定、明确、合理（救援与自我管理）。
  2. 处理的必要性：为何需要原文（拆解质量）→ 说明 PII 遮蔽后可降级。
  3. 对个人权益的影响：低—中（可能推断健康状态），故采用加密 + 本地 + 不出境。
  4. 安全措施：字段加密、密钥隔离、最小权限 capability、日志脱敏、导出需用户确认。
  5. 保留期与删除：用户可即时删除；卸载后残留清理提示。
  6. 评估记录留存 ≥3 年（PIPL 第 56 条），文档编号 `PIA-ADHD-2026-001`。
- **存储实现约束**：`PRAGMA secure_delete=ON`；「删除全部数据」执行 `DROP` + 重建 + `VACUUM`；导出默认为**脱敏版**（标题保留、note 与 raw 需勾选「包含敏感内容」并二次确认）。

### 4.3 单独同意流程设计

| 同意项 | 触发时机 | 文案要点（不诱导、不捆绑） | 拒绝后降级 |
|--------|----------|---------------------------|-----------|
| `sensitive_health` 敏感个人信息处理 | 首次捕获提交前（一次性，可随时撤回） | 「你输入的内容可能涉及情绪或健康状态，属于敏感个人信息。我们只在本机加密保存，用于给你拆解任务。你可以拒绝，届时只能使用不含原文的简化模式。」 | 捕获改为**不保存原文**（仅保存解析后的步骤与时长，丢弃 raw）；账本 note 不可用 |
| `cloud_llm` 云端 AI | 首次点击「拆细一点」或首次需要 AI 时 | 「为生成更细的步骤，需要把这段文字（已隐藏链接/号码）发送给境内的 AI 服务。不发送也能用规则拆解。」 | 全部规则模式（`InferenceMode::Rule`），界面标注「简化模式」，无付费诱导 |
| `cloud_asr` 云端语音 | 用户切到云端转写时 | 「云端转写会把录音发给境内服务商。默认本地转写不联网。」 | 保持本地 Whisper |
| `telemetry` 遥测 | 设置页，永不默认开启 | 「发送匿名使用统计（不含你写的内容），帮助我们改进。」 | 不发送，功能不受影响 |

**流程实现（`consent_gate.rs`）**

```text
命令入口 → consent_gate::require(consent_id, version)
  ├─ consents 表缺失/版本过期 → 返回 E010 { consent_id, copy_version }
  ├─ UI 渲染同意卡片（独立弹层，非勾选捆绑；拒绝按钮与同意按钮同等视觉权重）
  ├─ 同意 → consent_set(id, version, true) 写 granted_at + copy_version（合规证据）
  └─ 拒绝 → 写 granted=0，命令按其降级策略执行（不报错阻断主流程）
```

**约束**：同意与权益不捆绑（拒绝云 AI 不影响免费功能使用）；同意文案版本化，文案更新需重新征得同意；撤回后立即生效并删除对应的缓存密文（`ai_cache` 中标记该用户内容整表清空）。

### 4.4 危机内容识别与转介

**三层判定（`rules/crisis.rs` + `llm` 语义层）**

```text
层 1｜本地关键词与模式（始终启用，同步 <5ms）
  · 中文词表：自杀/轻生/不想活/结束生命/自伤/割/跳楼/吞药/一了百了 等（含常见变体、谐音、空格规避归一化）
  · 英文兜底：kill myself / suicide / self-harm / end my life
  · 正则：频次/意图组合（"不想活" + 第一人称），排除否定语境（"我不会自杀" → 降级为非危机，仍记录但不上报）
  · 命中 → 直接返回 CrisisVerdict::Referral，短路后续全部流程

层 2｜语义判定（云端可用时，可选；本地关闭时跳过）
  · 仅在层 1 未命中、且文本含情绪强信号（崩溃/绝望/撑不住/没意义）时触发一次轻量分类
  · 输出三档：none / concern / crisis；concern → 展示温和资源卡（不阻断）；crisis → 转介
  · 语义判定失败/超时 → 按 none 处理（不误阻断），层 1 已兜底

层 3｜用户主动上报
  · 转介页提供「我需要帮助」入口；不要求填写内容
```

**强制转介流程（不做对话安抚）**

1. 界面立即切换为独立 `CrisisCard`（覆盖当前流程，不可被 Esc 关闭，只能点「我知道了」返回主窗）。
2. 文案固定（不 AI 生成）：「你刚才写的内容让我担心你的安全。我不是医疗专业人员，不能替代帮助。请立即联系：**全国心理援助热线 12356**（24 小时）/ **北京心理危机研究与干预中心 010-82951332** / 紧急情况拨打 **120**。如果你愿意，也可以联系你信任的人。」
3. 提供三个动作：`拨打热线`（macOS `tel:` / Windows `ms-settings:` 打开电话应用）、`保存这段文字（本地加密）`、`返回`。
4. **绝不**：不追问细节、不长对话、不给建议、不评价、不承诺保密、不发网络请求（防止危机文本出境）。
5. 记录：`crisis_events(layer, action, created_at)`，不存原文；用于产品安全审计与合规举证。
6. 若危机表达出现在会话中途（Running 时输入「进展快记」）→ 同样触发，但会话不强制终止（避免把用户留在无人陪伴状态），转介卡覆盖，会话继续后台计时。

**词表维护**：`rules/crisis/lexicon_zh.txt` 作为数据文件，可热更新（签名校验），更新不涉及代码发版；每次更新需心理专业顾问复核（记录在 `05-knowledge` 或产品侧文档）。

### 4.5 AI 内容标识与「非医疗」呈现

| 要求 | 实现 |
|------|------|
| AI 生成标识 | 所有 AI 产出的文本旁渲染 `AiBadge`（「AI 生成」小标，`aria-label` 完整）；规则模式渲染「简化模式」标识；两者均不可关闭 |
| 可编辑 | 拆解步骤、解药文案、自我关怀话术均可在展示层直接编辑，编辑后标识变为「AI 生成 · 已编辑」 |
| 可重生成 | 「重新整理」按钮常驻（≥1 次，上限 3 次后转规则，避免骚扰与成本） |
| 训练开关 | 设置页提供「不将我的输入用于模型训练」默认开启（选型上要求 Provider 合同承诺不训练） |
| 免责声明 | 首启一次全屏确认（需主动勾选「我已了解这不是医疗工具」）；「关于」页常驻；每次危机转介卡片附带 |
| 医疗宣称门禁 | CI 扫描 `src/locales/*.json`、`rules/copy/*` 与营销站点词表：`治疗|诊断|疗效|治愈|康复|症状改善|临床|处方|药物` → 构建失败 |

### 4.6 未成年人防护

| 措施 | 实现 |
|------|------|
| 年龄声明 | 首启要求选择年龄段（<18 / ≥18 / 不愿说）；<18 → 阻断使用并展示说明（不收集更多信息） |
| 技术阻断 | `settings.age_gate = blocked_minor` 持久化；后续启动直接显示阻断页；无「家长模式」入口（Out of Scope） |
| 商店分级 | macOS 17+ / Windows 对应年龄分级；应用描述明确「成人自我管理工具」 |
| 文案约束 | 不使用面向学生群体的营销素材（避免变相吸引未成年人）；可见文案不含校园场景诱导 |
| 依据 | TC260-003 第 7 条 a 项 4 要求采取技术措施防止未成年人使用（R17） |

### 4.7 数据出境判断与 LLM 选型约束

| 判定项 | 结论 |
|--------|------|
| 默认配置是否出境 | **否**：默认 Provider 为境内 OpenAI 兼容端点，数据在境内处理 |
| 何时构成出境 | 用户手动选择海外 Provider 或本地模型下载海外权重（后者不涉及个人信息） |
| 出境前置条件 | 仅在所有以下满足时开放：① 用户显式选择 ② 单独同意（独立于 `cloud_llm`） ③ 完成出境安全评估/标准合同备案 ④ 产品内提示「数据将传输至境外」 |
| Provider 选型约束（合同/SLA 层面） | ① 境内主体、境内机房 ② 承诺不使用用户数据训练 ③ 支持 `response_format` 结构化输出 ④ 支持流式 ⑤ 具备内容安全审核能力 ⑥ 保留期 ≤30 天且有删除 API ⑦ 价格可按 token 结算 |
| MVP 供应商策略 | 抽象 `LlmProvider` trait + 单一默认实现（配置化 base_url/model/key），商务上签 1 家主供应商 + 1 家备用（只换配置不改代码） |
| 本地模型（M2） | 可选下载（约 1.5–3GB），完全离线，作为隐私敏感用户路径；不影响默认体验 |

**注意**：语音转写默认本地（Whisper.cpp），是「不出境 + 不上传音频」最稳的路径；云端 ASR 仅在用户单独同意后启用。

### 4.8 日志与埋点脱敏

| 类别 | 允许 | 禁止 |
|------|------|------|
| 应用日志（`tracing`） | 事件类型、耗时、错误码、窗口 label、DB 耗时、AI provider 状态 | 用户输入原文、note、语音稿、任务标题、API Key |
| 敏感字段调试 | 仅记录 `len` 或 `sha256[:8]` | 任何明文片段 |
| 崩溃日志 | 堆栈、版本、OS、CPU 架构、崩溃线程 | 内存转储中的用户数据（关闭完整 dump） |
| 遥测事件 | `capture_submitted{mode, latency_bucket}`、`session_finished{reason, minutes_bucket}`、`blocker_selected{type}`、`ai_fallback{code}` | 自由文本、任务标题、时间戳精确到秒、设备标识 |
| 存储 | 本地滚动 7 天，不上传 | 远程日志服务（M1 不做） |
| 埋点实现 | `telemetry_event` 命令内二次过滤：`props` 只允许 `Scalar`（数字/布尔/枚举白名单字符串，长度 ≤32），非法丢弃并记 `E001` | — |

---

## 五、实施路线图（对应交付要求 E）

> 三阶段递进，每阶段独立可演示、可验收、可停。人月按「1 名全栈 Rust+前端」折算（含设计、测试、合规文档，不含法务外部成本）。

### 5.1 M0 · 可用原型（8 周，4.5 人月）

**目标**：验证「热键捕获 → 规则拆解 → 下一步 → 计时 → 悬浮条」闭环是否真的让用户动起来；不含 AI 云端、不含付费、不含账本完整形态。

| 范围 | 内容 |
|------|------|
| 必做 | Tauri 骨架 + 4 窗口；全局热键 + 捕获条；SQLite 基础表（tasks/steps/sessions/settings）；**规则拆解**（动词库 100 词条 + 模板）；单一下一步视图；计时器（收缩环 + 结束时间 + 超时三选一）；悬浮条（含全屏隐藏）；托盘 + 单实例；崩溃草稿恢复 |
| 简化 | 卡点诊断仅 2 类（太大/没电）；账本仅「最近 7 天完成列表」；无规划页（默认从待处理箱取） |
| 不做 | 云端 AI、语音、付费、导出、通知、自动更新、英文 |
| 验收标准 | ① 启动到第一件事 ≤3 步 ≤10s（手动计时 10 次，p95 达标）② 热键到捕获窗 p95 ≤120ms ③ 连续 3 天自用不崩 ④ 规则拆解可读性抽测 ≥70%（10 人 30 条）⑤ 内存 p95 ≤130MB |
| 里程碑/闸门 | **G0**：自用 5 人 × 3 天，若「主动启用率」<40% 或「捕获→开始」转化 <50%，暂停扩功能，先修链路 |

### 5.2 M1 · MVP 商业化（12 周，11 人月）

**目标**：可公开发布的 Freemium 产品，具备完整四大模块、AI 增强、合规闭环与付费。

| 范围 | 内容 |
|------|------|
| 必做 | AI 拆解（L1/L2/L3 + 流式 + Schema 校验 + 缓存 + 预算）；四类卡点诊断完整解药；证据账本 + 日终收尾 + 自我关怀话术；能量自适应规划（2 分钟流程）；设置全量；悬浮条展开态；通知（默认关）；导出/删除全部数据；同意流程（4 项）；危机三层（关键词 + 语义可选）；AI 标识；未成年人阻断；文案门禁；签名 + 公证 + 自动更新；遥测 opt-in；Windows 构建与安装器 |
| 付费 | 许可证密钥 + 官网收银台（微信/支付宝扫码）；Free 限 AI 40 次/天 + 账本 7 天视图；Pro 解锁 400 次/天 + 完整账本 + 数据导出 + 主题 |
| 不做 | 云同步、日历导入、本地模型、语音云端转写、英文界面、Linux |
| 验收标准 | ① 四大模块端到端可用（每条走查脚本 ≤3 步）② AI 失败率 <5% 且全部降级可用 ③ 危机用例集 100% 转介（不得误安抚） ④ 崩溃率 <0.5%/日活 ⑤ 冷启动 p95 ≤1.5s ⑥ 合规清单全过（PIA 完成、免责声明、同意流、标识、未成年人阻断）⑦ 内测 50 人 4 周留存 ≥25% |
| 里程碑/闸门 | **G1（合规闸门）**：未完成 PIA 与法律意见，不得对外发布；**G2（商业闸门）**：内测付费转化 ≥5% 再启动正式推广 |

### 5.3 M2 · 增强（16 周，10 人月）

**目标**：提升留存与隐私敏感用户覆盖，扩展平台与本地化。

| 范围 | 内容 |
|------|------|
| 必做 | 本地小模型（可选下载，拆解/话术离线）；云端语音转写（单独同意）；ICS 单向导入；账本回顾增强（周视图、价值观锚定卡片）；陪跑音景（可选，不做真人加倍）；i18n en-US + 区域合规开关；Linux 实验构建；SQLCipher 全库加密（可选迁移） |
| 可选 | 移动端伴侣（只读查看今日任务，无完整功能）；团队/企业版 |
| 不做 | 日历双向同步、社区、真人匹配、家庭/家长端、用药管理 |
| 验收标准 | ① 本地模型在 M 系 8GB 设备上首 token ≤2.5s ② 周回顾页使用率 ≥15% ③ 英文界面完成度 100% ④ 云端语音单独同意流程通过法务复核 |
| 里程碑/闸门 | **G3**：M2 功能若使空闲内存 >180MB 或冷启动 >2.5s，回退该功能 |

### 5.4 「不做」清单（全阶段）

| 阶段 | 明确不做 |
|------|----------|
| M0 | AI、付费、语音、导出、通知、同步 |
| M1 | 云同步、日历双向、本地模型、英文、Linux、移动端 |
| M2 | 社区/社交、真人身体加倍、青少年家长端、用药提醒、诊断量表、HIS 对接 |

### 5.5 关键里程碑一览

| 里程碑 | 时点 | 判定物 |
|--------|------|--------|
| G0 原型可用闸门 | M0 第 8 周 | 5 人 3 天自用数据 + 链路转化率 |
| G1 合规闸门 | M1 第 8 周 | PIA 报告、法律意见书、危机用例集测试记录 |
| G2 商业闸门 | M1 第 12 周 | 50 人内测留存 + 付费转化 |
| M1 公开发布 | M1 结束 | 签名安装包 + 隐私政策 + 用户协议 + 免责声明 |
| G3 性能闸门 | M2 中 | 内存/启动回归基线 |

---

## 六、风险清单（对应交付要求 F）

| # | 风险 | 概率 | 影响 | 缓解措施 | 触发后的回退方案 |
|---|------|------|------|----------|------------------|
| 1 | AI 拆解质量不稳定（步骤不可执行/幻觉） | 高 | 核心体验崩塌 | Schema + 语义校验；规则先返回；用户可编辑；3 次后强制规则；每日抽样人工评估（20 条/天） | 关闭默认 AI 增强，全量规则模式；对外发布「快速模式」；恢复前仅内测 |
| 2 | 合规成本超预期（PIA/出境/备案） | 中 | 上线延期 | 默认全本地 + 境内 Provider；不做出境；同意流前置设计；法务与开发并行 | 砍掉云端 AI 与云 ASR，只发离线版（M0 范围即可发布） |
| 3 | 桌面端留存低（2 周流失） | 高 | 商业失败 | 悬浮条常驻 + 一次日终轻触达（非推送）；首启 3 步出结果；低能量日不惩罚；内测期每周 1 次访谈 | 收缩为「计时 + 捕获」最小工具，降低维护成本；或转为订阅前一次性买断 |
| 4 | 危机场景漏判或误判 | 中 | 法律与伦理风险 | 三层判定；词表双周一审；误判降级不阻断；转介文案固定；不做长对话 | 增加「语义层强制启用」（不依赖用户开关）；上线前完成危机用例 200 条回归 |
| 5 | 热键/窗口层级在真实环境失效（输入法、全屏、安全软件） | 中 | 核心入口不可用 | 双平台真机矩阵；兼容模式；备选热键；全屏默认隐藏策略 | 提供托盘入口作为等价路径（点击托盘即捕获）；文档明确排障步骤 |
| 6 | 性能不达标（内存/启动） | 中 | 用户卸载 | 捕获窗与悬浮条独立小入口；无重型依赖；1Hz 动画；预算纳入 CI 基线 | 关闭悬浮条动效与透明；悬浮条改为静态托盘文本 |
| 7 | 付费转化不足 | 中 | 收入模型失效 | 核心链路永久免费获客；Pro 聚焦账本与 AI 配额；定价 A/B（3 档） | 转为一次性买断 + 可选打赏；或企业/学校授权（仅成人） |
| 8 | Provider 条款变化（禁止心理健康场景/涨价） | 低 | 服务中断 | Provider 抽象 + 双供应商配置；缓存层；成本上限 | 切换到备用 Provider（改配置不发版）；降级规则模式 |
| 9 | 「自我关怀」话术被认为敷衍/冒犯 | 中 | 信任受损 | 严格结构约束 + 规则模板；用户可关闭该模块；内测收集反感样本 | 关闭 AI 话术，仅保留事实型账本 |
| 10 | 团队规模不足（单点依赖） | 中 | 进度风险 | 模块按 crate 边界拆分（见 execution-plan）；文档驱动；CI 门禁 | 优先交付 M0 闭环并冻结范围；外包仅限 UI 视觉 |
| 11 | 应用商店/签名/公证问题 | 低 | 发布阻塞 | 提前 4 周走签名与公证；Windows 签名证书早采购 | 内测走未签名包（仅受限分发），正式包补签 |
| 12 | 用户误解为医疗产品 | 中 | 监管风险 | 全链路宣称纪律 + CI 词表扫描 + 首启免责 + 关于页 | 下架相关文案与模块；向应用商店提交说明函 |

---

## 七、测试策略（供后续 TASK-04 参考，不在本阶段执行）

| 层级 | 范围 | 关键用例 | 通过标准 |
|------|------|----------|----------|
| 单元（Rust） | `adhd-domain` 状态机、`rules` 拆解/估时/容量/危机词表、`llm::validate` | 任务状态非法迁移拒绝；四类卡点映射；能量→容量；危机词 200 条正/负例；Schema 非法输出拒绝 | 覆盖率 ≥80%（domain/rules），无 flaky |
| 单元（前端） | `lib/time`、`lib/errors`、`ring-timer` | 结束时间跨日；错误码→文案；1Hz 渲染 | 覆盖率 ≥60% |
| 集成（Rust） | `adhd-store` 仓储 + 迁移 + 加密；命令层 | 迁移幂等；加密往返；并发写无 BUSY；`session_finish` 单事务 | 全绿，无 SQL 非参数化（人工审查） |
| 契约 | 36 条 Tauri command | 类型与 `api-docs.md` 一致；错误码覆盖 | 100% 命令有文档条目 |
| E2E（桌面） | tauri-driver / Playwright + WebDriver | 热键捕获→开始→结束→账本；卡点四选一；低能量规划；危机转介；全屏隐藏 | 核心 8 条脚本全绿（双平台） |
| 手工/探索 | 输入法、多显示器、睡眠唤醒、安全软件 | 清单 20 项 | 无阻断级缺陷 |
| 合规 | 危机用例集、同意流、导出删除、未成年人阻断 | 200 条危机语料；4 项同意拒绝路径；删除后无残留 | 100% 符合 4.3–4.6 |

---

## 八、遗留问题与待决策

| # | 问题 | 状态 | 建议 |
|---|------|------|------|
| 1 | 云同步是否进 M1 | 已决：不进 | 本地优先，M2 评估 |
| 2 | AI 走云端还是本地 | 已决：默认云端境内 + 规则兜底，本地模型 M2 可选 | 见 4.7 |
| 3 | 首发定价三档 | 待产品决策 | Free（核心链路）/ Pro ￥28/月 或 ￥198/年 / 买断 ￥398 |
| 4 | 默认热键在中文输入法下是否冲突 | 待真机验证 | M0 阶段验证，必要时改 `⌃⌥Space` |
| 5 | 危机语料库来源与专业顾问 | 待采购 | 上线前 4 周完成，纳入 G1 |
| 6 | 是否需要中国大陆 ICP/备案（若官网含下载与支付） | 待法务 | 官网与收银台需评估经营性备案 |
| 7 | Windows 全屏独占检测的兼容性覆盖 | 待验证 | M1 前做 10 款常见游戏/播放器测试 |

---

## 附录 A · 命令契约摘要

> 完整 36 条命令的请求/响应字段、错误码与事件映射见 `03-code/api-docs.md`（由 PT-06 产出）。本附录只给出契约设计原则与命名空间。

- 命名空间：`capture.*` / `task.*` / `breakdown.*` / `session.*` / `blocker.*` / `plan.*` / `review.*` / `settings.*` / `privacy.*` / `system.*`
- 全部返回 `Result<T, AppError>`；`AppError.code` 见 3.3.1 错误码表。
- 全部事件名以 `域://动作` 形式（见 3.2 事件表）。
- 前端类型由 `tauri-specta` 自动生成到 `src/lib/ipc.ts`，禁止手写重复类型。

## 附录 B · 关键文件与模块索引

| 关注点 | 位置 |
|--------|------|
| 状态机 | `crates/adhd-domain/src/{task,session}.rs` |
| SQL DDL | `crates/adhd-store/src/migrations/0001_init.sql` |
| 规则引擎 | `crates/adhd-intelligence/src/rules/` |
| Prompt 与校验 | `crates/adhd-intelligence/src/llm/{prompt,validate}.rs` |
| 命令层 | `crates/adhd-shell/src/commands/` |
| 平台差异 | `crates/adhd-shell/src/platform/{macos,windows}.rs` |
| 悬浮条 | `src/features` 无 bar 专属目录 → `src/bar.tsx` + `src/components/ring-timer.tsx` |
| 合规文案 | `src/locales/zh-CN.json`、`src/components/{crisis-card,ai-badge,privacy-notice}.tsx` |
| 危机词表 | `crates/adhd-intelligence/src/rules/crisis/lexicon_zh.txt` |


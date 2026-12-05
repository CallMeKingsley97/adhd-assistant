---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: CODE-REVIEW
author: 全应用代码审查合并报告员
date: 2026-12-04
run_mode: manual
baseline: 6e033bddd253d1d33701a6e4d2003507d6f21491
app_version: 0.6.0
review_result: FAILED
confirmed_bugs: 24
severity_counts:
  P0: 5
  P1: 19
evidence_status: 源码确认，未逐条运行复现
---

# ADHD Rescue v0.6.0 全应用 bug 审查报告

## 结论与阅读说明

**审查结论：FAILED。确认 24 个独立问题，其中 P0 5 项、P1 19 项；23 项涉及真实应用路径，1 项仅影响浏览器 mock/预览环境。** 严重问题集中在临时密钥下的敏感字段持久化、危机预检可靠性，以及云端 AI 的删除、撤回和脱敏边界。其余问题影响步骤推进、计时与日期、计划保存、任务入口和多窗口状态。

本报告对应提交 `6e033bddd253d1d33701a6e4d2003507d6f21491`、应用版本 `0.6.0`。三份调查报告经两份独立证据复核后合并；下列每项的“源码确认”均指已沿正常入口核对调用方、状态转换及补偿分支，**没有逐条运行复现，也没有在真实用户环境确认发生率**。P0 采用仓库规则中的严重安全、数据丢失或生产事故风险口径；P1 为需要修复的明确功能或错误处理缺陷。

审查工作已完成，应用仍存在需修复问题，因此结果为 FAILED。用户只授权审查和文档交付，**没有授权本轮修复，不进入自动修复流程**。尚未执行的独立验证阶段不能写作“测试通过”；其结果待补入预定的[现有检查验证报告](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/04-e2e/review-validation-report.md)。

下列“触发”用于说明正常操作下的可达条件，并非本轮操作记录。未来若需运行验证，应使用独立、可丢弃的虚构测试资料和隔离时钟/平台替身；涉及清空、退出、密钥失败和校时的场景不得对真实用户资料或系统环境执行。安全项仅给出防御性根因和修复方向，不提供故障载荷或利用命令。

| 来源 | 独立问题 | P0 | P1 | 真实路径 | 仅 mock |
| --- | ---: | ---: | ---: | ---: | ---: |
| 领域与存储 DS-01～DS-09 | 9 | 1 | 8 | 9 | 0 |
| AI/隐私/桌面 AI-001～AI-005 | 5 | 4 | 1 | 5 | 0 |
| 前端 FE-001～FE-010 | 10 | 0 | 10 | 9 | 1 |
| **合计** | **24** | **5** | **19** | **23** | **1** |

“完成后不推进步骤”由 DS-02 主责，前端交叉发现不另计；“计划 AI 候选集不一致”由 FE-010 主责，AI 分流交叉发现不另计；临时密钥问题也仅在 DS-01 计数。DS-08 仅保留有明确承诺的 45 分钟久坐提醒，日终设置的行为预期留在附录。下表是最终编号与来源的完整对应。

## 快速索引

| 最终编号 | 等级 | 来源 | 适用范围 | 问题 |
| --- | --- | --- | --- | --- |
| [BUG-001](#bug-001) | P0 | DS-01 | 真实路径 | 钥匙串降级时用一次性密钥写入永久敏感字段 |
| [BUG-002](#bug-002) | P0 | AI-001 | 真实路径 | 危机预检的 UTF-8 上下文切片可能终止应用 |
| [BUG-003](#bug-003) | P0 | AI-002 | 真实路径 | 清空数据后同进程仍保留旧 AI 配置和凭据 |
| [BUG-004](#bug-004) | P0 | AI-003 | 真实路径 | 撤回/关闭云端后，尚未发送的队列与重试仍可发送 |
| [BUG-005](#bug-005) | P0 | AI-004 | 真实路径 | 中文邻接证件号可能未被完整脱敏 |
| [BUG-006](#bug-006) | P1 | DS-02 | 真实路径 | “做完了”不完成关联步骤，下一步反复出现 |
| [BUG-007](#bug-007) | P1 | DS-03 | 真实路径 | 本地日期按 UTC 日查询，账本和回顾错位 |
| [BUG-008](#bug-008) | P1 | DS-04 | 真实路径 | 再次暂停后的时间轴终点越过当前时刻 |
| [BUG-009](#bug-009) | P1 | DS-05 | 真实路径 | 启动缓冲内取消仍写入证据和实际时长 |
| [BUG-010](#bug-010) | P1 | DS-06 | 真实路径 | 重启自动把应用关闭期间计为专注 |
| [BUG-011](#bug-011) | P1 | DS-07 | 真实路径 | “导出全部”遗漏一年以前的证据 |
| [BUG-012](#bug-012) | P1 | DS-08，已收窄 | 真实路径 | 已承诺的 45 分钟久坐提醒没有执行路径 |
| [BUG-013](#bug-013) | P1 | DS-09 | 真实路径 | 墙钟校正改变会话累计时长 |
| [BUG-014](#bug-014) | P1 | AI-005 | 真实路径 | 本地规则的细粒度拆解达不到标注步数 |
| [BUG-015](#bug-015) | P1 | FE-001 | 真实捕获窗 | 结果交接主窗后不复位，下次呼出仍是旧结果 |
| [BUG-016](#bug-016) | P1 | FE-002 | 真实路径 | 调整计划静默移除未展示的旧计划条目 |
| [BUG-017](#bug-017) | P1 | FE-003 | 真实路径 | 最新 100 条任务窗口挤掉旧未完/暂存任务入口 |
| [BUG-018](#bug-018) | P1 | FE-004 | 真实路径 | 计时中的卡点解药再次 start，与活动会话冲突 |
| [BUG-019](#bug-019) | P1 | FE-005 | 真实路径 | 暂停恢复后预计结束时间与剩余时长不一致 |
| [BUG-020](#bug-020) | P1 | FE-006 | 真实路径 | 清空数据后，已挂载记录/时间页保留旧快照 |
| [BUG-021](#bug-021) | P1 | FE-007 | 真实路径 | 主窗跨午夜后继续展示昨日计划 |
| [BUG-022](#bug-022) | P1 | FE-008 | **仅浏览器 mock/预览** | 拆解 mock 返回字符串，触发假错误与关联失效 |
| [BUG-023](#bug-023) | P1 | FE-009 | 真实轻量窗口 | 捕获窗和悬浮条不同步外观设置 |
| [BUG-024](#bug-024) | P1 | FE-010 | 真实路径 | AI 合法草稿无法引用页面已选中的特定任务 |

## P0：严重安全、数据安全与可靠性问题

<a id="bug-001"></a>
### BUG-001 · P0 · 钥匙串降级时，一次性密钥仍可写入永久敏感字段

**位置：**主位置 [crypto.rs:106](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/crypto.rs:106)；关联[真实库启动 state.rs:34](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/state.rs:34)、[可写 actor 启动 :47](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/state.rs:47)、[加密入口 crypto.rs:169](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/crypto.rs:169)、[任务写入 tasks.rs:84](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/tasks.rs:84)。

**前提与触发：**某次正常启动时钥匙串暂不可用或授权失败，用户随后正常保存捕获、草稿、结束备注或 AI 配置，再退出重启。隔离验证应模拟钥匙串失败，不能改动用户钥匙串。

**预期、实际与根因：**保存成功应代表敏感内容可跨重启恢复。当前降级生成仅在进程内保存的随机密钥，但真实 SQLite 仍保持完整写权限，加密入口不限制该模式。进程结束后密钥消失，降级期间新写入或覆盖的敏感字段无法解密；恢复原钥匙串密钥也不能恢复它们。影响限于这些加密字段，任务标题与结构可能保留，不能解释为整库丢失。

**确认与方向：**源码确认，未注入真实钥匙串故障。将临时密钥模式与永久敏感写权限联动，采用可恢复降级或明确拒写；以隔离的跨重启保存闭环验证恢复能力。

<a id="bug-002"></a>
### BUG-002 · P0 · 危机预检的 UTF-8 上下文切片可能终止应用

**位置：**主位置 [crisis.rs:155](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/rules/crisis.rs:155)；关联[判定入口 :323](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/rules/crisis.rs:323)、[捕获 capture.rs:51](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/capture.rs:51)、[聊天 plan_chat.rs:60](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs:60)、[release panic 配置 Cargo.toml:62](/Users/kingsley/Documents/code/rust/adhd-assistant/Cargo.toml:62)。

**前提与触发：**用户在捕获或规划对话中输入合法 Unicode 文本，危机预检需要提取相关上下文。这里只描述输入类别和防御条件，不提供触发文字、载荷或字节布局。

**预期、实际与根因：**所有合法 UTF-8 输入都应稳定返回判定，必要时交付转介卡。`educational_context` 直接按计算出的字节范围切片，没有保证两端字符边界；不合法的字符串索引会 panic。相邻否定判断的边界保护不能保护先执行的这一函数。正常 IPC 会同步经过它，release 的 abort 配置可能使整个桌面进程终止，中断响应及转介。

**确认与方向：**源码确认，未运行故障输入或桌面复现。统一使用安全字符窗口或字符迭代，保证两端边界；后续以 Unicode 性质回归验证任意合法输入不 panic。

<a id="bug-003"></a>
### BUG-003 · P0 · 清空数据后，同进程仍保留旧 AI 配置和 API Key

**位置：**主位置 [privacy.rs:82](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/privacy.rs:82)；关联[只重置用量 :87](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/privacy.rs:87)、[provider 持有 ai_runtime.rs:162](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs:162)、[重新同意 settings.rs:182](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/settings.rs:182)、[可用性 llm.rs:243](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/llm.rs:243)、[聊天取 runtime plan_chat.rs:66](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs:66)。

**前提与触发：**隔离资料中曾保存并启用模型；执行“删除全部数据”后不重启，在同一进程重新同意云端，再使用规划聊天。此路径无需重新保存模型或使用环境变量配置。

**预期、实际与根因：**清空应同时撤去内存中的旧配置与凭据，重新配置前模型应不可用。删除路径清表并恢复默认设置，却只对旧 AI 重置用量，没有清槽或重建。旧 provider 仍持有 Key；可用性查询仍认可它，默认云开关与重新同意满足后续门禁，聊天继续使用已删除的服务配置。

**确认与方向：**源码确认，未使用真实 Key 或网络。未重新同意的新调用仍受门禁阻拦，本条不主张该门禁失效。删除时清空运行时，并让持有旧引用的请求失效；配置列表、可用性和 provider 生命周期应同步。

<a id="bug-004"></a>
### BUG-004 · P0 · 撤回同意或关闭云端后，尚未发送的队列与重试仍可发送

**位置：**主位置 [ai_runtime.rs:253](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs:253)；关联[重试发送 :293](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs:293)、[聊天等待 :359](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs:359)、[并发队列 budget.rs:224](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/budget.rs:224)、[初始门禁 breakdown.rs:102](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/breakdown.rs:102)、[撤回 settings.rs:187](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/settings.rs:187)。

**前提与触发：**已同意并启用云端时正常发起请求，部分请求等待并发位或失败重试；用户随后成功撤回同意或关闭云开关。隔离验证需使用阻塞/重试 provider 替身，不发送真实内容。

**预期、实际与根因：**撤回成功后，尚未发送的内容及后续重试都应停止。当前只在 route 入口检查授权，随后独立任务克隆旧 runtime；等待预算和退避后，实际调用 provider 前不再检查当前授权，也没有取消通知。仍处于有效等待期的旧请求可以继续发送并消耗调用。

**确认与方向：**源码确认异步可达性，未运行并发网络复现。已经发出的内容无法追回，不属于本条证明。以授权/配置版本贯穿请求生命周期，在取得并发位和每次发送前复核，撤回时取消未发送任务及后续重试。

<a id="bug-005"></a>
### BUG-005 · P0 · 中文邻接的证件号可能未被完整脱敏

**位置：**主位置 [sanitize.rs:77](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/sanitize.rs:77)；关联[替换顺序 :18](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/sanitize.rs:18)、[增强输入 ai_runtime.rs:261](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs:261)、[发送 :302](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs:302)、[聊天输入 plan_chat.rs:89](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs:89)。

**前提与触发：**用户已授权并启用云端，在任务或聊天中自然书写证件号，号码与中文标签/正文紧贴，没有分隔。此处不列真实个人资料或发送样例。

**预期、实际与根因：**号码应整体替换并加入完整片段回显检查。当前证件规则依赖默认 Unicode 词边界；锁定 regex 的该语义把中文与数字都视作 word 字符，邻接处不形成边界，证件规则因而可能不匹配。后续手机号规则可能遮住局部，但不保证覆盖完整号码；不存在相应手机号形状子串时，号码可完整保留，完整片段也不会进入回显列表。

**确认与方向：**源码及锁定依赖语义确认，未处理真实 PII 或调用网络；不能扩大为所有证件号都会完整泄露。改用明确的数字序列边界和完整片段保护，验证中文邻接、分隔及手机号相邻场景。

## P1：功能与状态一致性问题

<a id="bug-006"></a>
### BUG-006 · P1 · “做完了”不完成关联步骤，下一步反复出现

**位置：**主位置 [sessions.rs:388](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:388)；关联[结束事务 :332](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:332)、[结束映射 session.rs:157](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/session.rs:157)、[步骤完成函数 steps.rs:221](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/steps.rs:221)、[下一步选择 next-step-view.tsx:82](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/next-step/next-step-view.tsx:82)。

**前提与触发：**虚构任务含一个或多个步骤，正常启动首个未完成步骤，在结束界面选择“做完了”，再进入下一步。

**预期、实际与根因：**结束应完成所关联步骤，并按剩余步骤推进任务。真实事务虽然收到 Completed 结果，却只写会话与证据，恒把任务设为 ready，没有更新步骤完成时间；独立的步骤完成函数没有生产调用补偿。前端继续查找首个未完成步骤，因此重复选中刚做完的步骤，全部步骤做完也无法沿此路径得到正确完成状态。mock 中有相应推进，不能用预览表现代表桌面真实行为。

**确认与方向：**源码确认，未运行会话。将关联步骤完成、任务状态计算和结束落账放入同一事务，事件广播实际新状态；同时核对计划读取及真实/mock 完成契约。本根因仅计一次。

<a id="bug-007"></a>
### BUG-007 · P1 · 本地日期按 UTC 日查询，账本与日回顾错位

**位置：**主位置 [evidence.rs:95](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/evidence.rs:95)；关联[范围查询 :140](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/evidence.rs:140)、[分钟统计 :187](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/evidence.rs:187)、[UTC 午夜工具 mod.rs:53](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/mod.rs:53)、[本地日期调用 ledger-view.tsx:31](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/ledger/ledger-view.tsx:31)、[真实时间写入 sessions.rs:376](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:376)。

**前提与触发：**非 UTC 时区使用应用，记录发生在本地日界与 UTC 日界之间，随后查看本日账本/回顾。可在隔离日期 fixture 中验证，无需改系统时区。

**预期、实际与根因：**本地“今天”应包含该本地日期的真实记录。前端传本地日历日，仓储却将其直接解释为 UTC 午夜区间；结束记录保存真实 UTC 时间，并未预偏移归属日。于是边界内记录被漏出本日或归入相邻日，分钟统计也随之偏差。时间页已转换本地午夜，两个页面还会对同日给出不同口径。

**确认与方向：**源码确认，未执行时区场景。统一日期契约，将本地日起止转换为 UTC 半开查询范围，保留真实事件时间戳；覆盖正负偏移及夏令时边界。

<a id="bug-008"></a>
### BUG-008 · P1 · 恢复后再次暂停，时间轴终点越过当前时刻

**位置：**主位置 [time.rs:167](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/time.rs:167)；关联[恢复累计 sessions.rs:253](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:253)、[恢复起点 :262](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:262)、[暂停冻结 scheduler.rs:216](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/scheduler.rs:216)、[终点约定 time.rs:11](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/time.rs:11)。

**前提与触发：**先运行一段后暂停，稍后恢复，运行较短一段再暂停，立即查询时间页。例如先累计 10 分钟，再恢复运行 5 分钟；示例仅是公式推导。

**预期、实际与根因：**页面允许近似合并多段分布，但终点应锚定实际暂停时刻，不能落在未来。resume 重设 started_at 并保留历史 actual_sec，再次 pause 后 actual_sec 是两段总和；绘图却以新起点加全部累计秒数作终点，将前段时间再次前移。示例中在恢复后第 5 分钟查询，会得到恢复后第 15 分钟的终点。

**确认与方向：**源码确认，未运行暂停组合。本条只报告终点越未来，不将近似分布本身判为缺陷。使用独立、稳定的实际暂停锚点计算终点，并避免延长等动作覆盖该锚。

<a id="bug-009"></a>
### BUG-009 · P1 · 启动缓冲内取消，仍留下证据和实际时长

**位置：**主位置 [sessions.rs:343](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:343)；关联[证据插入 :373](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:373)、[结束入口 session.rs:162](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/session.rs:162)、[取消承诺 timer-view.tsx:141](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/timer/timer-view.tsx:141)、[普通 finish 调用 :168](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/timer/timer-view.tsx:168)。

**前提与触发：**虚构任务点击开始，在三秒启动缓冲内点击取消，并且后端收到结束命令时仍处于 Starting。超过缓冲后的普通停止不纳入此项。

**预期、实际与根因：**界面承诺缓冲内取消“不会记录”。当前取消复用 stopped_here 的普通 finish；后端把 Starting 的墙钟差计入 elapsed，事务也没有取消分支，仍保存 finished session 和证据。即使实际秒为零，也会有证据；一至两秒时还能留下非零专注时长，污染账本和时间统计。时间页过滤零秒不能清除证据，mock 的缓冲保护也未作用于真实后端。

**确认与方向：**源码确认，未执行取消。明确缓冲取消的命令或事务语义，恢复任务状态的同时不计时、不入账，并使真实/mock 保持一致。

<a id="bug-010"></a>
### BUG-010 · P1 · 重启自动把应用关闭期间计入专注

**位置：**主位置 [scheduler.rs:223](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/scheduler.rs:223)；关联[启动恢复 crash.rs:122](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/crash.rs:122)、[只提示约定 state.rs:80](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/state.rs:80)、[启动调度 lib.rs:120](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/lib.rs:120)、[托盘退出 tray.rs:139](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/tray.rs:139)。

**前提与触发：**隔离资料中有未暂停的 Starting、Running 或 Overtime 会话，正常退出应用，间隔一段时间后重启。Paused 有冻结分支；隐藏到托盘仍在运行，不属于此问题。

**预期、实际与根因：**启动代码明确约定只提示、不自动恢复计时，用户选择继续前不应累计关闭期间。恢复逻辑只读取并提示旧会话，没有冻结其持久状态；调度器无条件重取 active，以当前墙钟减旧 started_at。离线间隔因此立即进入 elapsed，可能直接超时，后续结束会把偏差固化为实际时长与记录。

**确认与方向：**源码确认跨模块调用链，未退出或崩溃真实应用。启动时先冻结未结束会话，采用可解释的恢复状态和安全已用量，再由用户决定继续；跨进程恢复应独立于正常进程内计时。

<a id="bug-011"></a>
### BUG-011 · P1 · “导出全部”静默遗漏一年以前的证据

**位置：**主位置 [export.rs:180](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/export.rs:180)；关联[查询调用 :250](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/export.rs:250)、[仍有日期过滤 evidence.rs:114](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/evidence.rs:114)、[全部导出入口 privacy.rs:52](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/privacy.rs:52)、[导出界面 privacy-view.tsx:84](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/settings/privacy-view.tsx:84)。

**前提与触发：**隔离历史 fixture 中包含早于当前 UTC 日期减 365 天的正常证据，执行 JSON 或 Markdown 全部导出到临时目录。

**预期、实际与根因：**“全部数据”应包含历史证据，或事先明确可选范围。当前 collect 固定该日期下界，调用的全量列表只取消条数上限，仍过滤日期；任务、步骤、会话、计划却按全量导出，返回也没有截断元信息。旧自我关怀事件和证据备注因此缺失，不能靠会话集合完整重建，作为备份会给用户错误的完整性预期。

**确认与方向：**源码确认，未导出真实数据。缺失的是导出内容，不是数据库被删除，也不是第 366 条或 LIMIT 200 问题。使用真正全量的导出查询，或由用户明确选择范围并披露截断信息。

<a id="bug-012"></a>
### BUG-012 · P1 · 已承诺的 45 分钟久坐提醒没有执行路径

**位置：**主位置 [scheduler.rs:232](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/scheduler.rs:232)；关联[界面承诺 settings-view.tsx:373](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/settings/settings-view.tsx:373)、[设置定义 settings.rs:105](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/settings.rs:105)、[持久化 :216](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/settings.rs:216)、[通知接口 platform.rs:160](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/platform.rs:160)。

**前提与触发：**用户打开系统通知及久坐提醒，应用正常持续运行至界面所承诺的 45 分钟阈值。这里只核对可达代码，未实际等待提醒。

**预期、实际与根因：**可操作设置应按明确文案触发提醒。设置能够保存，但生产调度循环只有 tick、全屏和配额；字段引用、通知调用及前端补偿的核查均未找到受该开关控制的提醒执行者。仅存在通知接口和平台实现不能产生提醒，因此保存成功与实际能力脱节，用户依赖该提示时无法得到约定反馈。

**确认与方向：**源码确认缺少已承诺功能的调用链，未做系统通知实测。连接提醒调度并处理开关、阈值及重复抑制，或撤下当前功能承诺。日终设置缺少明确动作契约，仅列附录，不计本条影响或另增数量。

<a id="bug-013"></a>
### BUG-013 · P1 · 墙钟校正改变会话累计时长

**位置：**主位置 [scheduler.rs:223](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/scheduler.rs:223)；关联[时钟约定 clock.rs:3](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/clock.rs:3)、[真实 now :66](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/clock.rs:66)、[结束时长 session.rs:161](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/session.rs:161)、[暂停时长 :216](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/session.rs:216)。

**前提与触发：**正常活动会话中，系统墙钟发生向前或向后校正，例如自动同步；单纯切换时区不属于该条件。未来验证应注入隔离时钟，不修改用户系统时间。

**预期、实际与根因：**专注时长应依单调时间累计，符合 clock 模块自身约定。当前生产会话用 wall_now 与 started_at 差分，虽有单调 elapsed_ms 接口却未接入。向前校正会多计并可能立即超时，向后校正使当前段回退或归零；暂停、结束还会持久化偏差，影响倒计时、证据分钟及统计。暂停状态已有冻结分支，不扩大到该状态。

**确认与方向：**源码确认，未校时或运行故障注入。进程内采用单调锚累计，墙钟仅用于显示和持久时间戳；BUG-010 的跨进程恢复须另处理，两者为不同边界。

<a id="bug-014"></a>
### BUG-014 · P1 · 本地规则拆解达不到界面标注的细粒度步数

**位置：**主位置 [breaker.rs:388](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/rules/breaker.rs:388)；关联[通用条目 :335](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/rules/breaker.rs:335)、[基础步骤 :359](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/rules/breaker.rs:359)、[粒度文案 breakdown-panel.tsx:28](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/breakdown/breakdown-panel.tsx:28)、[规则结果入口 breakdown.rs:53](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/breakdown.rs:53)。

**前提与触发：**没有启用云端，或云增强失败回退时，用户选择“细：8–12 步”进行正常拆解；可用普通虚构任务验证，无需联网。

**预期、实际与根因：**可选粒度应满足标注范围，或明确说明本地限制。细粒度虽设最少八步，补齐循环又受仅三个 GENERIC 条目限制；命中动词仅有两个基础步骤，最终最多五步，无动词最多三步，无法达到八步。无动词的中粒度也达不到四步下界。问题来自可实现数量与界面承诺不一致，不是规则模式未调用 AI。

**确认与方向：**源码确认数量上限，未运行拆解。提供足量有效细分规则，或准确区分本地/云端能力；后续按普通有/无动词任务检查每种粒度的下限及步骤质量。

<a id="bug-015"></a>
### BUG-015 · P1 · 捕获结果交接主窗后不复位，下次呼出仍是旧结果

**位置：**主位置 [capture-bar.tsx:158](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/capture/capture-bar.tsx:158)；关联[调整交接 :174](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/capture/capture-bar.tsx:174)、[隐藏交接 windows.ts:94](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/windows.ts:94)、[复用窗口 platform.rs:54](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/platform.rs:54)、[快捷键显示 :175](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/platform.rs:175)。

**前提与触发：**真实捕获窗保存虚构任务后，点击“开始做”或“改一下”进入主窗，再用快捷键或主窗入口呼出捕获窗。

**预期、实际与根因：**已消费结果交接后，再次捕获应回到输入框。两个交接动作未复位 stage/result，只隐藏 WebView；窗口复用保留同一 React 状态，也没有再次显示时的复位监听。因此下次仍展示旧结果，连续捕获需要额外 Esc。经 window_show 打开还会恢复输入条高度，旧结果可能被裁切；具体裁切程度未实测。浏览器交接会导航，不套用该结论。

**确认与方向：**源码确认，未操作真实窗口。统一在交接完成或再次显示时复位已消费结果，并同步原生高度，明确需要保留的输入草稿与已完成交接的区别。

<a id="bug-016"></a>
### BUG-016 · P1 · 调整计划时，未展示的旧条目被静默移除

**位置：**主位置 [plan-view.tsx:67](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:67)；关联[选择过滤 :80](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:80)、[旧项装入 :131](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:131)、[保存集合 :212](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:212)、[全量替换 plan.rs:38](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan.rs:38)、[删除重插 plans.rs:231](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/plans.rs:231)。

**前提与触发：**旧计划中某 scheduled 项已落在最新七个候选之外；进入调整，至少保留或选择一个可见项并成功保存。无需依赖 active/done 是否应可编辑的产品取舍。

**预期、实际与根因：**未主动移除的安排应保留，或全部旧项应可见供决策。界面虽把旧项装入 picked，selected 和提交集合却只从当前候选过滤；服务端再全量替换，隐形旧项被删除。仓储把被移除任务退回 ready，不会保留计划安排。任务记录本身未删除。

**确认与方向：**源码确认，未保存真实计划。全部旧项不可见且未另选新项时按钮禁用，该场景不会发生删除。使展示、选择、替换集合一致，完整呈现已有安排，保留未明确移除的条目。

<a id="bug-017"></a>
### BUG-017 · P1 · 最新 100 条任务窗口挤掉旧未完/暂存任务入口

**位置：**主位置 [tasks.store.ts:24](/Users/kingsley/Documents/code/rust/adhd-assistant/src/store/tasks.store.ts:24)；关联[全状态过滤 tasks.rs:146](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/tasks.rs:146)、[创建时间排序 :163](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/tasks.rs:163)、[下一步与暂存入口 next-step-view.tsx:35](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/next-step/next-step-view.tsx:35)、[计划按 ID 启动 plan-view.tsx:492](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:492)。

**前提与触发：**存在未列入计划的旧 ready/captured 任务，之后至少 100 条更新任务占据查询窗口；更新任务即使 done/archived 也占名额。刷新主窗后尝试找到该旧任务。

**预期、实际与根因：**旧未完和暂存任务应有可达入口。唯一镜像请求没有状态/游标，仅取最新 100 条并替换数组；下一步、暂存和计划候选都依赖该镜像，没有正常翻页或缺失 ID 补拉，旧任务因此不可见。数据库未删除；已在计划中的旧任务仍可按 ID 启动，不能说所有旧任务都无法开始，但其标题/步骤镜像仍可能缺失。

**确认与方向：**源码确认，未批量创建资料。按所需状态分页查询，并按 ID 补齐引用任务，避免有限列表充当完整业务镜像。

<a id="bug-018"></a>
### BUG-018 · P1 · 计时中的卡点解药再次 start，与活动会话冲突

**位置：**主位置 [blocker-flow.tsx:96](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/blocker/blocker-flow.tsx:96)；关联[第三轮开始 :114](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/blocker/blocker-flow.tsx:114)、[计时中入口 timer-view.tsx:204](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/timer/timer-view.tsx:204)、[弹层 main-shell.tsx:123](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/main/main-shell.tsx:123)、[单会话拒绝 sessions.rs:194](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:194)。

**前提与触发：**健康相关同意已满足，当前会话仍活动；从计时器打开“我卡住了”，获得解药后点击开始该段时长，或第三轮“只做 2 分钟”。

**预期、实际与根因：**卡点救援应与当前会话协调，能够续用、调整或明确结束后切换。打开弹层和生成解药均未处理旧会话，按钮却无条件发起第二次 sessionStart；后端正确拒绝存在活动会话的启动，前端只得到错误。同任务 Active→Active 的幂等迁移也不能绕开单会话限制。

**确认与方向：**源码确认，未实际开始解药。定义当前会话上的卡点动作契约，避免重复 start。“先休息”是否必须暂停仍需产品确认，不作为本条已确认影响；也不扩大到无活动会话的全部卡点入口。

<a id="bug-019"></a>
### BUG-019 · P1 · 暂停恢复后，预计结束时间与剩余时长不一致

**位置：**主位置 [timer-view.tsx:70](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/timer/timer-view.tsx:70)；关联[ETA 公式 time.ts:27](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/time.ts:27)、[恢复写入 sessions.rs:253](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs:253)、[倒计时 session.store.ts:26](/Users/kingsley/Documents/code/rust/adhd-assistant/src/store/session.store.ts:26)、[tick 合并 :138](/Users/kingsley/Documents/code/rust/adhd-assistant/src/store/session.store.ts:138)、[悬浮条恢复 bar-view.tsx:77](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/bar/bar-view.tsx:77)。

**前提与触发：**十分钟会话已运行四分钟，暂停后在 10:10 恢复，查看主窗预计结束时间。该时间仅作代码推导例子，不是实测记录。

**预期、实际与根因：**剩约六分钟，应约 10:16 结束。后端恢复重设 started_at 并保留累计 actual_sec；倒计时正确扣累计值，ETA 却仍是新起点加全部 plannedSec，得到 10:20。若悬浮条恢复，主窗 tick 又未更新 startedAt，也没有修正 ETA，显示仍缺少一致的暂停恢复契约。用户据此安排下一项时，会得到与当前倒计时相互矛盾的结束钟点。

**确认与方向：**源码确认，未运行计时 UI。按权威剩余时长或统一 deadline 计算 ETA，并让不同窗口的恢复和 tick 同步同一事实，避免新段起点加总计划时长。

<a id="bug-020"></a>
### BUG-020 · P1 · 清空数据后，已挂载记录/时间页保留旧快照

**位置：**主位置 [ledger-view.tsx:23](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/ledger/ledger-view.tsx:23)；关联[回顾取数 :52](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/ledger/ledger-view.tsx:52)、[本地回顾 day-review.tsx:16](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/ledger/day-review.tsx:16)、[时间快照 time-view.tsx:69](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/time/time-view.tsx:69)、[清空事件处理 providers.tsx:164](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:164)、[清空成功提示 privacy-view.tsx:65](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/settings/privacy-view.tsx:65)。

**前提与触发：**隔离资料中主窗记录页已加载备注/回顾且保持挂载，在独立设置窗清空。时间页同类场景取无活动会话，避免结束事件偶然触发重载。

**预期、实际与根因：**清空成功后所有窗口应清除旧内容。删除事件只刷新 tasks/session/plan，组件自身 events、review、utterance、overview 没有失效；原页仍挂载，依赖 reloadKey 的取数也未重跑，旧备注、标题或统计继续可见。切换页签重新挂载可以恢复。

**确认与方向：**源码确认，未执行真实删除。本条只涉及旧组件快照，不声称数据库删除失败、越权读取或网络泄漏，定为 P1。统一清除世代，清空局部状态并取消/拒收旧请求结果。

<a id="bug-021"></a>
### BUG-021 · P1 · 主窗跨午夜后继续展示昨日计划

**位置：**主位置 [providers.tsx:90](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:90)；关联[计划初载 :98](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:98)、[变更事件 :125](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:125)、[阶段判断 plan-view.tsx:75](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:75)、[新日保存 :199](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:199)、[能量前置 plans.rs:186](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/plans.rs:186)。

**前提与触发：**同一主窗长驻跨本地午夜，旧日有计划，新日还没有；未重启、清空或触发新日计划重载，跨日后重新进入计划页。

**预期、实际与根因：**应读取新日计划，未安排时重新选择能量。Providers 只在挂载初载当天，plan store 没有日期失效；PlanView 只检查是否存在 plan，没有核对其 date。结果新日继续显示昨日安排和能量；保存却用新日日期，可能因新日尚无能量行而失败，而不是误写到昨天。

**确认与方向：**源码确认，未修改系统时间或等待跨日。显式维护本地日期，在午夜及窗口恢复时核对，并确保读取/保存目标日期一致。本条仅计计划日期失效，不另计记录和时间页的相关线索。

<a id="bug-022"></a>
### BUG-022 · P1 · 仅浏览器 mock/预览：拆解返回值导致假错误和请求关联失效

**位置：**主位置 [mock-transport.ts:1319](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/mock-transport.ts:1319)；关联[重新生成 :1330](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/mock-transport.ts:1330)、[自动 mock transport.ts:59](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/transport.ts:59)、[对象契约 ipc.ts:168](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/ipc.ts:168)、[同步消费 breakdown-panel.tsx:106](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/breakdown/breakdown-panel.tsx:106)、[事件补偿 :148](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/breakdown/breakdown-panel.tsx:148)。

**前提与触发：**在非 Tauri 浏览器开发/预览中，对虚构任务开始拆解或重新生成。本条不影响真实 Rust IPC，不能据此判断桌面拆解全部不可用。

**预期、实际与根因：**mock 应同步返回 BreakdownStart 对象。两个 handler 实际仅返回 requestId 字符串，面板读取 requestId/steps 为 undefined，再对 undefined 调 map，进入错误提示，同步请求关联也失效。随后 mock 异步事件仍可能填回步骤，但 done 未清 error，因此确认的是假错误与关联偏差，不是整个拆解永久失效。

**确认与方向：**源码确认，未启动浏览器或 mock。返回完整同步对象，增加显式契约约束；验证立即结果、异步结果和取消关联，防止预览给真实行为提供错误反馈。

<a id="bug-023"></a>
### BUG-023 · P1 · 捕获窗和悬浮条不同步外观设置

**位置：**主位置 [providers.tsx:111](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:111)；关联[设置监听 :157](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:157)、[监听开关 :170](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:170)、[各窗外观来源 :192](/Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx:192)、[禁用不订阅 events.ts:70](/Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/events.ts:70)、[全窗广播 bridge.rs:16](/Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/bridge.rs:16)。

**前提与触发：**捕获窗或悬浮条已经创建，再在设置中修改手动主题、字号或高对比，重新查看这些窗口。

**预期、实际与根因：**应用外观应在各窗同步。轻量窗只在初载读设置，后续 settingsChanged 订阅被 dialogWindow 条件排除；后端虽广播，前端不监听。各 WebView 使用独立 settings 镜像与 CSS，隐藏/显示不重新初载，因此主窗更新而轻量窗仍保留旧外观。系统深色变化仅能影响 auto，不能补偿手动配置；权限表已允许读取设置。

**确认与方向：**源码确认，未实测多窗口。销毁重建或重启可刷新，不代表实时同步有效。让设置监听独立于对话框许可，在所有可读取设置的窗口接收并应用变更。

<a id="bug-024"></a>
### BUG-024 · P1 · AI 合法草稿无法引用页面已选中的特定任务

**位置：**主位置 [plan_chat.rs:166](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs:166)；关联[前端候选 plan-view.tsx:69](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx:69)、[提交 plan-chat-panel.tsx:156](/Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-chat-panel.tsx:156)、[服务端重建 plan_chat.rs:72](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs:72)、[提示上下文 prompt.rs:203](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/prompt.rs:203)、[合法 ID 校验 validate.rs:465](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/validate.rs:465)。

**前提与触发：**有较新 scheduled 任务 A 和至少七个更旧 ready，均在前端 100 条内；页面选中 A，再使用计划聊天。无需真实模型即可核对合法集合。

**预期、实际与根因：**页面选中的候选应可被草稿安排。前端按创建时间混排取七，服务端先取 Ready，满七就跳过 Scheduled，并重建 allowed IDs。A 因而在页面内却在合法集合外，任何引用 A 的草稿都会被校验拒绝。用户可能在消息中写入 A 标题，所以不保证模型完全看不到标题，也不声称每次对话必失败。

**确认与方向：**源码确认，未调用 AI。统一筛选排序或返回权威候选快照，同时保留服务端合法性校验。AI 分流交叉发现仅在本项计一次。

## 待验证附录：不计入 24 项

以下线索仍缺正常可达性、时序、平台实测或明确产品预期。它们不是已确认 bug，也不增加 P0/P1 数量；后续只有补齐证据才能升级。

| 线索 | 已看到的静态事实与未闭合边界 | 后续验证重点 |
| --- | --- | --- |
| 日终设置的实际含义 | `day_close_time` 有装配、校验和保存，未找到执行路径；但无法确定约定动作应是提醒、打开回顾还是其他行为。见[后端复核收窄说明](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/backend-verification.md)。 | 先确认产品契约；不将它附加到 BUG-012 的已确认影响。 |
| actor 超时后事务继续 | [actor.rs:119](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/actor.rs:119) 的等待超时未取消 writer；尚无正常负载超过阈值并造成重试重复的证据。 | 隔离慢事务及调用方重试，区分超时响应与实际提交。 |
| 并发设置缓存覆盖 | [settings.rs:89](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/settings.rs:89) 由旧快照生成 next，异步平台动作后替换缓存；两个窗口时序可能让缓存与 DB 不一致。 | 用平台替身控制 await 次序，不能把普通顺序保存当作证明。 |
| 计划 done 读取 | [plans.rs:63](/Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/plans.rs:63) 固定 done=false；目前正常完成链先受 BUG-006 阻断。 | 修复步骤推进时核对已完成计划项读取，补齐正常 UI 的充分前提。 |
| 证据列表 200 条边界 | 列表截断与总分钟求和范围不同，计数取列表长度；正常单日/周高频规模尚未核实。 | 使用虚构高频资料检查列表、分页和统计，见[领域分流 DS-L04](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/domain-storage-review.md)。 |
| 活动任务暂存/归档后又 ready | 普通 finish 恒 ready，可能与同时归档冲突；尚未证明前端正常允许该组合。 | 核对活动会话期间入口及并发顺序，不仅证明后端函数存在。 |
| 计划超容量确认框残留 | 成功 start 会卸载计划页，不能认定正常成功后仍阻塞；保存成功而 start 失败的组合未复现。 | 隔离失败路径，观察 pendingSave 与重复提交。 |
| 同意回调被后到事件覆盖 | 主窗事件与 catch 回调可能竞争，真实事件/Promise 顺序尚未确认。 | 记录可控事件次序；捕获窗没有同样监听，不能直接套用。 |
| 输入法与减少动效设置 | 规划聊天 Enter 未检查 isComposing；系统 reduce 样式可能覆盖“完整”动效。 | 目标 WebView、输入法及系统设置实测，见[前端分流附录](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/frontend-review.md)。 |
| 拆解取消与回显校验范围 | breakdown_cancel 未停止后台任务，但“取消”的产品含义未定；PII 回显校验未覆盖所有输出字段，尚缺实际来源/可见字段闭环。 | 明确取消契约，使用虚构模型响应核对可达字段；撤回后发送已由 BUG-004 单独覆盖。 |
| 跨午夜预算回退 | 配额原子计数与队列失败回退的跨日次序可能不一致。 | 隔离时钟与队列时序，见[AI 分流待验证项](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/ai-desktop-review.md)。 |
| Windows 全屏检测 | 实现明确返回 false，是已标明的平台能力缺口，未做真机回归。 | 按 Windows 使用预期验证，不把静态能力限制冒称本轮实测 bug。 |

已核查并排除的关键误报包括：macOS/Windows 并非缺失原生 keyring feature；动态 IN 的值已参数化，不能据此报告 SQL 注入；正常 finish 已有重复结束保护；会话启动检查与插入位于串行事务；普通单次暂停已冻结已用量；单项删除模型配置会重建 AI，与 BUG-003 的清空路径不同；API Key 摘要和 Debug 已做隐藏。Tauri 的 44 个命令声明与 44 个 autogenerated permission 集合静态相等，但这不等于所有窗口行为已通过端到端验证。

## 模块覆盖与审查边界

“全应用”指纳入范围覆盖前端、五个 Rust 应用层及关键运行配置，并不表示所有文件逐行阅读或所有平台已运行。以下深度继承三份原始调查的真实记录；大型测试、模板、资源和生成文件的选择性核对不能换算为“全量逐行审查”。本报告不以初扫文件数冒充精审文件数。

| 模块/范围 | 实际检查内容与深度 | 主要限制 |
| --- | --- | --- |
| 前端入口、Providers、五个 stores | 读取 main/capture/bar/settings/preview 入口及根 HTML；逐段检查初始化、水合、事件、session/task/plan/settings 镜像。 | 未启动 WebView，未注入真实多窗口竞态。 |
| capture/main/next-step/timer/bar/breakdown/blocker | 逐段读取主体、正常/失败动作、卸载与取消、窗口交接及步骤/会话契约。 | OS 焦点、尺寸、键盘及输入法未实测。 |
| plan、设置/隐私/模型配置 | 逐段检查能量、选择、保存、容量确认、AI 草稿/历史、同意、导出/清空和模型增删改入口。 | 未执行保存、导出、清空、配置测试或真实 AI。 |
| ledger/time、components/ui、日期/格式/错误文案 | 读取页面和组件主体，核对快照、时间轴、实时叠加、日期及纯函数。 | 未做屏幕阅读器、像素、对比度及全 locale key 验证。 |
| IPC/events/transport/windows、mock | 读取主要契约、事件、真实/mock 切换及主命令，闭合候选调用链。 | 未把全部前端命令与 Rust 签名机械逐项比对；约 2196 行 mock 的所有 seed、模板和统计计算未逐行精审。 |
| 前端构建/样式/预览脚本 | 读取 package、TS/Vite/Tailwind 入口及 base/index/workspace 主体；核对 tokens、场景和脚本相关部分。 | tokens 非逐项色值验证；预览数组、专项脚本及 lockfile 非全量依赖审计。 |
| adhd-domain | 逐段检查 session/task/settings/time 及 plan/evidence/capture/breakdown 生产逻辑。 | plan_chat/llm/blocker/error/ids/schema 等以类型、引用和相关片段为主；非全部测试逐行阅读。 |
| adhd-store 核心与主仓储 | 逐段读取 actor/crypto/migrate/repo 日期工具、初始迁移及 tasks/steps/sessions/plans/evidence/settings；读取 consents/blockers。 | ai/llm/codec/error/lib/test_support 以定义及相关片段核对为主，AI 缓存由对应流交叉检查。 |
| adhd-shell 非 AI 业务 | 逐段检查 app_context/clock/crash/scheduler 及 capture/task/plan/session/time/blocker/review/export/settings/system 路由；读取 events/platform。 | test_support/routes 索引和内嵌测试选择性核对，未执行 runner。 |
| shell AI/隐私与 intelligence LLM | 逐段阅读 runtime/bootstrap/consent、breakdown/plan_chat/privacy/llm、provider、预算、脱敏、校验、prompt/cache 生产逻辑。 | 大型测试选读；真实模型、网络及并发时序未实测。 |
| intelligence 规则 | 阅读 breaker/blocker/capacity/compassion/crisis/safety 等生产逻辑。 | 模板/词表部分为结构与代表条目核对，未逐项验证医学、热线或语言学有效性。 |
| src-tauri 与桌面边界 | 阅读 Rust 入口、state/platform/bridge/tray/commands/fullscreen/build 生产逻辑和相关纯函数测试；读取窗口 capabilities 与 44 个 permissions 并静态比对集合。 | 未运行 GUI、快捷键、托盘、CoreGraphics、系统通知、钥匙串、睡眠/恢复或 Windows 真机。 |
| 根 Rust/发布配置与资产 | 核对 Cargo/toolchain、平台 feature、相关锁定依赖和 release.yml，读取图标脚本。 | 未执行 CI/全平台构建；生成 schema 未完整阅读，二进制图片/发布产物未作逐字节或视觉审计。 |

AI-004 的关键外部语义已按 Cargo.lock 对应的本地 regex 1.13.2 文档与源码核对；其余正式判断依据当前生产调用链。既有相关 Rust 单测仅作只读覆盖分析：它们多覆盖基础状态、空集合或普通单段情形，不能排除本报告的组合边界。没有把“存在测试”写作“本轮通过”，也没有因缺测试独立判 bug。

仍未证实的范围包括真实云服务行为、真实钥匙串故障、系统通知交付、全平台构建、桌面 E2E、睡眠恢复及跨午夜竞态。没有列出新发现的模块不表示该模块没有其他 bug；本轮静态审查也不能证明应用不存在其他问题。

## 验证计划与真实结果边界

截至本报告落盘，CODE-REVIEW 只执行源码、配置、依赖语义和相关既有测试内容的阅读/检索；**没有运行测试、构建、故障输入、GUI、真实数据库或网络请求**。TASK-04 尚未执行，下面是交给独立验证阶段的计划，不是成功结果。正式命令、退出码、日志和阻塞原因待该阶段在[review-validation-report.md（预定产物）](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/04-e2e/review-validation-report.md)中记录。

| 计划检查 | 要验证的范围 | 当前真实状态与解释 |
| --- | --- | --- |
| `pnpm typecheck`、`pnpm lint` | 类型与静态规则。 | **未运行，待 TASK-04。** 即使通过，也不排除手写 IPC/mock 运行值和业务时序缺陷。 |
| 现有前端 build，生成物隔离到本任务目录 | 生产打包入口与编译。 | **未运行，待 TASK-04 先确认副作用。** 不把编译通过称为 UI/E2E 通过。 |
| `cargo test --workspace --locked` | 现有 Rust 测试及其实际覆盖。 | **未运行，待 TASK-04 确认 fixture、依赖缓存和隔离性。** 不新增测试，不更新 lockfile；整体通过不等于逐项重现或排除。 |
| `cargo check --workspace --all-targets --locked` | Rust workspace/目标编译检查。 | **未运行，待 TASK-04。** 平台和缓存限制须如实记录，不为消除失败修改代码。 |
| 现有专项 mock 脚本 | 安全隔离后验证现有断言；重点核对是否覆盖同步拆解返回。 | **未运行。** 先确认不连接真实桌面/用户数据，且输出可隔离；非 React 脚本通过不能排除 BUG-022。 |
| 多窗口、日期、计时和 provider 替身场景 | 对正式条目提供更强行为证据。 | **本轮均未逐条运行复现。** 只有现有安全设施可满足时才执行；否则保留源码确认或未运行，不操作真实环境补证。 |

后续验证不得调用真实 AI、读取用户数据库/钥匙串、修改系统时钟或为测试新增代码。命令若不能安全隔离，应记录 blocked/not-run；如果验证发现新线索，应重新核对源码再调整问题记录，不能凭整体检查的成败直接改写这 24 项的证据状态。

## 只读声明与依赖文档

本轮只交付审查文档，**没有修复、格式化、重构或修改应用源码、配置、测试、迁移与依赖，没有访问真实用户数据、钥匙串或 AI 服务，没有提交或发布代码**。本合并任务仅新增本报告，其他角色产物及 workflow-state 由其所有者维护。修复方向是供后续安排的建议，不是已实施变更。

报告依据与完整溯源：

- [已确认需求及只读授权](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/01-requirement/requirement-report.md)、[审查设计](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/02-design/tech-design.md)、[主责与执行计划](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/02-design/execution-plan.md)。
- [前端原始调查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/frontend-review.md)、[领域与存储原始调查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/domain-storage-review.md)、[AI/隐私/桌面原始调查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/ai-desktop-review.md)。
- [独立前端证据复核](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/frontend-verification.md)、[独立后端证据复核与收窄裁定](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/backend-verification.md)。最终影响措辞优先采用这两份复核的边界。
- [基线记录](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/source-baseline.json)、[工作流状态](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/workflow-state.json)；[独立检查结果预定位置，待 TASK-04 生成](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/04-e2e/review-validation-report.md)。

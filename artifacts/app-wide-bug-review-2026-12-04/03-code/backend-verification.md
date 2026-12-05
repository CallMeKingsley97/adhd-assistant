---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: CODE-REVIEW
author: 后端独立证据复核员
date: 2026-12-04
run_mode: manual
---

# 后端候选证据独立复核

基线：`6e033bddd253d1d33701a6e4d2003507d6f21491`。已重读需求、02-design、workflow-state、code-reviewer 角色、global/code-review/sql-standard 和审查门禁，并针对 DS-01～09、AI-001～005 逐条重新读取生产路径、上下游及相关既有测试片段。此文只复核这 14 条，不作新一轮全仓调查。

结论：**13 条 accepted，1 条 downgraded（DS-08 收窄），0 条 rejected；保留 14 条源码确认问题，其中 P0 5 条、P1 9 条。** DS-08 仅保留明确承诺的久坐提醒，日终子断言移入待定附录；DS-02 应与前端同根因条目合并，最终全应用数量不能直接相加。下述 accepted 表示证据按所列条件成立，不表示已运行复现。

路径简写：`store/` = `crates/adhd-store/src/`；`shell/` = `crates/adhd-shell/src/`；`intelligence/` = `crates/adhd-intelligence/src/`；`domain/` = `crates/adhd-domain/src/`。其余路径均相对仓库根目录。

## 领域与持久化

| 候选 | 判定 / 级别 | 独立证据、可达条件与补偿核查 | 修正及现有测试边界 |
| --- | --- | --- | --- |
| DS-01 临时密钥写入永久库 | **accepted / P0** | `store/crypto.rs:106`、`:115` 在钥匙串失败时生成进程内随机密钥；`src-tauri/src/state.rs:34` 已打开真实持久库，`:39` 仅警告，`:47` 继续启动可写 actor。正常捕获经 `shell/routes/capture.rs:81` → `store/repo/tasks.rs:84` 加密提交；`crypto.rs:169` 不拒绝临时密钥写入。下次进程不持有这把密钥，新密文不可恢复。 | **限定降级期间新写入/覆盖的敏感字段**，不是整库或所有正常启动丢数据；标题和结构可保留。`crypto.rs:10` 明确允许临时降级及丢弃不可解字段，但这是不中断启动的设计，无法恢复降级期间“保存成功”的新内容；`:254` 的清敏感字段恢复也不补偿内容丢失。macOS/Windows 原生 keyring feature 见 `crates/adhd-store/Cargo.toml:24`。既有 `crypto.rs:365`、`:417` 分别覆盖持久密钥复用与换密钥解密失败，未覆盖真实启动的降级写入闭环。修复重点是临时模式与敏感永久写权限联动。 |
| DS-02 完成后不推进步骤 | **accepted / P1** | `src/features/next-step/next-step-view.tsx:82` 选第一条未完成步骤，`:91` 传入 stepIndex；`shell/routes/session.rs:79` 解析关联 stepId，`:157` 将 completed 正确映射到 Completed；但 `store/repo/sessions.rs:332` 的完整 finish 事务仅写会话和证据，`:388` 恒置 ready，`shell/routes/session.rs:181` 也广播 ready。`store/repo/steps.rs:221` 的完成函数只有仓储测试调用，未见生产补偿。 | 保留“关联步骤永不完成、下一步反复出现”的根因，并与前端重复项合并。`src/lib/mock-transport.ts:1450` 确有完成步骤/全部完成后 done 的分支，佐证真实与 mock 契约漂移。既有 `shell/routes/session.rs:311` 只核对会话、证据和 Ready，无关联步骤断言；不能拿该测试通过排除本项。修复应在结束事务里更新关联步骤、计算任务状态并广播实际状态。 |
| DS-03 本地日期按 UTC 查询 | **accepted / P1** | `src/features/ledger/ledger-view.tsx:31` 以本地日期调用列表与日回顾；`shell/routes/review.rs:33`、`:42` 原样传日期；`store/repo/evidence.rs:95`、`:140`、`:187` 使用 `store/repo/mod.rs:53` 的 UTC 午夜。正常 finish 在 `store/repo/sessions.rs:376` 使用当前 UTC 时间写 occurred_at，并无“预偏移归属时间”。非 UTC 时区的本地/UTC 日界间记录可被排除在本日之外。 | 源码注释 `evidence.rs:89` 的“算好的归属时间”与实际写入不一致，不能作为补偿；`shell/routes/time.rs:39` 则确实转换本地午夜，进一步形成页面口径差异。既有 `review.rs:146`、`:174` 只覆盖空日、反向范围，`evidence.rs:203` 仅字段列表检查，没有时区边界覆盖。统一以本地日历日起止转换 UTC 查询；无需改变真实时间戳。 |
| DS-04 再次暂停后时间轴终点越未来 | **accepted / P1** | `shell/routes/session.rs:216` 先算累计 elapsed；`store/repo/sessions.rs:253` 在 resume 重置 started_at 并保留累计 actual_sec；再次 pause 后 actual_sec 包含所有已跑段。`shell/routes/time.rs:167` 却用新 started_at 加**全部累计秒数**作 end，短新段可令 end 超过查询 now。`scheduler.rs:216` 对暂停返回冻结累计值，未修正这条绘图公式。 | **允许近似合并分布，只报告终点越未来**，不把无法还原每段当 bug。`time.rs:11`～`:13` 明确承诺终点锚定、不越结束时刻，故当前公式违反自身不变量。既有 `session.rs:458` 只验证累计值正确；`time.rs:719` 直接插入未 resume 的暂停行，均未覆盖该组合。修复应使用真实暂停锚点，避免复用可能被其他动作更新的字段。 |
| DS-05 Starting 取消仍入账 | **accepted / P1** | `src/features/timer/timer-view.tsx:141` 明确承诺“不会记录”，`:168` 却调用普通 stopped_here finish。`shell/routes/session.rs:162` → `scheduler.rs:223` 把 Starting 的墙钟差计入；`store/repo/sessions.rs:343`、`:373` 对未结束会话无缓冲取消分支，实际秒和证据均落库。 | 限定后端收到 finish 时仍处于 Starting；无需把已越过缓冲的普通停止也归入。0 秒仍有证据，1～2 秒可留下非零实际秒；时间页 `time.rs:160` 只过滤 0 秒 finished，无法清除账本记录。mock `src/lib/mock-transport.ts:1463` 有 `!wasStarting` 保护。既有 `shell/routes/session.rs:311` 启动后立即 completed 仍断言一条证据，未验证取消承诺。修复取消语义并统一真实/mock 契约。 |
| DS-06 重启自动计算离线时长 | **accepted / P1** | `shell/crash.rs:122` 只读取草稿和 active session；`src-tauri/src/state.rs:80` 明确写“只提示，不自动恢复计时”，未冻结会话。`src-tauri/src/lib.rs:120` 无条件启动调度，`shell/scheduler.rs:63` 重取持久 active，`:223` 用当前墙钟减旧 started_at，于是进程关闭期间进入 elapsed，后续 finish 固化该值。 | 限定重启前仍是 Starting/Running/Overtime 的会话；Paused 的 `scheduler.rs:220` 冻结分支有效。隐藏到托盘仍在运行，不属于本项。托盘退出 `src-tauri/src/tray.rs:139`、主窗退出 `src-tauri/src/lib.rs:171` 直接 exit，未见先暂停补偿。既有 `crash.rs:214` 只检查草稿恢复，`session.rs:458` 只检查同进程暂停。修复须把启动恢复状态与正常计时分开。 |
| DS-07 导出遗漏一年以前证据 | **accepted / P1** | `shell/routes/privacy.rs:52` 将入口定义为导出全部数据；`shell/routes/export.rs:180` 将证据范围固定到当前 UTC 日期减 365 天，`:250` 调用 `store/repo/evidence.rs:114`；该查询虽取消条数上限，`:119` 仍有日期过滤。同次 tasks/steps/sessions/plans 均取全量。 | 条件是已有早于该日期下界的正常历史证据；不是“第 366 条”或 LIMIT 200 缺陷，也不声称原数据库被删除。自我关怀事件及备注等不能由 sessions 完整重建。前端 `privacy-view.tsx:84` 没有披露此时间范围。既有 `export.rs:395`、`:476` 检查文件和集合存在，没有一年以前记录的完整性断言。修复导出专用全量查询或明确可选范围和截断元信息。 |
| DS-08 久坐提醒与日终设置无执行 | **downgraded / P1，保留久坐提醒** | `src/features/settings/settings-view.tsx:373`～`:377` 明确承诺每 45 分钟提醒；`domain/settings.rs:105` 也明确时长，设置经 `store/repo/settings.rs:216` 可持久化。`shell/scheduler.rs:232` 的完整循环只有 tick/fullscreen/quota；对生产源码的字段及 notify 引用复查未找到提醒调度或前端补偿。`shell/platform.rs:160`、`src-tauri/src/platform.rs:233` 仅有通知接口/实现，没有生产调用。 | 正式条目改为“开启系统通知和久坐提醒后，不存在承诺的 45 分钟提醒执行路径”。不声称已经等待观察。既有 `shell/routes/settings.rs:270` 附近测试只证明普通设置缓存/数据库/广播同步，不能证明提醒执行。**日终具体行为缺少明确产品契约，降为附录，不计独立 bug。** 修复连接受开关控制的提醒调度，或撤下当前可操作的功能承诺。 |
| DS-09 会话计时使用墙钟 | **accepted / P1** | `shell/clock.rs:3` 明确规定会话用单调时钟；真实 `clock.now()` 在 `:66` 返回 wall_now，而 `shell/scheduler.rs:74`、`:223` 以及 `shell/routes/session.rs:161`、`:216` 均以其做时长差。`elapsed_ms()` 生产会话没有调用。墙钟向前校正使 elapsed 增加并可立即超时；向后校正可使当前段回退/归零，暂停或结束会固化偏差。 | 限定实际系统时间校正，**不包括只切换时区**；暂停中的 frozen 分支有效。与 DS-06 分别是进程内时间源及跨进程恢复边界，当前可独立保留。`clock.rs:117`、`session.rs:458` 的既有测试让墙钟和模拟已用量一起前进，未覆盖两者独立变化。修复以进程内单调锚累计、墙钟只承担显示和持久时间戳。 |

## AI、隐私与桌面路径

| 候选 | 判定 / 级别 | 独立证据、可达条件与补偿核查 | 修正及现有测试边界 |
| --- | --- | --- | --- |
| AI-001 危机预检 UTF-8 panic | **accepted / P0** | `intelligence/rules/crisis.rs:155`～`:158` 以固定字节窗口直接切字符串，没有保证上下文窗口边界有效；`:323`、`:348` 的判定路径会到达该函数。相邻否定处理 `:163` 才有字符边界防御，执行顺序无法保护前者。正常捕获 `shell/routes/capture.rs:51`、规划聊天 `shell/routes/plan_chat.rs:60` 先执行预检；根 `Cargo.toml:62` release 为 panic abort，可能终止桌面进程并中断转介。 | 仅保留防御性根因、位置、影响和修复；不提供触发字符串或载荷。既有 `crisis.rs:424`、`:462`、`:503` 使用固定语料，未建立任意 Unicode 输入不 panic 的保证。未运行故障输入或真实桌面。修复统一安全字符窗口，保证两端边界并增加 Unicode 性质回归。按仓库严重可靠性标准保留 P0。 |
| AI-002 清库保留旧运行时与凭据 | **accepted / P0** | `shell/routes/privacy.rs:68` 清 settings/consents 等表后，`:82` 恢复默认缓存，`:87` 只对旧 ai reset_usage，没有 set_ai(None)/rebuild。`shell/ai_runtime.rs:162` 持有 provider，provider 持有配置并在 `intelligence/llm/providers/openai_compat.rs:51` / `anthropic.rs:78` 使用 Key。`domain/settings.rs:149` 默认云开关 true；重新同意 `shell/routes/settings.rs:182` 不重建 ai。`routes/llm.rs:243`、`:266` 将旧槽判为 available/configured；`routes/plan_chat.rs:63` 双闸通过后 `:66` 继续取得旧 runtime。 | 可达正常流程是**曾启用配置 → 删除全部 → 同进程重新同意 → 聊天**，不需要环境变量或重新保存模型；`src/features/plan/plan-chat-panel.tsx:122` 只以 runtime availability 放行、`:131` 可正常再次同意，配置列表为空不阻断。未再次同意的新调用仍受同意门阻拦，不应扩大为授权完全失效。单项删除配置会 rebuild，不能类推清库。既有 `privacy.rs:153` 只断言任务数归零；`plan_chat.rs:354` 确证缺同意门有效，未覆盖清库后旧槽。修复清槽并使持有旧 Arc 的请求失效。 |
| AI-003 撤回后队列/重试继续发送 | **accepted / P0** | 拆解在 `shell/routes/breakdown.rs:102` 检查当时同意/开关，`shell/ai_runtime.rs:108` 克隆 runtime 给独立任务，`:253` 随后 await 预算。`intelligence/llm/budget.rs:224` 的并发等待完成后，没有当前授权复核；`ai_runtime.rs:293`～`:302` 重试前同样只等待 backoff 后调用 provider。聊天 `routes/plan_chat.rs:63`、`ai_runtime.rs:359`、`:376` 有相同边界。撤回 `routes/settings.rs:187` 关开关，普通设置保存 `:127` 换缓存，但没有通知或取消旧任务。 | **只报告撤回/关闭成功后尚未实际发送的队列请求和后续重试**；已经发出的内容无法追回，不算此 bug 的证明。队列容量与超时仅限制等待，不能阻断仍在时限内放行的旧请求。既有 `budget.rs:437` 明确验证第二个聊天请求等待、释放后继续；`ai_runtime.rs:592` 验证二次调用；`settings.rs:542` 只核对撤回后的开关，三者未验证撤回时序。修复发送前复核授权/配置版本并取消未发送任务及后续重试。 |
| AI-004 中文邻接证件号脱敏遗漏 | **accepted / P0** | `intelligence/llm/sanitize.rs:77` 使用默认 Unicode 词边界；已独立读取锁定 `regex 1.13.2` 的本地 `UNICODE.md:184`～`:208`、`src/lib.rs:759`，该语义下中文和数字均为 word 字符，紧贴中文时边界不成立。`sanitize.rs:18`～`:21` 的替换顺序先证件后手机；`shell/ai_runtime.rs:261`、`:274`、`:302` 及 `routes/plan_chat.rs:89`、`:110`、`:121` 将该结果直接组成 provider 输入。 | 有效前提仍是用户已授权云端，本项违反的是发送前号码遮蔽承诺。**后续手机号规则可能遮住局部，不能保证遮住完整证件号；没有手机号形状子串时可完整保留。** 漏掉的完整证件片段也不会加入回显列表。既有 `sanitize.rs:109` 的证件测试使用分隔空格，`:141` 仅检查 11 位手机号不被证件规则吃掉；未覆盖中文邻接。不处理真实 PII、不发送网络。修复明确数字边界及完整片段回显保护。 |
| AI-005 本地细粒度达不到 8 步 | **accepted / P1** | `src/features/breakdown/breakdown-panel.tsx:28`～`:31` 标注中 4–6、细 8–12；真实 `shell/routes/breakdown.rs:53` 总先返回规则结果，云关闭/失败时它就是可用结果。`intelligence/rules/breaker.rs:359`～`:381` 命中动词仅 2 个基础步骤；`:335` 只有 3 个 GENERIC，`:388` 同时受此上限限制。L3 有动词最多 5 步、无动词 3 步；无动词 L2 也只能 3 步。 | 不把规则模式无 AI 本身视为缺陷；缺陷是可操作选项与实际最小步数不符。`breaker.rs:418` 说明 API 只强制上限，但不补偿 UI 的数量承诺，且 `:384` 明确意图补齐。既有 `:554` 测试仅断言各粒度不超过上限，没有检查下限。修复提供足量有效规则或准确披露本地模式能力。 |

## 收窄与未运行边界

- DS-08 的 `day_close_time` 仍只有装配、校验和持久化引用，`shell/scheduler.rs:20` 只声明检查周期。尚不能凭此确定日终时应自动打开回顾、发通知还是执行其他动作；该子断言留为产品预期待确认，不计独立确认 bug。
- 所有正式项均为**源码确认、按条件成立**；没有运行测试、构建、并发/时钟/Keychain 故障注入或 GUI，没有访问用户数据库、真实钥匙串、真实 AI 或外部服务。既有测试只读核查，未将其描述为本轮通过或复现。
- 唯一依赖关键语义是 AI-004 的 regex Unicode 边界，使用 Cargo.lock 对应的本地缓存源码核对；其余判断直接依赖当前生产源码，未猜测外部库行为。
- 仅新增本文件；未改原调查报告、workflow-state、源码、配置、依赖或测试。复核任务质量可交接为 passed；这不代表应用无 P0/P1，亦不授权自动修复。

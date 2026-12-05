---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: CODE-REVIEW
author: 领域与存储审查员
date: 2026-12-04
run_mode: manual
---

# 领域、存储与核心业务审查（PT-02）

## 结论与边界

基线：`6e033bddd253d1d33701a6e4d2003507d6f21491`。本流确认 9 项源码可证实的缺陷，其中 P0 1 项、P1 8 项；编号 `DS-*` 为合并前编号，须经独立复核并与其他流去重。此处“确认”指调用链和实际语义足以支持判断，**未运行或新增测试，未声称真机复现**。审查质量结果为 FAILED（存在 P0/P1），调查任务本身已完成；用户要求不修复，不触发 developer 回流。

本流仅写本文件，未修改源码、配置、依赖、测试或 workflow-state，未访问真实数据库、钥匙串或云服务。使用规则：global、code-review、sql-standard、gate-code-review；项目为 Rust/TS，Go 规则不适用。实现白名单/新 API 文档等面向 TASK-03 改动的门禁不适用本次只读任务。

## 已确认缺陷

### DS-01 · P0 · 钥匙串暂不可用时仍以一次性密钥保存永久数据

- **主位置**：`crates/adhd-store/src/crypto.rs:106`（`with_store`），特别是 115–116 行；关联 `src-tauri/src/state.rs:37`、`crates/adhd-store/src/crypto.rs:169`、`crates/adhd-store/src/repo/tasks.rs:88`、`crates/adhd-shell/src/routes/capture.rs:84`。
- **正常触发条件**：本次启动钥匙串读取/写入失败（如拒绝授权或钥匙串暂不可用），随后用户正常保存捕获、草稿、结束备注或 LLM 配置，再退出和重启。
- **预期**：无法保证持久密钥时应明确阻止永久敏感写入、采用可恢复的降级，或请求用户恢复授权，不能提示保存成功后在下次启动失去内容。
- **实际及根因**：`with_store` 随机生成 `Ephemeral` AES 密钥，仅存进程内；bootstrap 仅记录警告后仍把真实持久 SQLite 连接和这个 Crypto 装入完整可写 `AppContext`。`encrypt`/`encrypt_str` 不限制 `source`，所有写路径正常提交。进程结束后，该密钥消失；后续即便重新获得原钥匙串密钥，也无法解密本次新写密文。
- **影响**：本次降级运行写入的原始捕获、草稿、证据备注、AI 密钥等敏感字段永久不可读；非敏感任务标题/结构可能尚在，不能表述为整库全部丢失。若覆盖既有草稿或 AI 配置，还会取代先前可恢复版本。
- **证据状态**：源码确认；未故障注入真实 Keychain。macOS/Windows 已显式启用 keyring 原生 backend（`crates/adhd-store/Cargo.toml`），不是“默认使用 mock”的问题。
- **修复方向**：将临时密钥模式与永久存储写权限联动；允许纯本地规则/只读使用，但需安全持久密钥或用户显式选择后才能提交敏感永久写入，并加入跨重启降级回归验证。

### DS-02 · P1 · “做完了”只结束计时，步骤永不完成，下一步反复出现

- **主位置**：`crates/adhd-store/src/repo/sessions.rs:388`；关联 `crates/adhd-shell/src/routes/session.rs:168`、`:181`、`crates/adhd-store/src/repo/steps.rs:221`、`src/features/next-step/next-step-view.tsx:82`、`src/lib/mock-transport.ts:1450`。
- **触发条件**：任务有一个或多个步骤，用户启动第一步并在结束对话框选择“做完了”。
- **预期**：所关联步骤写入完成时间，后续从下一条未完成步骤开始；全部步骤做完后任务具有完成语义。
- **实际及根因**：真实 `finish_in_tx` 只写 session、evidence，随后无条件 `tasks.status='ready'`；没有按 `EndReason::Completed` 调用 `complete_in_tx` 或更新任一 `steps.completed_at`。全仓搜索 `complete_in_tx` 仅仓储定义和仓储测试使用。前端下一步明确使用 `find(!completedAt)`，因此同一步持续被选中。正常后端还恒广播 ready。mock transport 则会完成关联 step 并在全部完成后将 task 置 done，两种运行方式表现不一致。
- **影响**：桌面真实应用无法靠“做完了”推进拆解步骤；完成动作后任务重新出现。不是缺少视觉反馈，而是持久业务状态没有变化。
- **证据状态**：源码确认，正常调用链闭合；未执行 UI。
- **修复方向**：结束事务内根据 completed outcome 完成关联 step，并按剩余步骤决定 task 状态；事件载荷使用实际新状态，mock/real 共享契约验证。

### DS-03 · P1 · 本地日期请求按 UTC 日筛选，日回顾与账本漏记/错记

- **主位置**：`crates/adhd-store/src/repo/evidence.rs:95`、`:140`、`:187`；关联 `crates/adhd-store/src/repo/mod.rs:52`、`src/features/ledger/ledger-view.tsx:31`、`crates/adhd-shell/src/routes/review.rs:47`。
- **触发条件**：在非 UTC 时区跨本地与 UTC 日期边界使用应用。例如 UTC+8 用户本地 12 月 4 日 00:30 结束专注，`occurred_at` 保存 `12 月 3 日 16:30Z`，随后打开“今天”的日回顾。
- **预期**：本地 12 月 4 日的记录计入该日及其分钟总数，和前端日期分组、时间页本地日期口径一致。
- **实际及根因**：前端 `localDateString()` 请求 12 月 4 日；list_day/total_minutes 将其直接解释为 `[12-04 00:00Z,12-05 00:00Z)`，不会查询到这条记录。occurred_at 并不是预先偏移到“归属日”的虚构时间：session finish 写的就是 `ctx.clock.now()` 格式化 UTC，insert evidence 也是真实 UTC now。`list_range` 的首尾边界同样错位，周列表边缘日可漏记录。UTC 负偏移地区可将本地晚间记录排除或带入未来/前一天。
- **影响**：今日日回顾出现无记录或分钟数错误；与 time overview（已做 local midnight→UTC 转换）的同日统计不一致。
- **证据状态**：源码确认；未修改机器时区或运行测试。`day_start_utc` 确为 date naive `and_utc()`，无隐藏本地转换。当前 scheduler 没有日终定时处理来补偿此差异。
- **修复方向**：统一日期契约，在路由或 store 查询边界将本地日历日起止转换为 UTC 半开范围，并覆盖正负时区和 DST。

### DS-04 · P1 · 第二次暂停把累计专注秒加到新起点，时间轴画到未来

- **主位置**：`crates/adhd-shell/src/routes/time.rs:167`；关联 `crates/adhd-store/src/repo/sessions.rs:253`、`:262`、`crates/adhd-shell/src/scheduler.rs:215`。
- **触发条件**：09:00 开始，专注 10 分钟后暂停；10:00 恢复，10:05 再暂停，立即请求当日 time overview（示例时间不靠近日边界）。
- **预期**：允许将多个专注段合并成近似色块，但终点应锚定实际暂停时刻 10:05（或至少不能越过查询当前时刻），长度 15 分钟。
- **实际及根因**：第一次暂停 `actual_sec=600`；resume 将 `started_at` 改为 10:00 但保留 600；第二次暂停冻结 900。time 路由用 `started_at + live` 作为 paused end，得到 10:15，然后减 900 秒为 10:00。结果显示 10:00–10:15，查询当时是 10:05。前一段 600 秒在时间长度中保留是对的，但计算终点时又被加了一遍。
- **影响**：暂停后的色块结束钟点虚构为未来，暂停/恢复时色块跳变；跨夜时还可能错误裁剪。
- **证据状态**：源码确认。`routes/time.rs:11`–13 明确承认区间是近似，但承诺“终点锚定”“不越过结束时刻”。本条针对该承诺的计算错误，不把无法精确还原多段分布本身当成 bug。现有暂停跨夜测试只直接插入未 resume 的 paused 行，不能排除此链路。
- **修复方向**：记录或采用实际暂停时间作为终点（同时注意 extend 等动作不能覆盖该锚）；回归覆盖跑→暂停→恢复→再暂停，而非只构造单段暂停数据。

### DS-05 · P1 · 启动缓冲内取消仍写入证据与实际时长

- **主位置**：`crates/adhd-store/src/repo/sessions.rs:343`、`:373`；关联 `crates/adhd-shell/src/routes/session.rs:162`、`src/features/timer/timer-view.tsx:141`、`:168`。
- **触发条件**：点击开始，在 3 秒 Starting 缓冲内点击“取消”。
- **预期**：界面明确承诺“3 秒内可以取消，不会记录”；取消不应留下正向证据或实际专注秒。
- **实际及根因**：按钮调用普通 `finish({kind:'stopped_here'})`；后端 `elapsed_sec` 将 Starting 也视为运行墙钟，finish 无 Starting 取消分支，始终插入一条 stopped_here 证据和 finished session。1–2 秒后取消还会保存非零 actual_sec。即使为 0 秒，evidence 行仍插入。
- **影响**：取消操作污染账本/事件数量，可能在时间页出现 1–2 秒专注块。mock 的 finish 存在 `!wasStarting` 条件，进一步印证真实后端行为漂移。
- **证据状态**：源码确认，未执行取消。
- **修复方向**：为缓冲取消定义专门语义或同事务明确分支，保持任务复原但不计时不入账，真实与 mock 共用取消契约。

### DS-06 · P1 · 重启自动续算未结束会话，把应用关闭期间计为专注

- **主位置**：`crates/adhd-shell/src/scheduler.rs:223`；关联 `crates/adhd-shell/src/crash.rs:122`、`src-tauri/src/state.rs:79`、`src-tauri/src/lib.rs:120`。
- **触发条件**：运行中或 overtime 会话未手动暂停/结束时退出应用或发生崩溃，隔一段时间重新启动。
- **预期**：启动恢复代码明确约定“只提示，不自动恢复计时”，用户决定继续后再累计，关闭期间不作为专注。
- **实际及根因**：recover_on_startup 仅读出 active id、发送一个 settings changed hint，不改变持久 session 状态。setup 无条件启动 scheduler；active 查询重新拿到旧 running/starting/overtime session，`elapsed_sec` 以当前 now 减旧 started_at，整个离线间隔计入。Starting 也会自动推进 Running，Running 可立即变 Overtime。退出托盘路径是整个程序退出时也未看到 flush/pause 处理；隐藏到托盘则仍运行，应区别，不属于本条。
- **影响**：次日重开会显示长时间超时，时间页和最终结束记录把未运行期间算作专注；用户没有选择恢复也已发生。
- **证据状态**：源码确认，跨模块 static trace；未真实退出或崩溃应用。
- **修复方向**：启动前将未结束记录冻结到可解释的恢复状态；持久化安全心跳/已用量并单独处理“用户选择继续”；测试进程重启前后时间推进。

### DS-07 · P1 · “导出全部”静默遗漏超过一年的证据

- **主位置**：`crates/adhd-shell/src/routes/export.rs:180`、`:250`。
- **触发条件**：数据库包含早于导出当天 365 天的证据（例如长期使用的自我关怀记录、已无 task 的历史证据或旧备注），执行 JSON 或 Markdown 导出。
- **预期**：导出“全部数据”的账本完整，或明确告知并允许选择时间范围。
- **实际及根因**：`collect` 将 range.from 固定为 UTC now.date−365 天，随后传给 `list_range_all`。后者虽不设 200 条上限，但仍有 `occurred_at >= from AND < to` 过滤。与同一次导出全量 tasks/steps/sessions/plans 不一致，也没有返回 truncation 标志。
- **影响**：超过一年 evidence 的类型、时间和敏感备注不出现在备份。部分会话可以从 sessions 重建，但 evidence note、自我关怀事件等无法据此复原。本条不是 200 条限制问题。
- **证据状态**：源码确认；未写真实导出文件。
- **修复方向**：导出使用真正无时间截断的 evidence 查询，或在数据导出 UI/返回元信息明确范围并由用户选择。

### DS-08 · P1 · 久坐提醒和日终时间是可保存的空设置，没有执行路径

- **主位置**：`crates/adhd-shell/src/scheduler.rs:232`；关联 `src/features/settings/settings-view.tsx:367`、`:373`、`:379`，`crates/adhd-domain/src/settings.rs:104`、`crates/adhd-store/src/repo/settings.rs:213`。
- **触发条件**：打开系统通知和“久坐提醒”（UI 宣称每 45 分钟提醒），或设置日终时间后保持应用运行至该时刻。
- **预期**：久坐提醒按约定时机触发；用户设置的日终时间影响对应日终流程。
- **实际及根因**：spawn_loops 只有 ticker、fullscreen、quota 三个分支。`DAY_CLOSE_CHECK` 虽定义，却未创建 interval 或被使用；`day_close_time`/`break_reminder_enabled` 在应用逻辑中只有字段装配、验证和读写；全仓搜索 `notify` 没有任何生产调用，只有 trait 定义/平台实现和测试 Noop。没有前端计时器作为补偿。
- **影响**：用户可以成功保存这些选项，但等候后永远没有承诺的提醒/日终动作。
- **证据状态**：源码确认，基于全仓引用核查，不以等待 45 分钟作运行复现。日终具体 UX 尚不明确，最强可报告部分是 UI 明确承诺的久坐提醒；合并者可将日终项放附录。
- **修复方向**：实现并连接设置控制的调度；若当前版本不提供该功能，应避免可操作的虚假承诺。回归检查阈值、通知关闭和重复提醒抑制。

### DS-09 · P1 · 单调时钟未接入会话，系统时钟校正会改变专注时长

- **主位置**：`crates/adhd-shell/src/scheduler.rs:223`；关联 `crates/adhd-shell/src/clock.rs:1`、`:71`。
- **触发条件**：运行会话期间系统时间发生向前或向后校正（用户校时、同步或虚拟机时钟漂移；不是单纯时区切换）。
- **预期**：真实专注时长与剩余秒不受墙钟改动影响，符合 clock 模块的单调时钟声明。
- **实际及根因**：elapsed_sec 全程计算 `now.signed_duration_since(started_at)`，其中 now 来自 wall_now。Clock 虽提供 elapsed_ms/monotonic_elapsed_ms，生产会话/scheduler 没有使用。向前调一小时会立即多算一小时并超时；向后调使当前段归零/倒退，后续暂停会固化错误 actual_sec。
- **影响**：倒计时、超时、时间统计与证据分钟数被系统校时污染。
- **证据状态**：源码确认，未更改系统时间。与 DS-06 不同：一个是本次进程内墙钟变化，一个是跨进程恢复边界；可按修复根因决定是否合并。
- **修复方向**：本次进程内以 monotonic 锚累计，wall clock 仅作显示/持久化；重启恢复单独设计，不靠直接差分旧墙钟。

## 待进一步验证（不计入上述 9 项）

- **DS-L01 · actor 超时并不取消事务**：`actor.rs:119` recv_timeout 返回 Timeout，但 writer 在 `run_in_tx` 继续执行并 commit，且无中止标记。调用方视为失败后重试可能产生重复或“保存失败但实际已写”。缺少正常负载下超过 6 秒的实际证据，不能仅凭可注入慢闭包升级；建议隔离故障测试。
- **DS-L02 · 设置并发缓存快照覆盖**：`routes/settings.rs:89` 基于 cached snapshot 生成 next，在热键注册 await 后只按 patch 落库，再 `replace(next)`。两个窗口并发设置可让 DB 同时包含两个 patch，但后到缓存覆盖先到字段。需控制 await 时序复现，不将顺序普通设置误报为并发缺陷。
- **DS-L03 · plan item.done 恒 false**：`repo/plans.rs:63` 固定 done=false，从未 JOIN task 状态，done_count 恒零。当前完成链路已在 DS-02 断开，直接由正常 UI 构造已 done 计划项还不充分；修复 DS-02 时须同步核查此独立读取缺口，避免步骤修好而计划仍不能完成。
- **DS-L04 · evidence 列表 LIMIT 200 无分页**：`list_range`/`list_day` 截断，而总分钟 sum 全量、kind_count 取列表 len。一天/一周超过 200 次记录时统计会不一致。正常数据规模前提尚未核查，不并入主计数。
- **DS-L05 · 暂存/归档 active task 后 finish 无条件 ready**：可能复活已归档任务；需核对前端是否在会话中允许同时触发归档。未认为仅存在后端入口就等于正常 UI 可达。

## 已排除的重要线索

- **不是无原生 keyring feature**：store Cargo.toml 在 macOS/Windows 显式启用 apple-native/windows-native。Linux 当前 README 只承诺 macOS/Windows，不把 Linux 未持久 backend 记为现有支持平台 bug。
- **不是动态 IN SQL 注入**：tasks/list 和 plans 批量更新动态部分仅占位符数量，值均 params/params_from_iter 绑定。
- **不是 finish 重试重复账本**：finish_in_tx 先判断 finished 并返回，重复正常结束不会重复插 evidence。
- **不是会话启动允许两条 active**：active 检查和 insert 处于同一个串行写事务，正常启动请求串行化；未因缺唯一 partial index 就判定并发 bug。
- **不是暂停时间直接累计**：普通一次 pause/resume 会 freeze actual_sec 并在 resume 重置 started_at，elapsed_sec 对 Paused 返回冻结值；DS-04 专指时间轴显示锚计算。
- **不是 time overview 跨午夜整体归属本身错误**：该页明确约定按结束/查询本地日整体归属，且保留裁剪标记；没有以个人偏好要求拆分会话。

## 模块覆盖与阅读深度

本流没有宣称全仓逐行覆盖。以下区分逐段生产逻辑阅读、关联片段/引用核对、仅索引；测试阅读只核对与候选直接相关者，未全量逐行阅读所有测试。

| 范围 | 深度 | 具体内容/限制 |
| --- | --- | --- |
| domain/session.rs、task.rs、settings.rs、time.rs | 生产逻辑逐段阅读，关键测试核对 | 状态迁移、时长、结束、设置默认/范围与时间 IPC 契约 |
| domain/plan.rs、evidence.rs、capture.rs、breakdown.rs | 生产逻辑阅读 | 容量、列表/回顾、输入、拆解类型与校验 |
| domain/plan_chat.rs、llm.rs、blocker.rs、error.rs、ids.rs、lib.rs、schema/*.json、Cargo.toml | 类型/引用/索引核对，部分大输出截断，未完整逐段阅读 | AI 契约的深审由 PT03 主责；本流不以这些文件为“已逐行审查”证据 |
| store/actor.rs、crypto.rs、migrate.rs、repo/mod.rs、migrations/0001_init.sql | 生产逻辑逐段阅读，部分关联测试阅读 | 事务、连接、超时、退出、密钥、迁移/外键、日期工具 |
| store/repo/tasks.rs、steps.rs、sessions.rs、plans.rs、evidence.rs、settings.rs | 主业务生产路径逐段阅读，关联测试核对 | 创建/列表/更新/删、步骤替换/完成、会话生命周期、计划、证据日期及设置写入 |
| store/repo/consents.rs、blockers.rs | 生产逻辑阅读 | 同意变更、卡点保存与查询 |
| store/repo/ai.rs、llm.rs、codec.rs、error.rs、lib.rs、test_support.rs、Cargo.toml | 定义/引用和相关片段核对，未全量逐行 | LLM/cache/usage 由 PT03 深审；codec 日期序列化/错误映射只核对相关用途 |
| shell/app_context.rs、clock.rs、crash.rs、scheduler.rs | 生产逻辑逐段阅读，关联测试核对 | 缓存、AI槽只读边界、单调/墙钟、恢复、心跳、全屏、配额 |
| shell/routes/capture.rs、task.rs、plan.rs、session.rs、time.rs、blocker.rs、review.rs、export.rs、settings.rs、system.rs | 生产逻辑逐段阅读，关键测试片段核对 | 正常用户链、同意、平台动作、事件、导出；未逐行读完整所有内嵌测试 |
| shell/events.rs、platform.rs、lib.rs | 生产定义阅读/核对 | 事件总线、平台接口和Noop行为 |
| shell/test_support.rs、routes/mod.rs、Cargo.toml | 索引/引用核对 | 隔离 fixture 的运行由 TASK04 确认；不执行 |
| 跨流关联文件 | 仅所引片段 | src-tauri state/lib、前端 timer/next-step/plan/ledger、session store、mock finish，用于闭合候选链，非重复全量审查 |

## 本流验收自检

- 报告已落盘且 frontmatter 完整。
- 已覆盖业务状态、事务、持久化、恢复、日期/时间和部分失败；所有未深入文件列于上表。
- 确认缺陷具有定位、可达触发、实际/预期、根因影响、证据状态和修复方向；待验证项单独列出。
- 未运行测试；未对静态结论声称运行复现；未改源码或真实环境。
- 需合并者重点独立复核 DS-01 降级写入边界、DS-02 与 PT01 重复、DS-04 近似设计不变量，以及 DS-08 中日终具体产品预期。

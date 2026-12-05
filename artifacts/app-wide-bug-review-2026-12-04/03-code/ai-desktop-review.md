---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: CODE-REVIEW
author: AI、隐私与桌面集成审查员
date: 2026-12-04
run_mode: manual
---

# PT-03：AI、隐私与桌面集成静态审查

## 结论与证据范围

基线：`6e033bddd253d1d33701a6e4d2003507d6f21491`。本流发现 **5 项独立、源码确认的缺陷（4 项 P0、1 项 P1）**，另有一项与 PT-02 共同发现的数据持久化缺陷、一项交由 PT-01 收录的候选集契约缺陷，均不重复计数。P0 为仓库 devflow 的“严重可靠性/数据安全/隐私问题”，不表示已在真实用户环境发生。最终编号和严重度应由合并复核确定。

审查方法是读取生产函数、上游调用方、前端普通操作入口、已有相关单测和锁定依赖的语义说明；**没有执行测试、调用真实 AI、操作钥匙串、访问用户数据库或修改业务代码**。所有条目为源码确认，不能标记“已运行复现”。按用户确认的只读任务适配，TASK-03 变更白名单和新 API 文档门禁不适用，亦不触发自动修复。

## 已确认缺陷

### AI-001 / P0：危机预检的 UTF-8 上下文切片可能使应用异常退出

- **主位置**：`crates/adhd-intelligence/src/rules/crisis.rs:155`（同函数 `:156`、`:157`、`:158`）。
- **关联位置**：`crisis.rs:323`、`:348`；`crates/adhd-shell/src/routes/capture.rs:51`；`routes/plan_chat.rs:60`；`Cargo.toml:62`。
- **正常触发前提**：用户在捕获或规划对话输入包含危机关键词及普通多字节上下文的文字；上下文计算产生的边界未落在 UTF-8 字符边界。此处仅记录防御性条件，不提供可作为干扰应用使用的输入、字节布局或复现载荷。
- **预期**：预检对所有合法 UTF-8 输入均应返回判定，命中时显示固定转介卡。
- **实际与根因**：`educational_context` 直接对字符串使用计算出的字节范围切片，没有字符边界校验；Rust 字符串不允许在字符内部索引，因而存在 panic。相邻 `negation_context` 已显式处理字符边界，但本函数没有共享该处理。预检在正常 IPC 捕获/聊天链上同步执行，release 配置 `panic = "abort"` 使该 panic 可终止应用。
- **影响**：在最需要得到稳定响应的输入路径上异常退出，转介卡无法交付，并中断当前桌面进程。
- **验证状态**：源码确认；未运行触发输入或真实桌面应用。已有测试主要覆盖固定短词和单一语境，不能覆盖任意 UTF-8 边界。
- **修复方向**：用字符迭代或统一的安全字符窗口辅助函数提取上下文；两侧窗口均保证合法边界。补充混合 Unicode 输入的不 panic 性质测试，但本次不新增测试或补丁。

### AI-002 / P0：“删除全部数据”后，已删的模型配置和 API Key 仍被运行时继续使用

- **主位置**：`crates/adhd-shell/src/routes/privacy.rs:82`、`:87`。
- **关联位置**：`crates/adhd-domain/src/settings.rs:149`；`routes/settings.rs:182`；`routes/llm.rs:243`、`:266`；`routes/plan_chat.rs:63`、`:66`；`crates/adhd-shell/src/app_context.rs:154`。
- **正常触发前提**：用户曾保存并启用模型配置；在设置里完成“删除全部数据”；仍在同一进程内继续使用应用，并在界面再次同意云端 AI。无需环境变量兜底，也无需重新保存模型。
- **预期**：全部设置和模型记录被删除后，运行时应停止持有已删配置；对话状态应判定没有已配置模型，重新设置模型之前不能使用旧 Key/服务。
- **实际与根因**：删除路径清空 `settings` 后只将 AppSettings 缓存重置为默认值，并对现有 AI 调用 `reset_usage()`；没有清除/重建 AI 槽位。`ProviderRuntime` 继续持有旧 provider 及其 Key。默认 `cloud_llm_enabled = true`；`set_consent(..., true)` 仅写同意并广播，不重建运行时。`runtime_available` 和 `runtime_configured` 又以旧 `ai_now()` 认定可用，因此“和 AI 聊聊”入口仍可放行；重新同意后双闸满足，后端继续取该旧 runtime 发送请求。
- **影响**：界面告知“全部数据已删除”、模型摘要为空，但当前进程仍能向原配置服务发送后续内容并使用已删凭据；违反删除和“只发给设置里启用的那一个 AI 服务”的语义。这里不声称“未重新同意也能正常新发请求”；撤回/删除后新调用的同意门仍然有效。
- **验证状态**：源码确认，调用链从正常删除/重新同意/对话入口闭合；没有使用真实 Key 或网络。
- **修复方向**：删除成功后明确清空运行时和旧 provider，协调所有持有旧 Arc 的在途任务；必要时基于配置版本使旧请求失效。模型状态与设置空列表保持一致。

### AI-003 / P0：撤回云端同意或关闭开关后，排队/重试中的请求仍会新发网络调用

- **主位置**：`crates/adhd-shell/src/ai_runtime.rs:253`、`:293`、`:302`；规划对话同类路径 `:359` 及 `:380`。
- **关联位置**：`crates/adhd-shell/src/routes/breakdown.rs:105`；`routes/settings.rs:182`、`:187`；`crates/adhd-intelligence/src/llm/budget.rs:185`、`:224`。
- **正常触发前提**：已同意且启用云端时发起多个正常拆解，部分请求因并发限制处于队列，或某次正常请求将要进行失败重试；用户在设置窗口撤回云同意/关闭云开关，然后队列释放或重试启动。
- **预期**：撤回/关闭成功后尚未发出的请求不再发送；失败重试必须重新满足当前授权。已经发出的网络内容无法追回，与本项不混淆。
- **实际与根因**：同意门只在 route 启动增强前检查一次，随后 `spawn_enhancement` 克隆 runtime 到独立任务。运行时先 `budget.acquire().await` 排队，之后和重试前没有查询当前同意/开关，也没有授权版本或取消 token；`set_consent` 虽关掉设置开关，却既不取消旧任务也不通知它们。规划聊天类似地在 route 检查后取得 runtime，再进入独立预算等待/重试。
- **影响**：用户明确撤回后，原先尚未发送的内容仍可能发送到云端并消耗调用。这是授权时序缺陷，不是“已发请求无法收回”的固有限制。
- **验证状态**：源码确认的异步时序路径；未运行真实网络或并发复现。并发队列存在有已有 `unmetered_second_concurrent_request_waits` 等测试可佐证，但本流未执行它们。
- **修复方向**：将当前授权/配置版本带入请求生命周期，在取得并发位后、每次实际发送前复核；撤回、关闭、删除时取消未发送任务及后续重试，拒收失效请求结果。与 AI-002 的清空旧配置是相关但独立的不变量。

### AI-004 / P0：紧贴中文的证件号会绕过承诺的发送前脱敏

- **主位置**：`crates/adhd-intelligence/src/llm/sanitize.rs:77`。
- **关联位置**：`sanitize.rs:18`～`:21`；`crates/adhd-shell/src/ai_runtime.rs:261`、`:274`、`:302`；`routes/plan_chat.rs:89`、`:110`、`:121`。
- **正常触发前提**：云端已由用户同意并启用，用户自然书写的任务标题/聊天文本中，证件号与中文标签或正文紧贴，没有空格、标点分隔。仅讨论输入类别，不使用真实个人信息。
- **预期**：证件号整体替换为 `[证件]` 后才发送；被替换的完整片段也加入回显检查。
- **实际与根因**：证件正则使用默认 Unicode `\b`；中文字符和数字都是该语义中的 word 字符，相邻处不形成该断言所需边界，故整个证件规则可能不匹配。已只读核对锁定的本地 `regex-1.13.2/UNICODE.md:184`～`:208` 及 `src/lib.rs:759`，确认默认 `\b` 的语义。
- **后续规则核查**：URL/email 规则只处理自身格式，不会补偿普通证件号。phone 规则可能偶然匹配部分证件数字中的手机号形状，造成局部遮蔽，但不能保证遮蔽全部号码；对于不存在该手机号形状的证件号，原值会完整保留。因此不声称每个证件号都完整泄露，也不把它扩张为所有敏感信息都会漏掉。
- **影响**：特定常见中文书写格式下，本应被遮蔽的标识符可能完整或部分进入 provider 请求，且未加入完整片段回显列表。用户同意使用云端不等于取消发送前遮蔽的既定保护。
- **验证状态**：源码与锁定依赖语义确认，未运行实际发送或处理真实 PII。现有 `masks_id_card` 用空格分隔号码，不能覆盖此格式。
- **修复方向**：改为明确的号码边界策略，区别数字序列与 Unicode 词边界；保留完整原片段用于回显检查。覆盖中文邻接、分隔符、15/18 位和手机号相邻场景。

### AI-005 / P1：规则模式下“细：8–12 步”最多只能生成 5 步

- **主位置**：`crates/adhd-intelligence/src/rules/breaker.rs:386`、`:388`。
- **关联位置**：同文件 `:335`～`:340`、`:359`～`:381`；`src/features/breakdown/breakdown-panel.tsx:28`～`:31`；`crates/adhd-shell/src/routes/breakdown.rs:55`。
- **正常触发**：不配置/不启用云端 AI，或云增强失败时，在拆解面板选择“细（8–12 步）”。
- **预期**：本地简化模式按照所选粒度提供更细的步骤，至少满足界面标注的数量范围，或界面准确说明本地模式的限制。
- **实际与根因**：L3 的 `target_min` 虽为 8，补齐循环同时要求 `g < GENERIC.len()`，而 GENERIC 只有 3 个条目；命中动词时基础只有 2 步，因此最终最多 5 步；无动词时最多 3 步。规则产出不可能达到 8 步。L2 在无动词时也最多 3 步，与 4–6 的提示不符。
- **影响**：云端缺省/失败本应仍完整可用的拆解粒度选择没有实现界面承诺，选择 L3 也无法获得更细的本地结果。
- **验证状态**：源码确认，未执行拆解测试。并非因缺少测试推测；循环上下界直接证明数量上限。
- **修复方向**：为各粒度提供足量且不重复的细分规则，或准确区分本地/云端的能力与选项说明；以普通有/无动词标题验证各粒度返回数量。

## 跨流发现（不计入上述 5 项）

1. **临时密钥仍写持久库**：PT-02 主责条目。`src-tauri/src/state.rs:34` 先打开应用数据目录的持久 DB，`:38` 取得可能为 Ephemeral 的 Crypto，`:39` 仅 warn，`:47` 仍以同一 DB URL 启动读写 actor；没有内存隔离、拒写或可恢复密钥路径。Keychain 暂不可用时，本次新写入的加密字段重启后无法解密。已独立确认并回报 PT-02/主线程。**不能扩张为所有正常启动均丢密钥**：`adhd-store/Cargo.toml` 明确按 macOS/windows 启用 native 后端。
2. **计划 UI 与 AI 候选集不一致**：交由 PT-01 的 FE-010 收录。服务端 `routes/plan_chat.rs:163` 将 Ready 填满 7 个才考虑 Scheduled；PlanView 对统一时间排序列表筛选后取 7 个，产生不同集合。PT-01 已复核并主责记载。

## 待进一步验证的线索（不计正式 bug）

- `breakdown_cancel` 在 Tauri command 中直接转发到 `routes/breakdown.rs:241` 空操作；`spawn_enhancement` 没保存 JoinHandle 或取消注册表。停止后台请求的实现确实不存在，但 UI 的“取消”也可能仅表示放弃应用当前草稿；本流不把这一产品语义未确定的点单独算作正式 bug。其撤回授权后的继续发送问题由 AI-003 更明确地覆盖。
- `validate_breakdown` 的 PII 回显只拼接 action，未覆盖 title/done_when/warnings；`validate_plan_chat` 只检查 reply，草稿 note 只有长度校验。需结合真实模型返回类别、实际可见字段与可达原片段来源，进一步决定影响；不能仅因校验不完整就声称已泄露数据。
- `Budget::reset_if_new_day` 与队列失败时的配额回退使用独立原子计数，跨午夜的并发回退可能使新日计数不准；需要隔离时钟与队列时序验证，未将其计为已确认。
- Windows fullscreen detector 明确返回 false，为已标明的平台能力缺口，非本流的实测回归；用户若依赖该选项，需要 Windows 真机行为确认。

## 已排除的关键疑点

- **root workspace 中 keyring 没有 OS features**：不是 macOS/Windows bug，`crates/adhd-store/Cargo.toml` 的 target 依赖已分别启用 `apple-native` / `windows-native`。
- **设置页回显完整 API Key**：`SettingsSnapshot` 只包含 `LlmProfileSummary`，真实 Key 留在加密读取与 provider 构造路径；`ProviderConfig::Debug` 也已打码，没有据此认定泄露。
- **普通删除启用配置后保留旧 runtime**：单项 `llm::delete` 成功后明确 `ctx.rebuild_ai()`；AI-002 只针对不同的“删除全部数据”路径。
- **模型构造失败偷偷使用旧 provider**：`AppContext::rebuild_ai` 将构造失败替换为 None；非空配置列表无启用项时 factory 不回落环境变量，这些防御分支有效。
- **HTTP 错误体进入日志**：两种 provider 在非成功状态下不读取响应正文，错误仅保留状态码；没有将这一点报告为泄露。
- **Tauri 自定义命令权限缺失**：已静态读取 44 个 autogenerated permission 文件，并与 build.rs 的 44 个命令声明集合比对，missing/extra 均为空。窗口 capability 的实际需求仍需各调用链分别核对；集合相等不是端到端可用性的证明。
- **关闭到不可达托盘**：tray availability 与 close_request_action 对不可用托盘提供 quit 回退；本流没有发现静态确定的不可达回归。
- **macOS unsigned 发布**：README/release 明确披露当前未签名；不将这一既定交付限制伪装为新发现的运行 bug。

## 文件覆盖与检查深度

以下是本流真实阅读/核对范围，不是“所有源文件均逐行读完”的声明。生产实现重点逐段检查；大型测试文件只读相关单测或检索函数索引。代码证据来自当前工作树基线，未重新运行这些单测。

| 模块 | 阅读/核对范围 | 深度与边界 |
| --- | --- | --- |
| shell AI | `ai_runtime.rs`、`llm_bootstrap.rs`、`consent_gate.rs` | 生产路径逐段阅读；增强/对话预算、重试、事件、同意门与工厂；测试按相关分支选读 |
| shell routes | `breakdown.rs`、`plan_chat.rs`、`privacy.rs`、`llm.rs` | 生产函数逐段阅读；相关测试选读；跨读 settings/capture/app_context 验证删除/授权/运行时生命周期 |
| intelligence llm | `provider.rs`、`providers/openai_compat.rs`、`providers/anthropic.rs`、`budget.rs`、`sanitize.rs`、`validate.rs`、`prompt.rs`、`cache.rs`、各 mod | 全部生产逻辑读取；大型 tests 通过测试函数索引和相关用例选读，并非全部测试逐行阅读 |
| intelligence rules | `breaker.rs`、`blocker.rs`、`capacity.rs`、`compassion.rs`、`crisis.rs`、`mod.rs`、`safety.rs`、`lib.rs` | 生产逻辑阅读；模板/词表部分为结构和代表条目核对；未逐项做医学、热线可用性或语言学有效性验证 |
| Tauri Rust | `src/lib.rs`、`main.rs`、`state.rs`、`platform.rs`、`bridge.rs`、`tray.rs`、`commands.rs`、`fullscreen.rs`、`build.rs` | 生产逻辑与注册表阅读；相关纯函数测试核对；无真实窗口、快捷键、托盘、CoreGraphics 或钥匙串实测 |
| 权限与配置 | tauri.conf、main/capture/bar/settings/global capabilities、44 个 autogenerated permissions | 配置读取，命令集合静态比对，未运行 permission runner |
| 工程 | 根 Cargo.toml、rust-toolchain、src-tauri/Cargo.toml、intelligence/store Cargo.toml、Cargo.lock 相关依赖段、release.yml | 依赖/平台 feature 与构建发布参数核对；未全量审计 lockfile 所有三方依赖或执行 CI |
| 资产脚本 | `src-tauri/scripts/gen-icons.py` | 只读核对；未运行。已提交二进制图标不作视觉验收/逐字节分析 |
| 前端交叉引用 | BreakdownPanel、PlanChatPanel、PlanView、ConsentFlow、PrivacyView、PrivacyNotice、providers 相关片段 | 仅为上下游契约和普通操作可达性核对；全前端主责在 PT-01 |
| 存储交叉引用 | crypto.rs、actor.rs 的初始化/读写接口、store manifest | 验证持久库/密钥分支；完整存储/事务主责在 PT-02 |

未覆盖：src-tauri/gen 自动生成 schema 若存在只按 capability 引用处理，未完整阅读；发布产物和图片二进制未审查；没有执行全平台构建、GUI E2E、真实模型或真实钥匙串行为。对 README 的本地存储/脱敏承诺只用于核对明确用户预期，不把宣传文本当作已实测事实。

## 验证与只读自检

- 运行行为测试：未运行，交 TASK-04。
- 静态命令清单核对：读取 build.rs 和 44 个 permission TOML，注册与允许集合均为 44，缺失 0、额外 0；不记作行为测试通过。
- 写入白名单：只新增本文件；未修改源码、配置、测试、依赖或 workflow-state。
- 合并复核重点：5 项正式问题逐项重读引用，特别核查 AI-002 默认开关/重新同意/入口可用性链、AI-003“尚未发送”的队列/重试边界、AI-004 后续 phone 规则的有限补偿。没有网络或 UI 执行证据，不得改写成实测复现。

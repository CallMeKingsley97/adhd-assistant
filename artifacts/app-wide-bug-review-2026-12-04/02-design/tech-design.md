---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: TASK-02
author: 架构师
date: 2026-12-04
run_mode: manual
---

# 全应用只读审查设计

## 目标与约束

审查基线为 `6e033bddd253d1d33701a6e4d2003507d6f21491`，应用版本 `0.6.0`。目标是发现现有应用中可由证据支持的行为缺陷，交付可安排修复的 bug 文档。本文是审查方法设计，不是应用改造方案。

用户已确认 `01-requirement/requirement-report.md` 的范围：全量静态审查，必要时由独立验证阶段运行现有检查；本次不修改源码、配置、测试、依赖或用户数据，不调用真实云端 AI，不提交或发布代码。唯一可写边界为本任务 artifacts。TASK-03 实现和发现问题后的自动修复回流不适用。若检查失败，记录证据和限制，不自行修复。

本阶段读取了 `.codex/agents/architect.md`、`.codex/rules/architect.mdc`、`.codex/rules/global.mdc` 和 workflow-state 规范。通用规则中的实现白名单、实现验收及接口变更文档要求在本任务中不适用：没有业务代码或 API 变更。审查任务仍以独立报告产物、可验证验收和不重叠的主责模块组织。

## 应用链路与检查视角

```text
main / capture / bar / settings
  → React features、Zustand stores、IPC 与事件处理
  → Tauri commands、事件桥、各窗口 capability、平台实现
  → adhd-shell routes、运行时与调度器
  → adhd-domain 业务模型 / adhd-intelligence 规则与可选 LLM
  → adhd-store repository、actor、SQLite、加密与钥匙串
```

这是一份调用边界概览，不表示已证明所有路径均按此工作。审查应同时检查“正常操作能否完成”和“失败、重入、取消后是否仍保持一致”。优先沿可观察的用户行为追踪调用方、状态转换、落库与事件发布，避免仅按文件寻找孤立疑点。

| 用户行为或边界 | 主要代码位置 | 需要核实的约束 |
| --- | --- | --- |
| 捕获、草稿与任务列表 | `src/features/capture/`、`src/store/tasks.store.ts`、shell `routes/capture.rs` / `task.rs`、domain `capture.rs` / `task.rs`、store `repo/tasks.rs` | 保存成功/失败与 UI 一致；输入截断和空值语义一致；列表无静默遗漏 |
| 拆解、下一步与卡点 | `src/features/breakdown/`、`next-step/`、`blocker/`、shell `routes/breakdown.rs` / `blocker.rs`、intelligence rules | 取消和重试不会应用过期结果；步骤状态与任务关系正确；规则回退可用 |
| 专注开始、暂停、恢复、延长、结束/暂存 | `src/features/timer/`、`bar/`、`src/store/session.store.ts`、shell `routes/session.rs`、`scheduler.rs`、`crash.rs`、domain `session.rs` | 单会话约束、elapsed/remaining 计算、重复命令、恢复及结束证据一致 |
| 计划、能量与时间统计 | `src/features/plan/`、`time/`、`ledger/`、shell `routes/plan.rs` / `time.rs` / `review.rs`、domain `plan.rs` / `time.rs` | 本地日期与 UTC 一致；跨日/暂停处理正确；计划条目与任务生命周期同步 |
| 多窗口和系统动作 | 前端 providers/events/windows、Tauri `lib.rs` / `commands.rs` / `bridge.rs` / `tray.rs` / `platform.rs` | 窗口能力允许实际命令；事件订阅与清理正确；窗口隐藏、重开和托盘状态一致 |
| 设置、同意、AI 配置和请求 | 前端 settings、shell `routes/settings.rs` / `llm.rs` / `plan_chat.rs`、`consent_gate.rs`、`ai_runtime.rs`、intelligence `llm/` | 保存与启用语义一致；关闭或撤回后的运行时行为正确；失败和响应校验可用 |
| 数据保存、删除、导出和启动 | store actor/repo/migrate/crypto、shell `routes/privacy.rs` / `export.rs`、`app_context.rs`、Tauri 启动 | 事务与外键保持一致；删除后内存状态同步；迁移/解密失败不导致静默数据丢失 |
| 构建和发布 | root manifest/lock/toolchain、Vite/TS/Tailwind、Tauri config/capabilities/permissions、`.github/workflows/release.yml` | 配置可支持声明的平台和实际命令；不把未经实测的平台推断写成复现 |

## 并行调查与主责划分

同时安排三条独立调查流，适配当前“主线程 + 三个子 agent”的并发上限。主责按文件集合划分，详情见 `execution-plan.md`。各流可以只读引用其他流代码以核实上下游契约，但不得替其他流写报告。一个根因跨多个层时，先作为跨层线索记录，合并复核后仅生成一条正式 bug。

1. **前端与客户端状态**：所有 `src/` 和前端入口/构建配置。重点为用户动作、状态更新、异步请求结果、事件同步、错误反馈和 mock/真实传输差异。
2. **领域、存储与业务状态机**：domain、store，以及 shell 的非 AI 业务路由、应用上下文、时钟、崩溃恢复和调度。重点为持久化、事务、状态不变量、边界日期及统计。
3. **AI、隐私与桌面集成**：intelligence、shell AI/隐私路径、整个 Tauri 和 Rust/发布配置。重点为同意/配置/失败语义、取消和运行时缓存、IPC capability、平台/窗口生命周期。所有安全发现仅记录防御性根因、影响与修复方向，不提供攻击流程或利用工具。

## 证据门槛和严重度

正式条目必须同时具备：具体文件和稳定行号、适用前提与正常触发条件、预期和实际结果、完整根因链、可观察影响，以及验证状态。不得只因代码“看起来危险”、与习惯不同或缺少测试便认定 bug。检查现有测试、调用方和防御分支后仍成立的缺陷才可收录。

| 状态 | 判定标准 | 是否计入确认 bug |
| --- | --- | --- |
| 已运行重现 | 在允许的隔离条件下，现有检查实际表现支持缺陷；记录命令/输入类别、结果与日志 | 是 |
| 源码确认 | 明确且可达的调用链足以证明预期不变量被破坏；交叉检查没有其他分支补偿；未声称运行复现 | 是 |
| 待验证线索 | 依赖未核查的平台、库语义、时序或产品预期，证据尚不闭合 | 否，独立附录 |
| 排除/非缺陷 | 调用方已约束、实际有补偿、仅风格建议或与预期无冲突 | 否，可简要记录排除理由 |

严重度按本仓库 devflow 规则解释：P0 为严重安全/数据安全、数据丢失或生产事故风险；P1 为有明确影响的功能、性能或错误处理缺陷；P2 为非阻断建议。P0 需要特别强的可达性与影响证据，不因出现安全相关函数就升级。若仅有维护建议，报告可保留但不计入 bug 总数。

## 交叉复核与交付格式

调查流先产出各自的模块报告和文件覆盖清单。主线程安排独立复核人按每条候选发现重读上下游、实际分支和现有测试，合并同根因条目、剔除误报，核对最终行号。验证阶段补充真实检查结果后，正式报告不得把“整体测试通过”当作候选 bug 被重现或被排除的证据。

正式报告 `03-code/bug-review-report.md` 应包含：

- 基线、审查结论、确认 bug 数量和严重度统计。
- 按严重度排序的 bug 索引，稳定编号 `BUG-001` 起。
- 每项的主位置与关联位置、触发条件、预期/实际、根因与影响、验证状态及证据、建议修复方向。
- 已排除的关键线索与待进一步验证的候选，均不混入确认 bug 计数。
- 模块覆盖矩阵、实际阅读/检查范围、已有测试的覆盖边界及平台限制。
- 明确本次只报告、没有修复应用代码。

建议修复只说明保持何种约束、哪一层应处理以及回归测试目标，不编写补丁，不提供安全问题的可滥用复现细节。

## 验证设计

CODE-REVIEW 调查角色只读源码，不运行测试。随后由 TASK-04 独立验证角色先检查命令的副作用和本地依赖条件，再按项目现有体系执行必要检查。可考虑：`pnpm typecheck`、`pnpm lint`、`pnpm build`、`cargo test --workspace --locked`、`cargo check --workspace --all-targets --locked`；具体命令应由验证角色基于依赖缓存和隔离性决定。不得运行会访问真实用户数据、钥匙串、真实云服务或修改系统设置的检查。没有必要时不重复整体编译。

构建产物应在可配置时写到本任务 artifact/cache 路径，日志写本任务 `04-e2e/`；本地既有依赖可只读使用。Cargo/包管理器不得更新 lockfile，不安装全局依赖；若沙箱或网络限制阻止必要检查，按运行环境权限规则处理并如实记录。专项 mock 验证脚本只有确认不连接真实桌面应用/数据且输出路径可隔离时才可运行。未满足运行条件则记录 blocked/not-run，而不是改脚本或借用真实环境。

验证报告 `04-e2e/review-validation-report.md` 必须记录每条实际命令、退出结果、检查类型、日志位置、未运行原因和剩余风险。没有新增测试，这是用户“暂不修改应用/测试”的明确范围，不是遗漏开发步骤。

## 完成条件与剩余风险

三条调查均有报告或明确缺口；每个确认 bug 经独立复核；所有正式行号与基线一致；报告统计与条目数相符；实际验证与未运行内容如实记录；最终 git 检查证明没有本次业务改动。TASK-05 只沉淀本次审查过程经验，leader 输出 workflow summary。

这次审查无法证明不存在其他 bug。macOS/Windows 平台窗口、睡眠、全屏、快捷键、系统钥匙串及真实 AI 行为如果没有隔离实测，只能给出源码层面结论和明确限制。外部库语义若成为缺陷判断的关键前提，必须查可靠的当前文档或将其留为待验证。

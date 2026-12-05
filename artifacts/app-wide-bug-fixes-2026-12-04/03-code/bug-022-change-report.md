---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-05
run_mode: manual
bug_id: BUG-022
status: completed
---

# BUG-022 mock 拆解返回契约

已按 `02-design/remaining-fix-plan.md` BUG-022 完成最小修复。唯一生产修改是 `src/lib/mock-transport.ts`；本项独立差异见 [bug-022-source-diff.patch](bug-022-source-diff.patch)。保留工作区既有修改，未提交，未写 workflow-state、review 或 04-e2e。

`breakdown_begin` 与 `breakdown_regenerate` 现在明确返回 `Promise<BreakdownStart>`，在返回前生成非空规则步骤并组装 `{requestId, taskId, parsed, steps, mode: "rule"}`。`scheduleBreakdown` 接收该对象，40ms chunk 复用同步 `steps` 和首步，90ms done 复用同步 `steps`、`parsed` 与请求 ID；不再重新生成规则结果。异步 AI 模拟时序、授权判断、取消集合及再生成计数逻辑保持既有行为，通用 handler 表未重构。

## Acceptance 验证结果

| 验收项 | 结果 | 证据 |
|---|---|---|
| begin/regenerate 同步返回完整对象与非空可编辑规则步骤 | PASS | 公开 `createMockTransport().invoke` 两命令均在 24ms 模拟命令延迟后回包，早于任何规则事件；检查所有字段与步骤内容 |
| 同步与 40/90ms 规则事件一致 | PASS | 精确控制时间，检查 40ms chunk、90ms done，且 `strictEqual` 验证步骤数组、首步及 parsed 对象复用 |
| 取消后无后续事件 | PASS | 开启纯内存 AI 模拟，分别在首个 chunk 前及之后取消；取消完成后的 900ms 无新增 chunk/done |
| AI 模拟仍按既有时序工作 | PASS | 未取消时事件分别在 40/90/720/820ms 出现，同一请求 ID，最后为 ai 模式；关闭云端时只有规则事件 |
| 快速重新生成只接受当前 ID，面板无假错误 | PASS | 真实 `BreakdownPanel` TSX handler 连接公开 mock transport；begin 后 StepList 立即可编辑且无 alert；连续两次快速再生成后过期 ID 零状态写入，当前 ID 保持有效 |
| 手工编辑保护 | PASS | 当前请求的后续 done 不覆盖用户修改 |
| 未知任务 | PASS | 两命令均返回 E002，随后无拆解事件 |
| 类型、lint、独立差异检查 | PASS | `pnpm typecheck`、单文件 eslint、`git diff --check`、独立 patch 反向可应用检查均 exit 0 |

完整脚本为 [bug-022-mock-contract.cjs](bug-022-mock-contract.cjs)，10 个场景通过；命令结果见 [bug-022-verification.log](bug-022-verification.log)。负对照加载本项修改前的生产源码，在首个契约断言按预期失败（字符串而非对象），输出见 [bug-022-baseline-negative.log](bug-022-baseline-negative.log)。

## 验证边界与自检

本项只验证浏览器内存 mock 路径。面板检查执行了真实 TSX 处理器、真实 IPC 包装和公开 mock transport，但 React hooks/时间由 Node harness 控制，**未进行真实浏览器 DOM 走查**，也未验证桌面 Rust 路径。未调用真实 AI、数据库或网络。

已读取当前 workflow-state（large/manual、BUG-022 TASK-03 in_progress，无 last_error）、developer 角色、global/developer 规则及设计段落。Go/SQL 语言规则不适用于此次无 SQL 的 TypeScript 修改；沿用主线程已经检索的现代 Web guidance，无新增 Web API。角色文件所引用的 `.codex/runtime/runtime-adapter.md` 在仓库中不存在，已读取现存 workflow-state-spec 与 devflow 启动/默认配置，不影响已明确的本项白名单和状态交回要求。

本次没有 HTTP API 变更，无需更新 API 文档。独立复核及正式 TASK-04 验证由主线程继续派发。

---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 修复开发
date: 2026-12-04
run_mode: manual
---

# BUG-016 变更报告

## 变更范围

仅修改 `src/features/plan/plan-view.tsx`。未修改任务 store、IPC 契约或其他 BUG 的源码与状态产物。

## 实现

- 编辑集合按原计划顺序包含全部 `plan.items`，追加最多七个非既有的 ready/scheduled 候选，按 task ID 去重。界面、selected、total、buildItems 共用该集合，Active/Done 既有项也能展示与保留。
- 镜像缺失的既有 task 通过 `taskGet` 局部补齐；以 effect cleanup 拒收失效请求，并以 plan 引用标记已补齐数据。未补齐或失败时禁止保存及容量确认写入，并暂停 AI 应用入口；失败提供重新读取按钮。
- 既有桶、合法分钟与顺序原样保存，只有显式取消才从提交集合移除。分钟按钮补充既有的非档位值，例如 30/17 分钟；取消后再选也恢复原桶与分钟。
- 保存成功清除 `pendingSave`；自动启动只选 ready/scheduled 且计划未标记 done 的第一项。Active/Done 仍被保存，全 Done/Active 时不启动会话；overview 入口也按同一状态约束筛选。

## 验证

- `pnpm typecheck`：通过。
- `pnpm exec eslint --config src/dev/eslint.config.mjs src/features/plan/plan-view.tsx`：通过。
- `git diff --check`：通过。
- `node /private/tmp/bug016-plan-handlers.cjs`：11 个场景通过。转译并执行生产 PlanView TSX 处理器，使用真实 domain/time helper 与 store/IPC stub，未引入测试框架或依赖。

场景覆盖：最新七项之外的既有项、100 条镜像外引用的按 ID 补齐、Active/Done 保留、新增后完整有序替换、显式取消、30/17 分钟及桶保持、读取中与读取失败零写入/重试、过期异步响应拒收、全 Done/Active 不启动、跳过不可执行项并定位未完成步骤、容量确认、保存失败保留确认与保存成功清除确认（即使随后启动失败）。

## 验证边界

未运行真实应用或数据库；任务/计划/会话读写使用 stub。日期跨天 generation 仍按设计留给 BUG-021，任务完整镜像仍留给 BUG-017。

## Modern Web Guidance

沿用主线程本轮检索落盘的 `js` 指南；本项使用现有 React effect 生命周期与 Promise 错误处理完成局部补齐，不需要新 Web API 或依赖。

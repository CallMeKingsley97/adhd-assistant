---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 修复开发
date: 2026-12-04
run_mode: manual
---

# BUG-015 变更报告

## 变更范围

仅修改 `src/features/capture/capture-bar.tsx`。`src/lib/windows.ts` 的既有顺序已经满足“主窗显示成功后才返回”的交接边界，因此未改动。

## 实现

- 抽出 `resetConsumedResult()`，统一把已消费结果复位为输入态、清除 result/text/error、清理会话重试引用并把原生捕获窗高度收回 `64px`。
- `startNow` 和 `adjust` 只有在 `moveToMain` 成功返回后才调用 reset；交接或会话启动失败时保留结果供重试。
- `startNow` 记录已经成功启动的 task。若随后主窗交接失败，再次尝试只交接，不重复 `sessionStart`。
- `adjust` 增加错误提示和 finally 清理，并通过同步 `busyRef` 与 React `busy` 状态阻止同一事件循环内的快捷键、按钮和 Esc 重入。
- `keep`、结果态关闭、结果态 Esc 复用同一 reset；输入态关闭/Esc 仍按原语义保存未提交草稿，未把 focus 变成清稿操作。

## 验证

- `pnpm typecheck`：通过。
- `pnpm exec eslint --config src/dev/eslint.config.mjs src/features/capture/capture-bar.tsx`：通过。
- `git diff --check`：通过。
- `node /private/tmp/bug015-capture-handlers.cjs`：通过 15 个场景。脚本转译并执行生产 TSX 处理器，使用真实 `windows.ts` helper 和原生/IPC mock，覆盖连续 start/adjust、64px 复位、session/show 失败保留与重试、同轮连点、keep/close/Esc、草稿保留和 hide 失败。

## 风险边界

未运行真实 Tauri WebView；测试中的 `windowShow`、会话启动和高度 API 使用 mock。真实窗口显示成功后 `windows.ts` 仍会吞掉 hide 失败，但这不会阻止已显示主窗后的 reset。

## Modern Web Guidance

已阅读主线程本轮检索落盘的 `js` 指南及 skill，检查异步协调与错误处理章节；本次组件复位/React ref 操作锁不需要新 Web API，未强行引入取消器、超时或新依赖。

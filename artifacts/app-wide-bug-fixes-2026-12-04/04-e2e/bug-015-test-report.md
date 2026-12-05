---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 测试工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-015
result: passed
---

# BUG-015 验证

结论：passed。核对[开发实测](../03-code/bug-015-change-report.md)及[独立复核](../03-code/bug-015-review-report.md)：`node /private/tmp/bug015-capture-handlers.cjs`执行生产 TSX 处理器15个隔离场景全部通过；`pnpm typecheck`、组件定向 ESLint 均通过。本阶段未重复同组测试。

读取 `capture-bar.tsx` 与既有 `windows.ts`：连续 start/adjust 仅在主窗显示成功后消费结果；session/show 失败保留结果可重试，已成功启动的 task 不重复 `sessionStart`；同步 busy ref 阻止同轮按钮、快捷键、Esc 重入；keep、结果关闭/Esc 统一清理，输入态关闭/Esc 仍保存草稿。height 复位为64px，主窗先显示再隐藏捕获窗。

本阶段实际运行 `git diff --check -- src/features/capture/capture-bar.tsx`：退出0；两个源文件修改时间均早于审查报告，未发现 review 后新增源变化或未解决疑点。测试使用原生/IPC mock 与真实 helper，不访问用户数据、Keychain 或网络。真实 Tauri WebView、桌面 GUI 及平台窗口失败行为为 not-run；hide 失败沿用 helper 的 best-effort 边界。只新增本报告，未改源码、状态或历史报告。

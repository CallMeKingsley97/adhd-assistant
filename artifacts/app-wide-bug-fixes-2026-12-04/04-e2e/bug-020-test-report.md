---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 测试工程师
date: 2026-12-05
run_mode: manual
bug_id: BUG-020
result: passed
---

# BUG-020 验证

结论：**passed**，CR02001 已关闭。核对[核心实测](../03-code/bug-020-core-change-report.md)、[组件与早到事件实测](../03-code/bug-020-guards-change-report.md)、[变更汇总](../03-code/bug-020-change-report.md)及[最终独立复核](../03-code/bug-020-review-report.md)：生产 IPC/store 延迟成功与失败 **38 个断言**、真实处理器延迟结果 **34 个场景**、真实拆解组件早到事件与操作乱序 **11 个场景**均通过；typecheck、对应定向 ESLint 与 diff 检查通过。本阶段核对既有实测证据，未重复执行这些测试。核心脚本最初的沙箱 WebSocket `listen EPERM` 已经批准环境实际重跑消除，38 个断言通过、退出码 0。

Safari 15 兼容回修使用 `Object.prototype.hasOwnProperty.call`。最终 reviewer 已在生产 errors 模块的独立 VM 中模拟 `Object.hasOwn` 缺失，验证 E010 正常、E099/toString/__proto__ 回退 E015、stale 文案为空；回修后 typecheck 与单文件 ESLint 通过。本阶段核对源码及修改时间，指定源码均早于最终审查，无后续变更；实际执行 BUG-020 指定文件 `git diff --check`，通过。

验证覆盖清库后拒收旧成功/失败、镜像与弹层清理、旧授权及父回调和窗口交接阻断；删除命令成功回包豁免，新世代捕获与授权可继续。拆解事件按权威 requestId、任务、代际及操作序号匹配，缓存最多 64 条，并保留用户编辑。

真实 GUI、Safari/WebView、原生 Tauri 多窗口及真实 DB/Keychain/AI 操作为 **not-run**；Providers 的同步清理与 key 重建经源码审查，未做 DOM 挂载实测。世代作废仅阻断前端旧结果与后续副作用，不能取消已进入后端的写命令。本阶段仅新增本报告。

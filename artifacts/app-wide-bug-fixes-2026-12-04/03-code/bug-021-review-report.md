---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 代码审查员
date: 2026-12-05
run_mode: manual
bug_id: BUG-021
---

# BUG-021 独立代码审查

结论：**PASSED**。七文件初审及 CR02101 回修复核完成；P0：0，P1：0，P2：0。CR02101 已关闭，下一步交 test-engineer。

## CR02101 · 已关闭 · 日期身份贯穿 revision

复核位置：`src/app/providers.tsx:82`、`:126`、`:154`；`src/features/plan/plan-view.tsx:51`、`:59`；`src/features/plan/plan-chat-panel.tsx:79`、`:85`。

原问题为 A→B→A 合并提交后，日期字符串不变使旧页面和回调重新有效、计划漏重读。当前 Providers 已订阅 revision 并加入读取 effect 依赖；effect 与事件重读的 catch 都先同步校历，再核对日期、原 revision 和 020 generation。

PlanView 与 Chat 均使用 day:revision key，目标 revision 经 props 传入并固定于对应挂载；guard 先 syncCalendarDay，再检查原日期、revision、组件存活和 generation。中间 B 不提交时，最终 A 的 revision 仍变化，足以触发重读/重建并立即拒绝原挂载的聊天、确认及草稿，不依赖卸载完成。

已核对新增 23 场景的脚本与通过日志：生产 Providers 仅渲染初始/最终 A，以 Object.is 比较实际依赖并验证重读清除 loading；两个组件 key 确实改变；实际 guard 固定原 targetRevision。七条旧 handler 的成功/失败共 14 种、四条旧确认/草稿点击、Providers 旧成功/失败均覆盖。该证据使用生产函数/AST 与 hook 桩，未冒充真实 DOM 测试。

## 通过项与证据边界

- 七文件独立增量未越界；午夜/DST 构造、focus/visible、timer owner 清理、轻量窗权限通过。
- 单向跨日的日期/revision/generation 拒收、targetDay 提交、plan owner 释放与共享引用保留符合设计，017/020 防护保持。无其他问题。
- 接受修复后的 **78 场景**（原 55 + 新增 23）及 types/lint/diff 通过记录，未重复执行测试。真实 DOM/WebView/原生多窗口仍未测；前端失效不代表取消已进入后端的写命令。

已读取最新 workflow-state、变更报告、独立增量及验证脚本/日志；初审已加载 code-reviewer、global/code-review、checklist 与设计。SQL/Go 规则不适用。按派发要求不写 state、不改源码。modern-web-guidance 沿用已读 `js` 指引；本次无新 API 应用。

React 官方语义依据：[外部 store 快照比较](https://react.dev/reference/react/useSyncExternalStore)、[effect 依赖比较](https://react.dev/reference/react/useEffect)、[key 重置状态](https://react.dev/learn/preserving-and-resetting-state)。

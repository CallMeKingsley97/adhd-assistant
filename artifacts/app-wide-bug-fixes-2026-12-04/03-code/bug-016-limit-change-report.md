---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 修复开发
date: 2026-12-04
run_mode: manual
---

# BUG-016 条目上限增量报告

仅增量修改 `src/features/plan/plan-view.tsx`，保持既有完整候选集合、分钟、桶与顺序。

- 对齐后端 `MAX_PLAN_ITEMS = 30`。选择第 31 个新增项时显示“今天最多安排 30 件，可以先移除一件再添加。”，不加入选择；已选项仍可取消，移除后可换选新项。
- 外层处理器负责错误提示；functional updater 只返回选择状态，并检查实际 current 数量，避免同一轮渲染连点两个新增项越界，没有在 updater 里调用 `setError`。
- `saveAndStart` 再次校验超限集合：新增导致超过 30 件时零写入、不启动、不打开容量确认。历史超过 30 件且只包含既有项的集合仍完整保留、允许编辑与原样提交，不静默删项；真实后端仍保有其 30 件验证边界，拒绝时沿用错误提示。

验证：`pnpm typecheck`、单文件 ESLint 与 `git diff --check` 均通过。`node /private/tmp/bug016-plan-handlers.cjs` 共 15 个场景通过，其中新增 4 个场景覆盖已有 30 件拒选第 31 件/取消后替换、同轮渲染连点、历史 33 件保留及取消再还原、保存入口超限零写入。

未修改其他源码、工作流状态、原报告或 BUG-017；未操作真实应用。继续沿用主线程已检索的 Modern Web Guidance `js`，本增量不新增 Web API 或依赖。

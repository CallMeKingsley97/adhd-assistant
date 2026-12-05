---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 前端子开发工程师
date: 2026-12-05
run_mode: manual
---

# BUG-024 前端与 mock 变更

候选按 `createdAt DESC, id DESC` 混排取排除既有计划后的前七项，并补入全部旧项与 picked；已选项掉出窗口后仍展示、提交。selected 独立从 picked 构造，超过30、缺任务引用、非法状态或参数会在发送前明确阻断。

AI 草稿预览、总分钟、容量确认及提交共用旧计划合并逻辑：旧项原序保留，可编辑同ID采用草稿，遗漏旧项保留，新项按草稿序追加；Active/Done恢复旧桶及17/30等原分钟。提交前重读当前目标日 plan 与任务 store；缺引用、非法状态、重复、合并超过30均阻断。Done分钟纳入容量，容量由energy重算；确认绑定合并内容、容量、计划更新标记与任务状态，计划改变后需重新确认，新草稿清除旧确认。应用加同步在途保护，成功后不启动会话。

mock同步 selected长度/唯一/1..480/桶校验、单次内存事实快照、E∪S∪A排序与标题/状态/预计分钟权威读取、锁定合并、跨日拒旧结果。`plan_set_items`严格30上限，保留原分钟，从任务状态派生done/doneCount，保存失败不修改原计划；被移除Scheduled退回Ready。

## 变更边界

- `src/features/plan/plan-view.tsx`
- `src/features/plan/plan-chat-panel.tsx`
- `src/lib/mock-transport.ts`

仅写以上源码和本阶段报告/验证素材；未改workflow-state、review、04-e2e或通用架构。继承BUG-020数据世代与BUG-021 targetDay/revision guard；未新增IPC日期字段。

## Acceptance 验证结果

| 验收 | 结果 | 证据 |
|---|---|---|
| Scheduled/Ready统一排序与七项新增；候选外selected保留 | PASS | 实际mock task_list/快照与整组件PlanView handler |
| 伪造ID、重复、非法状态、非法分钟/桶、31项阻断 | PASS | 公开mock transport与整组件submit/apply |
| 遗漏旧项保留；Active/Done旧桶与17/30分钟恢复 | PASS | mock handler及TSX预览/提交断言 |
| 合并30/31边界、Done容量、当前计划变化再次确认 | PASS | 72分钟统一预览/提交与并发更新用例 |
| 跨日及revision/世代陈旧回调拒收 | PASS | mock在途跨日、整组件陈旧apply/send回调 |
| Safari 15.0–15.3缺少Object.hasOwn时的校验兼容 | PASS | 禁用该API后公开mock/整组件27场景通过 |
| 类型、定向lint、diff | PASS | tiny及旧Safari兼容修正后最终执行全部退出0 |

`node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-frontend-validation.cjs`：43场景通过。脚本加载完整生产TSX组件（只替换React hooks/store与墙钟）和公开mock transport；不访问真实AI/DB。验证素材向编译后的mock附加只读快照入口，辅助断言集合及容量；源码未增加测试出口。

旧源码负对照：`BUG024_BASELINE=/tmp/bug024-frontend-baseline node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-frontend-validation.cjs`，按预期退出1，首项即捕获旧`plan_set_items`把17/30分钟改为15/25。该临时基线由本子任务修改前复制。精确单bug差异另存 `bug-024-frontend-source-diff.patch`（485行、三白名单文件），避免包含前序020/021等累计修改。

最终检查：`pnpm typecheck`、`pnpm exec eslint --config src/dev/eslint.config.mjs src/features/plan/plan-view.tsx src/features/plan/plan-chat-panel.tsx src/lib/mock-transport.ts`、`git diff --check`全部通过。

TASK-03汇总兼容修正：把新增两处`Object.hasOwn`改为`Object.prototype.hasOwnProperty.call`，避免Safari 15.0–15.3缺API导致合法请求或预览失败。白名单生产源码已扫描，无剩余`Object.hasOwn`调用。`BUG024_NO_HAS_OWN=1 node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-frontend-validation.cjs --compat-only`：27个新增场景通过；加载mock模块前禁用宿主API，完整TSX模块在禁用API的VM中执行，覆盖全部五能量×三合法桶、合法整组件提交和`toString`/`constructor`/`__proto__`原型键拒绝。既有43场景未重复运行；补充兼容组后重新执行typecheck/定向lint/diff，均通过。精确source patch已重新生成，仍485行、三白名单文件。

## Modern Web Guidance

检查了forms与js。沿用项目ES2022编译范围和既有交互，本次未引入其建议的新Web API；前端检查服务于提交反馈，权威状态校验仍由后端承担。

## 限制

未调用真实AI/DB；完整应用前的跨窗口DB事务防并发语义仍沿用既有IPC/store架构。本阶段无已知未完成验收项，正式独立审查与TASK-04验证由主线程继续调度。

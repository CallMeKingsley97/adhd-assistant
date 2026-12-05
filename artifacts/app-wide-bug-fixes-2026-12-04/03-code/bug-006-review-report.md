---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-006
review_result: PASSED
---

# BUG-006 独立复核：完成步骤、任务与计划同步

**结论：PASSED。P0 0 项，P1 0 项，P2 0 项。** 本项完成路径、事务与计划读取/事件契约闭合，未发现需要打回的反例。

读取了当前 workflow-state、BUG-006 变更报告、预备修复方案及四个文件的当前差异。当前单项文件为 `store/repo/sessions.rs`、`store/repo/plans.rs`、`shell/routes/session.rs` 和 `src/lib/mock-transport.ts`，均在本项白名单；其他累计差异属于已完成修复。本项没有新增命令或改变 IPC 请求/返回类型，不需要新增 HTTP API 文档。仅新增本报告，不运行测试，不修改源码、状态或其他产物。

## 逐项复核

| 验收 | 结论与源码依据 |
| --- | --- |
| 完成关联步骤及推进下一步 | `sessions.rs:388` 仅在 Completed 分支调用步骤完成函数，随后按该任务剩余未完成步骤数选择 Ready/Done；非关联步骤不被完成。无关联步骤的 Completed 直接 Done，符合已收口方案。 |
| partial/其他结束不完成步骤 | 非 Completed 分支不调用完成函数，任务恢复 Ready。没有用结束会话本身推导所有步骤已完成。 |
| 重复结束幂等 | `sessions.rs:338`～`:340` 在任何写入前对 Finished 早返，保留首次会话结果、步骤完成时间和证据。mock `:1435` 也在修改活动会话、任务、计划或发布事件前早返。真实 route 可以重复发布当前状态的刷新事件，但不会重复业务写入；没有把刷新事件幂等要求扩大为必须绝对静默。 |
| 事务与回滚 | 会话、证据、关联步骤和任务更新都使用同一事务；错误通过 `?` 传播。步骤关联校验即使在完成更新后失败，也会通过 actor 的事务回滚撤销整组修改，不存在先提交步骤的路径。新增回滚测试包含步骤未完成、任务仍 Active 和证据零条检查。 |
| 计划完成状态与计数 | `plans.rs:67` 从 JOIN 的权威 task.status 派生 done，仅 Done 为真；get/list_all/list_by_task 均重新计数。row offset 在单计划与批量查询中分别为0/1，列次序一致，没有错读 status。 |
| 完整引用计划事件 | shell `session.rs:179`～`:183` 在结束写事务中同时取得真实任务状态和全部引用计划的完整快照，提交成功后才广播；计划查询失败也使结束整体回滚。`list_by_task` 过滤计划集合但载入该集合的全部条目，并非只返回当前任务条目；不广播未引用计划。 |
| 查询与排序一致 | get 与批量列表都 JOIN tasks，条目按 bucket、created_at 排列，批量列表额外按 plan_id 分组；没有因新增状态列或过滤丢掉其他条目。计划采用两次批量查询，不引入逐计划 N+1。 |
| mock 完成契约 | mock Completed 完成所关联步骤并保留首次 completedAt；全部步骤完成/无关联步骤为 Done，其他结束为 Ready。引用计划逐项从 tasks 派生 done、重算 doneCount，并发送完整 clone payload。正常启动创建的步骤关联与真实路径一致。 |

## 证据与边界

开发报告记录：store sessions 14 passed、plans 2 passed、shell session 12 passed，shell 全目标检查、TypeScript typecheck 和公共 mock transport 对照通过；本复核只读取报告及对应测试结构，未重新运行命令。测试覆盖两步推进、末步完成、无关联步骤、其他结束、幂等、回滚、六种任务状态的计划读取/导出和完整事件。

Starting 缓冲取消是否入账、暂停时间锚、计时墙钟和其他 mock 细节属于后续独立缺陷，本项没有声称关闭。未执行真实桌面、用户数据库或云端调用。BUG-006 可由主线完成正式验证记录后继续 BUG-007。

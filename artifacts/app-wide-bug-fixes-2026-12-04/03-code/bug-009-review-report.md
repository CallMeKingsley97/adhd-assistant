---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-009
review_result: PASSED
---

# BUG-009 独立复核：启动缓冲取消

**结论：PASSED。P0/P1/P2 均为0。** 已重读当前状态、BUG-009变更报告以及 sessions、shell session、mock 三个文件的关键生产差异和对应新增断言；未发现阻断反例。只写本报告，不修改源码、状态或其他产物，不重跑测试。

| 检查 | 独立结论 |
| --- | --- |
| 取消资格以事务状态为准 | `finish_in_tx` 在事务内重读会话；Finished首先早返，仅Starting且UserStop/Switch转入取消helper。第三秒Start先提交后观察Running则正常收尾，不按前端或事务前快照取消。 |
| 零实际、零证据、步骤未动 | `cancel_starting_in_tx`没有Crypto参数、证据插入或步骤完成调用；只在同事务写finished/actual_sec=0/权威now和恢复任务。备注不能使取消分支意外加密入账。Paused锚清除，不残留活动会话。 |
| 完成与正常停止不被吞 | Starting Completed不符合取消条件，仍执行正常结束事务、完成关联步骤并写证据；Running停止同样正常记账。未用“零分钟”作为删除所有正常结束的条件。 |
| 状态恢复与幂等 | 有计划引用恢复Scheduled，否则Ready；Done/Archived在UPDATE条件中排除，终态及updated_at保持。取消后再提交不同结果仍在Finished早返，不改为Completed或再写证据。helper对非Starting拒绝，不提供绕过正常结束的路径。 |
| 事务与结束时间 | helper全部操作在调用者事务内，错误传播可整体回滚；没有后台或外部IO。正常finish明确使用传入now作为ended_at和证据occurred_at，同一手动时钟下不再混入domain.apply的真实墙钟。 |
| mock契约 | 取消归零、不入账、不完成步骤，恢复Scheduled/Ready并保留终态updatedAt；正常完成及Running停止仍写正向证据，分钟floor/clamp与后端相同。Finished幂等及完整引用计划/结束心跳保留，与前项BUG-006完成契约兼容。 |

开发报告记录store sessions21、shell session14、shell全目标check、typecheck及mock009/mock006对照通过；本复核读取测试结构并确认其覆盖0/1/2秒、计划关联、带备注、重复结束、第三秒提交顺序、Starting Completed、权威now、终态保留与事务回滚，未重新执行命令。

改动限定本项三文件，不增加IPC、依赖或新失败状态。helper可供后续启动恢复复用，但本报告不声称BUG-010重启恢复已经修复。缓冲期由后端状态决定，超过三秒但调度尚未推进仍会被视作Starting；这是当前确定的事务状态契约，测试没有把未观察到的UI时序冒称实测。BUG-009可正式验证后继续下一项。

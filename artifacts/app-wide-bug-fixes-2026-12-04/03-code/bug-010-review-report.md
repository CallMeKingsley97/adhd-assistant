---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-010
review_result: PASSED
---

# BUG-010 独立复核：启动前冻结运行检查点

**结论：PASSED。P0/P1/P2 均为0。** 已重读当前状态、BUG-010报告、专用检查点与冻结生产路径、迁移及启动装配关键变动；没有发现本项阻断反例。仅新增本报告，不修改源码、状态或其他产物，未运行测试。

| 检查 | 独立结论 |
| --- | --- |
| 检查点与段基数区分 | checkpoint_in_tx只写checkpoint_sec/at，不覆盖actual_sec、started_at或时间轴字段。Start/TimeUp写累计快照但维持段基数；Pause/Finish固化累计，Resume从已冻结累计建立新起点和检查点，延长不移动快照。 |
| 迟到快照保护 | checkpoint事务重读ID对应的状态、段起点、actual基数与结束标记；旧Pause/Resume/Finish之前的快照被跳过。scheduler状态推进先比对完整Session，不让旧Start/TimeUp通过额外事件路径改写新检查点。已有更大秒数或未到保存周期的合法快照不会被倒写。 |
| 启动同步屏障 | Tauri state.rs迁移成功后在主连接同步执行freeze并提交，再构造DbClient/AppContext与AI；错误经`?`返回，setup不能拿到尚未冻结的上下文。after_setup仍只是只读提示，不承担与scheduler竞争的冻结任务。 |
| Running/Overtime恢复 | 同事务读取所有遗留运行记录；只采用配对且累计不低于actual、采样不早于当前段起点的检查点。否则保留已固化actual及保守段起点锚，不以启动now减旧started_at补算关机时长。转Paused后首tick冻结，用户Resume才开始新段。 |
| Starting/Paused/Finished | Starting调用BUG-009无Crypto取消helper，零实际、零证据、步骤不完成并恢复任务状态；原Paused不在冻结查询集合中，锚与updated_at不改；Finished也不再处理。多条记录中任何错误使整个恢复事务回滚，避免部分暴露运行上下文。 |
| 追加迁移和旧记录 | 0003追加两个nullable字段，checkpoint_sec限定u32范围；旧记录保留NULL。注册顺序在0002之后，测试保留旧库重开幂等和真实第二列ALTER失败时首列/版本整体回滚。没有重写0001或扩张Session IPC。 |
| 保存错误可见性 | 周期检查点写失败传播AppError而非静默宣称已保存；恢复只信最近成功落盘检查点。未知尾段可能少计，但不会补入离线时间。 |

开发报告最终记录migrate8、sessions24、crash8、scheduler11测试通过，以及store/shell/Tauri全目标check通过；对应持久库重建、5小时离线、Paused/Overtime、Starting取消、失败回滚和旧TimeUp回归结构与实现一致。本复核不把这些隔离结果扩张为真实用户数据库或桌面实测。

## 后续联动边界

当前可信检查点仍用墙钟采样`at >= started_at`及墙钟差控制保存周期。BUG-013接入单调计时后，应同步复核墙钟回拨时的检查点可信性、保存周期和恢复段标识，避免合法单调累计因墙钟排序被丢弃。本项的目标是重启只采用现有可信检查点、不补算离线；这条后续联动不要求在BUG-010扩大代码修改。

正常心跳下可能少计未保存的不足5秒尾段；延迟/存储失败时少计范围可扩大，旧NULL记录未知尾段不可恢复。该限制在开发报告明确，不影响本项安全冻结目标。可由主线正式验证后继续BUG-011。

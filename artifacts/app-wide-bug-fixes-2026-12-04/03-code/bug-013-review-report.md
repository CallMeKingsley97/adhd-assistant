---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-013
review_result: PASSED
---

# BUG-013 独立复核：单调会话计时与检查点集成

**结论：PASSED。P0/P1/P2均为0。** 已读取最新状态、集成设计、变更报告及核心源码/断言，未发现本项阻断反例。仅新增本报告，未改源码、状态或旧报告，未重跑测试。

| 核查 | 结论 |
| --- | --- |
| 会话锚与事务 | SessionOps在同一同步临界区完成DB操作与提交后register/clear，锁序为SessionOps→DB，writer只用克隆计时快照、不反锁。函数持锁期间没有await。start/真实Paused→Running提交成功后建锚，Pause/Finish只清对应ID；旧Finish不清新会话锚，失败回滚保留原锚。 |
| 单调累计 | 匹配ID/段起点/基数时才按mono差累计；Paused/Finished或缺锚只返回落盘actual，不从读取建锚、不补墙钟差分。Start/TimeUp、幂等Resume和Extend不重建锚；scheduler/session/time使用同一事实，时间页锁内取rows与live后锁外排版。 |
| 超时未知结果 | session写结果统一经committed；Timeout置共享needs_recovery，后续采样和操作返回E004，真实迟到commit测试验证不能把超时当作回滚。正常可确定错误不退役锚；恢复仍通过新进程启动冻结。 |
| 检查点与owner | 周期按累计秒差节流，不比较采样墙钟先后；新owner必须等于当前段started_at且sec不低于基数。允许墙钟回拨后的at早于段起点，修复BUG-010联动。legacy NULL沿用保守规则；错段/缺对不采信，损坏解析映射E004并使事务/启动失败。 |
| 追加迁移 | 0004仅追加nullable checkpoint_started_at，不猜测回填旧owner、不改旧迁移。start/resume及各种检查点维护owner，取消清owner。旧配对保留NULL、列冲突失败不记版本和重开回归均有对应断言。 |
| Starting展示 | TimerView消费匹配当前ID的权威tick，移除Date.now差分和本地重挂载三秒计时；session.store只拒绝错ID及同会话迟到Starting，未扩成新的事件协议。新会话Starting仍允许，取消状态继续由后端事务判定。 |

开发报告记录session19、clock2、app_context4、scheduler17、time19、checkpoint8、migrate9及既有store session24通过，Rust检查/typecheck/定向lint与隔离SSR/store回归通过。本复核读取核心断言确认其覆盖墙钟±1小时、mono一分钟、Pause/Resume/Extend、失败与超时、旧ID、owner回拨及前端缓冲，不重复执行命令或声称真实桌面验收。

## 剩余边界

旧finished ID的重复finish仍可能广播hasSession=false，这是既有会话事件合流问题，本项没有声称修复全部事件排序；按主线既定BUG-018处理。本项保证旧ID操作不退役新计时锚。ETA仍在BUG-019范围，单调值不能跨进程直接续算，重启继续冻结到可信检查点后显式Resume。白名单为集成九项加授权TimerView及session.store最小guard，其他既有改动保持。可正式验证后继续BUG-014。

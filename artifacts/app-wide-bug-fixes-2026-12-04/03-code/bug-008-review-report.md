---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-008
review_result: PASSED
---

# BUG-008 独立复核：持久暂停锚

**结论：PASSED。P0/P1/P2 均为0。** 已重读当前状态、BUG-008 change-report及四个文件的关键差异；本项没有发现阻断反例。仅新增本报告，未修改源码、状态或其他产物，未重跑测试。

| 检查 | 结论 |
| --- | --- |
| 追加迁移 | 新0002只新增nullable paused_at，0001未改，旧行保留NULL，不猜历史锚。migrate注册版本2，原有应用/幂等断言改为MIGRATIONS/latest_version，注入坏迁移使用latest+1；仍断言前半DDL回滚和失败版本未记录。旧库重开测试验证列仅添加一次、旧状态与实际秒不变。 |
| 聚合读取 | SessionRow增加可空paused_at，list_for_time在现有12列Session与标题后读索引13；通用Session/IPC字段没有扩张。finished路径仍用ended_at，不受残留暂停锚影响。 |
| Pause/Resume | sessions.rs:254的重复Pause在写入前早返，保留锚、actual_sec及updated_at。首次合法Pause在同事务写state/actual_sec/paused_at=now；Paused→Running的Resume或Start清锚并重置段起点。错误传播保留事务整体回滚。 |
| Extend与重开 | Extend只改planned_sec/updated_at，不改paused_at或started_at；独立锚不会被延长时间覆盖。临时文件库测试检查commit、重开、幂等apply后的锚和秒数稳定。 |
| 时间页 | time.rs:169取paused_at，旧NULL回退started_at并min(now)，不再把全部累计时长加到新段起点。长度仍取actual_sec，正常未裁剪终点是真实第二次暂停；未来锚有明确防御夹限。 |
| 既定跨午夜口径 | 进行中仍按查询日整体归属，clip_to_day沿用BUG-007本地边界。暂停跨午夜可裁为新查询日零高块，完整actual_sec仍统计；本项没有把产品口径改为按历史暂停日归属。 |

开发报告中的migration6、sessions17、time19及shell全目标check通过记录与新增测试结构一致。两段暂停、重复Pause、Extend/重复查询、落盘重开、回滚、旧库NULL和未来起点均有对应断言；本复核未重复执行命令。

历史NULL数据无法恢复真实暂停时刻，保守锚可能提前；报告明确了这个限制。min(now)在墙钟异常回拨时可夹限显示终点，未声称能修复计时墙钟缺陷。当前四文件均符合白名单，不修改依赖或通用IPC。BUG-008可完成正式验证后继续BUG-009。

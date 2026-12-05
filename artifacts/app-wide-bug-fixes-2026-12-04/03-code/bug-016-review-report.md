---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-016
review_result: PASSED
---

# BUG-016 独立复核：完整计划编辑集合

**结论：PASSED。P0/P1为0，P2建议1项。** 已读取当前状态、变更报告及PlanView关键处理器；仅新增本报告，不改源码、状态或其他产物，未重跑测试。

| 检查 | 结论 |
| --- | --- |
| 完整编辑事实 | 候选按原plan.items顺序包含全部既有项，再加最多七个非既有Ready/Scheduled；Map按ID去重。selected、total及buildItems从同一集合派生，不把七个新增上限用于裁掉已有项。 |
| 缺失任务水合 | taskGet按缺失ID补齐，effect cleanup拒收过期结果，hydrated绑定plan对象；未齐或失败时阻止保存、容量确认及AI应用，失败可重试。没有把未读到旧项当作用户删除。 |
| 显式删选与值保持 | enterPick收完整桶/分钟，取消再选优先恢复原值；非档位合法分钟进入按钮列表，Active/Done既有项仍可展示保留。只有明确取消才从selected移除。 |
| 保存与启动边界 | 成功setItems后清pendingSave，随后只选未done的Ready/Scheduled启动；Active/Done不自动启动，全部不可执行也不start。保存失败保留确认，启动失败不重新留下已成功保存的容量弹层。 |
| 范围与验证 | 唯一源码PlanView在白名单，任务store/IPC不改。报告记录typecheck、定向lint、diff及11个生产处理器隔离场景通过；本复核只读处理器/断言，没有真实窗口或数据库测试。 |

## P2建议：提前呈现30项计划上限

完整旧计划最多30项再加7个新候选，界面目前仍可能允许选择超过30项。服务端set_items在删除旧项之前校验MAX_PLAN_ITEMS，超限会明确E001且不写，因此不构成本项静默丢安排或P1阻断。建议后续在选择/确认处提示30项上限，避免用户提交后才见错误；不能以截断提交集合解决。

跨日generation、完整任务镜像与AI候选一致性分别留给BUG-021/017/024，本复核没有扩大本项。可正式验证后继续BUG-017。

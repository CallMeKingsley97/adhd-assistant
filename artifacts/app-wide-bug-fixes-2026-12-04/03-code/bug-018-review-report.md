---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-018
review_result: PASSED
---

# BUG-018 独立复核：卡点原子切段与事件合流

**结论：PASSED。P0/P1/P2均为0。** 已读取当前状态、设计、变更/IPC报告和九文件核心生产逻辑、回归断言。只新增本报告，不改源码、状态或其他产物，不重跑测试。

| 检查 | 独立结论 |
| --- | --- |
| 可选ID兼容 | Tauri Option、IPC可选/null和mock缺省/null均保持普通start；有活动仍E003。提供ID必须与事务内active匹配，无活动/不匹配零写入；旧shell四参wrapper保留，不把null改为第三种预期状态。 |
| 结束与启动原子性 | 同一SessionOps→DB事务校验目标/预期、旧Switch收尾和新INSERT，new.continue_of为旧ID。正常旧段只写一次PartialProgress，Starting复用零证据取消；目标关联首个未完成步骤。失败回滚旧会话、证据、任务，提交后才register新单调锚。 |
| 最终状态与计划 | 事务完成后取得去重旧/新任务和完整引用计划；同任务仅播最终Active，跨任务分别用真实ID与最终状态，共享计划只发一次。不是广播中间Ready或单条plan item。 |
| 旧ID与权威tick | 重复finish仍保留旧结束结果，读取真实active并发布其tick/bar；clear旧ID不退役新锚。start/extend/迁移/scheduler的plannedSec/actualSec一致，前端新字段可选，旧载荷继续估值。 |
| 前端水合与完成 | Providers对空镜像/新ID合并hydrate，保留最新tick、序号拒收旧回调；idle清镜像和在途水合并只刷新一次。store hydrate修订、finish仅请求ID清理、跨窗extend保留较新累计，未让旧finish/旧hydrate覆盖新段。 |
| 卡点动作和mock | 两个按钮共用同步busyRef，捕获点击时ID，时长与显示一致、第三轮2分钟；失败保留解药并水合。mock先验证/分配/准备再同步提交，正常四态切换、证据和完整计划事件与后端一致；没有前端串联finish→start留下半成功。 |

开发报告记录store27、shell session25、scheduler18、shell/Tauri check、typecheck/lint、前端19/publicmock7和旧006/009回归通过。对应新INSERT失败、旧锚继续、expected并发单赢家、四态/跨任务、旧finish与乱序水合等断言与实现一致；本复核没有重新执行或声称真实桌面验收。

九文件符合设计白名单，无新命令/权限；新增可选参数和tick字段在独立IPC契约中准确说明。单调准入、超时隔离和完成/取消旧修复保持；本项不扩张ETA（BUG-019）、全局数据清空generation（BUG-020）或任意事件序列协议。可正式验证后继续BUG-019。

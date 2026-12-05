---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-009
---

# BUG-009 变更报告

启动缓冲内停止现在由结束事务重读真实 SessionState 决定是否取消。仍 Starting 且结束原因是 UserStop/Switch 时，写 finished/actual_sec=0，不写证据、不完成步骤，按计划关联恢复 Scheduled 或 Ready；正常 Running 停止和 Starting Completed 继续正常结束落账。已结束会话重复操作保留首次结果。

已读取当前 BUG-009/TASK-03 workflow-state、remaining-fix-plan 的 BUG-009 和先前加载的 developer/global/developer/sql-standard 规则。只完成开发与自检，后续独立复核和正式验证由主线程调度。

## 变更文件与关键逻辑

| 文件 | 变更 |
|---|---|
| `crates/adhd-store/src/repo/sessions.rs` | finish 事务重读后，仅 Starting+UserStop/Switch 走取消。新增可复用 `cancel_starting_in_tx(tx, id, reason, now)`，不接收 Crypto，不加密备注、不写证据或后台 IO；Finished 幂等早返，非 Starting 拒绝取消。任务仍引用计划则 Scheduled，否则 Ready，Done/Archived 保持终态。正常 finish 的 ended_at 显式使用传入 now，避免 domain.apply 内部真实时钟与调用方手动时钟不一致。 |
| `crates/adhd-shell/src/routes/session.rs` | 文档说明缓冲取消和正常结束区别。增加路由0/1/2秒取消、计划恢复、权威结束时刻、Running停止/Starting Completed回归；既有“所有结束均写正向证据”测试先推进 Running，保留正常结束契约和测试。 |
| `src/lib/mock-transport.ts` | Starting 非Completed取消强制actualSec=0，保持步骤未完成、恢复Scheduled/Ready，终态任务不复活且不改其updatedAt。Finished仍幂等早返。正常完成均写证据，包括Starting Completed和零分钟正常结束；分钟按实际秒floor/clamp，与真实finish一致。仍广播任务、引用完整计划和结束心跳。 |

本轮源码仅修改以上三个白名单文件，唯一正式产物为本报告。未改 workflow-state、锁文件、依赖、其他源码或历史报告，没有包级格式化，也未开始 BUG-010。

## Acceptance 验证结果

| 验收项 | 结果 | 证据 |
|---|---|---|
| Starting 0/1/2秒停止归零不入账 | PASS | store覆盖3种秒数×UserStop/Switch×有无计划的12种情况；路由覆盖3种秒数×计划关联；actual_sec=0、证据零条，带备注取消也不写证据。 |
| 步骤与任务不残留Active | PASS | 取消后关联步骤未完成、active session为空；无计划任务Ready，有计划Scheduled，TASK_CHANGED携带实际状态。 |
| 已Done/Archived任务不复活 | PASS | store构造Starting期间任务已变终态，取消保持原终态；mock相同取消分支保留终态及原updatedAt。 |
| 重复取消无副作用 | PASS | store取消后再提交Completed/不同秒数与证据ID，返回与首次相同、仍无证据；路由及mock同样验证首次结果保持。 |
| 第三秒心跳竞争以事务状态为准 | PASS | store确定性覆盖两种提交顺序：Start先提交，finish重读Running并保留3秒/1证据；取消先提交，actual_sec=0/0证据，迟到Start被Finished状态拒绝。请求准备时的Starting状态不决定写事务分支。mock用可控时钟与ticker callback验证相同顺序。 |
| Running正常停止不被吞 | PASS | 既有正常证据测试保留；新增store/routing第三秒Running停止产生1条证据、3实际秒。mock同样生成1条零分钟正向证据。 |
| Starting Completed仍正常完成 | PASS | store/routing缓冲第2秒Completed保持2实际秒、1证据，完成关联末步并转Done；mock同样对照，不走取消。 |
| 结束时间同源 | PASS | 取消与正常结束均断言ended_at等于传入手动时钟now；正常结束证据occurred_at等于相同now。 |
| 取消事务失败整体回滚 | PASS | 无Crypto helper取消后注入非法SQL，回滚到Starting、无ended_at、任务Active；既有正常收尾和暂停锚回滚测试继续通过。 |

## 执行验证

| 命令 | 结果 |
|---|---|
| `cargo test -p adhd-store sessions --locked --offline` | 21 passed，0 failed。 |
| `cargo test -p adhd-shell routes::session --locked --offline` | 14 passed，0 failed。 |
| `cargo check -p adhd-shell --all-targets --locked --offline` | 通过。 |
| `npm run typecheck` | 通过。 |
| `node /private/tmp/bug009-mock-check.cjs` | PASS；通过公共invoke接口、可控Date及ticker，验证0/1/2秒取消、Scheduled/Ready、重复取消、tick顺序、Running停止、Starting Completed、权威结束时间。 |
| `node /private/tmp/bug006-mock-check.cjs` | PASS；此前两步/末步/无关联步骤/Partial/幂等及计划完整事件保持。 |
| `git diff --check` | 通过。 |

最后补齐mock取消终态updatedAt保持后，再执行TypeScript检查及两份mock脚本，结果通过。测试只使用独立内存库、固定测试密钥、Noop平台和已有本地TypeScript依赖；没有访问真实用户数据库、Keychain、网络或AI服务。

## 技能与范围说明

客户端修改前再次直接调用本地缓存modern-web-guidance CLI检索“取消Starting会话和恢复计划状态”；返回analytics/dialog等低相关指南，无适用于本项完成契约的指导，没有引入其API或UI建议，检索全程离线。

权威结束时间修正仅限本项finish写路径：采用调用方now覆盖domain.apply的结束时刻，保持会话和证据一致；没有扩展其他业务时钟。`cancel_starting_in_tx`为后续启动恢复复用准备，但本轮未实现BUG-010。

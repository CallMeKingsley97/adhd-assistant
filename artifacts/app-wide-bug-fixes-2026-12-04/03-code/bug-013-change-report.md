---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug: BUG-013
status: implementation_completed_pending_review
---

BUG-013 已按最新 `02-design/bug-013-integration-design.md` 实现。运行时长改由同一进程的单调锚计算；墙钟只用于持久时间戳、归属日和显示。墙钟前后跳一小时且单调推进一分钟时，tick、超时、暂停、时间页与证据只累计这一分钟。

## 实现与边界

- `app_context.rs` 新增所有上下文 clone 共用的 `SessionOps`，短同步锁覆盖会话读取、时钟取样、事务提交、锚更新及同步事件发布，锁序为 SessionOps → DB，不跨 await，writer 闭包只接收计时快照，不能反锁。锚包含会话 ID、段 `started_at`、落盘基数与单调起点；计算使用饱和运算。不存在匹配锚时仅返回落盘 `actual_sec`，读取历史快照不会建锚或补墙钟差分。
- `routes/session.rs` 的 start 与真实 Paused→Running 在提交成功后注册锚，pause/finish/取消只清对应会话的锚。Start、TimeUp、extend、幂等 resume 不重建锚。Starting 的主动推进与 pause/resume/extend 合并事务，避免后续失败留下半次状态迁移。finish 与状态迁移在 writer 内重读行并取单调累计，读错直接返回，不再使用 `unwrap_or(0)`。
- 明确事务失败保持原锚。`StoreError::Timeout` 可能对应迟到提交，会将共享 SessionOps 标为需要恢复，此后会话推进和采样均返回 E004，须重启后走已有启动冻结屏障；没有修改 actor 或声称超时已回滚。
- `scheduler.rs` 与 `routes/time.rs` 共用 SessionTiming 的单调累计。时间页持锁取得 rows 与对应 live 秒数，释放后再排版。scheduler 迁移错误返回调用方，超时后不再发布旧计时或采样；保留旧 tick 的事务快照 guard。
- `sessions.rs` 的周期 checkpoint 按累计秒数差至少五秒采样，不再按墙钟先后节流；低于当前基数或可信检查点的累计值被拒绝。保留状态、运行段起点、基数及 ended guard。
- 追加 `0004_checkpoint_segment.sql`，新增 nullable `checkpoint_started_at`，未改 0001/0003，未猜测回填旧 owner。start/resume 设置新段 owner，Start/TimeUp、pause/finish、周期采样与启动冻结维护 owner，Starting 取消清 owner。新配对以 owner 等于当前 `started_at` 且累计不小于基数判可信，允许 checkpoint 墙钟早于段起点；旧 NULL owner 继续保守校验墙钟。缺对/错段取基数，字段格式损坏返回 E004 并阻止提交。
- `clock.rs` 与测试 `ManualClock` 拆开 wall/mono；旧 `advance_secs` 仍同时推进两者，新增独立推进方法用于时钟跳变回归。
- `TimerView` 删除 `Date.now()-startedAt`、200ms effect 及本地倒计时状态，依据当前会话的权威 tick 推导 Starting 显示，重挂载不重给三秒，也不自行把状态切为 Running。
- 经主线补充授权，`session.store.ts` 仅增加两个必要 guard：拒绝明确不匹配当前 ID 的 tick；同会话离开 Starting 后拒绝迟到 Starting tick，防止准备期和取消展示重开。新会话 Starting 正常接受。本次未引入事件序列协议或扩大其他状态排序；snapshot/hydrate/session switch 的整体一致性留给后续既定项目。

本轮源文件仅设计白名单的 9 个 Rust/SQL 路径，加补充授权的 `TimerView` 与 `session.store.ts`。没有回滚前 001–012 的修改，没有修改配置、锁文件、工作流 state 或其他 source；未运行包级 fmt，未接触真实应用数据库、系统时间、Keychain。测试使用隔离内存库与临时文件库。

## 验证事实

| 检查 | 结果与覆盖 |
| --- | --- |
| shell `routes::session::tests` | 最终 19 passed；新增墙钟 ±3600/单调累计、多次恢复、幂等 resume/extend、时间页/证据同口径、Starting 合事务回滚、finish 失败保留锚、缺失 ID 读错、旧 finish 不清新锚、无锚读取不补算、并发 start 单赢家与共享锚。 |
| shell `clock::tests` | 2 passed；注入 wall/mono 独立，墙钟前后跳不改变单调值。 |
| shell `app_context::tests` | 4 passed；真实 actor 超时回归使用零预算与通道阻塞，调用方先超时，停止 tick/后续操作，放行 writer 后证实迟到 commit 仍可能发生，恢复标志保持。 |
| shell `scheduler::tests` | 17 passed；包括 wall 前后跳、每累计五秒持续 checkpoint、单调一分钟准确 TimeUp，以及既有迟到 TimeUp 对 pause/resume/finish 的保护与失败回滚。 |
| shell `routes::time::tests` | 19 passed；保留已修本地日边界、暂停锚、跨日、legacy、上限与总计一致性。live fixture 显式登记同进程锚，未让生产读取路径自动建锚。 |
| store `repo::sessions::tests` | 既有 24 passed；新增后用 checkpoint 过滤补验新边界，未无故整组重复。 |
| store `checkpoint` 过滤 | 8 passed；包含累计节流/迟到快照、新 owner 回拨后文件重开、离线零增长、显式恢复更新 owner、错 owner 保守取基数、损坏字段 E004、迁移兼容与失败回滚。 |
| store `migrate::tests` | 9 passed；追加 0004、旧配对保留 NULL owner、重复应用、既有重开幂等、列冲突失败不记录版本。 |
| shell/store all-target check | 通过；末次仅移动测试专用 StepId import 后补跑 shell all-target check，无 warning。 |
| Tauri check | `cargo check --manifest-path src-tauri/Cargo.toml` 通过；当次 StepId unused warning 已随后消除，未重复整个 Tauri check。 |
| 前端 | `npm run typecheck` 与仅 TimerView/session.store 的 ESLint 通过；store 补丁后两项再次通过。 |
| 隔离前端回归 | 使用 TypeScript 转译生产 `TimerView` 与 `session.store`，真实 React SSR 加 stub Zustand/IPC：elapsed 0/1/2 显示 3/2/1；Date.now ±1h、重复 mount 均不影响；Running 移除准备/取消；迟到 Starting 和错 ID tick 不更新镜像；新 ID Starting 可正常接受。全部断言通过。 |
| 差异 | `git diff --check` 通过。 |

以上 Rust 过滤测试均成功；未运行整仓测试。其余 shell 过滤组通过已构建测试二进制执行，避免重复 cargo 编译。前端验证为隔离 SSR/store 回归，没有声称完成真实浏览器或桌面窗口走查，后续 TASK-04 可据此补充交互验收。

## 主线复核提示

请重点检查锁序与提交后建锚、所有 timeout 都进入共享恢复状态、Start/TimeUp/幂等 resume 不重置锚，以及 checkpoint 新 owner 与 legacy NULL 分支。当前单调锚无法跨进程恢复；恢复继续采用 BUG-010 的冻结到可信 checkpoint 与显式 Resume，不补计未知尾段或离线时间。

已核对 modern-web-guidance 检索结果及主线落盘的 js/时间建模资料；本次前端仅删除墙钟差分并消费权威秒数，不适用 Temporal、日期建模或新增 Web API，无相关指南要求引入的新实现。

等待主线 CODE-REVIEW；本角色未进入 BUG-014，也未写入后续阶段目录。

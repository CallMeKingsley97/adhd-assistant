---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-02-preparation
author: 架构师
date: 2026-12-04
run_mode: manual
status: prepared
scope: BUG-013与BUG-010检查点集成
---

本稿细化 remaining-fix-plan 的 BUG013，等待前序逐项闭环后实施。已核对需求、architect/global、clock、session/time、scheduler 和仓储。当前检查点用 `now-cp_at<5` 节流，冻结用 `cp_at>=started_at` 判可信；回拨一小时后即使单调累计正确，也会停采样或丢失可信秒数，须一起修。

采用 `AppContext` 共享 `SessionOps: Mutex`，仅一个活动锚 `{id, started_at, baseActual, monoStart}`。同锁完成读取、wall/mono 取样、事务重读与提交、锚变更、同步事件发布；不跨 await，锁序为 SessionOps→DB，writer 闭包不得回锁。`elapsed` 只对匹配段计算 `baseActual+(monoNow-monoStart)/1000`，饱和运算；Paused/Finished 或无匹配锚只取落盘基数，不从旧快照建锚或回退墙钟差分。时间页同锁取得行与累计，再在锁外排版。

`start/apply_event/finish` 使用上述临界区：start、真实 Paused→Running 提交成功后按返回行登记锚；Start/TimeUp、extend、幂等 resume 不重建；pause/finish/取消成功只清对应锚。Starting 主动推进与后续操作合并事务，finish 禁止 `.unwrap_or(0)` 吞读错。明确回滚保留原锚；DB 超时可能迟到提交，标记需恢复并停止状态推进/采样，要求重启冻结，不能假设已回滚。

`checkpoint_in_tx` 改用累计秒差≥5节流，拒绝回退值，保留状态、段起点、基数 guard。追加 `0004_checkpoint_segment.sql` 的 nullable `checkpoint_started_at`：新配对以 owner=当前 started_at 且秒数≥基数为可信，不比较墙钟先后；start/resume 设置新 owner，Start/TimeUp/周期采样及 pause/finish 随配对维护，取消清 owner。`freeze_unfinished_in_tx` 同用此规则；owner NULL 的旧配对保留原保守校验，缺对/错段只取基数，格式损坏返回 E004。迁移不回填猜测，不改 0001/0003。

独立锚锁会留下提交与登记间隙；只放宽时间戳校验会误信 legacy 旧段。共享短锁加一个 owner 列最小且可审计，无新依赖或 IPC 变更。

验收：ManualClock 与 clock 单测拆开 wall/mono；wall±3600、mono+60 时 tick、超时、暂停、时间页和证据只增60。覆盖多次恢复、幂等/延长、旧 tick 与 finish/新锚竞争、失败回滚及超时停采样。文件 fixture 验证回拨后仍每5秒保存，重开采信早于 started_at 的新 owner 配对，离线零增量、显式恢复才建新锚；旧 NULL/错段/缺对、迁移幂等与失败不记版本均有回归。执行 shell 的 clock/app_context/scheduler/routes::session/routes::time、store 的 sessions/migrate 过滤测试及两 crate check。

实施白名单（仓库相对路径；回归在这些模块内补充）：

```text
crates/adhd-shell/src/clock.rs
crates/adhd-shell/src/app_context.rs
crates/adhd-shell/src/scheduler.rs
crates/adhd-shell/src/routes/session.rs
crates/adhd-shell/src/routes/time.rs
crates/adhd-shell/src/test_support.rs
crates/adhd-store/src/repo/sessions.rs
crates/adhd-store/src/migrate.rs
crates/adhd-store/migrations/0004_checkpoint_segment.sql
```

本轮仅新增本稿；未改源码、state 或既有 plan，未执行测试，以上均为待实施验收。

前端补充：`TimerView` 的 Starting 三秒目前仍以 `Date.now()-startedAt` 计算，纳入 BUG013。优先删去墙钟差分与其定时 effect，以匹配当前会话的权威 tick 推算 `elapsed=max(0,plannedSec-remainingSec+overtimeSec)`、`grace=max(0,3-elapsed)`；Starting 初始基数为0，因此包含起始缓冲秒数。状态和取消资格继续由 tick/后端事务决定，不用本地计时提前切成 Running。若保留200ms显示插值，仅按同一会话的最新权威取样加 `performance.now()` 差值，不能在每次 session 对象更新或重新挂载时重给完整三秒。

补充白名单：`src/features/timer/timer-view.tsx`；必要时允许 `src/store/session.store.ts`，仅增加按会话ID保存的单调取样信息，clear/切换/退出 Starting 时退役，不扩到 ETA（留给 BUG019）。不引入 Temporal 或库，沿用 Safari15 的 `performance.now()`。验收补充：Date.now 前后跳一小时、重挂载和迟到 tick 均不重开缓冲；权威 elapsed=0/1/2 显示3/2/1，第三秒收到 Running 后移除取消展示；本地插值到零不能伪造状态。运行前端 typecheck/lint，并用隔离 tick 与浏览器走查验证。

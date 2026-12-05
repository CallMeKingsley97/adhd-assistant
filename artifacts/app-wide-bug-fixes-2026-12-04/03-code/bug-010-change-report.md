---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
---

# BUG-010 修改报告

已实现重启时冻结到最近可信运行检查点：数据库迁移后、DbClient 与 AppContext 装配前，同步提交恢复事务；失败直接中止 bootstrap，因此首个调度心跳不能按上次的 started_at 把关机或崩溃后的离线墙钟计入专注。

本次只处理 BUG-010，不进入后续 bug。已有 BUG001–009 及 Unicode 回归修改保持；没有修改 workflow-state、lock、依赖、Clock 或 domain Session/IPC。

## 变更文件与方案映射

| 文件 | 变更及目的 |
|---|---|
| `crates/adhd-store/migrations/0003_session_checkpoint.sql` | 追加可空 `checkpoint_sec` / `checkpoint_at`；秒数限制在 u32 范围，旧行保持 NULL，不猜测历史运行时长。 |
| `crates/adhd-store/src/migrate.rs` | 注册第三次迁移；补旧持久库升级、重开幂等、第二条 ALTER 失败时回滚首列及版本的测试。 |
| `crates/adhd-store/src/repo/sessions.rs` | Start、Pause、Resume、Finish 与 Starting 取消同步维护检查点；运行保存只写检查点，不覆写 `actual_sec` 当前段基数。新增事务冻结入口与迟到快照保护。 |
| `crates/adhd-shell/src/scheduler.rs` | 每 5 秒保存累计运行快照；保存失败返回可记录错误。Start/TimeUp 推进也在事务内比对当前 Session，避免旧推进间接覆盖恢复后的检查点。 |
| `crates/adhd-shell/src/crash.rs` | 新增使用主连接的同步启动屏障；原 `recover_on_startup` 保持只读提示。补独立 fileDB 重建上下文与失败回滚回归。 |
| `src-tauri/src/state.rs` | migration 后直接调用同步屏障，再装配 DbClient、上下文及 AI；冻结失败通过 `?` 阻止 bootstrap 返回。after_setup 不承担冻结职责。 |

`checkpoint_sec` 保存包含当前活动段的累计秒数；`actual_sec` 在运行时仍只代表当前段之前已固化的累计基数。暂停与结束将权威累计同步固化，继续则用已冻结累计重新建立段起点与检查点。延长计划不会移动检查点或暂停锚。

冻结事务处理所有遗留 Starting、Running、Overtime。Starting 复用 `cancel_starting_in_tx`，零时长、无证据、步骤不完成，任务恢复既有 ready/scheduled 语义。Running/Overtime 转为 Paused，采用完整且属于当前段的检查点：检查点累计必须至少等于已落盘 actual，采样时刻必须不早于当前 started_at。无完整检查点或检查点属于旧段时，仅保留已落盘 actual，暂停锚保守取当前段 started_at；不会从启动 now 反推未知尾段。原 Paused 不更新任何字段。

保存检查点会在写事务内重新校验 session id、活动状态、started_at、actual 基数与 ended_at。Pause/Resume/Finish 后迟到的旧快照直接跳过；Start/TimeUp 状态推进额外比较完整 Session，变更过的计划或运行段等到下次心跳再判断。

## Acceptance 验证结果

| 验收项 | 结果 | 实际验证 |
|---|---|---|
| 独立持久库重建上下文前冻结，离线不入账 | PASS | `file_reopen_freezes_running_before_first_tick_and_resume_adds_only_new_segment`：保存 13 秒检查点；再运行 2 秒且尚未到保存周期；关闭上下文并推进 5 小时；迁移/冻结后才返回重建上下文，此时为 Paused、actual=13、paused_at=采样时刻，首 tick 剩余 587 秒且无超时。 |
| 暂停保持，显式继续仅增加新段 | PASS | 上述测试再推进 1 小时仍完全保持冻结 Session；Resume 后运行 7 秒、结束得到 20 秒；最终重开已结束记录不变，未重复累加检查点。 |
| Overtime 冻结与原 Paused 不变 | PASS | `file_reopen_freezes_overtime_and_leaves_existing_paused_session_unchanged`：遗留 Overtime 转 Paused，保留 73 秒；原已暂停并延长的 Session、updated_at 与 paused_at 均保持。 |
| Starting 无证据取消 | PASS | `file_reopen_cancels_starting_without_evidence`：2 秒缓冲后离线重开，finished/actual=0、任务 ready、evidence=0，首 tick 空闲。仓储已有取消回归同时覆盖关联步骤、计划任务与事务状态。 |
| 旧检查点不覆盖已固化累计 | PASS | `startup_freeze_preserves_closed_segments_when_checkpoint_is_missing_or_stale`：无检查点、累计低于 300 秒 actual、采样属于前一段、缺失配对字段均保留 actual=300；合法检查点采信 310 秒及采样锚。 |
| 新迁移注册、重开幂等及失败回滚 | PASS | `checkpoint_migration_preserves_legacy_running_data_and_is_idempotent_after_reopen` 保持旧 Running/actual=300 且检查点 NULL，重复迁移只有两个新列；`checkpoint_migration_failure_rolls_back_first_column_and_version` 验证真实 0003 第二列失败，第一列与版本均不提交。 |
| 冻结失败不暴露调度上下文，所有变更回滚 | PASS | `startup_freeze_failure_rolls_back_all_sessions_and_does_not_return_context`：第一条 Running 冻结后第二条 Starting 的任务更新注入失败，重建上下文返回 Err，第一条仍 Running/actual=0、暂停锚 NULL，Starting 未取消，证据为零。生产 bootstrap 在该屏障之后才构造上下文并返回，setup 才可能启动调度。 |
| 心跳周期、基数与错误可见性 | PASS | `heartbeat_checkpoints_every_five_seconds_without_changing_segment_base`：3 秒 Start 检查点→周期内不写→8 秒新检查点，actual 基数仍 0、updated_at 不移动；注入检查点失败返回 E004，原快照不变。 |
| 迟到心跳和状态推进不污染新检查点 | PASS | `checkpoint_rejects_late_snapshot_after_pause_resume_or_finish` 与 `delayed_time_up_cannot_overwrite_paused_resumed_or_finished_checkpoint` 分别覆盖直接保存与旧 TimeUp；恢复/结束仍保留 23 秒，旧 TimeUp 携带的 600 秒未写入检查点。 |
| after_setup 仅提示，没有并发冻结 | PASS | 持久回归中 Resume 后调用只读 `recover_on_startup`，仍是 Running；冻结只在同步 bootstrap 屏障执行。 |

## 实际命令结果

全部使用本地缓存离线执行，没有启动真实 App、访问真实用户库或 Keychain。

| 命令 | 结果 |
|---|---|
| `cargo test --offline -p adhd-store migrate::tests` | 8 passed，0 failed |
| `cargo test --offline -p adhd-store repo::sessions::tests` | 24 passed，0 failed |
| `cargo test --offline -p adhd-shell crash::tests` | 8 passed，0 failed |
| `cargo test --offline -p adhd-shell scheduler::tests` | 最终版本 11 passed，0 failed |
| `cargo check --offline -p adhd-store -p adhd-shell -p adhd-ai-assistant --all-targets` | 最终版本通过，包括 Tauri crate；未运行 Tauri 应用或真实平台测试 |
| `git diff --check` | 通过 |

## 自检与边界

本轮应用源码仅涉及设计白名单六个文件，报告仅写入本 TASK-03 的 `03-code/bug-010-change-report.md`；不执行包级格式化、网络操作、提交或状态写回。修改前保存了涉及的五个存量源码快照在 `/tmp/adhd-bug010-baseline`，逐文件增量应用，未恢复或覆盖其他已存在修改。

正常 1Hz 心跳和成功检查点保存下，重启可能少计不到一个 5 秒检查点周期的未知尾段；调度延迟或存储失败时，仅采用最近成功落盘快照，少计范围可能扩大，仍不补算离线时间。旧版本没有检查点的历史尾段无法准确恢复，选择保留已固化 actual。当前进程内墙钟校正的问题仍属于 BUG-013，本项未修改 Clock/monotonic 路径。

API 文档无需变更：只有内部存储与启动行为变化，Session 序列化字段及 IPC 命令签名保持。

TASK-03 已完成，交回主线程做本 bug 独立复核与后续验证，不自行进入 BUG-011。

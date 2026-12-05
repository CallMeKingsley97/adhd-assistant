---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
---

# BUG-012 修改报告

已将设置中承诺的每 45 分钟休息提醒接入真实调度循环。提醒只依赖 `Clock.elapsed_ms()` 的单调时间，通知总开关与休息提醒开关同时开启才开始周期；关闭任意开关清除周期，重新开启时重新起算。没有增加未定义的日终动作或 OS 空闲检测。

## 变更文件与方案映射

| 文件 | 修改及目的 |
|---|---|
| `crates/adhd-shell/src/scheduler.rs` | 增加 45 分钟周期与静态中文文案；`spawn_loops` 的 1Hz ticker 分支实际调用 `send_break_reminder`，平台错误只记错误码。新增 5 项隔离提醒回归。 |
| `crates/adhd-shell/src/app_context.rs` | 增加所有上下文 clone 共用的 `BreakReminderState` 单调锚；达到阈值时在短锁内领取并推进锚，随后在锁外 await 通知。新增同步设置发布方法，与提醒准入共享锁，防止旧设置快照重建已关闭周期。新上下文从构造时刻开始新周期。 |
| `crates/adhd-shell/src/routes/settings.rs` | 设置成功落盘后通过 `ctx.replace_settings` 发布；任意一个提醒开关真实变化时同步清除或重建周期。两个心跳之间快速 off/on 也不会沿用旧锚；同值开关或无关设置不重置。 |
| `crates/adhd-shell/src/test_support.rs` | 扩展 `RecordingPlatform` 的通知尝试/成功记录、失败注入与阻塞 future；增加可推进时钟与记录平台组合的隔离内存夹具。未修改 Clock 的真实实现。 |

两个开关全开时采用“应用运行且功能开启每 45 分钟”的口径，不依赖是否存在专注会话。提醒正文固定为“已经专注一段时间了，起来活动一下吧。”，标题“休息提醒”；不包含任务标题、原文、笔记、模型内容或其他个人数据。

本轮锚在调用 `Platform::notify(...).await` 之前就已推进到当前单调时刻。通知成功、失败或在途等待都不会允许同一周期重新发送；长时间没有调度且跨过多个周期时只尝试一次，不追补历史提醒。关闭后若已有平台通知在途，本项不取消已领取的通知，但之后不再领取下一轮。

## Acceptance 验证结果

| 验收项 | 结果 | 实际证据 |
|---|---|---|
| 44:59 无提醒，45:00 一次，下一周期再提醒 | PASS | `break_reminder_fires_at_45_minutes_and_repeats_without_burst`：2699 秒尝试数 0，2700 秒 1，同一时刻 clone 再调用仍 1，下一 2700 秒为 2。 |
| 双开关 gate 及快速 off/on 周期重置 | PASS | `break_reminder_each_gate_off_on_between_ticks_restarts_period` 分别切换通知总开关和提醒开关，在 44:59 关闭并立即开启、期间无心跳；旧阈值不发送，新启用 45 分钟后才发送；关闭任一后推进 5 个周期仍不发送。 |
| 同值开关或无关设置不重置 | PASS | 上述测试周期临界前更新字号并同值写入通知 true，下一秒仍按原新周期发送，没有额外延迟。 |
| 墙钟校正不影响，重建上下文新周期 | PASS | `break_reminder_uses_independent_monotonic_clock_and_new_context_starts_fresh` 使用独立 wall/mono 原子时钟，wall 前跳 100 天、后跳 200 天、再前跳 400 天都不触发或延迟单调阈值；重新构造上下文从当前 mono 重新起算。 |
| 通知失败不在 1Hz 刷屏 | PASS | `break_reminder_failure_advances_period_without_one_hz_retry`：首次阈值失败，后续逐秒调用不重试；下一周期才再次尝试，平台恢复后下一周期成功。 |
| 跨多个周期最多一次，无突发追补 | PASS | 第一项测试推进 4 个周期后连续调用 5 次，总尝试只增加 1；再满一轮才追加下一次。 |
| await 前领取、并发不重复、真实 loop 入口 | PASS | `break_reminder_real_loop_claims_once_before_blocked_notify_await` 实际启动 `spawn_loops`，ticker 到阈值进入替身的阻塞 notify；通知 future 尚未完成时 clone 调用仍只尝试一次；释放后成功一次并终止测试 loop。 |
| 静态中文内容，无任务 PII | PASS | 阈值测试预置不应进入通知的用户标题，所有记录均严格等于静态标题和正文，且不包含任务标题。 |

## 实际验证

| 命令 | 结果 |
|---|---|
| `cargo test --offline -p adhd-shell scheduler::tests` | 16 passed，0 failed；其中新增 5 项提醒测试，既有会话、检查点和全屏回归均通过 |
| `cargo test --offline -p adhd-shell routes::settings::tests` | 15 passed，0 failed |
| `cargo check --offline -p adhd-shell --all-targets` | 通过 |
| `git diff --check` | 通过 |

全部测试使用隔离内存数据库、固定测试密钥、Noop/Recording 平台与可控时钟。实际 loop 只调用测试通知替身，没有等待 45 分钟、发送用户通知、访问真实 App/Keychain 或修改系统时间。

## 自检与交接

本轮只修改主线程扩充许可的四个白名单源码文件与本 `03-code/bug-012-change-report.md`；已有其他 bug 修改保持。没有修改 workflow-state、lock、Clock 真实逻辑、依赖或其他源码，没有执行包级 fmt、联网或提交。

API 文档无需修改：设置字段和 IPC 命令签名保持，既有提醒开关获得实际执行路径。本 bug 无遗留实现事项；TASK-03 完成，交回主线程独立复核，不进入 BUG-013。

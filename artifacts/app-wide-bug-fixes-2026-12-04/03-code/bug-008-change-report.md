---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-008
---

# BUG-008 变更报告

第二次暂停现在使用独立持久化暂停锚作为时间轴终点，不再把前一段累计时长加到恢复后的新起点。Pause 成功写当前 now，Resume 清空，重复 Pause 和延长不改锚；通用 domain Session 与其 IPC 结构没有新增字段。

已读取当前 BUG-008/TASK-03 workflow-state、remaining-fix-plan 的 BUG-008 及既有 developer/global/developer/sql-standard 规则。本轮只完成实现与开发自检，独立审查和正式验证由主线程继续调度。

## 变更范围与逻辑

| 文件 | 变更 |
|---|---|
| `crates/adhd-store/migrations/0002_session_paused_at.sql`（新增） | 追加 nullable `sessions.paused_at TEXT`，旧行保留 NULL；不修改 0001，不猜测历史暂停时刻。 |
| `crates/adhd-store/src/migrate.rs` | 注册迁移2。现有测试的版本、应用清单和跳过数改用 latest_version/MIGRATIONS；注入失败版本用 latest+1，并继续断言合法前半DDL回滚且失败版本未记账。新增旧版 paused 行升级、重开和幂等验证。 |
| `crates/adhd-store/src/repo/sessions.rs` | SessionRow 只读聚合带 paused_at，时间页 JOIN 读取它；第一次合法 Pause 写锚，已经 Paused 的重复 Pause 直接返回并保留原实际秒及 updated_at。Paused→Running 的 Resume/Start 迁移清锚并更新运行段起点。Extend 继续只改 planned_sec/updated_at。 |
| `crates/adhd-shell/src/routes/time.rs` | Paused 终点取 `row.paused_at.unwrap_or(session.started_at).min(now)`，长度仍为累计 actual_sec；旧 NULL 行取运行段起点作为保守锚。保留既有进行中按查询日归属和跨午夜裁剪语义。修正旧测试的错误起点+累计秒预期，并增加两段暂停与 legacy 回归。 |

本轮源码只修改以上四项；唯一产物是本报告。没有改 workflow-state、其他源码、domain/IPC、依赖、lock、0001 或历史报告，没有包级 cargo fmt，也没有回滚此前修复。

## Acceptance 验证结果

| 验收项 | 结果 | 证据 |
|---|---|---|
| 10分钟→暂停→恢复5分钟→二次暂停 | PASS | store 回归记录两次不同真实锚，Resume 清除旧锚，最终累计900秒；shell 通过真实 start/pause/resume 路由和手动时钟验证未裁剪终点等于第二次暂停 now，起点为终点减900秒。 |
| 重复Pause不污染锚 | PASS | store 第二次 Pause 使用不同 now/999秒，返回仍等于首次900秒暂停结果；锚、actual_sec、updated_at均未改。shell 同样通过重复Pause验证绘图区间不变。 |
| 暂停后延长/重复查询不移动锚 | PASS | store Extend 后锚保持原时刻，SessionRow重读相同；shell 延长5分钟并重新查询后展示起止和900秒均相同。 |
| 重启读取稳定 | PASS | 在临时文件SQLite完成暂停、延长、commit，关闭连接后重开并重新执行迁移；SessionRow读取的 paused_at、Paused状态、actual_sec和planned_sec与落盘相同。 |
| 错误整体回滚 | PASS | Pause写锚和状态后注入无效SQL，事务失败后仍Running/actual_sec=0/paused_at=NULL；迁移失败测试保持前半DDL和版本记录均回滚的断言。 |
| 旧库升级幂等 | PASS | 仅应用0001后插入旧paused/900秒行，再应用迁移2，原状态/秒数保留且锚NULL；关闭重开后再次apply无新迁移、只存在一列paused_at。 |
| legacy保守稳定且不未来 | PASS | 旧NULL锚使用started_at，普通时间推进、延长、重读后端点保持相同；未来started_at场景端点被夹到查询now。原旧跨午夜测试继续保持当日零高块及完整actual_sec统计。 |
| 跨午夜不扩展统计口径 | PASS | 主线程明确要求保留进行中按query-day归属。新增锚的会话跨午夜后仍按新查询日裁为零高块，不晚于now；数据库内真实paused_at保持不变。 |

## 执行验证

| 命令 | 结果 |
|---|---|
| `cargo test -p adhd-store migrate --locked --offline` | 6 passed，0 failed。 |
| `cargo test -p adhd-store sessions --locked --offline` | 17 passed，0 failed。 |
| `cargo test -p adhd-shell routes::time --locked --offline` | 19 passed，0 failed，含既有 BUG-007 时区专项回归。 |
| `cargo check -p adhd-shell --all-targets --locked --offline` | 通过。 |
| `git diff --check` | 通过。 |

测试使用隔离内存库、临时目录文件库、固定测试密钥和Noop平台；未打开真实用户数据库、Keychain，没有网络或AI请求。

## 迁移与展示限制

旧paused行没有真实暂停历史，迁移保留NULL；started_at回退是稳定保守估计，可能使展示区间提前，不能声称恢复暂停时刻或原分段分布。新paused_at只恢复终点，绘制长度仍是累计actual_sec，多个运行段仍近似合并。

`min(now)`是防御未来锚或墙钟回拨的夹限。未裁剪且时钟正常时显示终点等于paused_at；跨午夜仍按既有查询日规则裁剪，可变为当日午夜零高块，因此裁剪后的displayEnd不保证等于历史暂停时刻，但持久锚不被查询、延长或重启改写。

BUG-008已完成本阶段实现与自检；未开始BUG-009，等待主线程继续调度。

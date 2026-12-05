---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-007
---

# BUG-007 变更报告

证据账本、统计、日回顾和时间页现在通过同一个 helper，把本地日历日期转换为 UTC 半开查询区间。开始日与结束日的次日边界分别解析，保留原事件 UTC 时间戳，支持跨日时区与真实夏令时变更。自我关怀轮换使用本地今天。

本轮承接 BUG-006 已完成状态；已核对当前 `workflow-state.json` 为 BUG-007/TASK-03、remaining-fix-plan 的 BUG-007，以及先前已加载的 developer/global/developer/sql-standard 规则。只完成实现与开发自检，后续独立审查和验证由主线程继续调度。

## 变更范围与关键逻辑

| 文件 | 变更 |
|---|---|
| `crates/adhd-store/src/repo/mod.rs` | 新增 `local_day_start_utc`、`local_date_range_utc`。正常日期直接解析午夜；使用 `earliest()` 处理时区转换器返回的重叠候选；午夜缺失时按秒寻找当天首个有效时刻，并往返验证 UTC→Local，拒绝跳变边界的伪有效结果。整日不存在、反向范围和日期溢出返回 Invalid/E001。闭区间终点取下一日独立解析结果，不加固定 24 小时或沿用起点 offset。原 UTC helper 仍供原调用者使用。 |
| `crates/adhd-store/src/repo/evidence.rs` | list_range/list_range_all/list_day/count_day/total_minutes 全部共享本地日期窗口，SQL 仍是参数化的 `occurred_at >= start AND occurred_at < end`。不改事件落库或返回时间。 |
| `crates/adhd-shell/src/routes/review.rs` | 日回顾自动采用仓储统一窗口；compassion 当日轮换改用 `ctx.today_local()`。增加日回顾/证据列表一致性与本地/UTC 跨日的轮换回归。 |
| `crates/adhd-shell/src/routes/time.rs` | 删除回退 UTC 午夜的旧 helper，查询与裁剪复用 store 安全边界。边界错误通过 Result 传播到 IPC E001；保留日期 MAX 的原有防御错误文案。原测试时间来自本地边界，继续保持此约定。 |
| `crates/adhd-shell/src/routes/export.rs` | 经主线程明确扩充白名单，仅把现有范围起止的 `now.date_naive()` 两行改为本地日期，避免 list_range_all 改为本地语义后，“本地今天”与 UTC 日期不一致造成新遗漏。保留现有一年范围，其移除属于 BUG-011。 |

最初白名单为四个文件；发现导出调用方的 UTC 今天兼容问题后已报告主线程，获准仅扩充 export.rs 两行。本轮没有改其他源码、依赖或 lock，没有包级格式化，没有写 workflow-state、generic/历史报告或后续阶段正式产物；此前修复保留。

## Acceptance 验证结果

| 验收项 | 结果 | 证据 |
|---|---|---|
| 正负时区日期窗口 | PASS | 独立子测试进程分别使用 Asia/Shanghai、America/Los_Angeles，断言本地日期对应的精确 UTC 起止。 |
| 真实 23/25 小时日 | PASS | America/New_York 2026-03-08 窗口为 05:00Z→次日04:00Z（23h）；2026-11-01 为04:00Z→次日05:00Z（25h）。使用系统 tzdb，没有用 FixedOffset 模拟 DST。 |
| 午夜缺失与整日不存在 | PASS | America/Sao_Paulo 2018-11-04 从当地01:00（03:00Z）开始；Pacific/Apia 2011-12-30 整日不存在，store helper 与时间页明确返回 E001。 |
| 日期首尾与事件时间保真 | PASS | 插入起点前1ms、恰起点、日内、终点前1ms、恰终点；首点包含、终点排除并归下一本地日，读取时间与原 UTC 时间完全相同。 |
| 列表/导出读取/计数/分钟同源 | PASS | list_range、list_range_all、list_day 读取相同3条事件；count_day=3、total_minutes=10；正负时区、纽约23/25小时日及缺失午夜均执行相同仓储断言。 |
| 日回顾同源 | PASS | review_day.evidence 与 evidence_list 反向排序后相等，事件数2、分钟5，首尾精确；上海和洛杉矶均通过隔离进程验证。 |
| 自我关怀本地日轮换 | PASS | 固定时钟选取上海和洛杉矶本地日期与UTC日期不同的时刻，连续调用产生不同模板；两条 SelfCareAction 均属于本地当日回顾。 |
| 时间页裁剪与异常传播 | PASS | 同样的正负偏移、纽约DST、圣保罗跳变中验证本地窗口3条会话和1800秒、首点裁剪与右边界排除；Apia不存在日和Date::MAX均返回E001。 |

午夜解析增加往返校验的原因：初次 Apia 回归发现当前锁定 chrono 在跳变精确午夜可能返回旧 offset，把不存在的本地时间映射到下一日。现在只接受 UTC→Local 还原后与输入完全相同的候选，否则继续寻找当天有效时刻，整日无有效秒时明确报错。正常日只执行一次候选解析；缺失午夜/整日搜索有 86400 秒的固定上界。

## 已执行验证

| 命令 | 最终结果 |
|---|---|
| `cargo test -p adhd-store local_day_bounds --locked --offline` | 3 passed；含父测试启动的6种真实时区情形。 |
| `cargo test -p adhd-store evidence --locked --offline` | 5 passed（其中4项是 evidence 模块，另命中1项既有 sessions 证据测试）；父测试另启动5种时区的仓储回归。 |
| `cargo test -p adhd-shell routes::review --locked --offline` | 10 passed；父测试另启动上海/洛杉矶的回顾与轮换子测试。 |
| `cargo test -p adhd-shell routes::time --locked --offline` | 17 passed；父测试另启动6种日期/时区情形。 |
| `cargo test -p adhd-shell routes::export --locked --offline` | 4 passed，验证兼容性两行变更后原导出行为。 |
| `cargo check -p adhd-shell --all-targets --locked --offline` | 通过。 |
| `git diff --check` | 通过。 |

TZ 专项父测试及对应 probe 均为 `#[cfg(unix)]`，通过 `Command.env("TZ", ...)` 仅向子进程注入时区，不改变父进程环境或用户系统时区。通用边界校验与普通仓储/回顾测试保留跨平台运行。当前环境为 macOS；Windows 的本地时区专项未运行，也不假定 Windows Local 会遵循 TZ。

初轮尝试的 Havana overlap fixture 与当前库转换结果不一致，未通过改写预期强行纳入验收；最终以精确 UTC 断言通过的纽约23/25小时日、圣保罗午夜跳变和Apia不存在日为依据。未增加依赖或下载数据。

测试均使用独立内存数据库、固定测试密钥或临时目录，无真实用户数据库、Keychain、网络或AI请求。本报告仅覆盖 BUG-007；导出全量策略与其他独立 BUG 继续按原顺序处理。

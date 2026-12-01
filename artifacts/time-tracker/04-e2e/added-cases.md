---
task_id: TASK-ADHD-TIME-TRACKER-20261201
stage: TASK-04
author: 测试工程师
date: 2026-12-01
run_mode: auto
---

# 新增测试用例：Time Tracker 时间追踪页面

> 全部沿用项目原生体系：Rust 内联 `#[cfg(test)]` + `test_support` 夹具（`fixture()` /
> `fixture_with_clock()`），前端不引入测试框架，改用 Vite SSR 脚本化验证。
> **未修改任何生产代码**。

## 一、改动文件清单

| 文件 | 类型 | 变更 |
|------|------|------|
| `crates/adhd-domain/src/time.rs` | 测试（既有文件 `#[cfg(test)]` 块内） | +1 用例 |
| `crates/adhd-store/src/repo/sessions.rs` | 测试（既有文件 `#[cfg(test)]` 块内） | +1 用例 |
| `crates/adhd-shell/src/routes/time.rs` | 测试（既有文件 `#[cfg(test)]` 块内） | +7 用例 |
| `src/dev/verify-mock-time.mjs` | 新增脚本化验证（181 条断言） | 新文件 |

无新增目录、无新增依赖、无新增测试框架。脚本放在项目既有的 `src/dev/` 开发工具目录下。

## 二、用例明细

### 2.1 `crates/adhd-domain/src/time.rs`

| 用例 | 场景 | 主要断言 |
|------|------|----------|
| `running_session_omits_ended_at_and_serializes_snake_case_state` | 进行中会话的 serde 形状 | `ended_at=None` 时 JSON 中**不存在** `endedAt` 键；`state == "running"`（snake_case）；camelCase 键集 `id/taskId/taskTitle/plannedSec/startedAt/actualSec/displayStartAt/displayEndAt/clippedStart` 逐项存在 |

风险对应：此前只测了 `TimeOverview.activeSessionId` 的省略，会话本身形状未覆盖；前端依赖「无 `endedAt` 即进行中」判断。

### 2.2 `crates/adhd-store/src/repo/sessions.rs`

| 用例 | 场景 | 主要断言 |
|------|------|----------|
| `list_for_time_orders_by_started_at_then_id` | `ORDER BY started_at ASC, id ASC` 与 13 列映射对位 | 同窗口两段会话按 `started_at` 升序返回；行内 `planned_sec=600`、`actual_sec=300`、`state=Finished`、`ended_reason=Completed` 全部正确映射 |

风险对应：排序契约此前无断言；显式列清单与 `row_to_session` 的列序对位错误只能靠字段级断言发现（SQL 用明确列名，不可用 `*`）。

### 2.3 `crates/adhd-shell/src/routes/time.rs`

| 用例 | 场景 | 主要断言 |
|------|------|----------|
| `finished_missing_ended_at_is_skipped_without_failing` | 损坏数据防御 | 插入 `state=finished` 且 `ended_at=NULL`、`actual_sec=300` 的会话；overview **成功返回**（不报错），所有 days 为空、`total=0`（不静默计入） |
| `active_session_outside_range_is_omitted_everywhere` | 进行中会话归属日不在 range | 用 `fixture_with_clock()` 插入 Running 会话后 `advance_secs(86_400)`，查询 [昨天, 今天)；所有 days 为空、`total=0`、`active_session_id == None`（不得跨日泄漏） |
| `overtime_session_is_live_and_counts_as_active` | `overtime` 五态之一 | `actual_sec` 按 `scheduler::elapsed_sec` 实时叠加（600 → 700）；`display_end_at == clock.now()`；`active_session_id == Some(id)` |
| `range_over_session_cap_returns_e001_instead_of_truncating` | 路由层 2000 上限 | 单事务批量插入 2001 条 finished 会话；返回 `E001`，detail 含「会话数量超出单次范围上限（2000）」，**不得静默截断** |
| `range_to_max_date_returns_defensive_e001` | 日期溢出防御 | `from=to=Date::MAX`（`validate_range` 通过，跨度 0 天）→ `Date::MAX.succ_opt()` 返回 `None` → `E001`「range.to 超出可表示日期」 |
| `paused_cross_midnight_yields_zero_height_block_but_still_counted` | paused 跨零点压缩 | 块归属今天；`display_start_at == display_end_at == local_midnight(今天)`；`clipped_start == true`；`actual_sec == 300` 仍计入今天 total；昨天为空；`active_session_id == Some(id)` |
| `same_day_sessions_are_ordered_by_display_start` | 同日多段排序 | 先插入 14:00 段、再插入 09:00 段；输出按 `display_start_at` 升序（09:00 在前），与插入顺序无关 |

### 2.4 `src/dev/verify-mock-time.mjs`（脚本化验证，非 E2E）

运行：`node src/dev/verify-mock-time.mjs`（退出码 0 = 全部通过）。

方法：Vite `createServer({ server: { middlewareMode: true }, appType: "custom" })` +
`ssrLoadModule("/src/lib/mock-transport.ts")` 加载**真实** mock 模块（与 `pnpm dev:mock` 同一份代码），
通过 `createMockTransport().invoke()` 断言行为。

| 分组 | 覆盖 | 断言数（约） |
|------|------|--------------|
| A 契约边界 | `from>to` / 跨度 367 天 → `E001`；366 天通过且 `days.length == 367`；同日 `days.length == 1` 且回显 range | 12 |
| B 默认预置近 7 天 | days 降序、sessions 升序、每日合计、`Σdays == total == ΣtaskTotals`、每天 ≥1 段、全 finished 且 `actualSec>0`、无 `activeSessionId` | 60 |
| C 默认预置近 30 天 / 未来范围 | 30 天 total ≥ 7 天 total；未来范围全空、`total=0`、`taskTotals=[]` | 20 |
| D `empty` 预置 | 全空日、`total=0`、`taskTotals=[]` | 8 |
| E `time-active` 预置 | `activeSessionId` 指向 running、缺省 `endedAt` 键、`actualSec>0`、`displayEndAt` 锚定查询时刻 ±5s、近 7 天每天 ≥1 段 | 20 |
| F `timer-paused` | `displayEndAt == startedAt+actualSec` 冻结、`displayStartAt == max(startedAt, 当日 00:00)`、计入 `activeSessionId` | 12 |
| G 裁剪不变量 | 全部块区间单调、不越出当日 00:00、`clippedStart ≡ startedAt < 当日 00:00` | 20 |
| H 生命周期 | starting 态立即结束（0 秒）不计入 total 也不进 days；`session_finish` 补发 `hasSession:false/sessionId:null/state:finished` 心跳（CR-007 回归）；删除任务后其会话从 days/taskTotals 消失、total 减少量 == 该任务会话合计（JOIN tasks 语义） | 20 |
| I `formatDurationSec` 边界 | 0 / 59 / 60 / 3599 / 3600 / 3660 / 7260 / -5 / NaN | 9 |

合计 **181 条断言**，实测 181/181 通过。

## 三、场景覆盖矩阵（功能 × 层级）

| 功能点 | Rust 单测 | 脚本化验证 | 真实 E2E |
|--------|-----------|-----------|----------|
| `validate_range`（from>to / 367 / 366 / 同日） | 既有 | A | not-run |
| `TimeOverview` camelCase 键集 | 既有 + 新增 | A/B/E | not-run |
| 进行中会话 serde 形状（无 `endedAt`、snake_case） | 新增 | E | not-run |
| 空日补全 / days 倒序 / 不变量 | 既有 | B/C/D | not-run |
| 跨零点 finished 归属结束日 + `clippedStart` | 既有 | G | not-run |
| 0 秒 finished 跳过 | 既有 | H | not-run |
| 窗口右开区间 `[from, to)` | 既有 | B | not-run |
| finished 缺 `ended_at` 防御 | **新增** | — | not-run |
| 进行中会话超出 range → 不泄漏 | **新增** | — | not-run |
| `overtime` 态 | **新增** | — | not-run |
| 路由层 2000 上限 → E001 | **新增** | — | not-run |
| `range.to = Date::MAX` 防御 | **新增** | — | not-run |
| paused 跨零点零高块 | **新增** | F | not-run |
| 同日 `display_start_at` 升序 | **新增** | B | not-run |
| `ORDER BY started_at, id` + 列映射 | **新增** | — | not-run |
| `task_title` JOIN / `LIMIT 2001` | 既有 | H（JOIN 语义） | not-run |
| mock 预置（default/empty/time-active/timer-paused） | — | B/C/D/E/F | not-run |
| `session_finish` 心跳（CR-007） | — | H | not-run |
| 43 条命令契约 | 既有 | — | not-run |
| 时间页签渲染 / ACL / tick 叠加 / 四模式视觉 | — | — | **not-run** |

## 四、运行前提

| 层级 | 前置条件 | 命令 |
|------|----------|------|
| Rust 单测 | Rust toolchain（workspace 已锁定），无需网络 | `cargo test --workspace` |
| 单 crate 最窄 | 同上 | `cargo test -p adhd-domain --lib time::`<br>`cargo test -p adhd-store --lib list_for_time`<br>`cargo test -p adhd-shell --lib routes::time` |
| 脚本化验证 | Node 18+、项目已 `pnpm install`（需 vite 可解析） | `node src/dev/verify-mock-time.mjs` |
| 静态检查 | clippy / rustfmt / pnpm 工具链 | `cargo clippy --workspace --all-targets`<br>`pnpm typecheck && pnpm lint && pnpm build` |

数据隔离：store 侧每个测试使用独立内存 SQLite（`file:adhd_test_{uuid}?mode=memory&cache=shared`）；
shell 侧 `fixture()` 每次新建临时库与固定密钥；mock 脚本每次 `createMockTransport()` 新实例并在
每个场景前重置预置。无常驻进程、无端口占用、无外部服务依赖。

## 五、未覆盖说明

- 前端无测试框架，按 tester Rule 2 不引入；React 渲染级与视觉走查为 **not-run**，需 `pnpm tauri dev` / `pnpm dev:mock` 人工执行。
- 跨午夜实时叠加（CR-008）属极低频展示层边界，刷新自愈，本次未新增可自动化覆盖的手段。

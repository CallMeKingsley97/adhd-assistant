---
task_id: TASK-ADHD-TIME-TRACKER-20261201
stage: TASK-02
author: 架构师
date: 2026-12-01
run_mode: auto
---

# 技术方案：Time Tracker 时间追踪页面

> 上游：`01-requirement/requirement-report.md`（需求分析 + 澄清结论）。
> 本文冻结的契约（类型、命令名、聚合口径、区间算法）是 TASK-03 全部 PT 的共同依据；
> 变更契约必须回到 TASK-02 修订，不得由 developer 自行改签名。

## 0. 决策摘要（对应需求报告 §8 的 8 个待决策项）

| # | 议题 | 决策 |
|---|------|------|
| 1 | 聚合口径 | 时长一律用 `sessions.actual_sec`（实际专注秒，暂停不计）。仅纳入 `finished` 与进行中（`state <> 'finished'`）会话；`finished` 且 `actual_sec = 0` 的会话不计（对齐证据账本 `finish` 时 `wasStarting` 不写证据的既有行为）。进行中会话的时长 = 查询时刻的 `elapsed_sec(session, now)`（与调度器同一函数）。 |
| 2 | 跨零点归属 | **按「结束时刻」的本地日历日归属，整体计入一天，不拆分、不重复计**：`finished` 用 `ended_at`，进行中用查询时刻 `now`。与 `evidence.occurred_at`（`finish_in_tx` 写入的结束时刻）同口径，保证「时间」页与「记录」页对同一会话的归属日一致。时间轴色块若越出当日 00:00 则在轴顶裁剪并标记 `clippedStart=true`（标注「延续」），但总时长仍按完整 `actual_sec` 计入。 |
| 3 | 前后端分工 | **后端一次命令同时返回明细（含派生绘制区间）与聚合（按日总计 / 按任务排行）**；前端只做展示与「进行中增量」叠加。理由：跨日/时区规则只实现一份，30 天数据量小（见 §3.3.4），多一次前端聚合只会制造两套口径。 |
| 4 | 进行中实时刷新 | **复用 `session://tick`（1Hz）驱动进行中块的时长与脉搏**，不另起页面定时器；仅在「会话结束（hasSession true→false）」「计划被延长（remainingSec 回涨）」「会话 id 变化」三种信号出现时节流重新调用 `time_overview`。理由：tick 已是权威时钟源、空闲时零开销，且暂停时 `remainingSec` 冻结，本页无需自己维护暂停累计。 |
| 5 | IPC 契约 | 新增 1 条只读命令 `time_overview`（命名空间 `time_`），参数 `range: DateRange`（本地日历日闭区间），校验：`from <= to`、跨度 ≤ 366 天（照抄 `routes/review.rs:26-37`）、结果会话数 ≤ 2000。 |
| 6 | 索引 | **本次不新增索引、不做数据库迁移**。新查询按 `ended_at` 范围过滤，现有 `idx_sessions_started` 帮不上；但单用户会话为千级行、页面手动触发，全表扫描 <1ms。触发条件：`sessions` 行数 > 1 万或 p95 > 20ms 时，加部分索引 `idx_sessions_ended ON sessions(ended_at) WHERE ended_at IS NOT NULL`（届时 sessions 索引 3→4，仍 ≤5）。 |
| 7 | 前端结构 | 主窗第 4 页签「时间」；`features/time/` 下拆 `time-view / time-axis / day-mini-axis / task-ranking`；范围切换复用 `ui/segmented`；空/加载/错误三态；SVG 块可键盘聚焦 + `aria-live` 详情区。 |
| 8 | 视觉与设计技能 | TASK-03 的 PT-05 执行时先调用宿主技能 `ui-ux-pro-max`（Skill 工具，位于 `~/.claude/skills/ui-ux-pro-max`，不是仓库依赖），按「夕照书桌」方向实现；颜色只允许 `tokens.css` 变量，禁止新增 hex/图表库/新依赖。设计方向见 §3.6.3。 |

---

## 一、背景与目标

### 1.1 背景

主窗口目前三个页签（今天 / 记录 / 计划），只回答「下一步做什么」与「做过什么（证据）」，
不回答「时间都去哪儿了」。`sessions` 表已完整记录每段专注的 `started_at / ended_at /
actual_sec / state`，但没有任何日期范围或聚合查询（`repo/sessions.rs` 仅
`get/active/list_all/recent`），前端也无图表资产（仅 `ring-timer.tsx` 手写 SVG）。

本次新增只读的「时间」页签：今日 24h 竖向时间轴为主视觉，可切近 7 天 / 近 30 天；
零新权限、零新依赖、零数据库迁移。

### 1.2 目标

- 今日：24h 竖向时间轴（已结束会话色块 + 进行中脉搏块）、今日总专注时长、按任务时长排行。
- 近 7 / 30 天：每日迷你时间轴（24h 横向带）+ 区间汇总排行；范围切换。
- 口径：`actual_sec`；跨零点按结束日本地日归属；总计 = 按日摊平 = 按任务摊平（硬不变量）。
- 温和叙述：无百分比、无排名比较、无「效率 / 浪费」；空状态与错误态温和可重试。
- 深/浅色、高对比、色弱、减少动效四种模式可用；色块不单靠色相区分。
- 契约同步：命令表 42 → 43 条，前后端逐字一致（既有契约测试守住）。

### 1.3 非目标

- 系统级应用/窗口/网页追踪、屏幕录制或辅助功能权限、新增同意项。
- 目标设定、效率评分、连续天数、提醒、导出、热力图、堆叠柱图、环形旭日图。
- 修改会话状态机、计时逻辑、`sessions` 表结构与迁移。
- 新增第三方图表库或任何 npm/cargo 依赖。

### 1.4 名词

| 术语 | 含义 |
|------|------|
| 会话（session） | 一次专注计时记录，见 `crates/adhd-domain/src/session.rs` |
| 实际专注秒 | `sessions.actual_sec`：只累计「在跑」区间，暂停不计；`started_at` 在恢复时被重置 |
| 归属日 | 会话计入哪一天：finished 取 `ended_at` 的本地日期，进行中取查询时刻的本地日期 |
| 绘制区间 | `displayStartAt..displayEndAt`：色块在时间轴上的几何范围，由后端按 §3.3.3 计算 |
| 进行中 | `state ∈ {starting, running, paused, overtime}`（`state <> 'finished'`） |

---

## 二、现状分析

### 2.1 现有链路

```mermaid
flowchart LR
    DB[(sessions / tasks)] --> REPO[adhd-store::repo::sessions]
    REPO --> ROUTE[adhd-shell::routes]
    ROUTE --> CMD[src-tauri commands.rs]
    CMD --> IPC[src/lib/ipc.ts]
    IPC --> UI[features/*]
    SCHED[adhd-shell::scheduler 1Hz] -->|session://tick| UI
```

关键事实（均已核对代码）：

- `crates/adhd-store/migrations/0001_init.sql:47-64`：`sessions` 含
  `task_id / started_at / ended_at / actual_sec / state / ended_reason`；索引 3 个：
  `idx_sessions_task_started`、`idx_sessions_state`（部分索引，非 finished）、`idx_sessions_started`。
  `task_id NOT NULL REFERENCES tasks(id) ON DELETE CASCADE`（删任务即删会话，不存在孤儿会话）。
- `crates/adhd-store/src/repo/sessions.rs:191` 起：`actual_sec` 只累计在跑区间；`Resume` 会把
  `started_at` 重置为恢复时刻，因此 `ended_at - started_at ≥ actual_sec` 恒成立（暂停越多差距越大）。
- `crates/adhd-shell/src/scheduler.rs:216` `elapsed_sec`：finished/暂停返回 `actual_sec`，其余
  `actual_sec + (now - started_at)`；1Hz 广播 `session://tick`
  （`hasSession / sessionId / remainingSec / overtimeSec / overtime / state`），空闲也每秒发一次
  `hasSession=false`。`src/app/providers.tsx` 已忽略空闲 tick。
- `crates/adhd-shell/src/routes/review.rs:26-37`：日期范围校验（`from <= to`、≤366 天）可复用。
- `crates/adhd-store/src/repo/evidence.rs` 的 `day_start_utc` 把「本地日期」当 UTC 00:00，
  属历史 UTC 语义；时间页必须用真正的本地日边界（见 §3.3.3 `local_midnight`）。
- 契约硬钉：`src-tauri/src/commands.rs:429` `COMMAND_NAMES: [&str; 42]`；`:481` 数量断言；
  `:504` 命名空间表（11 项）；`:538` 逐字比对 `src/lib/ipc.ts` 的 `IPC_COMMAND_NAMES`。
- `src-tauri/build.rs` `APP_COMMANDS` 生成权限 toml；`capabilities/main.json` 需加 `allow-*`。
- 前端：`src/features/main/main-shell.tsx:22` `Tab = "today"|"ledger"|"plan"`，`:32` TABS，
  `:190-261` 条件渲染；`src/lib/ipc.ts` 手写类型表；`src/lib/mock-transport.ts` 用
  `Record<IpcCommandName, …>` 强制补齐每条命令。
- 视觉：`src/styles/tokens.css` 语义色与 `--dur-*`；`[data-theme] / [data-contrast] / [data-cvd] /
  [data-motion]` 已由 `src/app/providers.tsx:190-213` 挂到 `document.documentElement`；
  `base.css` 的 reduce 规则会全局关闭动画。
- 预览：`src/dev/preview-page.tsx` 场景列表 + `mockPreset`；`preview.html` 固定加载
  `src/preview.tsx`，本次**无需改任何 html**（规避历史白名单缺口）。

### 2.2 问题与缺口

| 问题 | 影响 | 优先级 |
|------|------|--------|
| 无日期范围查询 | 时间页无法取数 | 高 |
| 无本地日边界工具 | 直接复用 `day_start_utc` 会把 UTC 日当本地日，东八区早 8 点前跨日错误 | 高 |
| 无 `ended_at` 索引 | 按结束日归属的查询走全表扫描 | 中（规模小，见 §3.4） |
| 命令表硬钉 42 条 | 漏任何一处同步都会 `cargo test` 失败 | 高（正是想要的防线） |
| 无图表资产 | 需要自绘 SVG + 无障碍方案 | 中 |
| 排行/占比易违规 | 产品禁止百分比与排名比较 | 中（用文案与任务清单兜底） |

---

## 三、方案设计

### 3.1 方案概述

新增一条只读命令 `time_overview`：给定本地日期闭区间，后端查询会话明细（JOIN 任务标题），
按 §3.3.3 口径计算归属日、绘制区间与汇总，返回 `TimeOverview`（按日 + 区间两个维度）。
前端「时间」页签直接渲染：今日用竖向 SVG 轴，7/30 天用横向迷你带；进行中块由
`session://tick` 驱动增量，其余数据靠命令返回，事件只做「该重拉了」的信号。

```mermaid
sequenceDiagram
    participant UI as 时间页签
    participant IPC as ipc.timeOverview
    participant CMD as time_overview (tauri)
    participant R as routes::time::overview
    participant DB as repo::sessions::list_for_time
    participant SCH as scheduler (1Hz)
    UI->>IPC: invoke({ range: {from,to} })
    IPC->>CMD: date range (camelCase)
    CMD->>R: overview(&ctx, range)
    R->>DB: SELECT 会话 JOIN 任务标题 (UTC 窗口)
    DB-->>R: SessionRow[]
    R-->>CMD: TimeOverview（明细+汇总）
    CMD-->>UI: 渲染今日轴 / 迷你带 / 排行
    SCH-->>UI: session://tick（每秒，仅驱动进行中块）
    Note over UI: 结束/延长/id 变化 → 节流重拉一次
```

### 3.2 关键决策与取舍

| 决策 | 备选 | 结论 | 理由 |
|------|------|------|------|
| 时长口径 | `actual_sec` / 墙钟 `ended-start` | `actual_sec` | 暂停不算专注；墙钟会把暂停、放空算进去；`actual_sec` 也已被证据账本采用 |
| 跨零点 | 开始日 / 结束日 / 拆两天 | 结束日整体归属 | 与 `evidence.occurred_at`（结束时刻）同口径，避免「时间」页与「记录」页对同一会话分属两天；拆两天无法从存储还原暂停区间分布，只能拍脑袋分摊 |
| 聚合位置 | 后端聚合 / 前端聚合 | 后端（同命令附明细） | 时区边界与跨日规则只写一份；30 天量级小，明细足够画轴 |
| 实时刷新 | 复用 tick / 页面定时器 / 新事件 | 复用 tick | tick 已存在且只在有会话时承载语义；页面定时器要自己维护暂停、漂移与后台耗电；新增事件是纯冗余 |
| 索引 | 新增部分索引 / 不新增 | 不新增 | 千级行全表扫描 <1ms；迁移有风险；见 §3.4 阈值 |
| 时间轴方向 | 竖向 24h（今日）/ 横向 24h（迷你带） | 今日竖向、7/30 横向条带 | 今日是主视觉，竖向符合「一天的纸带」；30 天若每天一个竖轴无法排布，横向带一行一天最紧凑 |

### 3.3 契约冻结

#### 3.3.1 领域类型（`crates/adhd-domain/src/time.rs`）

```rust
// 新增模块：adhd_domain::time；lib.rs 增加 `pub mod time;`
pub const MAX_OVERVIEW_DAYS: u32 = 366;      // 与 review.rs 校验一致
pub const MAX_OVERVIEW_SESSIONS: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeSession {
    pub id: SessionId,
    pub task_id: TaskId,
    pub task_title: String,          // 任务「当前」标题（改名后历史会话显示新名，文档写明）
    pub planned_sec: u32,            // 供前端由 tick 反算 live elapsed
    pub started_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    pub actual_sec: u32,             // 归属到该日的实际专注秒（不是墙钟）
    pub state: SessionState,         // 五态：starting/running/paused/overtime/finished
    pub display_start_at: Timestamp, // 绘制区间（已裁剪到当日 00:00..24:00）
    pub display_end_at: Timestamp,
    pub clipped_start: bool,         // true = 起点被 00:00 裁剪（跨零点「延续」标记）
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeDay {
    pub date: Date,                  // 本地日历日
    pub total_actual_sec: u32,
    pub sessions: Vec<TimeSession>,  // 按 (display_start_at, id) 升序
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeTaskTotal {
    pub task_id: TaskId,
    pub task_title: String,
    pub actual_sec: u32,
    pub session_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeOverview {
    pub range: DateRange,            // 回显请求范围
    pub days: Vec<TimeDay>,          // range.to → range.from 倒序（今天在前），含空日
    pub total_actual_sec: u32,
    pub task_totals: Vec<TimeTaskTotal>, // actual_sec 降序 → title 升序 → id 升序
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_session_id: Option<SessionId>, // 进行中会话且其归属日落在 range 内
}

/// 范围校验（E001）；文案与 review.rs 一致。
pub fn validate_range(range: &DateRange) -> Result<(), AppError>;
```

`DateRange` 复用 `adhd_domain::evidence::DateRange`（`from`/`to` 为 `Date`，serde camelCase）。

TypeScript 镜像（`src/lib/ipc.ts`，字段同名 camelCase；`Date`/`Timestamp` 映射为
`DateString`/`IsoTimestamp`）：

```ts
export interface TimeSession {
  id: SessionId; taskId: TaskId; taskTitle: string; plannedSec: number;
  startedAt: IsoTimestamp; endedAt?: IsoTimestamp | null;
  actualSec: number; state: SessionState;
  displayStartAt: IsoTimestamp; displayEndAt: IsoTimestamp;
  clippedStart: boolean;
}
export interface TimeDay { date: DateString; totalActualSec: number; sessions: TimeSession[] }
export interface TimeTaskTotal { taskId: TaskId; taskTitle: string; actualSec: number; sessionCount: number }
export interface TimeOverview {
  range: DateRange; days: TimeDay[]; totalActualSec: number;
  taskTotals: TimeTaskTotal[]; activeSessionId?: SessionId | null;
}
```

#### 3.3.2 命令与校验

| 项 | 值 |
|----|----|
| wire 命令名 | `time_overview`（snake_case；命名空间 `time_`） |
| Tauri 签名 | `pub async fn time_overview(state: State<'_, TauriState>, range: DateRange) -> Result<TimeOverview, AppError>` |
| 参数键 | `{ range: { from: "YYYY-MM-DD", to: "YYYY-MM-DD" } }`（camelCase，与 `evidence_list` 同形） |
| 前端方法 | `ipc.timeOverview(range: DateRange): Promise<TimeOverview>` |
| 授权 | `main` 窗口 `allow-time-overview`（其余窗口不授予） |
| 校验 | `from <= to`；`(to - from).num_days() <= 366`；查询结果 > 2000 条 → E001（detail 只含计数与上限，无用户内容） |
| 幂等 | 纯读，无副作用，不广播任何事件 |

`api-docs.md` 必须写明：范围是**本地日历日**闭区间；返回的 `days` 倒序；`activeSessionId`
可能为空；时长一律是实际专注秒。

#### 3.3.3 归属、区间与聚合算法（冻结）

```
overview(ctx, range):
 1. time::validate_range(&range)?                       // E001
 2. now = ctx.clock.now(); today = ctx.today_local()
 3. from_utc = local_midnight(range.from)
    to_utc   = local_midnight(range.to.succ_opt()?)      // 次日边界 <
 4. rows = db.read(|c| sessions::list_for_time(c, from_utc, to_utc))?
 5. if rows.len() > MAX_OVERVIEW_SESSIONS -> E001 "会话数量超出单次范围上限（2000）"
 6. for row in rows:
      s = row.session
      if finished:
          ended = s.ended_at.ok_or(warn+skip)            // 防御：finished 必有 ended_at
          if s.actual_sec == 0 { skip }                  // starting 缓冲内结束：无专注
          anchor = ended; live = s.actual_sec
      else:
          anchor = now;   live = scheduler::elapsed_sec(&s, now)   // 暂停时返回冻结值
      day = anchor.with_timezone(&Local).date_naive()
      if !range.contains(day) { skip }                   // 进行中会话不属于本范围则忽略
      end   = finished ? ended
            : paused ? s.started_at + live               // 暂停：块冻结，不随时间漂移
            : now
      start = end - live
      (ds, de, clipped) = clip_to_day(day, start, end)
      days[day].sessions.push(TimeSession{...})
 7. days = (range.from..=range.to).rev()                 // 倒序；空日也输出，total=0
      sessions 按 (display_start_at, id) 升序
 8. task_totals = group(days.sessions) by task_id：
      actual_sec = Σ live；session_count = 条数；
      排序 (actual_sec desc, task_title asc, task_id asc)
 9. total_actual_sec = Σ days.total_actual_sec
    active_session_id = 进行中会话且 today ∈ range 时 Some(id)
10. 不变量（单测断言）：Σ days.total == total == Σ task_totals.actual
```

`clip_to_day(day, start, end)`（区间单调、始终落在当日边界内）：

```
 ds = local_midnight(day); de = local_midnight(day.succ)
 if end < ds: 返回 (ds, ds, true)        // 极端：暂停跨夜，块高 0 但仍计入总时长
 end = min(end, de); start = max(start, ds); start = min(start, end)
 clipped = 原始 start < ds
```

`local_midnight(date)`（本地日边界，正确处理 DST）：

```rust
fn local_midnight(date: Date) -> Timestamp {
    use chrono::{Local, TimeZone};
    let naive = date.and_hms_opt(0, 0, 0).expect("valid midnight");
    Local.from_local_datetime(&naive)
        .earliest()                       // DST 跳变取最早有效时刻
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|| naive.and_utc())// 理论兜底：不存在则按 UTC 0 点
}
```

设计要点与已知边界（写入 api-docs 与代码注释）：

- **暂停会话的几何是近似**：`started_at` 在 resume 时被重置，存储无法还原暂停前的区间。
  统一规则「end 锚定、长度 = actual_sec」保证：块不越过结束时刻、不与其他会话重叠
  （同刻至多一个 active 会话，`start_in_tx` 的 E003 保证），且当日所有块长度之和
  （未裁剪部分）与总时长一致。
- 跨零点会话只计入结束日；开始时段的块因 00:00 裁剪不可见，`clippedStart=true` 由前端标「延续」。
- 任务标题取当前值；任务删除会级联删除其会话（不存在「无标题」记录）。
- finished 但缺 `ended_at` 的防御分支只 `tracing::warn!(session_id)` 并跳过，不记标题。

#### 3.3.4 数据量与上限评估

- 需求报告与种子数据显示单日会话约 1–10 段；估计近 30 天 ≤ 300 行，
  单行 JSON ≈ 200–250 B，响应 ≈ 60–75 KB，Tauri 进程内 IPC 无网络成本。
- 硬上限 2000 行（对应 366 天 × ~5.5 段/天），超限返回 E001 而不是静默截断。
- 读路径走 `DbClient::read`（连接池），不占用写 actor；查询为单条 JOIN，无循环 SQL。

#### 3.3.5 错误映射

| 路径 | 错误 | 说明 |
|------|------|------|
| `validate_range` 失败 | E001 | detail 只写字段与界限，不含用户内容 |
| 会话数 > 2000 | E001 | detail 含计数与上限 |
| 查询/事务失败 | E004 / E015 | 复用 `From<StoreError> for AppError` |
| 无数据 | 不是错误 | 返回 `days` 全空、total=0，前端渲染温和空态 |

### 3.4 存储层查询（`crates/adhd-store/src/repo/sessions.rs` 增量）

```rust
/// 一条会话 + 当前任务标题（只读聚合用）。
pub struct SessionRow { pub session: Session, pub task_title: String }

/// 时间页窗口查询：finished 按 ended_at 落在 [from,to)；进行中无条件返回（全局至多 1 条）。
/// LIMIT 2001：调用方据此判断是否超出上限，避免静默截断。
pub fn list_for_time(conn: &Connection, from: Timestamp, to: Timestamp)
    -> Result<Vec<SessionRow>, StoreError>;
```

```sql
-- 显式字段列表（禁 SELECT *）；s.id 等全部限定，避免与 tasks.id 歧义。
-- 索引说明：按 ended_at 过滤无现成索引，走全表扫描——单用户千级行（<1ms）；
-- 当 sessions > 1 万行或 p95 > 20ms 时，新增部分索引
--   idx_sessions_ended ON sessions(ended_at) WHERE ended_at IS NOT NULL
-- （sessions 索引 3 → 4，仍 ≤ 5，满足 sql-standard S2）。
SELECT s.id, s.task_id, s.step_id, s.planned_sec, s.started_at, s.ended_at,
       s.actual_sec, s.state, s.ended_reason, s.continue_of, s.created_at, s.updated_at,
       t.title
FROM sessions s
JOIN tasks t ON t.id = s.task_id
WHERE s.state <> 'finished'
   OR (s.state = 'finished' AND s.ended_at >= ?1 AND s.ended_at < ?2)
ORDER BY s.started_at ASC, s.id ASC
LIMIT 2001
```

`row_to_session` 复用现有映射（0..11 列）；第 12 列标题单独读取。所有绑定参数化。

### 3.5 契约联动清单（改任何一处都必须同步，否则契约测试失败）

| 文件 | 变更 |
|------|------|
| `crates/adhd-domain/src/lib.rs` + `time.rs` | `pub mod time;` + 上述类型与 `validate_range` |
| `crates/adhd-store/src/repo/sessions.rs` | `SessionRow` + `list_for_time`（含 SQL 注释与单测） |
| `crates/adhd-shell/src/routes/mod.rs` | `pub mod time;` |
| `crates/adhd-shell/src/routes/time.rs` | `overview()` + `local_midnight` + 聚合单测 |
| `crates/adhd-shell/src/lib.rs` | 模块注释「42 条命令」→「43 条命令」 |
| `src-tauri/src/commands.rs` | 新命令薄封装；`COMMAND_NAMES` 42→43；数量断言 43；命名空间表 `[_; 11]`→12 并加 `("time_", "time_overview")` |
| `src-tauri/src/lib.rs` | `handlers!` 注册 `commands::time_overview` |
| `src-tauri/build.rs` | `APP_COMMANDS` 追加 `"time_overview"` |
| `src-tauri/capabilities/main.json` | 追加 `"allow-time-overview"` |
| `src/lib/ipc.ts` | 类型镜像；`IPC_COMMAND_NAMES` 追加 `time_overview`（43 条）；`ipc.timeOverview` |
| `src/lib/mock-transport.ts` | handlers 增加 `time_overview`（`Record<IpcCommandName,…>` 漏加即类型报错）；种子会话与口径复刻 |
| `artifacts/time-tracker/03-code/api-docs.md` | 新命令完整契约 + 聚合口径 + 错误码 |

### 3.6 前端设计

#### 3.6.1 结构

```
src/features/time/
  time-view.tsx        页面：范围状态、取数、tick 订阅、增量叠加、三态、布局
  time-axis.tsx        今日竖向 24h SVG 轴（可聚焦色块 + 详情区 + 脉搏）
  day-mini-axis.tsx    7/30 天：一行一天的 24h 横向迷你带
  task-ranking.tsx     柔和条形清单（按任务时长，无百分比/名次）
src/lib/time.ts        +formatDurationSec(sec)："12 分钟" / "1 小时 5 分" / "不到 1 分钟"
src/features/main/main-shell.tsx   Tab 增加 "time"、TABS 第 4 项（Clock3 图标）、条件渲染、onStartFocus
src/dev/preview-page.tsx           新增时间场景 + 顶部「色弱」开关；MainShell 增加 initialTimeRange 预览参数
src/styles/tokens.css              +--dur-pulse: 2400ms（reduce 置 0ms；full 恢复 2400ms）
src/styles/base.css                +.time-pulse 与 @keyframes time-breathe（仅 opacity）
```

`TimeView` props：`{ initialRange?: "today" | "7d" | "30d"; onStartFocus?: () => void }`。
`MainShell` 传给 TimeView 的回调 = `() => selectTab("today")`；空态按钮「先开始一小步」用它。

范围 → 请求映射（本地日期，前端用 `localDateString/dateOffsetString`）：

| 预设 | range |
|------|-------|
| 今天 | `{ from: 今天, to: 今天 }` |
| 近 7 天 | `{ from: 今天-6, to: 今天 }` |
| 近 30 天 | `{ from: 今天-29, to: 今天 }` |

#### 3.6.2 进行中实时刷新（复用 tick）

- `useAppEvent(EVENTS.sessionTick)`（页面挂载即订阅；7/30 范围也订阅，但只在 today 范围做增量绘制）。
- `liveElapsed = plannedSec - remainingSec + overtimeSec`（会话快照的 `plannedSec` + tick 的权威
  剩余/超时；暂停态 remaining/overtime 冻结，因此自动停住）。
- `delta = max(0, liveElapsed - 快照里该会话的 actualSec)`；今日总时长与进行中任务条
  都 + delta，保证「总计 = 排行之和」不变量在实时态仍成立。
- 重拉触发（任一命中，500ms 防抖合并为一次 `time_overview`）：
  1. `hasSession` 由 true → false（会话结束/被清理，块要变 finished）；
  2. tick 的 `sessionId` 与快照 `activeSessionId` 不同（换了会话）；
  3. 同一会话 `remainingSec` 比上一次增加 ≥ 1（浮条上「延长 5/10 分钟」会让 plannedSec 变化，
     tick 无法携带新 plannedSec，只能重拉校正）。
- 不订阅 `task://changed`（与时间页无关，避免每秒刷新）；不新增事件、不改 scheduler。
- 页面仅在 `main` 窗口且当前页签为「时间」时挂载；切走即卸载，无后台空转。

#### 3.6.3 视觉方向（PT-05 先调用 `ui-ux-pro-max`，再按以下约束实现）

设计基调「一页纸上的时间」：暖纸底、单列叙事，主视觉是一条从午夜到午夜的竖向纸带。

- 今日轴：左侧固定刻度（0 / 6 / 12 / 18 / 24 加每小时短刻度），刻度用 `--ink-tertiary`；
  轨道底色 `--bg-sunken`，块右对齐留出标题区；块高最小 6px（短会话不至消失）。
- 色块：填充只用 `--time` / `--time-soft` + 按 `hash(taskId) % 3` 的 SVG 纹理
  （实底 / 细斜纹 / 点纹，描边一律 `--border`，高对比下自动变 `--border-strong`）；
  纹理是「不单靠色相」的兜底；块内空间够时显示截断标题（≤8 字），不够只显示时长。
- 进行中：轴底端「正在发生」块——虚线轮廓 + 「正在发生」文字 + `--dur-pulse` 呼吸透明度；
  `[data-motion=reduce]`/系统 reduce 下动画归零（静态块 + 文字，语义不丢）。
- 概览：`--font-editorial` 大字号显示总时长（`.num` 等宽），下方一句温和叙述；
  不做百分比、环比、目标进度。
- 排行：`task-ranking` 每条 = 标题 + 以「本组最长任务」归一宽度的柔和条（`--time-soft` 底、
  `--time` 填充）+ 绝对时长；**无序号、无百分比、无「第 N」**；超过 8 条时折叠为「全部 N 件」。
- 7/30 天：一行一天（今天在最上），左侧 `formatDayLabel`（今天/昨天/MM-DD），
  右侧 24h 横向带（同一纹理规则，不可单独聚焦），条带右侧只显示当日总时长；
  下方「这段时间的时间分布」排行；空日条带留白并写「这天留白」。
- 卡片延续 `rounded-card border-line bg-surface`；不加阴影（阴影仅浮窗）；不新增颜色。
- 预览（`src/dev/preview-page.tsx`）新增：时间·今天 / 时间·今天进行中 / 时间·近 7 天 /
  时间·近 30 天 / 时间·空状态；页头新增「色弱」开关（`AppearanceOverride.colorVisionFriendly`），
  与既有浅/深、高对比、减少动效开关一起走查四种模式。

#### 3.6.4 无障碍

- 今日轴 `role="group" aria-label="今天的时间轴，按小时排列"`；每个块
  `<g tabindex="0" role="img" aria-label="{标题}，{开始}–{结束}，专注 {时长}">`，
  `focus-visible` 用 `--focus-ring` 描边（SVG 内用外层 stroke 或加矩形描边）。
- 悬停与聚焦共用同一选中态；轴下方常驻详情区（`aria-live="polite"`）显示同一信息，
  Tab 顺序 = 范围切换 → 色块（按时间正序）→ 排行。
- 迷你带整体 `role="img" aria-label="{日期}，共 N 段专注，总计 {时长}"`；
  逐块信息不单独暴露（成功标准只要求今日轴可聚焦查看）。
- 纯装饰元素（刻度、纹理 `<defs>`）`aria-hidden`；`useId` 生成 pattern id，避免多实例 id 冲突。

#### 3.6.5 文案与空/加载/错误态（全部温和，无百分比/排名/效率评价）

| 场景 | 文案 |
|------|------|
| 页头 | eyebrow `A GENTLE TALLY`；标题「时间都去哪儿了。」；副标「只记录已经发生的事，没有应该怎样。」 |
| 今日概览 | 「今天有 {n} 段专注，共 {时长}。」；有数据时补一句「最长的一段是 {时长}。」 |
| 区间概览 | 「近 {7/30} 天里，有 {n} 段专注，共 {时长}。」 |
| 今日空态 | 「今天还没有专注记录。开始一小步，时间会留下痕迹。」+ 按钮「先开始一小步」 |
| 区间空态 | 「这段时间还没有专注记录。」 |
| 排行标题 | 今日「今天的时间花在哪里」/ 区间「这段时间的时间分布」 |
| 空日（迷你带） | 「这天留白」 |
| 加载 | 「正在整理这段时间…」 |
| 错误 | 内联卡片 + 「再试一次」按钮（`errorMessage` 本地化文案） |

禁止词检查（acceptance 硬项）：新增文案不得含「效率」「浪费」「占比」「%」「排名」「第 1」
以及 `FORBIDDEN_PRAISE_WORDS` 的 6 个词（`crates/adhd-domain/src/evidence.rs:154`）。

#### 3.6.6 mock 与预览保真

- mock 需新增历史会话种子：默认与 `timer-*` 预置下，用 `tsAtDaysAgo` 在最近 7 天每天 1–3 段、
  近 30 天再铺若干段（引用 `seedCore` 的任务标题），写入 `state.sessions` 与 `sessionMeta`；
  `empty` 预置不铺。
- mock `time_overview` 必须复刻全部口径（评审可逐条对照 §3.3.3）：
  1. `from > to` 或跨度 > 366 天 → E001；
  2. finished 按 `endedAt` 本地日期归属、0 秒完成会话不计；
  3. 进行中归今天，paused 的绘制终点取 `startedAt + actualSec`（冻结）；
  4. `days` 倒序并含空日；`totalActualSec = Σ days = Σ taskTotals`；范围含今天时给 `activeSessionId`。
- mock 头部注释「42 条命令」→「43 条命令」。

---

## 四、影响面与兼容性

### 4.1 文件级变更清单（与 execution-plan 白名单一一对应）

| PT | 文件 | 类型 |
|----|------|------|
| PT-01 | `crates/adhd-domain/src/lib.rs`、`crates/adhd-domain/src/time.rs` | 修改 / 新增 |
| PT-02 | `crates/adhd-store/src/repo/sessions.rs` | 修改（追加查询与测试） |
| PT-03 | `crates/adhd-shell/src/lib.rs`、`crates/adhd-shell/src/routes/mod.rs`、`crates/adhd-shell/src/routes/time.rs`、`src-tauri/src/commands.rs`、`src-tauri/src/lib.rs`、`src-tauri/build.rs`、`src-tauri/capabilities/main.json` | 修改 / 新增 |
| PT-04 | `src/lib/ipc.ts`、`src/lib/mock-transport.ts` | 修改 |
| PT-05 | `src/lib/time.ts`、`src/features/main/main-shell.tsx`、`src/features/time/{time-view,time-axis,day-mini-axis,task-ranking}.tsx`、`src/dev/preview-page.tsx`、`src/styles/tokens.css`、`src/styles/base.css` | 修改 / 新增 |
| PT-06 | `artifacts/time-tracker/03-code/api-docs.md` | 新增 |

不涉及：数据库迁移（`migrations/`、`migrate.rs`）、事件表（`events.rs`）、会话状态机、
`scheduler.rs`、任何 `*.html`（`index.html/preview.html` 不改）、`package.json`/`pnpm-lock.yaml`。

### 4.2 兼容性

| 维度 | 结论 | 说明 |
|------|------|------|
| 数据兼容 | 兼容 | 只读查询；无迁移；旧库直接可用 |
| 向前兼容 | 兼容 | 命令表 42→43 为加性；契约测试与文档同批更新 |
| 窗口/权限 | 兼容 | 仅 `main` 增加 `allow-time-overview`；其余窗口授权不变 |
| 事件 | 兼容 | 不新增、不修改事件；仅消费既有 `session://tick` |
| 回滚 | 简单 | 代码回退即可；无数据写入、无 schema 变更，命令多余无副作用 |

---

## 五、风险与应对

| 风险 | 概率 | 影响 | 应对 |
|------|------|------|------|
| 时区/跨日归属写错（UTC 日 vs 本地日） | 中 | 高（东八区凌晨数据错日） | 统一 `local_midnight`；测试时间一律由该函数派生，不写死本地时刻，CI 任意时区可过 |
| 命令表/权限/ipc 漏同步 | 中 | 高（运行时 ACL 拒绝或 `cargo test` 红） | §3.5 清单 + 既有 3 条契约测试；PT-03/PT-04 合并后跑全量 |
| 暂停会话几何近似被误解为 bug | 中 | 低 | 规则与边界写入 api-docs 与代码注释；块端锚定保证不外溢、不重叠 |
| 排行/文案被产品规则打回 | 中 | 中 | 文案表 + 禁用词 acceptance；无百分比/序号 |
| 全表扫描随数据增长变慢 | 低 | 低 | §3.4 阈值与后续索引方案已写明 |
| tick 无法感知「延长」导致时长少算 | 中 | 低 | remainingSec 回涨触发重拉；页面切回时重新取数 |
| 脉搏动画增加耗电/眩晕 | 低 | 低 | 仅活动会话、仅当前页签、仅透明度动画；reduce 模式静态 |
| mock 与后端口径漂移 | 中 | 中 | mock 复刻四条规则并写入 acceptance；走查对照 §3.3.3 |
| `ui-ux-pro-max` 引入额外依赖 | 低 | 中 | 白名单不含 `package.json`/锁文件；acceptance 明确「无新依赖」 |

---

## 六、测试方案

| 层级 | 内容 | 通过标准 |
|------|------|----------|
| 领域单测（PT-01） | serde camelCase、`validate_range` 正反例（from>to、367 天、366 天通过） | `cargo test -p adhd-domain` |
| 存储单测（PT-02） | 窗口过滤（finished 用 ended_at、active 无条件返回）、标题 JOIN、跨日会话只出现一次、LIMIT 2001 常量存在 | `cargo test -p adhd-store` |
| 应用单测（PT-03） | 归属日（结束日/今天）、跨零点裁剪与 `clippedStart`、0 秒完成跳过、paused 冻结区间、总计不变量、空日补全、days 倒序、范围校验 E001 | `cargo test -p adhd-shell` |
| 契约测试（PT-03/PT-04） | `COMMAND_NAMES` 43 条、命名空间 12 组、`ipc_ts_command_list_matches_handlers` 通过 | `cargo test --workspace` |
| 前端静态（PT-05） | typecheck / lint / build；无新增 hex 颜色（`tokens.css` 外）；`package.json` 未变 | `pnpm typecheck && pnpm lint && pnpm build` |
| 走查（PT-05/PT-04） | `pnpm dev:mock`：今日有数据/进行中/空态、近 7/30 天、四模式（深/浅、高对比、色弱、减少动效）；聚焦块可见详情 | 预览场景可完整走查 |

不新增前端测试框架（项目现状无），沿用 typecheck/lint/build + mock 预览走查。

---

## 七、上线与回滚

1. 代码合并 → `cargo test --workspace`、`pnpm typecheck/lint/build` 全绿。
2. 本地启动确认「时间」页签与 ACL（未授权时会被拒绝，需确认 `allow-time-overview` 生效）。
3. 无数据库迁移、无灰度；发布即全量。
4. 回滚：回退代码即可；会话数据未被改写，回滚后其他页签不受影响。

---

## 八、遗留问题

| 问题 | 状态 | 说明 |
|------|------|------|
| `ended_at` 索引 | 已决策（暂不加） | 行数 >1 万或 p95>20ms 时加 `idx_sessions_ended`（部分索引） |
| 暂停会话的绘制区间 | 已决策（近似） | 存储无法还原暂停前的区间分布；end 锚定 + actual 长度 |
| 任务改名后的历史标题 | 已决策 | 显示任务当前标题；如需历史快照需另建字段，超出本次范围 |
| 延长会话后的实时校正 | 已决策 | remainingSec 回涨触发一次重拉 |
| 系统级应用追踪 | 明确排除 | 需求报告 §6 |

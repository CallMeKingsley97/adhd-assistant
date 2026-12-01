---
task_id: TASK-ADHD-TIME-TRACKER-20261201
stage: TASK-02
author: 架构师
date: 2026-12-01
run_mode: auto
---

# 执行计划：Time Tracker 时间追踪页面

> 切分依据是层与职责边界，不是时间顺序。所有 PT 共享 `tech-design.md` §3.3 冻结的契约
> （类型、命令名、聚合口径、区间算法），彼此不读取对方源码；单 PT 编译失败在合并后由
> 集成验收统一校验。PT 之间无依赖，`files_whitelist` 全局互斥。

```yaml
task_slug: time-tracker
parallel_tasks:
  - id: PT-01
    title: 冻结时间页领域契约：TimeOverview 系列类型、范围校验与 serde 形状
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/time.rs
    pseudocode: |
      1. lib.rs 增加 `pub mod time;`，保持无 glob 重导出（与 llm/plan_chat 同样式），放在 evidence 之后的字母序位置。
      2. time.rs 定义常量 MAX_OVERVIEW_DAYS = 366 与 MAX_OVERVIEW_SESSIONS = 2000，注释写明前者与 routes/review.rs 校验同源。
      3. 定义 TimeSession：id/task_id/task_title/planned_sec/started_at/ended_at/actual_sec/state/display_start_at/display_end_at/clipped_start；除 ended_at 外全部必填，整体 `#[serde(rename_all = "camelCase")]`。
      4. 定义 TimeDay（date/total_actual_sec/sessions）、TimeTaskTotal（task_id/task_title/actual_sec/session_count）、TimeOverview（range/days/total_actual_sec/task_totals/active_session_id），active_session_id 用 `skip_serializing_if`。
      5. 实现 `pub fn validate_range(range: &DateRange) -> Result<(), AppError>`：from > to → E001「range.from 不能晚于 range.to」；`(to - from).num_days() > 366` → E001「时间范围不能超过一年」；文案与 review.rs 逐字一致。
      6. 单测：TimeOverview 序列化键全为 camelCase 且不含 activeSessionId（None 时）；serde 反序列化 DateRange 的 "2026-12-01" 形状；validate_range 覆盖 from>to、367 天（E001）、366 天与同日（Ok）。
      7. 不新增 derive 之外的依赖，不引入 chrono 新特性；不修改 evidence::DateRange 本身。
    acceptance:
      - "cargo test -p adhd-domain 通过"
      - "TimeOverview 序列化结果包含 totalActualSec / displayStartAt / clippedStart 等 camelCase 键，无 snake_case 键"
      - "activeSessionId 为 None 时序列化结果不含该字段"
      - "validate_range 对 from>to 与 367 天跨度返回 E001，对同日与 366 天跨度返回 Ok"
      - "MAX_OVERVIEW_DAYS == 366 且 MAX_OVERVIEW_SESSIONS == 2000"

  - id: PT-02
    title: 存储层：时间页窗口查询 list_for_time（finished 按 ended_at、进行中无条件、JOIN 标题）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/sessions.rs
    pseudocode: |
      1. 新增 `pub struct SessionRow { pub session: Session, pub task_title: String }`，紧邻 COLUMNS 常量之后。
      2. 新增 `pub fn list_for_time(conn: &Connection, from: Timestamp, to: Timestamp) -> Result<Vec<SessionRow>, StoreError>`：SQL 按 tech-design §3.4 原文，sessions 字段全部以 s. 限定，JOIN tasks 取 t.title。
      3. WHERE 条件：`s.state <> 'finished' OR (s.state = 'finished' AND s.ended_at >= ?1 AND s.ended_at < ?2)`；参数化绑定 RFC3339 字符串（fmt_ts），ORDER BY s.started_at ASC, s.id ASC。
      4. LIMIT 2001（MAX_OVERVIEW_SESSIONS + 1），注释说明调用方据此判断超限，禁止静默截断；不把 2001 抽成 store 常量，避免 store 依赖 domain::time（仅注释引用）。
      5. 复用 row_to_session 读取 0..11 列，第 12 列 `row.get::<_, String>(12)` 作为 task_title；行转换闭包返回 SessionRow。
      6. 单测（沿用 fixture + seed_task 模式，时间戳直接写库）：finished 且 ended_at 在窗口内被返回；ended_at 在窗口外不返回；state='running' 时即使 started_at 远超窗口也返回；返回行的 task_title 等于 tasks.title；超过 2001 行时返回 2001 条（用一次写事务批量插入构造）。
      7. 不修改既有 get/active/recent/list_all 的任何行为；不新增迁移与索引。
    acceptance:
      - "cargo test -p adhd-store 通过"
      - "list_for_time 对 ended_at 在 [from,to) 的 finished 会话返回、对窗口外的 finished 会话不返回"
      - "进行中会话（state='running'）无论 started_at 是否在窗口内都被返回"
      - "返回行的 task_title 与 tasks.title 一致"
      - "SQL 使用参数化绑定且字段列表显式（无 SELECT *），LIMIT 为 2001"
      - "未新增迁移文件，migrate 表数断言（14 张表）仍通过"

  - id: PT-03
    title: 应用层与 Tauri 接线：time_overview 路由（归属/裁剪/聚合）、命令注册、ACL 与契约测试 43 条
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/mod.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/time.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/commands.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/build.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/capabilities/main.json
    pseudocode: |
      1. routes/mod.rs 增加 `pub mod time;`；time.rs 实现 `pub async fn overview(ctx: &AppContext, range: DateRange) -> Result<TimeOverview, AppError>`，顺序严格按 tech-design §3.3.3 的 10 步。
      2. time.rs 私有 `fn local_midnight(date: Date) -> Timestamp` 按 §3.3.3 实现（Local.from_local_datetime(...).earliest() 兜底 naive.and_utc()），并私有 `fn clip_to_day(...)` 返回 (start,end,clipped)。
      3. 查询：`ctx.db.read(move |c| sessions::list_for_time(c, from_utc, to_utc))`；> MAX_OVERVIEW_SESSIONS → E001「会话数量超出单次范围上限（2000）」；finished 缺 ended_at 时 tracing::warn!(session_id) 并跳过，不记标题。
      4. 进行中会话用 `crate::scheduler::elapsed_sec(&s, now)` 取 live 秒；paused 时绘制终点 = started_at + actual_sec；归属日取 end 的 Local 日期；不在 range 内则跳过。
      5. 聚合：days 由 `(range.from..=range.to).rev()` 生成（空日 total=0、sessions=[]）；sessions 按 (display_start_at, id) 升序；task_totals 按 (actual_sec desc, title asc, id asc)；active_session_id 仅当进行中会话归属今天且今天在 range 内。
      6. commands.rs 新增 `#[tauri::command] pub async fn time_overview(state: State<'_, TauriState>, range: DateRange) -> Result<TimeOverview, AppError>`；COMMAND_NAMES 改为 [&str; 43] 追加 "time_overview"；数量断言改 43；namespaces 表 [_; 11] → 12 并加 ("time_", "time_overview")。
      7. src-tauri/src/lib.rs 的 handlers! 注册 commands::time_overview；build.rs 的 APP_COMMANDS 在 review 组之后追加 "time_overview"；capabilities/main.json 追加 "allow-time-overview"。
      8. adhd-shell/src/lib.rs 模块注释「42 条命令」→「43 条命令」，命令数说明与 commands.rs 一致。
      9. 单测（routes::time::tests，使用 fixture + 直接写库造会话）：跨零点会话只归结束日且 clippedStart=true；0 秒 finished 被跳过；paused 会话绘制终点 = started_at+actual_sec；days 倒序且含空日；Σ days == total == Σ task_totals；367 天返回 E001。
      10. 命令契约测试（commands.rs）：ipc_ts_command_list_matches_handlers 通过（此时 ipc.ts 由 PT-04 同步，合并后成立）；单 PT 阶段至少保证 COMMAND_NAMES 内部自洽（43 条、无重复、snake_case、命名空间 12 组）。
    acceptance:
      - "cargo test --workspace 全部通过（含命令契约测试 ipc_ts_command_list_matches_handlers）"
      - "COMMAND_NAMES.len() == 43 且包含 time_overview，命名空间断言表为 12 组"
      - "build.rs APP_COMMANDS 含 time_overview 且 capabilities/main.json 含 allow-time-overview"
      - "跨零点 finished 会话只出现在结束日的 days 中，clippedStart 为 true"
      - "finished 且 actual_sec=0 的会话不出现在任何 days 中"
      - "Σ days[].totalActualSec == totalActualSec == Σ taskTotals[].actualSec"
      - "days 长度等于区间天数且按日期倒序；367 天跨度返回 E001"
      - "进行中会话的 actualSec 等于 scheduler::elapsed_sec 的返回值（暂停时等于冻结的 actual_sec）"

  - id: PT-04
    title: 前端契约与 mock：ipc 类型/timeOverview 方法（43 条命令）与 mock 时间页实现
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/ipc.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/mock-transport.ts
    pseudocode: |
      1. ipc.ts 在 DateRange/DayReview 附近新增 TimeSession / TimeDay / TimeTaskTotal / TimeOverview 接口（字段与 tech-design §3.3.1 逐字一致，可选字段用 `?:` 并允许 null）。
      2. IPC_COMMAND_NAMES 追加 "time_overview"（共 43 条），文件头注释「42 条命令」→「43 条命令」；ipc 对象新增 `timeOverview: (range: DateRange) => call<TimeOverview>("time_overview", { range })`。
      3. mock-transport.ts 头部注释「42 条命令」→「43 条命令」；Preset 联合类型追加 "time-active"（在 timer-* 预置基础上再铺历史会话）。
      4. 新增 `seedHistorySessions()`：用 tsAtDaysAgo 在最近 7 天每天 1–3 段、近 30 天每天 0–2 段 finished 会话，引用 seedCore 的任务 id，actualSec 30..1800，endedAt = startedAt + actualSec + 随机暂停；写入 state.sessions，并在 resetState 的 non-empty 分支调用。
      5. handlers 增加 `time_overview`（Record<IpcCommandName,…> 保证漏加即类型错误）：from>to 或跨度>366 天 → fail("E001")；finished 按 endedAt 本地日期归属、actualSec=0 跳过；进行中归今天、paused 绘制终点取 startedAt+actualSec、其余终点取 Date.now()；绘制区间按本地 00:00..24:00 裁剪并置 clippedStart。
      6. 输出 days 倒序且含空日（dateOffsetString 递减）、sessions 按 displayStartAt 升序、taskTotals 按 actualSec 降序，totalActualSec = Σ days = Σ taskTotals；范围含今天且 activeId 存在时给 activeSessionId。
      7. 不修改其余 42 条 handler 行为；不改 mockPreset 既有预置语义（time-active 仅额外铺历史）。
    acceptance:
      - "pnpm typecheck、pnpm lint、pnpm build 均通过"
      - "IPC_COMMAND_NAMES 为 43 条且包含 time_overview，与后端 COMMAND_NAMES 逐字一致"
      - "mock 的 time_overview 在 from>to 与 367 天跨度时返回 E001"
      - "mock 返回的 days 倒序且包含无会话的空日（totalActualSec 为 0）"
      - "mock 的 totalActualSec 等于 Σ days[].totalActualSec 等于 Σ taskTotals[].actualSec"
      - "默认与 timer-* 预置下最近 7 天每天至少 1 段历史会话；empty 预置下 time_overview 返回全空 days"

  - id: PT-05
    title: 前端页面：时间页签、24h 竖向轴、7/30 天迷你轴、排行、tick 实时叠加、四模式与预览
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/time.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/main/main-shell.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/time/time-view.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/time/time-axis.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/time/day-mini-axis.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/time/task-ranking.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/dev/preview-page.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/styles/tokens.css
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/styles/base.css
    pseudocode: |
      1. 先调用宿主技能 ui-ux-pro-max（Skill 工具，参数含 plan/design 与「夕照书桌 + 竖向时间轴」方向），确认视觉方案后再落代码；不新增任何 npm 依赖、不引入图表库。
      2. time.ts 增加 `formatDurationSec(sec: number): string`：<60 → "不到 1 分钟"，<3600 → "{m} 分钟"，否则 "{h} 小时 {m} 分"（m=0 省略）；纯函数可直接被单测/走查核对。
      3. main-shell.tsx：Tab 增加 "time"，TABS 第 4 项 { value: "time", label: "时间", icon: Clock3 }；渲染分支 `<TimeView initialRange="today" onStartFocus={() => selectTab("today")} />`；不改动既有页签行为。
      4. time-view.tsx：范围 Segmented（今天/近 7 天/近 30 天）→ range 计算用 localDateString/dateOffsetString；useEffect 调 ipc.timeOverview；loading/error/empty 三态；layout 为页头 + 概览 + （今日 time-axis | 区间 day-mini-axis 列表）+ task-ranking；错误态内联 Card + 重试按钮。
      5. time-view.tsx 订阅 `useAppEvent(EVENTS.sessionTick)`：liveElapsed = plannedSec - remainingSec + overtimeSec；delta = max(0, live - 快照 actualSec) 叠加到今日总计与进行中任务条；hasSession true→false / sessionId 变化 / remainingSec 回涨 ≥1 时 500ms 防抖重拉；仅在 range 含今天时叠加。
      6. time-axis.tsx：SVG viewBox 竖向 0–24h，每小时刻度 + 0/6/12/18/24 标签（--ink-tertiary）；块 right-aligned，最小高 6px；填充 --time/--time-soft + 按 hash(taskId)%3 的 useId pattern（实底/斜纹/点纹），描边 --border；块 <g tabIndex=0 role="img" aria-label="{标题}，{开始}–{结束}，专注 {时长}">，hover/focus 共用选中态；进行中块虚线 + 「正在发生」+ .time-pulse；clippedStart 时块顶标「延续」；轴下 aria-live=polite 详情区。
      7. day-mini-axis.tsx：一行一天，横向 24h 条带（role="img" aria-label="{日期}，共 N 段专注，总计 {时长}"），块不可单独聚焦；空日显示「这天留白」；左侧 formatDayLabel。
      8. task-ranking.tsx：按 taskTotals 顺序渲染，条宽 = actualSec / 本组最大 actualSec（--time-soft 底、--time 填充），文本显示标题 + formatDurationSec；无序号/百分比/名次；超过 8 条折叠为「全部 N 件」按钮展开。
      9. tokens.css 增加 `--dur-pulse: 2400ms`，并在 [data-motion="reduce"] 置 0ms、[data-motion="full"] 恢复 2400ms；base.css 增加 `.time-pulse { animation: time-breathe var(--dur-pulse) ease-in-out infinite; }` 与 `@keyframes time-breathe { from/to { opacity: .55 } 50% { opacity: 1 } }`（仅 opacity）。
      10. 文案严格用 tech-design §3.6.5 表；不得出现「效率/浪费/占比/%/排名/第 1」及 FORBIDDEN_PRAISE_WORDS 六词。
      11. preview-page.tsx：新增时间·今天 / 时间·今天进行中（preset time-active）/ 时间·近 7 天 / 时间·近 30 天 / 时间·空状态（preset empty）五个场景（render 用 `<MainShell initialTab="time" initialTimeRange=… />`）；页头新增「色弱」开关映射 appearanceOverride.colorVisionFriendly；MainShell 新增可选 initialTimeRange 参数并透传 TimeView。
      12. 今日轴 Tab 顺序 = 范围切换 → 色块（时间正序）→ 排行；迷你带在 7/30 模式下不抢占焦点。
    acceptance:
      - "pnpm typecheck、pnpm lint、pnpm build 均通过"
      - "主窗口出现第 4 个页签「时间」，点击后渲染 TimeView，其余三个页签行为不变"
      - "今日视图渲染 24h 竖向轴，块数量等于 mock 今日会话数，进行中块带「正在发生」文字"
      - "近 7 天与近 30 天视图每天一行迷你轴，空日显示「这天留白」，范围切换后数据对应变化"
      - "键盘 Tab 可聚焦每个今日色块，聚焦后详情区（aria-live）显示标题/开始–结束/时长"
      - "页面新增可见颜色全部来自 tokens.css 变量（无新增 hex 字面量），package.json 与 pnpm-lock.yaml 未变"
      - "减少动效模式（preview 开关或系统偏好）下脉搏块静止；高对比/色弱模式下色块纹理与描边仍可区分"
      - "新增文案不含「效率」「浪费」「占比」「%」「排名」「第 1」及 FORBIDDEN_PRAISE_WORDS 六词"
      - "空状态显示「今天还没有专注记录。开始一小步，时间会留下痕迹。」且按钮可回到「今天」页签"

  - id: PT-06
    title: 生成 API 接口文档（api-docs.md）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/time-tracker/03-code/api-docs.md
    pseudocode: |
      1. 读取本次新增的 commands.rs::time_overview、routes/time.rs::overview、domain::time 类型与 src/lib/ipc.ts 镜像，逐字段比对后成文。
      2. 沿用既有多任务 api-docs 结构：通用约定（Tauri IPC 非 HTTP、camelCase 参数、RFC3339 UTC、Date 为本地日历日）→ 接口列表 → 错误码表 → 窗口授权矩阵。
      3. 写入 time_overview 完整契约：wire 名称、参数 { range: { from, to } }、返回 TimeOverview 全部字段表（含 TimeSession/TimeDay/TimeTaskTotal 子表），枚举值全列 SessionState 五态。
      4. 写明聚合口径：actual_sec（暂停不计）；仅 finished 与进行中；finished 且 actualSec=0 不计；跨零点按结束日本地日整体归属、clippedStart 的含义与裁剪规则；进行中时长 = elapsed_sec。
      5. 写明请求/响应 JSON 示例（今日单会话 + 进行中、近 7 天空日、空态），示例时间戳与日期自洽，不含任何真实用户数据。
      6. 错误响应覆盖代码中所有 error return 路径：E001（from>to、>366 天、>2000 条会话）、E004/E015（存储失败经 From<StoreError> 映射），逐条给出触发条件与 detail 措辞约束。
      7. 更新授权矩阵（仅 main 窗口 allow-time-overview）与命令总数说明（42 → 43），并注明契约测试位置（commands.rs 的 COMMAND_NAMES / ipc_ts_command_list_matches_handlers）。
      8. 与 tech-design §3.3.3 的 10 步算法逐条对照，确保文档中每条行为描述都有对应实现位置（函数名/文件），避免出现无代码支撑的承诺。
    acceptance:
      - "api-docs.md 存在且非空"
      - "文档中命令名 time_overview 与 commands.rs 的 COMMAND_NAMES 完全一致"
      - "TimeOverview/TimeSession/TimeDay/TimeTaskTotal 的字段表与 adhd-domain/src/time.rs 的 struct 字段一一对应（camelCase），无自造字段"
      - "SessionState 五个枚举值（starting/running/paused/overtime/finished）全部列出"
      - "错误响应覆盖 E001 三条校验路径与 E004/E015 存储失败路径"
      - "文档写明跨零点归属规则（结束日本地日、整体计入、clippedStart 裁剪）与 actual_sec 口径"
```

## 自检（Step 5.3）

| 检查项 | 结果 | 说明 |
|--------|------|------|
| Step A：files_whitelist 全局互斥 | PASS | 6 个 PT 共 22 条路径两两无交集；`adhd-domain/src/lib.rs` 仅 PT-01，`adhd-shell/src/lib.rs` 仅 PT-03，两者是不同 crate 的同名文件 |
| Step B：PT 数量 ≤ max_parallel_sub_developers（6） | PASS | 6 个 PT，等于上限 |
| Step C：每个 PT 的 pseudocode ≥ 5 行 | PASS | PT-01 7 行、PT-02 7 行、PT-03 10 行、PT-04 7 行、PT-05 12 行、PT-06 8 行 |
| Step D：API 文档 PT 存在 | PASS | PT-06，acceptance 含「api-docs.md 存在且非空」；本需求新增 IPC 命令 `time_overview`（Tauri 进程内 API 契约变更），按 5.2.1 必须包含 |
| Step E：未指向 04-e2e/ 或 05-knowledge/ | PASS | 唯一 artifact 路径为 `03-code/api-docs.md` |

## 白名单覆盖核对（相对 tech-design §4.1）

- §4.1 列出的文件全部被某个 PT 覆盖：PT-01（domain）、PT-02（store）、PT-03（shell 路由 + src-tauri
  与 ACL）、PT-04（ipc/mock）、PT-05（前端页面/样式/预览）、PT-06（api-docs）。
- 不涉及但常被误改的文件（`migrations/`、`migrate.rs`、`events.rs`、`scheduler.rs`、`package.json`、
  `pnpm-lock.yaml`、`index.html`、`preview.html`、`README*`）**不在任何白名单**，developer 不得触碰。
- 测试文件不在白名单：Rust 单测按项目惯例内联在对应源文件 `#[cfg(test)]` 中（属该文件的白名单范围），
  TASK-04 如需补充测试再按现有体系处理。
- 跨 PT 的契约联动（PT-03 的契约测试依赖 PT-04 的 `ipc.ts` 同步）属于技术方案 §3.5 已声明的同批变更，
  不构成运行期依赖：任一 PT 单独改动都不会导致其它 PT 的文件被读取或改动，合并后统一跑
  `cargo test --workspace` 验证。

---
task_id: TASK-ADHD-TIME-TRACKER-20261201
stage: TASK-04
author: 测试工程师
date: 2026-12-01
run_mode: auto
---

# 测试报告：Time Tracker 时间追踪页面

> 上游：`02-design/tech-design.md`（§3.3 冻结契约）、`02-design/execution-plan.md`（6 PT）、
> `03-code/change-report.md`（含「九、P2 修复记录」）、`03-code/review-report.md`、`03-code/api-docs.md`。
> 测试体系沿用项目原生：Rust 内联 `#[cfg(test)]` + `test_support` 夹具；前端无测试框架，
> 不引入新框架，用 Vite SSR 脚本化验证 mock 数据层。

## 一、结论

- **结果：PASSED**。新增 Rust 单测 **9 条**（domain 1 / store 1 / shell 7），新增脚本化验证 **1 个（181 条断言）**。
- 关键命令：`cargo test --workspace` **483 passed / 0 failed / 2 ignored**；`cargo clippy --workspace --all-targets` exit 0（告警与基线同，改动文件新增告警 0）；`pnpm typecheck / lint / build` 全部 exit 0；`node src/dev/verify-mock-time.mjs` **181/181**。
- 未发现生产缺陷，无需打回 developer；未修改任何生产代码。

## 二、测试范围与缺口识别

变更面：新增只读命令 `time_overview` 的完整链路——`adhd-domain::time` 契约 → `adhd-store::repo::sessions::list_for_time` → `adhd-shell::routes::time::overview` → `src-tauri` 命令/ACL → `ipc.ts` / `mock-transport.ts` → `src/features/time/*`。

基线（TASK-03 已交付）：domain 9、shell `routes::time` 8、store `list_for_time` 4，共 21 条相关单测。
逐条对照 tech-design §3.3.3 十步算法与 execution-plan acceptance 后，确认的**真实缺口**：

| 缺口 | 风险 | 补充层级 |
|------|------|----------|
| `finished` 缺 `ended_at` 的防御分支（损坏数据不得整单失败） | 错误处理 / 数据健壮性 | shell 单测 |
| 进行中会话归属日不在 range 时不得计入任何 day，且 `activeSessionId` 必须缺省 | 语义一致性（activeSessionId 收窄后的回归） | shell 单测 |
| `overtime` 五态之一在归属/时长/active 判定上的行为 | 分支覆盖（五态只测了 3 态） | shell 单测 |
| 路由层 >2000 条 → E001（去重保护，不静默截断） | 上限保护（原有 store 侧 2001 测试，缺路由层断言） | shell 单测 |
| `range.to = NaiveDate::MAX` 的 `succ_opt()` 防御分支 | 边界 / 溢出 | shell 单测 |
| paused 跨零点压缩为「零高块但仍计入总时长」 | 契约明写的极端边界 | shell 单测 |
| 同日多段会话按 `display_start_at` 升序输出 | 排序契约 | shell 单测 |
| 存储层 `ORDER BY started_at ASC, id ASC` 与 13 列映射对位 | 查询契约 | store 单测 |
| `TimeSession.ended_at=None` 省略 `endedAt` 键、`state` 为 snake_case | serde 形状（进行中会话形状未覆盖） | domain 单测 |
| mock `time_overview` 口径、预置不变量、生命周期（0 秒完成跳过、结束心跳、任务删除 JOIN 语义） | 前端数据层契约 | 脚本化验证 |

已覆盖充分、**未重复新增**：`validate_range` 正反例（from>to / 367 天 / 366 天 / 同日）、`TimeOverview` camelCase 键集与 `activeSessionId` 省略、空日补全与 days 倒序、`Σ days == total == Σ taskTotals`、跨零点 finished 归属结束日 + `clippedStart`、0 秒 finished 跳过、窗口右开区间 `[from,to)`、进行中无条件返回、`task_title` JOIN、`LIMIT 2001`、43 条命令契约（`ipc_ts_command_list_matches_handlers` 等）。

## 三、新增测试清单

见 `added-cases.md`。文件与函数级明细：

| 文件 | 新增用例 |
|------|----------|
| `crates/adhd-domain/src/time.rs` | `running_session_omits_ended_at_and_serializes_snake_case_state` |
| `crates/adhd-store/src/repo/sessions.rs` | `list_for_time_orders_by_started_at_then_id` |
| `crates/adhd-shell/src/routes/time.rs` | `finished_missing_ended_at_is_skipped_without_failing`、`active_session_outside_range_is_omitted_everywhere`、`overtime_session_is_live_and_counts_as_active`、`range_over_session_cap_returns_e001_instead_of_truncating`、`range_to_max_date_returns_defensive_e001`、`paused_cross_midnight_yields_zero_height_block_but_still_counted`、`same_day_sessions_are_ordered_by_display_start` |
| `src/dev/verify-mock-time.mjs` | 脚本化验证（181 条断言，见 §4.4） |

## 四、执行结果（真实执行）

### 4.1 最窄范围（先跑）

| 命令 | 结果 | 计数 |
|------|------|------|
| `cargo test -p adhd-domain --lib time::` | PASS | 10 passed / 0 failed（基线 9 + 1） |
| `cargo test -p adhd-store --lib list_for_time` | PASS | 5 passed / 0 failed（基线 4 + 1） |
| `cargo test -p adhd-shell --lib routes::time` | PASS | 15 passed / 0 failed（基线 8 + 7） |

### 4.2 全量 Rust

| 命令 | 结果 | 计数 |
|------|------|------|
| `cargo test --workspace` | PASS | **483 passed / 0 failed / 2 ignored**（基线 474 → +9）；分 crate：tauri 9（2 ignored）/ domain 77 / intelligence 150 / shell 176 / store 71 |

2 条 ignored 为既有图形会话相关测试，与本次变更无关。

### 4.3 静态检查与构建

| 命令 | 结果 | 说明 |
|------|------|------|
| `cargo clippy --workspace --all-targets` | PASS（exit 0） | 告警与基线一致：domain 2（lib）/5（lib test）、store 3/7、shell 1/13、intelligence 2、tauri 1/2。新增/修改的 `routes/time.rs`、`adhd-domain/src/time.rs` **零告警**；`repo/sessions.rs` 的 2 条 `redundant_closure`（:845/:856）位于既有测试 `active_returns_none_after_finish`，属基线，非本次新增 |
| `rustfmt --check --edition 2021 crates/adhd-domain/src/time.rs` | PASS | exit 0 |
| `rustfmt --check --edition 2021 crates/adhd-shell/src/routes/time.rs` | PASS | 我新增的测试代码格式化后 exit 0；未改动生产逻辑 |
| `rustfmt --check --edition 2021 crates/adhd-store/src/repo/sessions.rs` | 基线漂移（未改善亦未恶化） | HEAD 版本即有 109 行 fmt 漂移；改动前后 `Diff in` 命中数均为 15，我新增的测试块未产生新 diff，未整仓格式化 |
| `pnpm typecheck` | PASS（exit 0） | — |
| `pnpm lint` | PASS（exit 0） | — |
| `pnpm build` | PASS（exit 0） | 产物 `main-TxV3n7Wc.js` 70.91 kB |

### 4.4 脚本化验证（mock 数据层，非 E2E）

命令：`node src/dev/verify-mock-time.mjs` → **181/181 checks passed**。

方法：脚本用 Vite `createServer({ server: { middlewareMode: true }, appType: "custom" })` 的 `ssrLoadModule` 直接加载**真实的** `src/lib/mock-transport.ts` 与 `src/lib/time.ts`（与 `pnpm dev:mock` 同一份模块），通过 `createMockTransport()` 的 `invoke` 断言 mock 的 `time_overview` 行为。

覆盖：
1. 契约边界（from>to / 367 天 → E001；366 天通过且 days=367；同日 days=1 且回显 range）；
2. `default` 预置近 7 天与近 30 天（days 长度/倒序/sessions 升序/每日合计、`Σdays == total == ΣtaskTotals`、每天 ≥1 段、全部 finished 且 actualSec>0、无 activeSessionId、近 30 ≥ 近 7）；
3. 未来范围（全空日、total=0、taskTotals=[]、无 activeSessionId）；
4. `empty` 预置全空；
5. `time-active` 预置（activeSessionId 存在且指向 running、缺省 `endedAt` 字段、actualSec>0、displayEndAt 锚定查询时刻 ±5s、近 7 天每天 ≥1 段）；
6. `timer-paused`（displayEndAt = startedAt+actualSec 冻结、displayStartAt = max(startedAt, 当日 00:00)、计入 activeSessionId）；
7. 全部块（近 7 天）区间单调、不越出当日 00:00、`clippedStart` 与「startedAt 早于当日 00:00」严格等价；
8. 生命周期：starting 态立即结束（0 秒）不计入 total 且不进任何 days；`session_finish` 补发 `hasSession:false/sessionId:null/state:finished` 心跳（CR-007 回归）；删除任务后其会话从 days/taskTotals 消失且 total 减少量等于该任务会话合计（JOIN tasks 语义）；
9. `formatDurationSec` 边界（0/59/60/3599/3600/3660/7260/-5/NaN）。

## 五、未运行 / 阻塞项

| 项 | 状态 | 原因与替代检查 | 人工复现命令 |
|----|------|----------------|--------------|
| 真实 Tauri 窗口 E2E（时间页签渲染、ACL `allow-time-overview` 实际拦截、键盘 Tab 详情区、tick 实时叠加） | **not-run** | 需 GUI 会话与真实 WebView；本环境仅能跑数据层与 Rust 单测。替代：mock 数据层脚本化验证 + Rust 路由单测 + 命令契约测试 | `pnpm tauri dev` |
| 视觉/四模式人工走查（脉搏动画、深/浅、高对比、色弱、减少动效） | **not-run** | 需人工目视；已有静态核验（`--dur-pulse` 四档、纹理 + 描边双重区分，见 review-report） | `pnpm dev:mock` → 界面走查「时间」5 场景 |
| 前端组件渲染级测试（React 渲染、aria-live 内容） | **not-run（按设计）** | 项目无前端测试框架，按 tester Rule 2 不引入新框架；`pnpm typecheck/lint/build` 只证明类型/规范/打包，**不计为集成或 E2E 通过** | — |

## 六、剩余风险

1. **mock 与后端双实现口径漂移**：本次用 181 条脚本断言锁定 mock 与 §3.3.3 一致，但两套实现长期仍可能各自演进；建议后续改动 `time_overview` 时同步复跑该脚本（已入库 `src/dev/verify-mock-time.mjs`）。
2. **真实窗口链路未实测**：`allow-time-overview` 的运行时 ACL、`session://tick` 驱动的重拉三条件（结束/换会话/延长）只在 mock 层验证了数据与心跳形状，真实 WebView 行为待人工确认。
3. **时区/DST**：单测时间一律由 `local_midnight` 派生，理论上任意 CI 时区可过，但本次仅在当前机器时区（UTC+8）实际运行，未在多时区矩阵下复跑。
4. **保留的 4 条 P2**（CR-003/004/008/009）仍存在：其中 CR-008（跨午夜实时叠加归属日）属前端展示层极低频边界，刷新即可自愈，本次未新增可自动化覆盖的手段。

## 七、变更范围声明

- 仅修改测试与测试支持文件：3 个 Rust 源文件的 `#[cfg(test)]` 块 + 新增 `src/dev/verify-mock-time.mjs`。
- 未修改任何生产代码；`git status` 中其余变更均来自 TASK-03 / CODE-REVIEW 既有产物，未回滚他人改动。

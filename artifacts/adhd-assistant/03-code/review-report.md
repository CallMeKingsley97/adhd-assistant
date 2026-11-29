---
task_id: TASK-ADHD-ASSISTANT-20261128
stage: CODE-REVIEW
author: 代码审查员
date: 2026-11-29
run_mode: auto
---

# 代码审查报告（第二轮复审）

## 审查结论

- **结果**: FAILED
- **审查文件数**: 43 个重点文件/配置（本轮针对 12 项 P1 修复点逐条回读代码 + 全链路回归）
- **问题总数**: 18（P0: 1，P1: 7，P2: 10）
- **上一轮 12 项 P1 复核**: FIXED 6 / PARTIALLY_FIXED 5 / WAIVED 1
- **前置硬校验**: 0.1 越界 FAIL；0.2 acceptance 完成度 PASS（0 FAIL，2 PARTIAL 已说明）；0.3 API 文档存在但一致性 FAIL
- **审查依据**: `.claude/rules/code-review.md`（R1–R6）、`sql-standard.md`、`global.md`、`.claude/checklists/gate-code-review.md`；项目主语言为 Rust，`lang-golang` 不适用

> 结论：开发者对上一轮 P1 的修复大部分落地且质量不错（状态机、尺寸、命令数、事务、全屏均真实修复）。但**同意文案版本前后端不一致**导致真实 Tauri 下敏感健康同意永远无法授予、捕获主链路永久 E010，属生产阻断级 P0；另有 7 项 P1 残留（拆解应用状态、计划事件载荷、捕获「改一下」交接、热键回滚、AI 生产接线、api-docs 漂移、白名单门禁）。打回 developer。

## 前置硬校验（Step 0）

### 0.1 越界检查：FAIL

`execution-plan.md` 的 `files_whitelist` 并集**仍不包含**以下实际变更：

| 文件 | 现状 | 说明 |
|------|------|------|
| `index.html` | 新增，被 `tauri.conf.json` 作为主窗入口 | PT-05 白名单只有 `main.html`；change-report §7 用「命名笔误的显式申报」处理，但申报不等于白名单变更 |
| `preview.html` | 新增（已移出生产构建） | 不随包分发，但仍在变更集内且不在任何 PT 白名单 |
| `postcss.config.js` | 已删除 | 删除也是一次变更，该路径不在任何 PT 白名单 |

已消除项：`scripts/gen-icons.py` 移入 `src-tauri/`（PT-04 白名单覆盖 `src-tauri`）。`Cargo.lock`、`src-tauri/icons/**`、`dist/**` 属生成物/白名单覆盖，未计入。

> 该门禁 developer 无法自行闭合，需 architect/main 修订 execution-plan 白名单（或由用户确认命名笔误）。修订前 0.1 按规则保持 FAILED。

### 0.2 acceptance 完成度：PASS（附注）

`change-report.md` §2 已补逐 PT 的 Acceptance 验证结果表，共 32 行：**29 PASS / 2 PARTIAL / 1 WAIVED / 0 FAIL**。

- PARTIAL：PT-04 #1（未做 Windows 交叉编译）、PT-05 #6（无 a11y 自动化测试），均给出受限原因，TASK-04 可补。
- WAIVED：PT-04 #6（tauri-specta 改用手写 `ipc.ts` + 命令表契约锁），已写入 `workflow-state.json.decisions[deviation_recorded]`。
- 按门禁清单「表格无 FAIL 项」判定为 PASS；但 §8 汇总写「25 PASS」与逐行统计（29）不符，见 P2 CR-034。

### 0.3 API 文档产物完整性：存在，但一致性 FAIL

`03-code/api-docs.md` 存在且非空（975 行），但与实现存在多处漂移，见 P1 CR-032。

## 上一轮 CR-001~CR-012 复核结果

| CR | 上一轮问题 | 结论 | 本轮证据 |
|----|-----------|------|----------|
| CR-001 | 4 个手写文件不在任何 PT whitelist | **PARTIALLY_FIXED** | gen-icons.py 已移入 `src-tauri/scripts/`（PT-04 覆盖）、postcss.config.js 已删、preview 移出生产构建；但 `index.html`/`preview.html` 仍不在白名单，execution-plan 未修订（grep 无命中） |
| CR-002 | 缺 Acceptance 验证结果表 | **FIXED** | change-report §2 补 32 行验收表；仅汇总计数错误（CR-034） |
| CR-003 | 拆细→应用链路契约双向不一致 | **PARTIALLY_FIXED** | `BreakdownStart` 对象已对齐（`crates/adhd-shell/src/routes/breakdown.rs:18-29`、`src/lib/ipc.ts:161-167`）；草稿 nil UUID 已处理（breakdown.rs:159）。残留：apply 不推状态（CR-027）、api-docs 仍写 string（CR-032） |
| CR-004 | 调度器不推进会话状态机 | **FIXED** | `scheduler.rs` tick 对 Starting>3s 应用 Start、Running 超时应用 TimeUp，状态机测试覆盖；残留吞错（CR-040） |
| CR-005 | 捕获窗高度混用物理/逻辑像素 | **FIXED** | `src-tauri/src/platform.rs:40-50,115-126` 全部改 `LogicalSize`，`src/lib/windows.ts` 同步 |
| CR-006 | 同意版本校验被绕过 | **PARTIALLY_FIXED** | 后端已校验版本（`consent_gate.rs:27,74`）；但前端硬编码版本与后端不一致 → 新 P0 CR-026 |
| CR-007 | 修热键不生效、E012 不返回 | **PARTIALLY_FIXED** | 先注册新键→落库→注销旧键、冲突 E012 已实现（`routes/settings.rs:50-82`）；回滚注销错键 → CR-030 |
| CR-008 | AI 增强未接入应用 | **PARTIALLY_FIXED** | `ai_runtime.rs` 三道闸与 done/failed 已实现；但生产 `AppContext` 未 `with_ai`、无 chunk → CR-031 |
| CR-009 | 全屏自动隐藏未实现 | **FIXED** | `src-tauri/src/fullscreen.rs` 真实 CGWindowList 检测 + `scheduler::reconcile_fullscreen` + 设置 UI + 3 条测试；Windows stub 已声明限制（CR-041） |
| CR-010 | 命令数 37 ≠ 36 | **FIXED** | 删除 `task_steps`，`commands.rs` 测试、build.rs、capability、`ipc.ts` 均为 36 |
| CR-011 | tauri-specta 未使用 | **WAIVED** | `workflow-state.json.decisions` 已登记偏差；手写 `ipc.ts` 由 `ipc_ts_command_list_matches_handlers` 锁定 |
| CR-012 | 会话启动绕过 TaskStatus 状态机 | **FIXED** | `repo/sessions.rs:108-174` 读取当前状态并按 domain 迁移（Captured→Ready→Active），含 captured 起始测试 |

## P0 严重问题（必须修复）

### [CR-026] 同意文案版本前后端不一致：真实 Tauri 下同意永远无法授予，捕获主链路永久 E010

- **文件**:
  - 前端硬编码：`src/lib/domain.ts:116`（`CONSENT_VERSION = "v1-2026-11"`）
  - 前端发送：`src/features/settings/consent-flow.tsx:42`（`ipc.consentSet(consentId, CONSENT_VERSION, nextGranted)`）
  - 后端常量：`crates/adhd-store/src/repo/consents.rs:48`（`COPY_VERSION = "v1"`）
  - 后端拒绝：`crates/adhd-shell/src/routes/settings.rs:134-137`（`version != CONSENT_COPY_VERSION` → E001）
  - Mock 掩盖：`src/lib/mock-transport.ts:1510-1523`（不校验版本，直接存前端传入值）
- **类别**: 功能阻断 / 合规（数据安全）
- **描述**:
  1. 用户在同意弹层点「同意」时，前端发送 `"v1-2026-11"`；真实后端要求 `"v1"`，`consent_set` 恒返回 E001，同意状态永远写不进去。
  2. 结果是 `sensitive_health` 永远未授予 → `capture_submit` 在危机预检后永远返回 E010，捕获主链路在真实应用里不可用；云端 LLM 同意同样无法授予。
  3. E010 已携带 `version` 字段（`AppErrorShape.version`），但 `errors.ts::consentIdFromError` 只取 `consentId`，`ui.store.openConsent` 也不接收 version，前端从未使用后端下发的版本，而是另写了一个常量。
  4. Mock transport 接受任意版本，单测/浏览器预览全部通过，掩盖了真实链路故障。
- **建议修复**: 前端不再硬编码版本，改为从 E010 的 `version` 字段透传（`openConsent(consentId, version)`），或在前后端共享同一常量并由契约测试断言一致；mock 增加版本校验；补一条「前端常量 == 后端 COPY_VERSION」的契约测试。

## P1 一般问题（必须修复）

### [CR-027] `breakdown_apply` 不推进任务状态，却广播 `task://changed status:"ready"`

- **文件**: `crates/adhd-shell/src/routes/breakdown.rs:179-199`；`artifacts/adhd-assistant/03-code/api-docs.md:331`
- **类别**: 功能缺陷 / 契约一致性
- **描述**: 事务内只替换 `steps` 并更新 `tasks.est_min`，没有更新 `tasks.status`；随后广播 `{taskId, status:"ready"}`，api-docs §3.3 也写「task.status → ready」。事件消费者会把 UI 状态改成 ready，但数据库仍是 `captured/scheduled`，重启/刷新后回退；同时 task 状态机与文档不一致。
- **建议修复**: 在同一事务内读取任务状态并用 domain 迁移推进到 `ready`（`scheduled→ready`、`captured→ready` 均为合法迁移），或修正事件与文档。建议前者，保持三方一致。

### [CR-028] `plan://changed` 载荷是 `{date}`，前端按 `DayPlan` 消费，`PlanView` 可能崩溃

- **文件**: `crates/adhd-shell/src/routes/plan.rs:31-32,46-47`；`src/app/providers.tsx:120-126`；`src/features/plan/plan-view.tsx:73-74`
- **类别**: 功能缺陷 / 事件契约
- **描述**: 后端两处 `emit_topic(PLAN_CHANGED, {"date": ...})` 只发日期；前端 `setPlan(plan)` 把该对象直接写入 plan store，随后 `plan.items.length` 解引用 `undefined` 抛错（计划页在收到 `plan_set_energy`/`plan_set_items` 事件后即可能白屏）。api-docs 事件表也写载荷为 `DayPlan`。
- **建议修复**: 后端改为广播完整 `DayPlan`（`load_or_empty` 的结果），或前端只把事件当刷新信号（`planGet(date)`），二者取一并同步文档与 mock。

### [CR-029] 捕获「改一下」未把 taskId 交给主窗，主窗可能拆解错误任务

- **文件**: `src/features/capture/capture-bar.tsx:161-167`；`src/lib/windows.ts:69-77`；`src/features/main/main-shell.tsx:56-78`；`artifacts/adhd-assistant/03-code/frontend-needs.md`（P0-4）；`change-report.md` §4.3
- **类别**: 功能缺陷 / 契约缺口
- **描述**: `frontend-needs.md` P0-4 明确要求「捕获结果点『改一下』时把本次 taskId 传给主窗」。实现只调用 `moveToMain({ demoBreakdown: "1" })`；Tauri 路径下 `moveToMain` 仅 `windowShow("main")` 并关闭捕获窗，参数被丢弃；主窗用 `demoBreakdown` 取「第一个 ready/scheduled 任务」进入拆解，可能是别的任务。change-report §4.3 声称 6 项 P0 契约缺口全部处理，实际跳过了这一项。
- **建议修复**: 通过一次性事件（如 `breakdown://requested {taskId}`）或 Tauri app state 把 taskId 交给主窗，主窗据此打开拆解；同时更正 change-report 的完成度描述。

### [CR-030] 设置热键回滚注销错键：落库失败时新键仍注册，旧键失效

- **文件**: `crates/adhd-shell/src/routes/settings.rs:52-74`
- **类别**: 错误处理缺陷
- **描述**: 注册循环先注册所有新键；落库失败时回滚循环注销的是 `action_accel(&previous, action)`（**旧键**），而旧键此时可能尚未注销、新键又保持注册。结果是「设置保存失败，但热键已被改掉且未持久化」，重启前后行为不一致。另外第 53-61 行若第二个动作注册失败，第一个已注册的新键不会被撤销（泄漏）。
- **建议修复**: 回滚时注销 `hotkey_changes` 中的**新加速键**；用 guard 收集已成功注册的 `(action, new_accel)`，任一步失败时逆序注销；补「DB 失败后热键仍为旧值」的测试。

### [CR-031] AI 增强生产路径仍未接通：`AppContext` 未注入 AI，`breakdown://chunk` 永不发出

- **文件**: `src-tauri/src/state.rs:49-56`；`crates/adhd-shell/src/app_context.rs`（`with_ai` 仅测试使用）；`crates/adhd-shell/src/ai_runtime.rs:53-89`
- **类别**: 架构一致性 / Plan 完成度
- **描述**: `TauriState::bootstrap` 用 `AppContext::new(...)` 构造，未调用 `.with_ai(...)`，生产环境 `ctx.ai = None`；`ai_runtime::spawn_enhancement` 只发 `done`/`failed`，从不发 `breakdown://chunk`，而 api-docs 与前端类型都声明了 chunk。此外 Provider 忽略 `allow_cloud`/预算，硬编码 Gentle 语气。上一轮 CR-008 声称「AI 增强已接运行时」，实际只在测试中可达。
- **建议修复**: bootstrap 时注入真实 AiRuntime；按契约补 chunk 事件；Provider 读取 `allow_cloud`、`BudgetPolicy` 与 `tone` 设置；若 MVP 决定不做，需 architect 修订文档并从 api-docs 移除承诺。

### [CR-032] api-docs 与实现多处漂移（PT-06 产物质量不达标）

- **文件**: `artifacts/adhd-assistant/03-code/api-docs.md`
- **类别**: API 文档
- **描述**（逐条对照实现）:
  1. §3.1:299、§3.2:314 写响应为 `string`（requestId），实现返回 `BreakdownStart` 对象。
  2. §0.3:88 前置门禁链写「consent_gate → crisis 预检」，实现已前移为「crisis 预检 → 同意门」（`routes/capture.rs:44-59`，CR-025 修复未同步文档）。
  3. 事件表:953-955 承诺 `breakdown://chunk` 与 `done {requestId, parsed, inference}`，实现只发 `done {taskId, mode}`，chunk 不存在。
  4. §3.3 写 apply 后 `task.status → ready`，实现不更新状态（CR-027）。
  5. §8.1 `settings_get` 涉及表仍只写 `settings`，实现同时读 `consents`（CR-014 残留）。
  6. §1.3:168 写草稿「超长截断而非报错」，实现 `draft_save` 超 500 字返回 E001（`routes/capture.rs:159-163`）。
- **建议修复**: 以代码为准逐条更新 api-docs；对 chunk/parsed 等未实现承诺，要么补实现（CR-031），要么删除。文档是 PT-06 的正式产物，不一致即 P1。

### [CR-033] 前置硬校验 0.1 仍未通过：index.html / preview.html 不在任何 PT 白名单

- **文件**: `02-design/execution-plan.md:109-119`（PT-05 白名单）；`03-code/change-report.md:270-281`
- **类别**: 范围 / 流程（硬门禁）
- **描述**: 见 0.1。change-report §7 的处理是「显式申报」，但门禁要求是「实际变更文件 ⊆ whitelist 并集」，申报不改变白名单；`preview.html` 与已删除的 `postcss.config.js` 同样不在集合内。
- **建议修复**: 由 architect/main 修订 execution-plan 白名单（补 `index.html`、`preview.html`，并明确 postcss 删除），或由用户确认命名笔误并登记 decisions。修订前门禁维持 FAILED。

## P2 建议（可选修复，不影响审查结论）

### [CR-034] change-report §2 汇总计数错误

- **文件**: `03-code/change-report.md:102-109,293`
- **描述**: 32 行验收实际为 29 PASS / 2 PARTIAL / 1 WAIVED / 0 FAIL，汇总写「25 PASS」（25+2+1=28≠32）。不影响门禁判定（无 FAIL），但报告可审计性受损。

### [CR-035] 过期文档注释未同步

- **文件**: `crates/adhd-shell/src/routes/capture.rs:3-4`；`crates/adhd-shell/src/routes/system.rs`（`crisis_check` 的 layer 取值注释）；`src-tauri/src/platform.rs`（NSWorkspace 旧注释）
- **描述**: capture 模块头仍写「consent_gate → crisis 预检」，与实现相反；其余注释与实际 API 形态不一致。建议随 CR-032 一并清理。

### [CR-036] `session://tick` 文档载荷缺 `hasSession`

- **文件**: `api-docs.md:952`；`src/lib/ipc.ts:205-211`
- **描述**: 实现每 1Hz 都发 `hasSession`（无会话时为 false），文档只写 `{remainingSec, overtimeSec, state}`；前端类型已按实现标注。补文档即可。

### [CR-037] `task://changed` 在删除时发送非法状态 `"deleted"`

- **文件**: `crates/adhd-shell/src/routes/task.rs:85-88`；`src/lib/ipc.ts:56`
- **描述**: `TaskStatus` 六态无 `deleted`，事件载荷与类型定义不符。当前消费者只做 refresh，未造成故障。建议删除事件改为独立语义或使用 `archived`。

### [CR-038] dialog/fs 插件仍在初始化但权限已撤，形成死插件

- **文件**: `src-tauri/src/lib.rs:78-79`；`src-tauri/Cargo.toml:33-34`；`src-tauri/capabilities/settings.json`
- **描述**: CR-024 撤掉了 settings 窗的 dialog/fs 权限（正确），但插件仍被 `init()` 并编译进二进制，扩大攻击面且无任何 capability 使用。建议移除依赖与初始化。

### [CR-039] 计划全量替换的 stale 回退用循环 UPDATE

- **文件**: `crates/adhd-store/src/repo/plans.rs:160-166`
- **描述**: 每个被移除任务执行一条 `UPDATE`，计划条目上限内可接受；建议合并为单条 `UPDATE ... WHERE id IN (...)`，减少语句数（SQL 规范 S3）。

### [CR-040] 调度器静默吞掉 `apply_event` 错误

- **文件**: `crates/adhd-shell/src/scheduler.rs:84-89`
- **描述**: `if let Ok(updated) = result` 丢弃 Err，状态机迁移失败时无日志、无告警，1Hz 循环会持续重试且不可观测。建议 `tracing::warn!` 记录错误码与 session id。

### [CR-041] 全屏检测仅 macOS，Windows 恒 false

- **文件**: `src-tauri/src/fullscreen.rs`；`change-report.md` 已知限制
- **描述**: 已实现 macOS CGWindowList 检测，FFI 所有权（retain/release）正确；Windows 为 stub 且 2 条测试 ignored。已声明限制，TASK-04 需在目标平台补测。

### [CR-042] 悬浮条热键直接 toggle 窗口，不同步 `settings.bar_visible`

- **文件**: `src-tauri/src/platform.rs:176-181`
- **描述**: 热键处理器直接 show/hide 窗口，未走 `settings::set`，设置项与实际可见性会漂移；CR-021(c) 只修了 `bar_toggle` 命令路径。建议热键复用同一设置写入路径。

### [CR-043] `capture_draft_save` 文档与实现不一致

- **文件**: `api-docs.md:168`；`crates/adhd-shell/src/routes/capture.rs:159-163`
- **描述**: 文档写「超长截断」，实现超 500 字返回 E001。与 CR-032 第 6 条同源，择一修正。

## 已验证通过项（本轮确认）

- SQL 全量参数化；无 `SELECT *`；动态部分仅列名常量/占位符数量；分页上限 clamp 200。
- AES-256-GCM 字段级加密与 AAD 绑定一致；`recover_sensitive_fields` 已改为 `unchecked_transaction` 全成或全不成（`crypto.rs:254-273`）。
- 危机预检前移且零联网、不落库（`capture.rs:44-59`），命中先加高窗口再返回 E011。
- 会话状态机：Starting→Running（3s）→Overtime 已由 tick 推进；`start_in_tx` 走 domain 迁移；`finish` 单事务写 session+evidence+task。
- 捕获窗尺寸全部 `LogicalSize`；`setCaptureHeight` 在危机卡 dismiss 时收回到 64。
- 命令表 36 条，前后端与 build.rs/capability 三方一致；`ipc_ts_command_list_matches_handlers` 锁死。
- 全屏检测 FFI 所有权正确（wrap_under_get_rule 的 retain 配平 release）。
- 产品硬约束：无 streak/完成率/红色失败态；超时为 overtime 语义。
- 验证命令（本轮实跑，只读）：`cargo test --workspace` 330 passed / 0 failed / 2 ignored；`cargo check --workspace --all-targets` exit 0；`npx tsc --noEmit` exit 0；`npm run lint` 0 error / 0 warning；`npx vite build` 成功（capture 入口 102.5KB gzip，预算 120KB）。

## 审查边界与后续

- 本轮只读审查，未修改任何业务代码、change-report、api-docs 或 workflow-state（遵循 code-review R5 与协作约束）。
- 修复优先级建议：**CR-026（P0）→ CR-030/CR-027/CR-028/CR-029（功能）→ CR-031/CR-032（接线与文档）→ CR-033（需 architect 修订白名单）**。
- 重新提交时重点复验：consent 版本契约测试、breakdown_apply 后 DB 状态、plan 事件载荷、捕获「改一下」taskId 交接、热键失败回滚。
- 结论：**FAILED**，打回 developer。

---

# 第三轮复审（针对第二轮 CR-026~CR-043 修复）

> 审查时间：2026-11-29；审查方式：只读；对每条修复逐条回读代码，不默认「已修即过」。
> 本轮未修改业务代码、change-report、api-docs、workflow-state。

## 第三轮审查结论

- **结果**: FAILED
- **问题总数**: 10（P0: 0，P1: 6，P2: 4）
- **上轮 18 项复核**: FIXED 13 / PARTIALLY_FIXED 3（CR-032/034/036）/ OPEN 1（CR-033）/ 保留限制 1（CR-041）
- **前置硬校验**: 0.1 越界 **FAIL（CR-033 未闭合）**；0.2 acceptance PASS（29 PASS / 2 PARTIAL / 1 WAIVED / 0 FAIL）；0.3 API 文档存在（1036 行）但一致性仍不达标
- **判定依据**: `gate-code-review.md`「任一越界文件 → 直接 FAILED」；另有 5 项新 P1（隐私删除令牌、AI 触发点、配额不重置、1Hz 空转、文档残留漂移）

> 结论：上一轮 P0（同意版本）与主要 P1（apply 状态、plan 载荷、窗口交接、热键回滚、AI 接线、插件裁剪、SQL 批量回退、调度器日志）均已**真实修复**，质量可信。但白名单硬门禁仍 1 项未闭合（需 architect/main 修订），且本轮新发现**真实 Tauri 下「删除全部数据」永久失败**（前后端令牌常量漂移，mock 掩盖）、AI 触发点与设计不符、配额从不跨日重置、主窗空闲时 1Hz 全量刷新。打回 developer。

## 实跑验证（本轮真实输出）

| 命令 | 结果 |
|------|------|
| `cargo test --workspace` | **339 passed / 0 failed / 2 ignored**（lib 9、domain 50、intelligence 113、shell 113、store 54；另 6 组无测试目标） |
| `cargo check --workspace --all-targets` | exit 0，`Finished dev profile`，无 error/warning |
| `npx tsc --noEmit` | exit 0 |
| `npm run lint` | exit 0（eslint 无输出） |
| `npx vite build` | exit 0；产出 4 入口（index/capture/bar/settings），`dist/index.html` gzip 0.42KB、`capture.js` gzip 2.53KB、共享 CSS gzip 6.87KB；`dist/` 无 preview.html |

> 验证结果与 change-report §3 一致（339 项）。构建通过并不覆盖下列运行时契约问题。

## 前置硬校验（Step 0）

### 0.1 越界检查：FAIL（CR-033，维持上轮结论）

`execution-plan.md` 未修订（全文仅 `main.html`，无 `index.html`/`preview.html`）；实际仓库：`index.html` 存在（`tauri.conf.json` 主窗 `url: "index.html"`）、`preview.html` 存在（`src/preview.tsx` 入口，已移出生产构建）、`main.html` 不存在。两者仍不在任何 PT `files_whitelist` 内。

- 这属于硬门禁失败，developer 无权修改设计产物；**需 architect/main 修订 execution-plan 白名单**（或用户确认命名笔误并登记 decisions），否则每轮都会在同一处循环打回。
- `postcss.config.js` 已删除、`gen-icons.py` 已移入 `src-tauri/`（PT-04 覆盖），这两项已消除。

### 0.2 acceptance 完成度：PASS

change-report §2 共 32 行 = 29 PASS / 2 PARTIAL / 1 WAIVED / 0 FAIL，与 execution-plan 的 32 项 acceptance 一一对应，无 FAIL → 按门禁通过（PARTIAL/WAIVED 已在上一轮认定可接受）。

### 0.3 API 文档产物：存在，但一致性 P1

`03-code/api-docs.md` 1036 行，§0.3 门禁链、§3.1 BreakdownStart、§1.3 草稿 E001、§3.3 apply 语义、§8 settings 快照、AI 环境变量均已改正；仍残留 6 处漂移（见 CR-048），PT-06 acceptance #3「字段类型与契约一致」未真正满足。

## 上轮问题复核表（CR-026~CR-043）

| CR | 上轮问题 | 结论 | 本轮证据 |
|----|---------|------|----------|
| CR-026 (P0) | 同意版本前后端漂移 | **FIXED** | 后端唯一源 `consents.rs:48 COPY_VERSION="v1"` → `settings.rs:19-30,47` 下发；前端 `consent-flow.tsx:42,49` 只读 store，`settings.store.ts:36` 来自 `settingsGet`；mock `mock-transport.ts:574,1497,1520` 用 "v1" 且校验；`settings.rs:149` 校验；测试 `settings.rs:380`、`consent_gate.rs:187` |
| CR-027 | apply 不推进状态却广播 ready | **FIXED** | `breakdown.rs:143` 事务内 Captured→Ready，`207-214` 重读库后广播真实状态；测试 `breakdown.rs:427,468` |
| CR-028 | plan 事件只发 {date} | **FIXED** | `plan.rs:34,49` 广播完整 DayPlan；测试 `plan.rs:145` |
| CR-029 | 捕获「改一下」不传 taskId | **FIXED** | `windows.ts:70-78` handoff；`system.rs:91-93` 发 `breakdown://requested`；`main-shell.tsx:84-99` 按 id 打开（未到则等刷新） |
| CR-030 | 热键回滚注销错键 | **FIXED** | `settings.rs:68,85` 逆序注销**新键**；`92-97` 成功后用 previous 注销旧键；测试 `settings.rs:316` |
| CR-031 | AI 未注入生产 / 无 chunk | **FIXED（范围见 CR-045）** | `state.rs:61-62` 注入；`ai_bootstrap.rs` 装配且不打印密钥；`ai_runtime.rs:70-83` 先 chunk 后 done、`95` failed；`148` 预算先于网络；`provider.rs:35-44` Debug 打码 |
| CR-032 | api-docs 多处漂移 | **PARTIALLY_FIXED** | 主体已改；残留 6 处 → CR-048 |
| CR-033 | 白名单越界 | **OPEN** | execution-plan 未变；见 0.1 |
| CR-034 | §2 汇总计数错误 | **PARTIALLY_FIXED** | §2 已改 29；§8（change-report:316）仍写 25，§6 限制#4（282-283）仍称 AI 未注入 → CR-049 |
| CR-035 | 过期注释 | **FIXED** | `capture.rs:3-6` 顺序与实现一致 |
| CR-036 | tick 文档缺 hasSession | **PARTIALLY_FIXED** | 文档已补，但与三种实际载荷仍不一致 → CR-048(f) |
| CR-037 | task://changed 发 "deleted" | **CLOSED（契约化）** | api-docs 事件表与 `ipc.ts:481-487` 均已显式声明删除态 |
| CR-038 | dialog/fs 死插件 | **FIXED** | `lib.rs:67-78` 仅 4 个插件；`79-81` 注释说明移除原因 |
| CR-039 | 计划回退循环 UPDATE | **FIXED** | `plans.rs:166-180` 单条 `UPDATE ... IN ({placeholders})`，值全绑定，动态仅占位符个数 |
| CR-040 | 调度器吞错 | **FIXED** | `scheduler.rs:93-99` `tracing::warn!` 记录 session/state/code |
| CR-041 | 全屏仅 macOS | **保留限制** | 与上轮一致（Windows stub），未新增问题 |
| CR-042 | 悬浮条热键不同步 bar_visible | **FIXED** | `platform.rs:176-199` 异步 spawn + `try_state` + 走 `routes::system::bar_toggle`；启动早期无 state 时忽略 |
| CR-043 | 草稿文档与实现不一致 | **FIXED** | api-docs:171-172 已写 E001；`capture.rs:160-163` 实现一致 |

## P1 一般问题（必须修复）

### [CR-033] 前置硬校验 0.1 未通过：index.html / preview.html 不在任何 PT 白名单（OPEN）

- **文件**: `02-design/execution-plan.md:109-119`（PT-05 白名单）；`index.html`、`preview.html`、`tauri.conf.json`
- **类别**: 范围 / 流程（硬门禁）
- **描述**: 同 0.1。change-report §7 的「显式申报」不能替代白名单修订；门禁规则是实际变更文件 ⊆ whitelist 并集。
- **建议修复**: architect/main 修订 execution-plan（补 `index.html`、`preview.html`，删除 `main.html` 或声明其改名），并在 decisions 登记；developer 无需再改代码。

### [CR-044] `privacy_delete_all` 令牌前后端不一致：真实 Tauri 下「删除全部数据」永久 E001（阻断级）

- **文件**:
  - 后端常量：`crates/adhd-shell/src/routes/privacy.rs:31-33`（`expected_token() = "DELETE-ALL-DATA"`），校验 `:63`
  - 前端：`src/features/settings/privacy-view.tsx:50,162-178`（要求用户输入 `DELETE-ALL`）
  - Mock：`src/lib/mock-transport.ts:1547`（接受 `"DELETE-ALL"`）
  - 文档：`api-docs.md:865-877`（写「UI 预登记的一次性随机串」）
- **类别**: 功能缺陷 / 合规（删除权）
- **描述**: 用户按界面提示输入 `DELETE-ALL`，设置窗把它作为 token 发送；真实后端要求 `DELETE-ALL-DATA`，恒返回 E001。浏览器预览与 mock 全部通过，真机功能不可用——与上轮 CR-026 同一类"mock 掩盖真实漂移"。这是产品承诺的「删除全部本机数据」唯一入口，属隐私合规硬约束。
- **建议修复**: 统一为单一常量：前端展示并校验后端 `expected_token()` 的值（或后端改收 `DELETE-ALL`），mock 同步；补一条前端 token == 后端常量的契约测试；api-docs 改为固定令牌说明（若保留固定令牌，需说明与「随机串」的差异）。

### [CR-045] AI 触发点与设计/文档不一致：capture_submit 与 breakdown_regenerate 从不启动 AI 增强

- **文件**:
  - `crates/adhd-shell/src/routes/capture.rs:1-7`（头注释声称异步 AI 回填）；`:120-126` 只发 `task://changed` + `breakdown://done {taskId, mode:"rule"}`
  - `crates/adhd-shell/src/routes/breakdown.rs:122-140`（regenerate 只生成规则结果，无 `enhancement_allowed`/`spawn_enhancement`，也无预算/同意校验）
  - `spawn_enhancement` 唯一业务调用方：`breakdown.rs:79`
  - 设计：`tech-design.md:1002`（capture_submit 固定顺序含 `spawn AI enhance`）；PT-04 伪代码 #4
  - 文档：`api-docs.md:104-111`（capture_submit 事件 chunk→done|failed）、`:332`（regenerate「AI 结果走事件」，错误 E009/E011）
- **类别**: 功能缺陷 / 契约一致性
- **描述**: 唯一能触发 AI 的是 `breakdown_begin`；捕获主链路提交后只得到规则结果，`breakdown://chunk|failed` 在捕获路径永不发生，与设计、api-docs、PT-04 #4 均不符。`breakdown_regenerate` 同样不启动 AI，因此文档声明的 E009（配额）/E011（危机）在该命令上不可达。
- **建议修复**: 二选一并三处对齐——(a) capture_submit 在落库后按同意闸 spawn AI 增强（与设计一致）；(b) regenerate 复用 begin 的增强触发；若 MVP 决定不做，需 architect 修订 tech-design/execution-plan 并从 api-docs 删除承诺。不能保留「文档有、代码无」。

### [CR-046] AI 每日配额从不重置：`reset_if_new_day` 无调用方，配额实际是「进程生命周期」

- **文件**: `crates/adhd-intelligence/src/llm/budget.rs:108-120`（定义与注释「由调度器每日调用一次」）；`crates/adhd-shell/src/scheduler.rs:215-238`（循环内无调用）；`ai_runtime.rs:112-124`（Budget 进程内单例）
- **类别**: 功能缺陷 / 性能与额度
- **描述**: Free 档 40 次用尽后，E009 会一直持续到应用重启，跨日后也恢复不了；api-docs 与代码注释都写「当日配额」。
- **建议修复**: 在调度器每日（或每次 acquire 前低频检查）调用 `reset_if_new_day()`；补「跨日恢复额度」单测（可用注入时钟替代 `Instant`）。

### [CR-047] 主页空闲时 1Hz 重复水合 + 全量刷新；tick 载荷三套形状且与前端类型不符

- **文件**:
  - `src/app/providers.tsx:129-145`（未检查 `hasSession`，session 为空即 `hydrate()+tasks.refresh()`）
  - `crates/adhd-shell/src/scheduler.rs:55-64`（空闲每秒发 `{hasSession:false}`）、`:114-122`（活跃载荷无 hasSession，有 sessionId/overtimeSec/overtime）
  - `crates/adhd-shell/src/routes/session.rs:101-112`（start 载荷缺 overtimeSec）、`:181-184`（finish 只发 hasSession:false）
  - `src/lib/ipc.ts:205-211`（类型要求 remainingSec/overtimeSec/state 必填，仅 hasSession 可选）
- **类别**: 性能 / 事件契约
- **描述**: 无会话时主窗每秒执行一次 `session_active` + `task_list`（limit 50）刷新，长期空转耗电与 DB 抖动；同时同一 topic 存在三种载荷形状，`applyTick` 在收到 start/finish 载荷时会用 `undefined` 计算 `actualSec`（NaN 瞬态），类型与运行时不一致。
- **建议修复**: 主窗只在「当前有 session 或收到 hasSession!==false 且带 state」时处理 tick；空闲心跳不触发 hydrate；后端统一 tick 载荷（建议恒带 hasSession/sessionId/remainingSec/overtimeSec/state），或前端类型按实际联合类型建模并加守卫。

### [CR-048] api-docs 残留 6 处漂移（PT-06 acceptance #3 仍未满足）

- **文件**: `artifacts/adhd-assistant/03-code/api-docs.md`
- **类别**: API 文档
- **描述**（逐条对照代码）:
  1. `:429-431` `session_finish` 请求写 `{ reason: "completed"|"user_stop"|"switch"|"time_up" }`；实现为 `{ kind: "completed"|"partial"|"stopped_here", note? }`（`routes/session.rs:21-39`、`ipc.ts:213-216`）。
  2. `:832,848` `ExportPath` 写 `{ path: string }` 且称「仅允许保存对话框选择的白名单路径」；实现为 `{ format, dest? }`，默认下载目录，`export.rs:87-107` 对 `dest` 不做白名单校验（对话框已移除）。
  3. `:867,877` `DeleteConfirm.scope` 写 `"all" | "sensitive_only"`；实现 `DeleteScope` 只有 `All`（`privacy.rs:17-19`），`ipc.ts:432-435` 也只有 `"all"`；`sensitive_only` 分支不存在。
  4. `:254` `task_update` 称「title 变更会同步刷新 steps 首步动作」；`tasks.rs:183-222` 只更新 tasks 行，无步骤同步。
  5. `:890` `crisis_check` 窗口写「全部」；`src-tauri/capabilities/bar.json` 未授予 `allow-crisis-check`（bar 实际不能调用）。
  6. `:1002` `session://tick` 写单一形状 `{ hasSession, remainingSec, overtimeSec, state }`；实际三种（见 CR-047），且空闲/finish 载荷缺 state/remainingSec 必填字段。
- **建议修复**: 以代码为准逐条改正；`ExportPath` 的路径安全声明要么补校验（限制在用户目录/下载目录）要么如实写；`sensitive_only` 要么实现要么删除；补「文档与实现一致性」的自检清单，避免下轮继续漂移。

## P2 建议（可选修复，不影响审查结论）

### [CR-049] change-report 自检章节与正文不一致

- **文件**: `03-code/change-report.md:316`（§8 仍写「25 PASS」）、`:282-283`（§6 限制#4 仍称「state.rs 未注入具体 Provider」）
- **描述**: §2 已改 29 PASS、`state.rs:61-62` 已注入 AI；两处旧结论会让后续阶段误判。建议同步。

### [CR-050] 残留生成物 `task_steps` 权限文件

- **文件**: `src-tauri/permissions/autogenerated/task_steps.toml`（11:33 生成）；`src-tauri/gen/schemas/acl-manifests.json` 仍含 `allow-task-steps`
- **描述**: 命令已删除（36 条），无 capability 引用，不构成授权；但生成物残留会误导审计。建议清理后重新执行 `tauri build/check` 生成。

### [CR-051] `privacy_delete_all` 不广播任务/计划刷新事件

- **文件**: `crates/adhd-shell/src/routes/privacy.rs:86-89` 只发 `settings://changed`；`src/app/providers.tsx:115,149-155`
- **描述**: 已打开的主窗只在 settings 事件里重载设置，任务/计划 store 仍保留已删数据，直到下一次 task/plan 事件或重启。建议 delete_all 后附带一次刷新信号（或广播 `task://changed` 批量语义）。

### [CR-052] `breakdown_regenerate` 的 hint 只拼进规则标题，不影响 AI

- **文件**: `crates/adhd-shell/src/routes/breakdown.rs:130-135`
- **描述**: 与 CR-045 同源；若补 AI 触发，hint 应进入提示词而非仅拼接标题。当前行为至少与「重新生成」的产品预期有差距，建议随 CR-045 一并明确。

## 本轮已验证通过项

- 同意版本单一数据源全链路闭合（后端常量 → 快照 → store → 弹层 → mock 校验 → 契约测试）。
- `breakdown_apply` 事务内状态推进 + 广播真实状态；重复 apply 不把 scheduled/active 踢回 ready。
- `plan://changed` 完整 DayPlan；前端按日期过滤后 setPlan。
- 捕获「改一下」taskId 经 `window_show.handoff` → `breakdown://requested` → 主窗精确定位。
- 热键「先注册新键 → 落库 → 注销旧键」，两种失败路径均逆序注销新键，有部分失败测试。
- AI 运行时接线：环境变量装配、密钥不落日志（Debug 打码）、预算先于网络、chunk→done、失败 fallback、语气取自设置。
- 插件仅保留 single-instance/global-shortcut/notification/autostart；导出走 Rust `std::fs`。
- SQL：全量参数化；动态仅列名常量/占位符数量/表名白名单（`privacy.rs:63-71`、`plans.rs:166-180`）；无 `SELECT *`；分页上限 200。
- 安全扫描：无 `dangerouslySetInnerHTML`/`innerHTML`、无 `localStorage` 业务数据、无硬编码密钥/IP/端口；危机检测本地同步零联网、不落库原文。
- 产品硬约束：无 streak/完成率/红色失败态；超时为 overtime；所有结束原因计入证据。
- 命令表 36 条：`commands.rs`、`build.rs`、capabilities、`ipc.ts` 四方一致（`command_count_matches_contract`）。
- 会话状态机由 tick 推进（Starting 3s → Running → Overtime），`start_in_tx` 走 domain 迁移（Captured→Ready→Active）。
- 实跑验证五项全部通过（见上表）。

## 审查边界与后续

- 本轮只读：未修改业务代码、change-report、api-docs、workflow-state；唯一写入为本报告。
- 下轮建议顺序：**CR-044（隐私删除阻断）→ CR-045（AI 触发点）→ CR-046/047（配额与空转）→ CR-048（文档）→ CR-033（architect/main 修订白名单）**。
- CR-033 无法由 developer 闭合；若白名单不修订，下一轮仍将因同一硬门禁 FAILED。建议主线程本轮同步推动 architect 修订 execution-plan，避免无效循环。
- 结论：**FAILED**，打回 developer。

---

# 第四轮复审（针对第三轮 CR-044~CR-052 修复）

> 审查时间：2026-11-29；方式：只读（唯一写入为本报告）。
> 对 developer 声称已修的每一项逐条回读代码并实跑；不默认「已修即过」。

## 第四轮审查结论

- **结果**: FAILED
- **审查范围**: 上轮 CR-044~052 涉及源文件逐个回读 + 本轮新代码风险点专项 + 前两轮结论回归抽查（证据文件见各条）
- **问题总数**: 19（P0: 1，P1: 7，P2: 11）
- **上轮 9 项复核**: FIXED 6（CR-044/045/047/050/051/052）/ PARTIALLY_FIXED 3（CR-046、CR-048、CR-049）
- **前置硬校验**: 0.1 PASS（白名单例外已由用户确认登记）；0.2 形式 PASS、实质 1 项 PASS 不成立（CR-060）；0.3 文档存在但一致性仍不达标（CR-059）
- **判定**: 存在 P0（敏感信息未按承诺脱敏即外发）→ 按 R2 直接 FAILED。

> 结论：上轮阻断项 CR-044 与 CR-045/047/050/051/052 均已真实修复，质量可信；CR-046 只解决了「从不重置」的一半，CR-048 仍有 9 处文档漂移，CR-049 的报告数据仍未与实测对齐。本轮新发现 **P0：设计要求的 PII 遮蔽从未被调用，而同意文案告诉用户「已隐藏链接与号码」**，属数据安全与合规承诺不符；另有 7 项 P1（AI 步骤被覆盖丢失、同意跨窗口不同步、暂停不计时失效、配额语义与持久化、导出缺步骤、文档漂移、验收自证失实）。打回 developer。

## 实跑验证（本轮真实输出）

| 命令 | 结果 |
|------|------|
| `cargo test --workspace` | **343 passed / 0 failed / 2 ignored**（domain 50、intelligence 114、shell 116、store 54、src-tauri 9+2 ignored；其余 5 个目标各 0 项）。另单跑 `cargo test -p adhd-shell submit_without_cloud_consent` → 1 passed |
| `cargo check --workspace --all-targets` | exit 0（增量检查 0.25s，无 error/warning 输出） |
| `npx tsc --noEmit` | exit 0 |
| `npm run lint` | exit 0（eslint 无输出） |
| `npx vite build` | exit 0；4 入口，`dist/` 无 preview.html；gzip：capture.js 2.53KB、main 13.47KB、settings 6.78KB、共享 index chunk 96.00KB |

## 前置硬校验（Step 0）

### 0.1 越界检查：PASS（依据用户确认的白名单例外）

- `workflow-state.json.decisions[]` 中确实存在 `kind = "whitelist_exception"`、`stage = "TASK-03"`、`role = "main"`、`user_confirmed = true`、`files_exempted = ["index.html", "preview.html"]` 的条目（at 2026-11-29T20:51:23+08:00）。按本轮指令，不再以 0.1 判 FAILED。
- 本轮全部源码变更均落在对应 PT 白名单目录内：`crates/adhd-intelligence`（PT-03）、`crates/adhd-store`（PT-02）、`crates/adhd-shell`、`src-tauri`（PT-04）、`src`（PT-05）。`Cargo.lock` 与 `src-tauri/gen/**` 属生成物，沿用前轮口径不计入。
- **流程瑕疵（不阻断，但需登记）**：execution-plan 本身仍未修订（`main.html` 仍在 PT-05 白名单），例外完全依赖 decisions 条目；且该条目 stage 标为 TASK-03，严格说白名单属 TASK-02 设计产物。建议主线程在收尾时把「白名单例外 + 计划未修订」写入 workflow-summary，避免后续审计误读为漏改。
- 观察项：工作区根新增 `.codegraph/`（含 9MB `codegraph.db`，20:55），非产品代码、不在任何白名单，见 CR-067。

### 0.2 acceptance 完成度：形式 PASS，实质存疑

change-report §2 仍为 32 行 = 29 PASS / 2 PARTIAL / 1 WAIVED / 0 FAIL，表格无 FAIL → 形式 PASS。但 **PT-03 #4 的 PASS 证据失实**：报告写「并发由 `Semaphore` 限制」，仓库内 `grep -rn Semaphore` 无任何命中；实现是超并发直接返回 E014，而不是设计要求的「排队（上限 4）」。按 R6 记为 P1 CR-060（不改变「表格无 FAIL」的形式判定，但该 PASS 不可采信）。

### 0.3 API 文档产物：存在，一致性仍 P1

`03-code/api-docs.md` 1047 行；上轮 6 项中 4 项已改对（FinishOutcome、ExportPath/Result、DeleteScope、task_update 语义），本轮抽查 9 处仍有漂移，见 CR-059。PT-06 acceptance #3「字段类型与契约一致」仍未真正满足。

## 上轮问题复核表（CR-044~CR-052）

| CR | 上轮问题 | 结论 | 本轮证据 |
|----|---------|------|----------|
| CR-044 | 删除令牌前后端漂移 | **FIXED** | 后端单一源 `privacy.rs:31-33` → `settings.rs:55` 下发 `delete_confirm_token`；前端只读 store（`privacy-view.tsx:51,54,167,186`、`settings.store.ts:14,28,35,40`）；mock 常量与校验同值（`mock-transport.ts:583,1507,1557`）；`settings.rs:388-406` 用下发令牌实删成功。前端无第二份常量 |
| CR-045 | 捕获/重生成不触发 AI | **FIXED（副作用见 CR-054）** | `capture.rs:137-151`、`breakdown.rs:147-160` 均调 `spawn_enhancement`；三闸共用 `breakdown.rs:102-120`；两条测试真实可证伪（`capture.rs:371-468`，负例运行时 `available()=true`、若被调用必计数，断言为 0，已单跑通过） |
| CR-046 | 配额从不重置 | **PARTIALLY_FIXED** | 调度器 60s 循环确会调用（`scheduler.rs:245-247`）；`ProviderRuntime` 转调 `reset_if_new_day`（`ai_runtime.rs:151-154`）；trait 默认空实现存在（`:57`），`NeverRuntime` 等测试替身编译通过（343 测试全绿）。残留：24h 计时而非「当日」、内存态重启清零、`ai_usage` 从不写入 → CR-057 |
| CR-047 | 空闲 1Hz 水合 + 载荷三种形状 | **FIXED（残留第 4 种形状）** | 前端 `providers.tsx:132` 对 `hasSession===false` 直接 return；`applyTick` 数值守卫（`session.store.ts:120-145`）。后端 scheduler 空闲/活跃与 start/finish 均已统一（`scheduler.rs:66-69,122-132`；`session.rs:107-117,185-188`）；但 pause/resume 仍是裸形状 → CR-061 |
| CR-048 | 文档 6 处漂移 | **PARTIALLY_FIXED** | 4 处已对；仍余 9 处（含会话幂等自相矛盾、reason 分类、apply 事件、consent_set 事件、快照缺字段等）→ CR-059 |
| CR-049 | change-report 自检不一致 | **PARTIALLY_FIXED** | §8 已改 29 PASS（change-report:332）；§6 限制#4 已改为环境变量接线（:296-300）；但 §3.1 仍写 339/113/113，实测 343/114/116 → CR-071 |
| CR-050 | task_steps 权限残留 | **FIXED** | `src-tauri/permissions/autogenerated/` 恰 36 个 toml；全仓 `grep task_steps` 无命中，gen/schemas 亦无 `allow-task-steps` |
| CR-051 | delete_all 后主窗脏数据 | **FIXED** | `privacy.rs:86-89` 广播 `{keys:["*"],reason:"delete_all"}`；`providers.tsx:156-166` 据此刷新任务/会话/计划；mock 同步（`mock-transport.ts:1562`） |
| CR-052 | hint 只污染标题 | **FIXED** | `breakdown.rs:134` 标题不再拼 hint；`ai_runtime.rs:164-171` 传入提示词；`prompt.rs:79-81` 截断 100 字；测试 `hint_goes_into_the_prompt_not_the_title` |

## P0 严重问题（必须修复）

### [CR-053] PII 遮蔽从未执行：用户被告知「已隐藏链接与号码」，实际原文直接发给云端

- **文件**:
  - 能力存在但零调用：`crates/adhd-intelligence/src/llm/sanitize.rs:14`（`sanitize()` 定义）；全仓 `grep` 无任何生产调用点
  - 实际发送原文：`crates/adhd-shell/src/ai_runtime.rs:164-171`（`user_hint` + `breakdown_prompt(&req.title, …)`）；`crates/adhd-intelligence/src/llm/prompt.rs:65`（`任务：{title}`）、`:79-81`（`用户补充：{hint}`）
  - 回显检查形同虚设：`ai_runtime.rs:190` 以 `&[]` 作为 redacted；`validate.rs:142` 的 `echoes_pii` 因此恒为 false
  - 对外承诺：`src/lib/domain.ts:129`「需要把这段文字（**已隐藏链接与号码**）发送给境内的 AI 服务」
  - 设计要求：`02-design/tech-design.md:1277-1280`（User 输入经 PII 遮蔽；URL/邮箱/手机号/证件号替换）与 `:1475`（输入经 PII 遮蔽后的任务标题）
- **类别**: 数据安全 / 合规（同意文本与实际行为不符）
- **描述**:
  1. 云端拆解路径把任务标题与「重新生成」的补充说明原样写入 prompt 发送，URL、邮箱、手机号、身份证号不会被替换。
  2. 用户在同意弹层看到的正是「已隐藏链接与号码」——这是取得同意的关键事实；实际行为与之相反，等同以不实说明取得数据处理授权。
  3. `sanitize` 模块与 `redacted_fragments` 机制已写好并有单测，但**从未接线**；连 PII 回显后置检查也因传入空列表而失效，等于第二道防线同时缺失。
  4. 上轮及更早审查只核对了「危机不联网」「密钥不进日志」，未核对「外发前是否脱敏」，属审查盲区，本轮补齐。
- **建议修复**: `ProviderRuntime::enhance` 在组装 prompt 前调用 `sanitize::sanitize(title)` 与 `sanitize(hint)`，用遮蔽后的文本入 prompt，并把 `redacted_fragments` 传给 `validate_breakdown`；补「含手机号的标题不会以原文出现在 CompletionRequest」单测（可用 RecordingProvider 断言 system/user 均不含原号码）。若 MVP 决定不脱敏，必须同时改同意文案并让 architect 修订设计——不能保留「文案承诺、代码不做」。

## P1 一般问题（必须修复）

### [CR-054] AI 增强成功反而把步骤删到只剩 1 步：chunk 覆盖全量步骤，done 又拿不到完整 steps

- **文件**:
  - 后端 chunk 只带下一步：`crates/adhd-shell/src/ai_runtime.rs:79-90`（`stepsSoFar: [outcome.parsed.next_step]`）
  - done 只发 `ParsedTask`：`ai_runtime.rs:91-100`；而 `ParsedTask` 无 steps 字段（`crates/adhd-domain/src/breakdown.rs:35-48`）；`validate_breakdown` 校验出的 `steps` 向量被丢弃，只返回 `ParsedTask`（`validate.rs:103-113,153`）
  - 前端无条件覆盖：`src/features/breakdown/breakdown-panel.tsx:118-122`（`setSteps(draftsToSteps(task.id, payload.partial.stepsSoFar))`）
  - done 只在空列表时补：`:125-139`（`current.length > 0 ? current : …`）
- **类别**: 功能缺陷 / 数据丢失（用户编辑结果被覆盖）
- **描述**: `breakdown_begin` 先渲染 4–6 条规则步骤；AI 成功后 chunk 到达，panel 用仅含 1 条 `nextStep` 的 `stepsSoFar` **整体替换**步骤列表；随后 done 因列表非空不再写。最终用户看到并可能 `breakdown_apply` 的只有 1 步，而不是 AI 生成的 4–6 步。若用户此时已手工编辑，编辑内容也被覆盖。文档承诺「chunk 可立即渲染、done 完整结果」（api-docs:323）与实现不符。
- **建议修复**: 在 `ParsedTask`（或其事件载荷）中携带完整 `steps` 并由 done 覆盖；chunk 只做增量合并（按 seq 合并而非整体替换），或在 panel 侧对 chunk 仅在「AI 尚未给全量」时替换下一步而不裁剪已有步骤。补一条「AI 成功后面板步骤数 ≥ 规则步骤数且用户编辑不丢」的前端/契约测试。

### [CR-055] 同意状态跨窗口不传播；`consent_set` 成功却广播 `consent://required`

- **文件**:
  - 后端：`crates/adhd-shell/src/routes/settings.rs:176-184`（成功后发 `CONSENT_REQUIRED`，载荷 `{consentId, version, granted}`）
  - 文档：`api-docs.md:806` 写 `consent_set` 事件为 `settings://changed`；`:1020` 定义 `consent://required` 为「缺同意」
  - 前端：`src/app/providers.tsx:171-176` 收到 `consent://required` 即 `openConsent(payload.consentId)`；`:156-166` 只有 `settings://changed` 才 `settings.load()`
  - 判定依据：`src/features/breakdown/breakdown-panel.tsx:83-86` 用本窗口 store 的 `consents.cloud_llm.granted` 计算 `allowCloud`
- **类别**: 功能缺陷 / 事件契约
- **描述**:
  1. 在设置窗授予 `cloud_llm` 后，后端不发任何让其他窗口刷新同意状态的信号；主窗的 `consents` 仍为 `granted:false`，`breakdown_begin` 永远带 `allowCloud:false`，AI 在真实使用路径（主窗拆解）上不可用，直到重启。
  2. 反倒广播了语义相反的 `consent://required`：其他窗口（main/settings）会立即弹出同意卡——用户刚点完「同意」，又被问一次。
  3. 撤回 `cloud_llm` 走 `set()` 恰好补发 `settings://changed`，所以只有「授予」这一半是坏的，更易漏测。
- **建议修复**: `consent_set` 成功后广播 `settings://changed`（或新增 `consent://changed`）并让前端在收到后重载快照；`granted:true` 时**不得**再发 `consent://required`。同步修正 api-docs 与 mock，补「设置窗授予后主窗 store 变为 granted」的契约测试。

### [CR-056] 暂停不暂停：真实后端按墙钟累计，暂停期间照常计入并触发超时/证据分钟

- **文件**:
  - `crates/adhd-shell/src/scheduler.rs:211-218`（`elapsed_sec` 直接 `now - started_at`，注释「暂停期间不扣减由上层负责」，但无上层实现）
  - `crates/adhd-shell/src/routes/session.rs:162-166`（finish 用同一函数算 `actual_sec`）；`sessions.rs:287-300`（`minutes = actual_sec/60` 写入证据）
  - 领域模型无 `paused_at`/`paused_accum` 字段：`crates/adhd-domain/src/session.rs:127-145`；`0001_init.sql:47-64` 亦无
  - Mock 却扣除了暂停：`src/lib/mock-transport.ts:660-665`
  - 设计：`tech-design.md:469`「暂停（累计 actual_min）」；`:475` 墙钟校正
- **类别**: 功能缺陷 / 证据完整性
- **描述**: 用户暂停 30 分钟后继续，`elapsed` 仍包含这 30 分钟；悬浮条/计时器在暂停期间 remaining 归零、`overtime=true`（scheduler:111-132 不因 Paused 阻止计算），恢复后立刻进入 Overtime；最终写入证据的分钟数包含暂停时长。Mock 的扣除逻辑让浏览器演示完全正常，又是一处「mock 掩盖真机差异」。
- **建议修复**: 在 sessions 增加 `paused_at`/`paused_accum_sec`（或等价事件日志），`elapsed_sec` 扣除暂停区间；至少让 pause 时把已用量固化、resume 时重置基准。补「暂停 10 分钟后 remaining 不变、overtime 不增加、finish 的 actual 不含暂停」测试，并让 mock 与后端使用同一算法。

### [CR-057] 「当日配额」未落实：24 小时计时、仅内存、重启即清零，`ai_usage` 从未写入

- **文件**:
  - `crates/adhd-intelligence/src/llm/budget.rs:114-120`（`Instant` 满 24h 才重置）
  - `crates/adhd-shell/src/ai_runtime.rs:127-135`（`Budget` 进程内单例，`used_today` 初值 0）
  - `crates/adhd-store/src/repo/ai.rs:98-123`（`usage_add_in_tx` 定义，**全仓无调用方**）；`ai_usage` 仅出现在 `privacy.rs:47` 的删除清单
  - 文档/设计：`api-docs.md:58`（E009「当日 AI 配额用尽」）；`tech-design.md:1301`（Free 40 次/天）
- **类别**: 功能缺陷 / 契约（额度与计费）
- **描述**: 调度器循环已能调用（CR-046 的一半），但重置依据是「距上次重置满 24h」而非自然日：晚上 11 点启动的应用，额度在次日晚 11 点才恢复。更关键的是配额只存在内存：**重启应用即重新获得 40 次**，跨日恢复与重启清零都不可区分；`ai_usage` 表被设计与文档声明为配额依据，实际零写入，导出/删除之外完全无用。E009 因此在业务上不成立。
- **建议修复**: 以本地日期为 key 从 `ai_usage` 读取当日用量（或启动时载入、每次成功后 `usage_add_in_tx`），`reset_if_new_day` 改为比较 `today()`；`Budget` 支持注入时钟并补「跨日恢复」「重启后额度不复活」测试。若 MVP 有意内存化，需 architect 修订设计与文档并去掉 E009 的「当日」承诺。

### [CR-058] 数据导出缺步骤/会话/计划，UI 与文档承诺不实；200/365 天上限静默截断

- **文件**:
  - 仅导出任务与证据：`crates/adhd-shell/src/routes/export.rs:44-52`（`ExportBundle { tasks, evidence }`）、`:123-173`
  - 静默上限：`export.rs:128-131`（tasks `limit: 200`）、`:149-152`（evidence 365 天 + `list_range` 内 `LIMIT 200`）
  - UI 承诺：`src/features/settings/privacy-view.tsx:84`「内容包含任务、**步骤**与记录」、`:104`「默认只导出整理后的**步骤**」
  - 文档：`api-docs.md:828`「涉及表：全表只读」
- **类别**: 功能缺陷 / 数据可携带性（合规承诺）
- **描述**: 导出的 JSON/Markdown 没有 `steps`、`sessions`、`day_plans`、`blocker_events`；设置页却明确告诉用户包含「步骤」。数据导出是隐私页的核心承诺（也是删除前唯一的自救手段），缺步骤意味着用户导出后无法复原拆解结果。任务超过 200 条或证据超过 200 条时无提示、无分页，用户会以为导出完整。api-docs 的「全表只读」同样不实。
- **建议修复**: 在 bundle 中加入 steps（按 task 批量取，注意 N+1）、sessions 与 plan；或把 UI 文案改为如实描述并给出上限提示。文档按实际导出范围改写，并说明截断策略。

### [CR-059] api-docs 仍余 9 处与实现不符（PT-06 acceptance #3 未满足）

- **文件**: `artifacts/adhd-assistant/03-code/api-docs.md`
- **类别**: API 文档
- **描述**（本轮逐条对照，9 处）:
  1. `:374` 写 `session_start` 幂等「已有 active 返回该会话」，同节 `:399` 又写返回 E003；实现为 E003（`routes/session.rs:295` 测试、`repo/sessions.rs:132`）。文档自相矛盾且与实现相反。
  2. `:441-445` 仍按 `completed/time_up/user_stop/switch` 解释结束语义；实现 `FinishOutcomeKind` 只有 `completed/partial/stopped_here`（`routes/session.rs:29-58`），`EndReason::Switch/TimeUp` 在 finish 路径不可达。
  3. `:344` `breakdown_apply` 事件仍含 `breakdown://done`；实现只发 `task://changed`（`routes/breakdown.rs:229-236`）。
  4. `:806` `consent_set` 事件写 `settings://changed`；实现发 `consent://required`（`routes/settings.rs:177-184`，见 CR-055）。
  5. `:736-740` `SettingsSnapshot` 未列 `deleteConfirmToken`，而同文件 `:884` 又引用它；实现字段存在（`routes/settings.rs:36`、`ipc.ts:418`）。
  6. `:1013` 声称 tick 单一形状、`hasSession=false` 时其余为 0/缺省；实际 pause/resume 载荷只有 `{sessionId,state}`（`routes/session.rs:226-232`），是第 4 种形状。
  7. `:110`、`:296` 声明 `capture_submit`/`breakdown_begin` 涉及 `ai_usage`/`ai_cache`；两者均无生产读写（`usage_add_in_tx`、`cache_get/cache_put_in_tx` 零调用）。
  8. `:327` 为 `breakdown_begin` 列 E009/E010/E011；命令本身永不在返回值里产生它们（AI 在 spawn 之后，错误只走 `breakdown://failed`）。
  9. `:828` `privacy_export` 写「全表只读」，实际只读 tasks/evidence（CR-058）。
- **建议修复**: 以代码为准逐条改正；对每条命令的「涉及表」「事件」「错误码」建立与代码的对照自检（可在测试里断言命令表即可，无需运行时），避免每轮继续漂移。

### [CR-060] PT-03 acceptance #4 自证失实：无 `Semaphore`，第 3 个并发被 E014 拒绝而非排队

- **文件**:
  - `artifacts/adhd-assistant/02-design/execution-plan.md` PT-03 acceptance 第 4 项「第 3 个并发请求排队而非并行」
  - `03-code/change-report.md:61` 证据写「并发由 `Semaphore` 限制」——全仓 `grep -rn Semaphore` 无命中
  - 实现：`crates/adhd-intelligence/src/llm/budget.rs:126-143`（超过 `max_concurrent` 直接返回 E014）
  - 设计：`tech-design.md:1302`「超出发排队（上限 4），捕获路径永不排队失败」
- **类别**: Plan 完成度（R6）/ 验收可信度
- **描述**: 设计明确要求超并发排队；实现与测试（`budget.rs:196-205` 断言第 3 个必须报 E014）都把「拒绝」固化为预期，与设计相反。change-report 却引用一个不存在的 `Semaphore` 判 PASS。这不只是文档问题：捕获路径在并发 2 时直接失败（错误只走事件，用户无感，但 AI 增强丢失）。
- **建议修复**: 要么按设计实现有界等待队列（`tokio::sync::Semaphore` + 超时 4），要么由 architect 正式修订 acceptance/设计为「快速失败」并同步 api-docs 的 E014 语义；同时更正 change-report 证据。修复前该 acceptance 不得标 PASS。

## P2 建议（可选修复，不影响审查结论）

### [CR-061] `pause/resume` 的 tick 是第 4 种载荷形状，悬浮条会短暂显示 00:00

- **文件**: `crates/adhd-shell/src/routes/session.rs:226-232`；`src/lib/ipc.ts:205-218`（类型要求 remainingSec/overtimeSec/state 必填）；`src/features/bar/bar-view.tsx:26-42`
- **描述**: pause/resume 只发 `{sessionId,state}`，`hasSession` 缺省而非 false，bar 的早退条件不触发，`remainingSec: undefined` 覆盖现有值，时间显示为 00:00，直到下一个 1Hz 心跳（≤1s）恢复。主窗因 `applyTick` 守卫不会 NaN，但类型与运行时不一致。建议统一为完整形状（含 `hasSession:true` 与数值字段）。

### [CR-062] 捕获路径的 AI 事件无任何消费方

- **文件**: `crates/adhd-shell/src/routes/capture.rs:137-151`；`src/features/capture/capture-bar.tsx`（无 `breakdown://*` 订阅）
- **描述**: 捕获提交后 AI 增强会发 `chunk/done/failed`，但捕获窗不监听、主窗仅在拆解面板打开时按 requestId 过滤；事件实际无人消费。用户若不在主窗打开该任务，永远看不到增强结果。建议捕获结果卡订阅本 requestId 的 done，或明确「增强仅在拆解页可见」并让设计接受。

### [CR-063] AI 成功后 `tasks.inference` 仍为 `rule`，重启后来源标识回退

- **文件**: `crates/adhd-shell/src/routes/breakdown.rs:57-72`（begin 固定写 Rule）；`ai_runtime.rs:91-100`（done 不落库）；`src/features/next-step/next-step-view.tsx:89`（按 task.inference 显示徽标）
- **描述**: 用户应用了 AI 步骤，数据库仍记 `rule`；重启后 AiBadge 显示「简化模式」，与内容不符。建议 AI 结果 apply 时或 done 后更新 tasks.inference（需区分「AI 仅建议、用户自改」的情形）。

### [CR-064] 结果态按 Esc 回输入态不恢复捕获窗高度

- **文件**: `src/features/capture/capture-bar.tsx:183-188`（`handleEscape` 中 result → input 仅改 stage）
- **描述**: 提交后窗口被后端加到 176，Esc 回输入态未调 `setCaptureHeight(64)`，留下大片空白（危机卡关闭路径 `:227-233` 是有复位的）。建议复用同一复位。

### [CR-065] 后端空闲心跳仍每秒两次查询

- **文件**: `crates/adhd-shell/src/scheduler.rs:143-175`（`publish_bar_state` 每次都 list ready + list scheduled + count）
- **描述**: 前端空转已修（CR-047），后端 1Hz 仍固定 2–3 次只读查询，长挂场景仍有 DB 抖动。建议空闲时降频（如 5s）或缓存上次任务快照。

### [CR-066] 热键切换悬浮条为读-改-写，连按可能丢一次；早期无 state 静默

- **文件**: `src-tauri/src/platform.rs:176-199`
- **描述**: 每次按下 spawn 一个任务，`settings_now().bar_visible` 读到同一旧值后并发写入，快速连按会得到一次切换。另外 `try_state` 为 None 时直接 return、无日志；建议加单飞/串行化与 debug 日志。无死锁风险（`hotkeys` 互斥锁不跨 await 持有）。

### [CR-067] 工作区根出现 `.codegraph/` 工具缓存（9MB）

- **文件**: `.codegraph/codegraph.db`、`.codegraph/.gitignore`（20:55 生成）
- **描述**: 非产品代码、不在任何白名单、未在 change-report 申报，且仓库 `.gitignore` 未覆盖。建议移出工作区或加入忽略清单，避免打包/审计误读。

### [CR-068] `hint` 可能被上下文预算截断；与 CR-053 同源未脱敏

- **文件**: `crates/adhd-intelligence/src/llm/prompt.rs:79-86`
- **描述**: hint 排在标题/能量/最近证据之后，300 字预算不足时会被整体截掉（用户写了「别让我打电话」却没进模型）。建议将用户显式输入优先保留，或单独预算。脱敏随 CR-053 一并处理。

### [CR-069] `delete_all` 后内存配额未重置；`reset_if_new_day` 无单测

- **文件**: `crates/adhd-shell/src/routes/privacy.rs:68-90`；`budget.rs:114-120`
- **描述**: 删除全部数据清空了 `ai_usage` 行，但 `ProviderRuntime.budget.used_today` 仍保留，用户删库后额度不会恢复（反而重启才恢复）。CR-046 要求的「跨日恢复额度」测试也未补。建议 delete_all 同步重置 Budget 或接受重启语义并记录。

### [CR-070] 过期注释与类型注释不一致

- **文件**: `crates/adhd-shell/src/routes/system.rs:18`（`layer` 注释仍写 `local_lexicon / regex / semantic`，实际返回 `keyword|semantic|none`）；`src/lib/ipc.ts:508-511`（`ConsentRequiredPayload` 未含实现实际发送的 `granted`）
- **描述**: 不影响运行，但会误导下一轮审查与前端消费。建议随手清理。

### [CR-071] change-report §3.1 测试总数与实测不符（339/113/113 对 343/114/116）

- **文件**: `03-code/change-report.md:117-122`（§3.1 写 intelligence 113 / shell 113 / 合计 339）
- **描述**: CR-049 的主体（§8 的 29 PASS、§6 限制#4）已修，但同一份报告的 §3.1 仍是旧数据；本轮实测 `cargo test --workspace` 为 343 passed（intelligence 114、shell 116、src-tauri 9+2 ignored）。报告内部再次出现「自检数据 ≠ 实跑数据」，下游无法判断哪一版可信。
- **建议修复**: 以本轮日志数字统一 §3.1，crate 小计与合计直接照抄命令输出；后续每轮修复后重跑一次并整段替换，而不是只改局部章节。

## 新代码风险点专项结论（本轮指令第 8 条）

| 风险点 | 结论 | 证据 |
|--------|------|------|
| `plans.rs` 动态 IN | **安全**：占位符个数来自 `stale.len()`，值全部 `ToSql` 绑定，空集合已提前返回；无注入面；条数受写路径 `MAX_PLAN_ITEMS=30` 约束 | `plans.rs:155-180`；`tasks.rs:274-283`、`steps.rs:110-133` 同模式 |
| `platform.rs` 热键异步写设置 | **无死锁**：`hotkeys` 互斥锁只在注册/注销内短持有，不跨 await；`try_state=None` 返回（启动早期忽略，可接受）；残留读改写竞态见 CR-066 | `platform.rs:176-199`、`:203-213` |
| `prompt.rs` 新增 `hint` | **不会注入 system**：hint 仅拼进 user 上下文，trim 后截 100 字；总体 300 字预算可能截掉它（CR-068）；未脱敏（CR-053） | `prompt.rs:39-92`；`ai_runtime.rs:164-171` |
| `ai_bootstrap.rs` 密钥日志 | **安全**：三项环境变量齐全才启用；失败只 warn 错误种类；不打印 key；`ProviderConfig` Debug 打码 | `ai_bootstrap.rs:24-66`；`provider.rs:36-47,158-167` |
| `ProviderConfig` Debug | **正确**：`api_key` 恒为 `<redacted>`，有单测 | `provider.rs:36-47`、`:158` |
| 其他 SQL | 全量参数化；无 `SELECT *`；动态仅列名常量/占位符个数/表名白名单；分页 clamp 200 | `privacy.rs:63-71`；`tasks.rs:143`；`evidence.rs:97-100` |
| 前端安全 | 无 `dangerouslySetInnerHTML`/`innerHTML`/`localStorage` 业务数据；无硬编码密钥/IP/端口 | 全仓 grep 无命中 |
| 危机路径 | `capture_submit` 先预检后同意门、不落库不联网；`crisis_check` 窗口声明与 capabilities 一致（capture/settings/main 有、bar 无） | `capture.rs:44-59`；`capabilities/*.json`；`api-docs.md:75,77,899` |

## 本轮已验证通过项

- CR-044 删除令牌单一来源全链路闭合，且有「用下发令牌实删成功」的后端测试；mock 不再放水。
- CR-045 两条触发路径真实接入，三闸共用，负例测试可证伪（已单跑）。
- CR-046 调度循环确实每分钟调用 `reset_daily_budget`；trait 默认实现不影响测试替身编译。
- CR-047 主窗空闲不再 1Hz 水合/刷新；`applyTick` 有数值守卫；scheduler 空闲/活跃与 start/finish 载荷已统一。
- CR-049/050/051/052 均已真实修复（见复核表）。
- 命令表 36 条与 permissions/ipc.ts/build.rs 一致；343 项测试全绿；五项验证命令全部通过。
- AES-GCM AAD、事务回滚、单写 actor、危机零联网等上轮结论未被本轮改动破坏（抽查确认）。

## 审查边界与后续

- 本轮只读：未修改业务代码、change-report、api-docs、workflow-state；唯一写入为本报告。
- 下轮修复顺序建议：**CR-053（P0，脱敏接线）→ CR-054/055/056（用户可感知功能）→ CR-057/058/060（额度、导出、验收）→ CR-059（文档）→ P2**。
- 重新提交时重点复验：RecordingProvider 断言外发文本已脱敏；设置窗授予后主窗 `consents` 即时可用；暂停 10 分钟后 remaining/overtime/actual 不变；AI 成功后面板步骤不减少；导出含 steps；`ai_usage` 有写入且重启后当日用量不归零。
- 结论：**FAILED**，打回 developer。

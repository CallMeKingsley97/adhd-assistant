---
task_id: adhd-assistant
stage: TASK-03
author: 开发工程师
date: 2026-11-29
run_mode: auto
---

# Tauri Command 契约文档（本地 IPC API）

> **本文档是前端与 Rust 内核之间唯一的接口事实来源。**
> 事实来源：`02-design/tech-design.md` §3.2（窗口与事件）、§3.3.1（错误码）、§3.3.4（命令表）、§3.4（DDL）。
> 类型定义以 `crates/adhd-domain` 为准。
>
> **与计划的偏差（已记录）**：技术方案 §3.3.4 原定由 `tauri-specta` 自动生成
> `src/lib/ipc.ts`；实际实现为**手写**，并用 `src-tauri/src/commands.rs` 的
> `ipc_ts_command_list_matches_handlers` 测试锁死前后端命令表（命令名逐字比对），
> 任何一侧改漏都会让 `cargo test` 失败。未使用的 `tauri-specta`/`specta` 依赖已移除。
> **修改本文件时必须同步**：`crates/adhd-domain` 的 serde 形态、`src/lib/ipc.ts`、`build.rs` 的 `APP_COMMANDS`、对应 capability 文件。

## 0. 通用约定

| 项 | 约定 |
|----|------|
| 传输 | Tauri IPC（进程内，非 HTTP）。无端口、无网络、无鉴权头 |
| 调用方式 | `invoke<T>(command, args)`，args 为 camelCase |
| 命令命名 | `snake_case`，按 10 个命名空间分组 |
| 返回 | 统一 `Result<T, AppError>`；`Err` 一定是 `AppError` 结构 |
| 序列化 | 全部 `#[serde(rename_all = "camelCase")]`；`Option` 为 `None` 时不出现该字段 |
| 时间 | `Timestamp` = RFC3339 UTC 字符串（毫秒精度）；`Date` = `YYYY-MM-DD`（本地日历日） |
| ID | `TaskId`/`SessionId`/`PlanId`/`StepId`/`EvidenceId`/`BlockerEventId`，UUIDv7 字符串 |
| 并发 | 均为 `async`；写操作经单写 actor 串行化，UI 线程不阻塞 |
| 事件 | 写命令在事务内完成「业务写 + 事件广播」；广播失败不影响写成功 |

### 0.1 统一错误结构

```ts
interface AppError {
  code: "E001" | ... | "E015";
  messageKey: string;   // 本地化 key，UI 只按此取文案，禁止解析 detail
  retryable: boolean;   // UI 是否可展示「再试一次」
  detail?: string;      // 仅供日志与诊断，不直接展示给用户
  consentId?: ConsentId; // 仅 E010：缺的是哪一项同意
  version?: string;      // 仅 E010：当前同意文案版本
}
```

| 码 | 含义 | 可重试 | UI 处置 |
|----|------|--------|---------|
| E001 | 参数校验失败 | 否 | 内联提示 |
| E002 | 资源不存在 | 否 | 刷新列表 |
| E003 | 状态冲突（已有 Active 会话） | 是（用户选择后） | 弹「继续 / 开始新的」二选一 |
| E004 | 存储失败（磁盘满 / 损坏） | 是 | 提示 + 引导导出备份 |
| E005 | 加解密失败 | 否 | 引导重新授权钥匙串 |
| E006 | 网络不可达 | 是 | 静默降级规则模式 |
| E007 | AI 超时 | 是 | 先用规则结果 + 「重新整理」 |
| E008 | AI 输出不符合 Schema | 是（自动重试 1 次） | 规则兜底 |
| E009 | 当日 AI 配额用尽 | 否 | 简化模式提示（**不催促付费**） |
| E010 | 缺少必要同意 | 否 | 唤起同意流程 |
| E011 | 危机内容拦截 | 否 | 显示转介卡片，**不重试、不联网** |
| E012 | 热键冲突 | 否 | 设置页改键 |
| E013 | 系统权限缺失 | 是 | 引导系统设置 |
| E014 | Provider 限流 | 是（指数退避 ≤2 次） | 规则兜底 |
| E015 | 内部错误 | 是 | 上报 crashlog |

### 0.2 窗口授权矩阵

授权由 Tauri ACL 在 IPC 层执行：`src-tauri/build.rs` 用 `AppManifest::commands`
声明应用命令，`src-tauri/capabilities/*.json` 按窗口最小授权。未授权的调用在
进入命令体之前就被拒绝。

| 窗口 | label | 尺寸 | 允许的命令 |
|------|-------|------|-----------|
| 主窗口 | `main` | 900×700（min 720×560） | 业务命令全集 |
| 捕获窗 | `capture` | 560×64 透明无边框（结果卡 176 / 危机卡 340） | `capture_submit`、`capture_draft_get/save`、`crisis_check`、`breakdown_begin/apply/cancel`、`session_start`、`settings_get`（只读外观）、`consent_set`、`window_show` |
| 悬浮条 | `bar` | 320×44（展开 360×72） | `session_pause/resume/finish/extend/active`、`blocker_options/apply`、`bar_toggle`、`window_show`、`settings_get` |
| 设置窗 | `settings` | 720×640（min 640×560） | `settings_get/set`、`consent_set`、`privacy_export/delete_all`、`telemetry_event`、`crisis_check`、`bar_toggle`、`window_show` |

> 捕获窗可以跨窗口 `window_show("main" | "capture" | "settings")`：窗口切换由 Rust 侧
> 校验，前端只表达意图。
> `bar://state` 事件携带 `sessionId`，悬浮条无需 `task_*` 命令即可控制当前会话。

### 0.3 前置门禁链

每条命令的执行顺序**固定**：

```text
crisis 预检（接触用户原文时） → consent_gate（需要时） → 参数校验 → 落库 → 广播事件
```

- `crisis` 预检：**先于同意门**。命中返回 `E011` 并广播 `crisis://triggered`，
  **绝不发起网络请求**。处在危险里的人必须先看到热线，而不是先读一屏同意说明；
  该检查是纯本地规则，不落库、不联网、不接触敏感数据，因此不需要
  「敏感健康线索」同意。
- `consent_gate`：缺同意返回 `E010`，不落库。只拦「落库」，不拦求助。
- 危机拦截的 `matched` 只保留命中的词形，**不携带原文**。

---

## 1. capture 命名空间（3 条）

### 1.1 `capture_submit`

提交一次捕获。**先落库，规则结果立即返回，AI 增强异步回填。**

| 项 | 值 |
|----|----|
| 窗口 | `capture`、`main` |
| 幂等 | 否（每次创建新任务） |
| 涉及表 | `tasks`、`steps`；AI 闸门全开时另写 `ai_usage`（每次放行一行） |
| 事件 | `breakdown://chunk` → `breakdown://done` \| `breakdown://failed` |

**请求**

```ts
interface CaptureRequest {
  text: string;        // 2..=500 字，超长返回 E001
  source: "hotkey" | "voice" | "manual" | "import";
  locale: string;      // 如 "zh-CN"，长度 ≤16
}
```

**响应**

```ts
interface CaptureResult {
  taskId: string;
  parsed: ParsedTask;
  mode: "ai" | "rule" | "cached";
  latencyMs: number;
}
```

**行为约束**

1. 事务内 `INSERT tasks(status='captured')` → 返回 `parsed`（规则，<50ms）。
2. `mode` 恒为 `"rule"`（首次提交不等待 AI）。
3. AI 增强异步进行；若用户已编辑标题/步骤，**不得覆盖**。
4. 危机命中：返回 `E011`，**不落库**（避免危机原文持久化）。

**错误**：`E001`（文本长度）、`E011`（危机）、`E004`（存储）、`E010`（缺 sensitive_health 同意）

### 1.2 `capture_draft_get`

| 项 | 值 |
|----|----|
| 窗口 | `capture`、`main` |
| 幂等 | 是 |
| 涉及表 | `settings`（key = `draft.capture`） |

**请求**：无
**响应**：`Draft | null`

```ts
interface Draft { text: string; updatedAt: string; }
```

**行为**：读取崩溃恢复草稿；无草稿返回 `null`（不是错误）。

### 1.3 `capture_draft_save`

| 项 | 值 |
|----|----|
| 窗口 | `capture`、`main` |
| 幂等 | 是（同内容重复保存无副作用） |
| 涉及表 | `settings`（`value_enc`，加密） |

**请求**：`{ draft: Draft }`
**响应**：`null`

**行为**：Esc 保草稿时调用。草稿以密文落盘，最长 500 字；**超过 500 字返回 `E001`**
（不静默截断——用户以为存了全文、恢复时少了半段，比直接告知更糟）。

**错误**：`E001`、`E004`、`E005`

---

## 2. task 命名空间（5 条）

### 2.1 `task_list`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 是 |
| 涉及表 | `tasks` |

**请求**

```ts
interface TaskFilter {
  status?: "captured" | "ready" | "scheduled" | "active" | "done" | "archived";
  date?: string;      // YYYY-MM-DD
  limit?: number;     // 1..=200，默认 50，超出被 clamp 而非报错
  cursor?: string;    // "{created_at}|{task_id}"，来自上一页最后一条
}
```

**响应**：`TaskWithSteps[]`（按 `created_at DESC`，最多 200 条）

```ts
interface TaskWithSteps extends Task {
  steps: Step[];                    // 按 seq 升序；无步骤时为空数组
}

interface Task {
  id: string;
  title: string;                    // 1..=200 字
  status: TaskStatus;
  source: "hotkey" | "voice" | "manual" | "import";
  locale: string;
  granularity?: "L1" | "L2" | "L3";
  estMin?: number;                  // 1..=480
  inference?: "ai" | "rule" | "cached";
  createdAt: string;
  updatedAt: string;
  archivedAt?: string;
}
```

> 线上形状是任务字段平铺 + `steps` 键（Rust 侧 `#[serde(flatten)]`）。
> 步骤一次性批量取回（单条 `IN (...)` 查询），不做逐任务查询。

**错误**：`E001`（cursor 格式非法）

### 2.2 `task_get`

**请求**：`{ id: string }`
**响应**：`TaskWithSteps`（任务字段平铺 + `steps: Step[]`）

**错误**：`E002`（不存在）

### 2.3 `task_update`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 否 |
| 涉及表 | `tasks`、`steps` |
| 事件 | `task://changed` |

**请求**

```ts
interface TaskPatch {
  title?: string;    // 1..=200 字
  estMin?: number;   // 1..=480
  status?: TaskStatus;   // 必须满足状态机，否则 E003
}
```

**响应**：`Task`

**行为**：`status` 变更走 `TaskStatus::can_transition_to`；非法迁移返回 `E003`。
`title` 变更**只更新任务行**，不会改写已有步骤的文案（步骤是用户确认过的产物，
自动改写会让「拆解结果」和用户看到的东西对不上）。

**错误**：`E001`、`E002`、`E003`

### 2.4 `task_archive`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 是 |
| 事件 | `task://changed` |

**请求**：`{ id: string }`
**响应**：`null`

**行为**：`status → archived`，写 `archived_at`。已归档时重复调用直接成功。

**错误**：`E002`

### 2.5 `task_delete`

**请求**：`{ id: string }`
**响应**：`null`

**行为**：物理删除，`steps`/`sessions` 级联（`ON DELETE CASCADE`）。
**注意**：`evidence` 的 `task_id` 是 `ON DELETE SET NULL`——**证据不会被删**，这是产品硬约束。

**错误**：`E002`

---

## 3. breakdown 命名空间（4 条）

### 3.1 `breakdown_begin`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 否 |
| 涉及表 | `tasks`；AI 闸门全开时另写 `ai_usage`（不做 `ai_cache` 读写） |
| 事件 | `breakdown://chunk`、`breakdown://done`、`breakdown://failed`（仅 AI 路径） |

**请求**

```ts
interface BreakdownOpts { allowCloud: boolean; }
// (taskId: string, granularity: "L1"|"L2"|"L3", opts: BreakdownOpts)
```

**响应**：`BreakdownStart`

```ts
interface BreakdownStart {
  requestId: string;
  taskId: string;
  parsed: ParsedTask;       // 规则结果（随返回值同步到达）
  steps: DraftStep[];       // 规则产出的全部步骤，前端可直接展示并 apply
  mode: "rule";             // 恒为 rule；AI 结果走事件
}
```

**行为**

1. **立即返回** `BreakdownStart`，同步产出规则结果（不等待 AI）；`steps` 随返回值到达，前端不必等事件。
2. 若 `allowCloud = false`、`cloudLlmEnabled = false` 或未授权 `cloud_llm` → 只返回规则结果，不发任何 AI 事件。
3. AI 增强在 `BudgetPolicy` 约束下进行：连接超时 1.5s、首 token 超时 3s、总超时 8s（L3 为 12s）；失败重试 1 次（temperature 降 0.2），两次都失败即回退规则。
4. **发送前 PII 最小化**：任务标题与 `hint` 先经 `sanitize()` 替换 URL/邮箱/手机号/证件号，再进 prompt；
   同意文案承诺的「已隐藏链接与号码」由此兑现。
5. 所有 AI 输出必须通过 `validate::validate_breakdown`（JSON → Schema → 语义 → 医疗过滤 → PII 回显）；
   回显检查用的是第 4 步产出的遮蔽片段列表，而不是空列表。
6. 成功时先发 `breakdown://chunk`（含校验后的**全量步骤**），再发 `breakdown://done`（同样含全量 `steps`）。
   `ParsedTask` 本身只有 `nextStep`，只发它会把 4–12 步缩成 1 步。
6. 任一环节失败 → `breakdown://failed { code, fallback: true }`，UI 保持规则结果。
7. `tone` 取自用户设置（`ToneStyle`），不由调用方指定。

**错误**：`E002`（任务不存在）、`E004`（存储）——返回值里**不会**出现 E009/E010/E011；
AI 侧的 E006/E007/E008/E009/E014 只经 `breakdown://failed` 通知，规则结果始终可用。

### 3.2 `breakdown_regenerate`

**请求**：`{ taskId: string, hint?: string }`（hint ≤100 字）
**响应**：`BreakdownStart`

**行为**：带用户提示重新拆解；`hint` 会进 prompt（同样先经 `sanitize()`），不会拼进标题；
返回同 `BreakdownStart`（`mode` 恒为 `rule`，AI 结果走事件）。
**错误**：`E002`、`E004`（AI 错误只走 `breakdown://failed`）

### 3.3 `breakdown_apply`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 否 |
| 涉及表 | `steps`、`tasks` |
| 事件 | `task://changed`（不发 `breakdown://done`） |

**请求**：`{ taskId: string, steps: Step[] }`（1..=12 步，超限 `E001`）
**响应**：`Task`

**行为**：全量替换该任务的步骤（事务内先删后插）。

- `task.status = captured` → 推进到 `ready`（有了步骤就可开始）；
- 已处于 `scheduled` / `active` 的任务**保持原状态**，重新拆解不得把它踢回 `ready`
  （那会让悬浮条的「今天还剩几件」凭空变化）；
- `task://changed` 广播的 `status` 与库内最终状态一致。
**错误**：`E001`、`E002`、`E003`

### 3.4 `breakdown_cancel`

**请求**：`{ requestId: string }`
**响应**：`null`

**行为**：取消 in-flight 请求；已完成的取消为空操作（幂等）。
**错误**：无（未知 `requestId` 也返回成功）

---

## 4. session 命名空间（6 条）

### 4.1 `session_start`

| 项 | 值 |
|----|----|
| 窗口 | `main`、`bar` |
| 幂等 | **否**（已有非 finished 会话时返回 `E003`，不返回旧会话） |
| 涉及表 | `sessions`、`tasks` |
| 事件 | `session://tick`（1Hz 起）、`task://changed` |

**请求**：`{ taskId: string, stepIndex: number, plannedMin: number }`（plannedMin 1..=360）

**响应**：`Session`

```ts
interface Session {
  id: string;
  taskId: string;
  stepId?: string;
  plannedSec: number;      // 60..=21600
  startedAt: string;
  endedAt?: string;
  actualSec: number;
  state: "starting" | "running" | "paused" | "overtime" | "finished";
  endedReason?: "completed" | "user_stop" | "switch" | "time_up";
  continueOf?: string;
  createdAt: string;
  updatedAt: string;
}
```

**行为**

- 已有 `state ∉ finished` 的会话 → 返回 `E003`，`detail` 中含现有 `sessionId`，UI 弹二选一。
- 新建时 `state = starting`，3 秒内可取消（`session_finish` 且 `outcome.reason = "user_stop"`）。
- 任务状态同步 `→ active`。

**错误**：`E001`、`E002`、`E003`

### 4.2 `session_pause` / 4.3 `session_resume`

| 项 | 值 |
|----|----|
| 窗口 | `main`、`bar` |
| 幂等 | 是（同态事件视为幂等成功） |

**请求**：`{ id: string }`
**响应**：`Session`
**事件**：`session://tick`（完整心跳载荷，与调度器同形状）

**时长语义**：`actualSec` 只累计真正在跑的区间。暂停时把已用量固化；
继续时把当前段的起点重置为恢复时刻，之后 `remainingSec` 从冻结值继续。
暂停期间剩余时间不变，也不会被判成超时。

**错误**：`E002`、`E003`（已 finished 时收到 Pause/Resume）

### 4.4 `session_finish`

| 项 | 值 |
|----|----|
| 窗口 | `main`、`bar` |
| 幂等 | 是（重复 Finish 成功） |
| 涉及表 | `sessions`、`evidence`、`tasks` |
| 事件 | `task://changed`、`session://tick`（hasSession=false）、`bar://state` |

**请求**

```ts
interface FinishOutcome {
  kind: "completed" | "partial" | "stopped_here";
  note?: string | null;   // 可选备注，加密存储
}
```

**响应**：`Session`

**行为（关键）**

1. `evidence` 写入与 `tasks.updated_at` 更新**在同一事务**。
2. **所有结束结果都计入正向证据**，映射按 `FinishOutcome.kind`：
   - `completed` → `EvidenceKind::SessionCompleted`
   - `partial` → `EvidenceKind::PartialProgress`（落库 `EndReason::UserStop`）
   - `stopped_here` → `EvidenceKind::StoppedHere`（落库 `EndReason::UserStop`）
   `EndReason::Switch` / `TimeUp` 由调度器/领域内部使用，`session_finish` 不会产生。
   实际分钟数只含真正在跑的区间，暂停时长不计入。
3. 会话不足 60 秒仍写证据——**不存在「失败会话」这个概念**。
4. `session://tick` 停止派发。

**错误**：`E002`、`E004`

### 4.5 `session_extend`

| 项 | 值 |
|----|----|
| 窗口 | `main`、`bar` |
| 幂等 | 否 |

**请求**：`{ id: string, addMin: number }`（**只接受 5 或 10**，其他值 `E001`）
**响应**：`Session`

**行为**：超时态三选一中的「再 5 分钟 / 再 10 分钟」；累加到 `plannedSec`（上限 21600s）。

**错误**：`E001`、`E002`、`E003`

### 4.6 `session_active`

**请求**：无
**响应**：`Session | null`

**行为**：返回当前未结束的会话；无则 `null`。用于启动恢复与 bar 初始化。

---

## 5. blocker 命名空间（2 条）

### 5.1 `blocker_options`

| 项 | 值 |
|----|----|
| 窗口 | `main`、`bar` |
| 幂等 | 是 |
| 涉及表 | `tasks`、`blocker_events`（只读） |

**请求**：`{ taskId: string }`
**响应**：`BlockerOption[]`（**恒为 4 条，顺序固定**）

```ts
interface BlockerOption {
  blocker: "too_big" | "too_vague" | "too_afraid" | "no_energy";
  label: string;       // 「它太大了」
  hint: string;        // 「它看着像个无底洞」
  suggested: number;   // 0.0..=1.0，规则推荐强度
}
```

**行为**：**没有第五个「其他」选项**。`suggested > 0` 的项前端可高亮，但不得预选（用户必须先做选择）。

**错误**：`E002`

### 5.2 `blocker_apply`

| 项 | 值 |
|----|----|
| 窗口 | `main`、`bar` |
| 幂等 | 否 |
| 涉及表 | `blocker_events`、`evidence` |
| 事件 | `task://changed` |

**请求**：`{ taskId: string, blocker: BlockerType, choice?: string }`
**响应**：`Intervention`

```ts
interface Intervention {
  blocker: BlockerType;
  action: string;                    // ≤20 字，主按钮文案
  rationale: string;                 // ≤40 字
  estMin: number;                    // 1|2|5|10|15|25|45|60（规则决定，AI 不可改）
  sessionTemplate?: number;          // 秒，如 120
  alternatives: { action: string; estMin: number }[];
  inference: "ai" | "rule" | "cached";
}
```

**行为（关键）**

1. 解药 **100% 由规则生成**；AI 只能改写 `action` / `rationale` 的措辞。
2. `estMin`、`sessionTemplate`、`alternatives`、`blocker` **一律以规则为准**，AI 输出中的对应字段被忽略。
3. 措辞校验：含「棒/厉害/加油/一定/必须/你应该」或医疗表述 → 整条拒绝，回退规则版本。
4. `choice` 为用户在「最多 3 轮」中选择的备选动作；为空时用主推动作。
5. 第 3 轮后返回休息路径建议（`blocker = no_energy` 的温和版本），不循环。

**错误**：`E001`、`E002`、`E009`、`E011`

---

## 6. plan 命名空间（4 条）

### 6.1 `plan_get`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 是 |
| 涉及表 | `day_plans`、`plan_items` |

**请求**：`{ date: string }`（YYYY-MM-DD）
**响应**：`DayPlan`

```ts
interface DayPlan {
  id: string;
  date: string;
  energy: "e1" | "e2" | "e3" | "e4" | "e5";
  capacityMin: number;
  items: PlanItem[];
  doneCount: number;
  createdAt: string;
  updatedAt: string;
}

interface PlanItem {
  taskId: string;
  bucket: "must" | "want" | "tiny";
  plannedMin: number;
  movedFrom?: string;
  done: boolean;
}
```

**行为**：当日无计划时**不报错**，返回 `E002` 由前端切换为「先选能量」空态。或前端用 `plan_set_energy` 创建。

**错误**：`E001`、`E002`

### 6.2 `plan_set_energy`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 否 |
| 涉及表 | `day_plans` |
| 事件 | `plan://changed` |

**请求**：`{ date: string, level: EnergyLevel }`
**响应**：`DayPlan`

**容量表（规则，不可改）**

| 档 | 容量 | 建议任务数 |
|----|------|-----------|
| e1 | 45 min | 1 |
| e2 | 90 min | 2 |
| e3 | 150 min | 3 |
| e4 | 210 min | 4 |
| e5 | 270 min | 5 |

**错误**：`E001`

### 6.3 `plan_set_items`

**请求**：`{ date: string, items: PlanItemInput[] }`（≤30 条）

```ts
interface PlanItemInput { taskId: string; bucket: "must"|"want"|"tiny"; plannedMin: number; }
```

**响应**：`DayPlan`
**行为**：全量替换当日条目。超出容量 **20% 仅提示不阻断**（`DayPlan` 无 `overCapacity` 字段，前端自行按 `capacityMin` 计算）。任务状态同步 `→ scheduled`。
**错误**：`E001`、`E002`、`E004`

### 6.4 `plan_replan`

**请求**：`{ date: string, newEnergy: EnergyLevel }`
**响应**：`PlanSuggestion`

```ts
interface PlanSuggestion {
  date: string;
  energy: EnergyLevel;
  capacityMin: number;
  totalMin: number;
  overCapacity: boolean;
  suggestions: string[];     // 人类可读建议，≤3 条
  deferTaskId?: string;      // 建议延后的任务
}
```

**行为**：中途能量再评；只给建议，**不自动改动计划**。
**错误**：`E001`、`E002`

---

## 7. ledger 命名空间（3 条）

### 7.1 `evidence_list`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 是 |
| 涉及表 | `evidence` |

**请求**：`{ range: { from: string, to: string } }`（YYYY-MM-DD，跨度 ≤366 天）
**响应**：`EvidenceEvent[]`（按 `occurredAt DESC`，游标分页，单页 ≤200）

```ts
interface EvidenceEvent {
  id: string;
  kind: "session_completed" | "partial_progress" | "stopped_here" | "captured_thought" | "self_care_action";
  taskId?: string;
  minutes?: number;
  note?: string;      // 已解密；解密失败时省略该字段
  at: string;
}
```

**重要**：**不存在** `failed` / `missed` / `streak` 相关字段或事件类型。

**错误**：`E001`

### 7.2 `review_day`

**请求**：`{ date: string }`
**响应**：`DayReview`

```ts
interface DayReview {
  date: string;
  evidence: EvidenceEvent[];
  kindCount: number;
  smallest?: EvidenceEvent;
  promptNext?: string;
  totalMinutes: number;
  lowEnergy: boolean;
}
```

**行为**

- 当日无记录：`kindCount = 0`，前端渲染固定文案「今天没有记录。休息也是可以的一天。」
- `lowEnergy = true` 时前端渲染「今天已经够了。」
- **永不返回完成率、streak、未完成计数**。

### 7.3 `compassion_get`

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 幂等 | 否（AI 可生成不同措辞） |
| 涉及表 | `ai_usage` |

**请求**：`CompassionCtx`

```ts
interface CompassionCtx {
  evidence?: EvidenceEvent;
  taskTitle?: string;
  tone: "gentle" | "neutral" | "direct";
}
```

**响应**：`CompassionUtterance`

```ts
interface CompassionUtterance {
  structureTags: ("fact" | "common_humanity" | "not_worse" | "optional_next_step" | "third_person")[];
  text: string;                      // 4..=120 字
  mode: "ai" | "rule" | "cached";
}
```

**行为（关键）**

1. `structureTags` **至少 3 条**，否则拒绝（规则版本也遵守）。
2. 含「棒/厉害/加油/一定/必须/你应该」→ 拒绝，回退规则版本。
3. UI 必须渲染 `AiBadge`（`mode = "ai"`）或「简化模式」标识（`mode = "rule"`），**标记不可关闭**。
4. 设计依据：空洞的积极自我陈述对低自尊人群适得其反（研究 R11）。

**错误**：`E009`、`E011`

---

## 8. settings 命名空间（2 条）

### 8.1 `settings_get`

| 项 | 值 |
|----|----|
| 窗口 | `settings`、`main`、`capture`（只读外观）、`bar`（只读外观） |
| 幂等 | 是 |
| 涉及表 | `settings`、`consents` |

**请求**：无
**响应**：`SettingsSnapshot`（设置字段平铺 + `consents` + `consentVersion`）

```ts
interface SettingsSnapshot extends AppSettings {
  consents: Record<ConsentId, ConsentState>;  // 四类同意恒在，未授予时 granted=false
  /** 当前同意文案版本，由后端下发 */
  consentVersion: string;
  /** `privacy_delete_all` 的二次确认令牌，由后端下发（防误触，不是秘密） */
  deleteConfirmToken: string;
}

interface ConsentState {
  consentId: ConsentId;
  version: string;
  granted: boolean;
  grantedAt?: string;
}
```

> 一次调用即返回授权表：否则设置窗隐私页只能显示「尚未请求」，
> 重启后会重复询问用户。
>
> `consentVersion` **必须**用它去调 `consent_set`。前端不要自己写一份常量——
> 两边各写一份迟早漂移，而 `consent_set` 会校验版本，漂移的后果是同意永远
> 存不进去、捕获主链路被 `E010` 永久卡死。

```ts
interface AppSettings {
  tone: "gentle" | "neutral" | "direct";
  notificationsEnabled: boolean;      // 默认 false
  dayCloseTime: string;               // "HH:MM"，默认 "21:00"
  breakReminderEnabled: boolean;      // 默认 false
  hotkeyCapture: string;              // 默认 "Alt+Shift+Space"
  hotkeyBarToggle: string;            // 默认 "CmdOrCtrl+Shift+B"
  asrMode: "local" | "cloud";         // 默认 local
  cloudLlmEnabled: boolean;           // 默认 true；真正闸门是 CloudLlm 同意（默认未授予）
  telemetryEnabled: boolean;          // 默认 false
  reduceMotion: "auto" | "reduce" | "full";
  highContrast: boolean;
  colorVisionFriendly: boolean;
  fontScale: number;                  // 0.9..=1.3，默认 1.0
  theme: "auto" | "light" | "dark";
  barVisible: boolean;                // 默认 true
  hideBarOnFullscreen: boolean;       // 默认 true；退出全屏后自动恢复
  ageGate: "unknown" | "adult" | "blocked_minor";
  locale: string;
}
```

### 8.2 `settings_set`

| 项 | 值 |
|----|----|
| 窗口 | `settings`、`main` |
| 幂等 | 否 |
| 事件 | `settings://changed` |

**请求**：`{ patch: SettingsPatch }`（字段同上，全部可选）
**响应**：`AppSettings`（完整更新后状态）

**校验**：`dayCloseTime` 必须 `HH:MM` 且 `h<24, m<60`，否则 `E001`。`fontScale` 必须 `0.9..=1.3`。`hotkeyCapture` 注册失败返回 `E012`。

**错误**：`E001`、`E004`、`E012`

---

## 9. privacy 命名空间（3 条）

### 9.1 `consent_set`

| 项 | 值 |
|----|----|
| 窗口 | `settings`、`main` |
| 幂等 | 是 |
| 涉及表 | `consents` |
| 事件 | `settings://changed` |

**请求**：`{ consentId: "sensitive_health"|"cloud_llm"|"cloud_asr"|"telemetry", version: string, granted: boolean }`
**响应**：`ConsentState`

```ts
interface ConsentState {
  consentId: ConsentId;
  version: string;
  granted: boolean;
  grantedAt?: string;
}
```

**行为**：撤回同意写 `revoked_at` 而非删除记录（合规审计需要）。`copyVersion` 记录用户当时看到的文案版本。
写入成功后广播 `settings://changed { keys: ["consents"] }`，各窗口重载快照才能拿到新状态；
**不会**广播 `consent://required`——那是「缺同意」的触发信号，刚同意完又弹一次是反向反馈。

**错误**：`E001`、`E004`

### 9.2 `privacy_export`

| 项 | 值 |
|----|----|
| 窗口 | `settings` |
| 幂等 | 否 |
| 涉及表 | `tasks`、`steps`、`sessions`、`day_plans`、`plan_items`、`evidence`（只读） |

**请求**

```ts
type ExportFormat = "json" | "markdown";
interface ExportPath {
  format: ExportFormat;
  dest?: string | null;   // 目标目录；缺省用系统「下载」目录
}
// (dest: ExportPath, includeSensitive: boolean)
```

**响应**：`ExportResult`

```ts
interface ExportResult {
  path: string;
  bytes: number;
  includesSensitive: boolean;
}
```

**行为**

- 由 Rust 侧直接写文件（`std::fs`），前端不需要 dialog/fs 插件权限，因此**没有**「保存对话框选择的白名单路径」这一步。
- `dest` 缺省为系统下载目录；传入时必须是可创建的目录，否则 `E004`。
- 导出内容包含 `tasks`（任务）、`steps`（拆解步骤）、`sessions`（专注记录）、
  `plans`（每日计划）与 `evidence`（证据账本）——与隐私页文案一致；
  任务与证据**不设 200 条上限**，不会静默截断。
- `includeSensitive = false` 时敏感字段（`raw_input`/`note`/步骤 `hint`）导出为 `null` 而非密文。
- `includeSensitive` 参数**不记录到任何日志**。

**错误**：`E004`（磁盘/目录不可写）、`E005`

### 9.3 `privacy_delete_all`

| 项 | 值 |
|----|----|
| 窗口 | `settings` |
| 幂等 | 是 |
| 涉及表 | 全表 |

**请求**

```ts
type DeleteScope = "all";              // M2 只有 All
interface DeleteConfirm {
  token: string;                       // 固定确认令牌，由 settings_get 下发
  scope: DeleteScope;
}
```

**响应**：`null`

**行为**

- `token` 必须等于 `settings_get` 下发的 `deleteConfirmToken`（当前为 `"DELETE-ALL-DATA"`），否则 `E001`。
  它不是秘密，作用是防误触。**前端必须用下发的值**——两边各写一份常量，
  不一致就意味着「删除全部数据」永远失败（曾经就是 `"DELETE-ALL"` vs `"DELETE-ALL-DATA"`）。
- 清空全部业务表 + `VACUUM` + `PRAGMA secure_delete`，删除后设置恢复默认值。
- 这是唯一允许全表 DELETE 的命令。
- `scope = "sensitive_only"` **不支持**（M2 未实现），传其它值会因反序列化失败返回 `E001`。

**错误**：`E001`、`E004`

---

## 10. system 命名空间（4 条）

### 10.1 `crisis_check`

| 项 | 值 |
|----|----|
| 窗口 | capture、settings、main（**不含 bar**） |
| 幂等 | 是 |
| 涉及表 | `crisis_events`（仅命中时写一行元数据：`layer` + `action`，**不存原文**） |

**请求**：`{ text: string }`
**响应**：`CrisisCheckResult`

```ts
interface CrisisCheckResult {
  verdict: "none" | "refer";   // 只区分「要不要给转介卡」，不给模型置信度
  layer: "keyword" | "semantic" | "none";  // 命中层级，便于日志与调参
  referral?: string;           // 命中时的转介文案；未命中不出现该字段
}
```

**行为**

- **纯本地同步，p95 <5ms，绝不联网。**
- 命中 `crisis` → 写一行 `crisis_events` 元数据（`layer=keyword|semantic`，`action=referral_shown`）→ 广播 `crisis://triggered { route: "referral" }`（**载荷不含原文**）。
- `verdict` 只有两档：`none` / `refer`。**「强情绪」不单独成档**——没有可靠证据的强情绪应该给温和资源，而不是判定为「关注」；这与 `CrisisVerdict` 的内部三档（`None`/`Concern`/`Crisis`）不同，对外不暴露 `concern`。
- 三层识别：①本地词表（简体/繁体/谐音/空格规避，200+ 词条）②正则（插入式规避）③语义（可选，需 `cloud_llm` 同意）。

**错误**：无（空文本按 `verdict: "none"` 正常返回，不报错——捕获过程中的半句话不该弹错误）

### 10.2 `bar_toggle`

| 项 | 值 |
|----|----|
| 窗口 | `bar`、`settings` |
| 幂等 | 是 |
| 涉及表 | `settings`（`bar.visible`） |

**请求**：`{ visible: boolean }`
**响应**：`boolean`（实际生效的可见状态）

**错误**：`E004`

### 10.3 `window_show`

| 项 | 值 |
|----|----|
| 窗口 | 全部（capture / bar / settings / main 均可调用） |
| 幂等 | 是 |

**请求**：`{ label: "main" | "capture" | "bar" | "settings", handoff?: WindowHandoff | null }`
**响应**：`null`

```ts
type WindowHandoff = { kind: "breakdown"; taskId: string };
```

**行为**

- `settings` 单例：已存在则聚焦复用。
- `capture` 定位到光标所在屏，且**不抢占前台焦点**（nonactivating panel）。
- `handoff.kind = "breakdown"`：显示窗口后广播 `breakdown://requested { taskId }`，
  主窗据此为**这一条**任务打开拆解面板。捕获窗点「改一下」走这条路径——
  `window_show` 本身带不了参数；没有 `handoff` 时主窗只能猜「第一个 ready 的任务」。
- 不带 `handoff` 时行为与以前完全一致（不广播任何事件）。
- 非法 label → `E001`。

**错误**：`E001`

### 10.4 `telemetry_event`

| 项 | 值 |
|----|----|
| 窗口 | `settings`、`main` |
| 幂等 | 否 |
| 涉及表 | `telemetry_queue` |

**请求**

```ts
type Scalar = number | boolean | string;   // string 必须来自枚举白名单且 ≤32 字符
interface TelemetryProps { [k: string]: Scalar }
// (name: EventName, props: TelemetryProps)
```

**响应**：`null`

**行为（关键）**

1. `telemetryEnabled = false` 时**直接返回成功且不写入任何东西**（静默丢弃）。
2. `props` 二次过滤：只接受 `Scalar`；字符串必须是白名单枚举；非法键值丢弃并记 `E001` 日志。
3. `props_json` 总长 ≤512 字符，超长截断。
4. **禁止任何自由文本进入 props**（防止用户内容外泄）。

**错误**：`E001`（仅在过滤后 props 为空时作为可忽略日志，不阻断调用方）

---

## 附：AI 增强的部署配置

AI 增强是**可选接线**：三个环境变量齐全且合法才启用，否则保持规则模式
（`ctx.ai = None`，应用完全可用，只是收不到 `breakdown://chunk|done`）。

| 环境变量 | 说明 |
|----------|------|
| `ADHD_LLM_BASE_URL` | OpenAI 兼容端点，例如 `https://api.example.cn/v1`；必须是 https，或指向 `127.0.0.1`/`localhost` |
| `ADHD_LLM_MODEL` | 模型名 |
| `ADHD_LLM_API_KEY` | 密钥；只在进程内使用，不落盘、不写日志 |

- 密钥不进仓库、不进配置文件；`ProviderConfig` 的 `Debug` 输出为 `<redacted>`，日志与断言失败信息都不会带出密钥。
- 启动时 `ai_bootstrap::build_ai_runtime()` 校验失败只 `warn`，不阻断启动。
- 生效仍受三重闸门约束：`allowCloud`、`cloudLlmEnabled`、`cloud_llm` 同意。

## 附：Rust → UI 事件总线

| 事件 | 载荷 | 广播对象 | 触发时机 |
|------|------|----------|---------|
| `bar://state` | `BarState` | bar | 会话状态变化、任务切换 |
| `session://tick` | `{ hasSession, sessionId?, remainingSec, overtimeSec, state }` | main、bar | 1Hz；`hasSession=false` 时其余字段为 0/缺省，消费方应直接忽略该心跳 |
| `breakdown://chunk` | `{ requestId, partial: { taskId, title, nextStep, stepsSoFar } }` | capture、main | AI 校验通过后先发；`stepsSoFar` 是**全量步骤** |
| `breakdown://done` | `{ requestId, taskId, parsed, steps, inference, mode }` | capture、main | AI 完成；`steps` 为全量步骤 |
| `breakdown://requested` | `{ taskId }` | main | 其它窗口请求「为某任务打开拆解面板」（经 `window_show` 的 `handoff`） |
| `breakdown://failed` | `{ requestId, code, fallback }` | capture、main | AI 失败（`fallback` 恒为 `true`） |
| `task://changed` | `{ taskId, status }` | main、bar、settings | 任务状态变更；`status` 为六态之一，物理删除时为 `"deleted"` |
| `plan://changed` | `DayPlan` | main、bar | 计划变更 |
| `consent://required` | `{ consentId, version }` | main、settings | 缺同意 |
| `crisis://triggered` | `{ route: "referral" }` | 触发来源窗口 | 危机命中（**不含原文**） |
| `settings://changed` | `{ keys: string[] }` | 全部 | 设置变更 |
| `app://update-available` | `{ version }` | settings | 检查到更新 |

```ts
interface BarState {
  mode: "hidden" | "idle" | "running" | "paused" | "overtime" | "capture_hint";
  title?: string;         // 当前任务标题；空闲时为「下一件」
  remainingSec?: number;
  overtimeSec?: number;
  idleCount: number;      // 今天还没做的任务数（不是失败计数）
  sessionId?: string;     // 活跃会话 id；悬浮条只有拿它才能暂停/继续
}
```

> 调度器每秒重算并推送一次；`mode` 为 `capture_hint` 表示今天什么都还没记。

---

## 附：前端使用约束（审查项）

1. **所有业务数据读写必须经 `lib/ipc`**；组件层禁止直接 `invoke`，禁止 `localStorage` 存业务数据。
2. 图标按钮必须有 `aria-label`；状态变化用 `aria-live="polite"`。
3. UI 中**不得出现** streak、积分、完成率、未完成计数、红色失败提示。
4. 所有 AI 生成文本旁必须有 `AiBadge` 或「简化模式」标识，**不可关闭**。
5. 超时态使用灰蓝色「+」样式，**不使用红色告警**。
6. 捕获窗首帧只允许引入 `lib/ipc`、`lib/time` 与 `CaptureBar`（gzip ≤120KB 预算）。

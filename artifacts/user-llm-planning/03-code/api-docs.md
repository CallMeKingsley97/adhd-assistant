---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-03
author: 开发工程师
date: 2026-11-30
run_mode: auto
---

# 用户自带 LLM 接入今日计划：API 契约文档

> 面向前端开发，涵盖本次需求新增/变更的全部 IPC 命令、快照字段、同意版本与错误映射。
> 事实来源：`02-design/tech-design.md` §3.3（契约冻结）与 `crates/adhd-domain` 的 serde 形态。
> 命令总数 **36 → 42**；新增 6 条命令，其余 36 条契约不变。
>
> **契约锁定测试**：`src-tauri/src/commands.rs::COMMAND_NAMES`（42 条）与
> `src/lib/ipc.ts::IPC_COMMAND_NAMES`（42 条）由 `ipc_ts_command_list_matches_handlers`
> 逐字比对；`build.rs::APP_COMMANDS` 与 `capabilities/*.json` 同步。
> **Key 安全**：本文档所有示例中的 Key 一律写作 `sk-***`；真实 Key 只存在于
> 加密 KV（`settings.value_enc`）与进程内存，`settings_get`、日志、错误、`Debug` 输出均不含明文。

## 1. 通用约定

| 项 | 约定 |
|----|------|
| 传输 | Tauri IPC（进程内，非 HTTP）。无端口、无网络、无鉴权头 |
| 调用方式 | `invoke<T>(command, args)`，args 为 camelCase |
| 命令命名 | `snake_case`；本次在第 8 章前新增 `llm` 命名空间（4 条）、在 `plan` 后新增 `plan_chat` 命名空间（2 条） |
| 返回 | 统一 `Result<T, AppError>`；`Err` 一定是 `AppError` 结构 |
| 序列化 | 全部 `#[serde(rename_all = "camelCase")]`；`Option` 为 `None` 时不出现该字段 |
| 时间 | `Timestamp` = RFC3339 UTC 字符串；`Date` = `YYYY-MM-DD`（本地日历日） |
| ID | `TaskId`、配置 `id` 均为 UUIDv7 字符串 |

### 1.1 本次新增/变更的错误映射

新增 4 个文案 key（前后端 locale 已同步）：

| key | zh-CN | 触发路径 |
|-----|-------|----------|
| `error.llm_not_configured` | 还没有可用的模型，先到设置里添加一个。 | `plan_chat_send` 无可用运行时：`ctx.ai_now()` 为 `None` 或 `available() == false`（无配置、未启用、启用项构建失败且无环境变量兜底）→ `E001` + 该 key |
| `error.llm_connection_failed` | 连不上这个模型服务，检查地址和 Key 后再试。 | `llm_test_connection` 的 `Network` / `Timeout` / `Server` 失败 → `E006` / `E007` |
| `error.llm_config_invalid` | 模型地址或 Key 不对，检查后再试。 | Provider 返回 400/401/403/404 → `ProviderError::Config` → `E001` + 该 key（`llm_test_connection` 与 `plan_chat_send`）；`plan_chat_send` 中由 `provider_error_to_app` 映射 |
| `error.plan_draft_invalid` | AI 给的安排里有不可用的任务或时间，这次没有采用。 | `validate_plan_chat` 判定草稿语义非法：`draft = null` + `draftErrorKey = "error.plan_draft_invalid"`，**回复仍返回**，不报错 |

完整错误码覆盖（本次涉及的 return 路径）：

| 码 | 本次来源 | 说明 |
|----|----------|------|
| E001 | `LlmProfile::validate`；`llm_profile_save` 第 9 套配置 / 新建缺 Key；`PlanChatRequest::validate`；`provider_error_to_app(Config)` | 参数校验；detail 只含字段名与长度 |
| E002 | `llm_profile_save`（更新不存在的 id）、`llm_profile_delete`、`llm_profile_activate`、`llm_test_connection` | 配置不存在 |
| E006 | `llm_test_connection`（`ProviderError::Network`） | 网络不可达 |
| E007 | `llm_test_connection`（`ProviderError::Timeout` / `Server` / 15s 探测超时）；`plan_chat_send`（`Timeout` / `Server` / 20s 业务超时） | 超时/服务端错误 |
| E008 | `plan_chat_send`（`ProviderError::Malformed`；外层 JSON/Schema/禁用词/医疗/PII 两次尝试均失败）；`llm_test_connection`（`Malformed`） | 输出不符合契约 |
| E010 | `plan_chat_send` → `consent_gate::gate_cloud_llm_on_db` | 未同意 `cloud_llm` / 同意版本不是 `v2` 时 `messageKey = "consent.cloud_llm"` 且**广播** `consent://required`；已同意但 `cloudLlmEnabled=false` 时 `messageKey = "consent.cloud_llm_disabled"` 且**不广播**（重弹同意卡无法打开开关） |
| E011 | `plan_chat_send` → `safety::ensure_safe`（最新 user 文本） | 危机命中；**先于同意门与任何网络调用** |
| E014 | `plan_chat_send`（`ProviderError::RateLimited`，429/529；并发队列满）；`llm_test_connection`（429/529） | 可重试 |
| E015 | `AiRuntime::plan_chat` 默认实现 | 测试替身不支持规划对话（生产不会出现） |

### 1.2 窗口授权矩阵（增量）

| 窗口 | 新增允许的命令 |
|------|----------------|
| `main` | `plan_chat_status`、`plan_chat_send` |
| `settings` | `llm_profile_save`、`llm_profile_delete`、`llm_profile_activate`、`llm_test_connection` |

> `settings_get` 本就在两个窗口的既有权限里，其新增字段不需要额外权限。
> 其余 36 条命令的授权不变。

### 1.3 前置门禁链（`plan_chat_send` 专项）

```text
PlanChatRequest::validate → safety::ensure_safe(最新 user) → gate_cloud_llm_on_db
  → 服务端重算候选 → sanitize → ai.plan_chat → 轮次 +1 → 返回 PlanChatReply
```

- **危机先于同意**：命中危机返回 `E011`，不调用运行时、不发网络请求。与 `capture_submit` 顺序一致。
- **同意门**：`cloud_llm` 已授予且版本为 `v2`（缺同意 → `E010` + 广播 `consent://required { consentId: "cloud_llm", version: "v2" }`），且 `cloudLlmEnabled = true`（开关关闭 → `E010` + `messageKey = "consent.cloud_llm_disabled"`，**不广播**）。前端必须按 `messageKey` 区分：缺同意弹同意卡，开关关闭引导到设置页打开开关。
- **永不写计划**：本命令不触碰 `day_plans` / `plan_items`；草稿仅返回给前端，落库只能经 `plan_set_items`。

---

## 2. llm 命名空间（4 条，设置窗）

### 2.0 类型

```ts
type LlmProtocol = "openai_compat" | "anthropic_messages";

/** 设置页列表使用的配置摘要：只有 hasApiKey，永不包含 Key 本身。 */
interface LlmProfileSummary {
  id: string;
  name: string;
  protocol: LlmProtocol;
  baseUrl: string;   // 必须含 API 前缀，例如 https://api.openai.com/v1
  model: string;
  hasApiKey: boolean;
  active: boolean;
}

interface LlmProfileInput {
  id?: string | null;      // null/缺省 = 新建
  name: string;            // trim 后 1..=40
  protocol: LlmProtocol;
  baseUrl: string;         // 1..=200；https:// 任意主机；http:// 仅 127.0.0.1 / [::1] / localhost（host 严格相等，禁止 userinfo）
  model: string;           // 1..=80
  apiKey?: string | null;  // null/缺省 = 更新时保留旧 Key；新建时必须给出
}

interface LlmTestResult {
  ok: boolean;
  latencyMs: number;
  model: string;
  protocol: LlmProtocol;
}
```

> 协议 wire 名固定为 `"openai_compat"` / `"anthropic_messages"`（`adhd-domain::llm::LlmProtocol`）。
> Base URL 必须包含 API 前缀：OpenAI 兼容层拼 `{base}/chat/completions`，Anthropic 层拼 `{base}/messages`。

### 2.1 `llm_profile_save`

保存（新建或更新）一套配置。

| 项 | 值 |
|----|----|
| 窗口 | `settings` |
| 参数 | `{ input: LlmProfileInput }` |
| 返回 | `LlmProfileSummary` |
| 涉及表 | `settings`（`llm.profiles` 密文、`llm.active_id` 明文） |
| 事件 | `settings://changed { keys: ["llmProfiles", "llmActiveId"] }` |

**行为**

1. `id` 为空 → 生成 UUIDv7 新条目；已达 8 套上限返回 `E001`。
2. `id` 存在但找不到 → `E002`。
3. `apiKey` 为空 → 沿用旧 Key；新建时为空 → `E001`。Key 只写入加密列（`value_plain IS NULL`）。
4. 保存后立即 `rebuild_ai()`；若保存的就是启用项，新 Provider 立刻生效（无需重启）。
5. 返回值只有摘要：**没有 apiKey 字段，也没有 Key 的任何片段**。
6. **悬空启用项自动清理**：若库中的 `llm.active_id` 指向的配置不在当前列表里（典型场景：`llm.profiles` 解密失败按空列表降级），保存时按「未启用」处理并删除该行，**不报错**。这样密文损坏/Keychain 临时不可用后，重新添加模型即可恢复，不会恒返回 `E001`。

**请求示例**

```json
{
  "input": {
    "id": null,
    "name": "工作用模型",
    "protocol": "openai_compat",
    "baseUrl": "https://api.example.com/v1",
    "model": "gpt-4o-mini",
    "apiKey": "sk-***"
  }
}
```

**响应示例**

```json
{
  "id": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70",
  "name": "工作用模型",
  "protocol": "openai_compat",
  "baseUrl": "https://api.example.com/v1",
  "model": "gpt-4o-mini",
  "hasApiKey": true,
  "active": false
}
```

**错误**

| 码 | 场景 |
|----|------|
| E001 | 名称/模型/地址长度非法；远程明文 http 或带 userinfo 的地址；新建缺 Key；第 9 套配置 |
| E002 | 更新时 `id` 不存在 |
| E004 | 落库失败 |
| E005 | 加密失败 |

### 2.2 `llm_profile_delete`

删除一套配置；若它是启用项则同时停用。

| 项 | 值 |
|----|----|
| 窗口 | `settings` |
| 参数 | `{ id: string }` |
| 返回 | `null` |
| 事件 | `settings://changed { keys: ["llmProfiles", "llmActiveId"] }` |

**请求示例**

```json
{ "id": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70" }
```

**响应**：`null`

**行为**：删除启用项后 `llm.active_id` 行被**删除**（不是写空串）；随后 `rebuild_ai()` 把运行时置为 `None`（保持规则模式，不回落到环境变量）。删除后剩余配置仍可解密读取。

**错误**：`E002`（配置不存在）、`E004`、`E005`

### 2.3 `llm_profile_activate`

启用 / 停用。

| 项 | 值 |
|----|----|
| 窗口 | `settings` |
| 参数 | `{ id: string \| null }`（`null` = 停用全部） |
| 返回 | `null` |
| 事件 | `settings://changed { keys: ["llmProfiles", "llmActiveId"] }` |

**请求示例**

```json
{ "id": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70" }
```

**响应**：`null`

**行为**：同一时刻至多一个启用项；启用后立即 `rebuild_ai()`。`id = null` 时删除启用项并让运行时置空——列表为空或启用项损坏时，这是唯一的恢复入口。

**错误**：`E002`（id 不存在）、`E004`、`E005`（启用项重写加密 KV 失败）

### 2.4 `llm_test_connection`

测试连接：只发送 `ping` 文本。

| 项 | 值 |
|----|----|
| 窗口 | `settings` |
| 参数 | `{ id: string }` |
| 返回 | `LlmTestResult` |
| 涉及表 | 无（不写 `ai_usage`、不计数） |

**请求示例**

```json
{ "id": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70" }
```

**成功响应**

```json
{
  "ok": true,
  "latencyMs": 318,
  "model": "gpt-4o-mini",
  "protocol": "openai_compat"
}
```

**行为**

- **不要求** `cloud_llm` 同意：只发固定文本 `ping`，不含任何用户数据。
- 不计数、不写 `ai_usage`、不占用增强的 40 次日配额。
- 业务超时 15 秒；detail 只含 HTTP 状态码（Provider 侧不读响应体）。

**错误**

| 码 | 场景 | messageKey |
|----|------|------------|
| E001 | 400/401/403/404 | `error.llm_config_invalid` |
| E002 | 配置不存在 | 默认 |
| E006 | 连接失败 | `error.llm_connection_failed` |
| E007 | 超时（含 15s 探测超时）、5xx | `error.llm_connection_failed` |
| E008 | 响应无法解析 | 默认 |
| E014 | 429 / 529 | 默认 |

---

## 3. plan_chat 命名空间（2 条，主窗）

### 3.0 类型

```ts
type ChatRole = "user" | "assistant";

interface ChatTurn {
  role: ChatRole;
  text: string;   // trim 后 1..=1000
}

interface PlanChatCandidate {
  taskId: string;
  title: string;
  estMin?: number | null;
}

interface PlanChatContext {
  energy: "e1" | "e2" | "e3" | "e4" | "e5";
  capacityMin: number;   // 服务端按 energy 重算并忽略客户端值
  candidates: PlanChatCandidate[];
  selected: PlanItemInput[];  // plannedMin 必须是 1/2/5/10/15/25/45/60 档位
}

interface PlanChatRequest {
  messages: ChatTurn[];    // 前端持有全量会话；首条与末条必须是 user
  context: PlanChatContext;
}

interface PlanDraft {
  items: PlanItemInput[];  // taskId 必须来自服务端候选；bucket ∈ must/want/tiny
  note?: string | null;    // ≤200 字
}

interface PlanChatReply {
  reply: string;
  draft?: PlanDraft | null;
  draftErrorKey?: string | null;  // 草稿被拒时为 "error.plan_draft_invalid"
  roundsToday: number;
}

interface PlanChatStatus {
  roundsToday: number;
  day: string;        // YYYY-MM-DD
  available: boolean; // 后端当前是否有可用的聊天运行时（配置或环境变量兜底）
  configured: boolean; // 是否有有效启用项或环境变量兜底；构建失败时 true 但 available 为 false
}
```

**请求约束（服务端强制）**

| 约束 | 不满足时 |
|------|----------|
| `messages` 非空 | `E001` |
| 首条与末条必须是 `user` | `E001` |
| 每条 trim 后 1..=1000 字 | `E001` |
| `selected[].plannedMin` ∈ EST_MIN_TIERS（3 会归一化为 2；0 或 >480 拒绝） | `E001` |
| 服务端只取最后 12 条历史，截断后首条若为 assistant 则丢弃 | 静默处理 |

### 3.1 `plan_chat_status`

读取今日对话状态。

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 参数 | 无 |
| 返回 | `PlanChatStatus` |
| 涉及表 | `settings`（只读 `plan_chat.day` / `plan_chat.rounds`） |

**响应示例**

```json
{
  "roundsToday": 3,
  "day": "2026-11-30",
  "available": true,
  "configured": true
}
```

**行为**

- `roundsToday` 按本地自然日；跨日后返回 0（下一次成功对话从 1 开始）。
- `available` 为 `ctx.ai_now().is_some() && available()`——无配置且无环境变量时为 `false`，前端据此提示「先去设置添加模型」。
- `configured` 表示「是否有有效启用项或环境变量兜底」。它与 `available` 的组合语义：
  | configured | available | 含义 | 前端动作 |
  |---|---|---|---|
  | `false` | `false` | 确实没有任何模型 | 提示「先添加一个模型」并打开设置窗 |
  | `true` | `false` | 有启用项，但 Provider 构建失败 | 提示「模型配置暂时不可用」并打开设置窗 |
  | `true` | `true` | 可用（含**仅环境变量部署**：快照 `llmActiveId` 为空但后端运行时可用） | 放行进入对话 |
- **入口判定以本命令为事实源**：前端不得再用 `settings_get.llmActiveId` 单独判断「是否可发」——仅环境变量部署时该字段为空，但对话其实可用。
- 悬空启用项（`llm.active_id` 指向不存在的配置）一律按未启用计算（`configured`/`available` 都不含它）；`settings_get` 的 `llmActiveId` 同样归一化为 `null`。

**错误**：`E004`

### 3.2 `plan_chat_send`

发送一轮规划对话。

| 项 | 值 |
|----|----|
| 窗口 | `main` |
| 参数 | `{ req: PlanChatRequest }` |
| 返回 | `PlanChatReply` |
| 涉及表 | 只读 `tasks`（服务端重算候选）；成功后写 `settings`（`plan_chat.day/rounds`）；**不写计划、不写 `ai_usage`** |

**请求示例（首次）**

```json
{
  "req": {
    "messages": [{ "role": "user", "text": "今天只有两小时，怎么排？" }],
    "context": {
      "energy": "e3",
      "capacityMin": 150,
      "candidates": [
        { "taskId": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70", "title": "写周报", "estMin": 25 }
      ],
      "selected": [
        { "taskId": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70", "bucket": "must", "plannedMin": 25 }
      ]
    }
  }
}
```

**请求示例（第二轮，携带历史）**

```json
{
  "req": {
    "messages": [
      { "role": "user", "text": "今天只有两小时，怎么排？" },
      { "role": "assistant", "text": "可以先做最要紧的一件，二十五分钟就够。" },
      { "role": "user", "text": "把回邮件也加进去，十分钟。" }
    ],
    "context": { "energy": "e3", "capacityMin": 150, "candidates": [], "selected": [] }
  }
}
```

**成功响应（带草稿）**

```json
{
  "reply": "今天可以先把最要紧的一件放前面，做二十五分钟就够。很多人也会在开始时卡住。要不要先按这个安排试试？",
  "draft": {
    "items": [
      { "taskId": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70", "bucket": "must", "plannedMin": 25 },
      { "taskId": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f71", "bucket": "want", "plannedMin": 10 }
    ],
    "note": "先从最要紧的一件开始，其余留到有余力时。"
  },
  "draftErrorKey": null,
  "roundsToday": 1
}
```

**成功响应（草稿被拒，回复保留）**

```json
{
  "reply": "你问的这件事，很多人也会在开始前停一下。可以先挑一件只做五分钟。",
  "draft": null,
  "draftErrorKey": "error.plan_draft_invalid",
  "roundsToday": 2
}
```

**草稿语义规则（`validate_plan_chat`）**

以下任一情况 → `draft = null` + `draftErrorKey = "error.plan_draft_invalid"`，**不返回错误、不丢弃回复**：

- `items` 不是数组、为空、超过 30 条
- `taskId` 不是合法 UUID，或不在服务端算出的候选集（最近 50 条 `ready|scheduled` 的前 7 条）
- `bucket` 不是 `must` / `want` / `tiny`
- `plannedMin` 不在 `1/2/5/10/15/25/45/60`（不做静默归一化，`7` 直接判非法）
- `taskId` 重复
- `note` 超过 200 字

外层 JSON / Schema / 禁用词 / 医疗表述 / PII 回显失败 → `E008`（运行时已自动降温重试 1 次）。

**行为**

1. **危机预检先于同意门**：最新 user 文本命中危机 → `E011`，不调用运行时、不发网络请求。
2. 同意门失败 → `E010`：缺同意/版本过期广播 `consent://required`；仅开关关闭返回 `messageKey = "consent.cloud_llm_disabled"` 且不广播。
3. 服务端重算候选（不信任客户端提交的候选集）；候选标题与用户消息经 `sanitize` 遮蔽链接/邮箱/手机号/证件号。
4. 运行时内部：独立预算（无日配额、并发 1、20s 总超时、重试 1 次），成功后才累加轮次。
5. **任何失败都不写 `day_plans` / `plan_items`**；草稿应用只能由前端在用户确认后调用 `plan_set_items`。

**错误**

| 码 | 场景 | 备注 |
|----|------|------|
| E001 | 请求形状非法；无可用运行时（`messageKey = "error.llm_not_configured"`）；Provider 配置错误（`messageKey = "error.llm_config_invalid"`） | — |
| E006 | 网络不可达 | 可重试 |
| E007 | 20s 业务超时 / 5xx | 可重试 |
| E008 | 输出不符合契约（两次尝试均失败） | 可重试 |
| E010 | 未同意 / 同意版本不是 `v2` | `messageKey = "consent.cloud_llm"`，广播 `consent://required` |
| E010 | 已同意但开关关闭 | `messageKey = "consent.cloud_llm_disabled"`，**不广播**；前端引导到设置页打开开关 |
| E011 | 危机命中 | **不重试、不联网**，前端显示转介卡 |
| E014 | 429/529 或并发队列满 | 可重试 |

---

## 4. `settings_get` 快照新增字段

`SettingsSnapshot` 新增两个**加性**字段（`AppSettings` 与 `SettingsPatch` **不新增字段**，
`settings_set` 无法写入配置或 Key）：

```ts
interface SettingsSnapshot extends AppSettings {
  consents: Record<ConsentId, ConsentState>;
  consentVersion: string;               // 本次为 "v2"
  deleteConfirmToken: string;
  llmProfiles?: LlmProfileSummary[];    // 新增；无配置时为空数组
  llmActiveId?: string | null;          // 新增；停用时为 null
}
```

**响应片段示例**

```json
{
  "tone": "gentle",
  "cloudLlmEnabled": true,
  "consentVersion": "v2",
  "deleteConfirmToken": "DELETE-ALL-DATA",
  "llmProfiles": [
    {
      "id": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70",
      "name": "工作用模型",
      "protocol": "openai_compat",
      "baseUrl": "https://api.example.com/v1",
      "model": "gpt-4o-mini",
      "hasApiKey": true,
      "active": true
    }
  ],
  "llmActiveId": "019ad3a1-6f2b-7c3e-9a10-2b3c4d5e6f70"
}
```

**硬约束**

- `llmProfiles` **绝不包含 `apiKey`**，也不包含 Key 的任何片段；只给 `hasApiKey` 布尔。
- `llmActiveId` 只会指向 `llmProfiles` 中存在的配置；悬空引用（指向已不存在的配置）一律下发 `null`，`active` 标记也全部为 `false`。
- 旧前端可忽略这两个字段（加性契约）；缺失时按空数组 / null 处理。
- 摘要里的 `baseUrl` / `model` / `name` 是配置原文（不含秘密），可以展示。

---

## 5. 同意版本变化（v1 → v2）

| 项 | 变化 |
|----|------|
| `consents::COPY_VERSION` | `"v1"` → `"v2"` |
| `settings_get.consentVersion` | 下发 `"v2"` |
| `consent_set` | 版本不是 `"v2"` → `E001` |
| `cloud_llm` 文案 | 覆盖「任务标题、时长与对话内容（已隐藏链接与号码）会发送给你配置的 AI 服务」 |
| `CONSENT_NAME.cloud_llm` | 「云端 AI」 |
| mock `MOCK_CONSENT_VERSION` | `"v2"`，`consent_set` 真校验 |

**失效后果**：旧版（`v1`）同意自动失效，`cloud_llm` 视为未同意；首次云端调用会返回 `E010` 并要求重新确认。这是合规要求，不是缺陷。撤回 `cloud_llm` 同意会同步把 `cloudLlmEnabled` 置为 `false`（既有行为不变）。

---

## 6. 运行时装配与环境变量

优先级（不可交换）：

1. `llm.profiles` 非空 → 只认启用项；启用项缺失/已删/构建失败 → 规则模式（**不回落环境变量**）。
2. 配置列表为空 → 读 `ADHD_LLM_BASE_URL` / `ADHD_LLM_MODEL` / `ADHD_LLM_API_KEY`（仅当 `env_fallback = true`，生产启动即为 true）。

| 环境变量 | 说明 |
|----------|------|
| `ADHD_LLM_BASE_URL` | OpenAI 兼容端点，例如 `https://api.example.cn/v1`；必须是 https，或 http 且 host 严格为 `127.0.0.1`/`::1`/`localhost`（不接受 `*.localhost` 前缀与 userinfo） |
| `ADHD_LLM_MODEL` | 模型名 |
| `ADHD_LLM_API_KEY` | 密钥；只在进程内使用，不落盘、不写日志 |

- HTTP 客户端层超时 25s；业务超时由 `BudgetPolicy` 的 tokio timeout 兜住：增强 8s（L3 12s）、规划对话 20s。
- 配置变更（save / delete / activate）成功后立即重建运行时；`cloudLlmEnabled` 与同意状态不触发重建（门控在调用时判断）。

---

## 7. 前端集成示例

```ts
import { ipc } from "./lib/ipc";

// 1) 保存配置（新建）
const summary = await ipc.llmProfileSave({
  id: null,
  name: "工作用模型",
  protocol: "openai_compat",
  baseUrl: "https://api.example.com/v1",
  model: "gpt-4o-mini",
  apiKey: "sk-***", // 只发送一次；之后留空即保留旧 Key
});

// 2) 启用并测试
await ipc.llmProfileActivate(summary.id);
const probe = await ipc.llmTestConnection(summary.id);
console.log(probe.ok, probe.latencyMs);

// 3) 规划对话（携带历史，末条必须是 user）
const status = await ipc.planChatStatus();
const reply = await ipc.planChatSend({
  messages: [{ role: "user", text: "今天只有两小时，怎么排？" }],
  context: {
    energy: "e3",
    capacityMin: 150,
    candidates: [{ taskId: task.id, title: task.title, estMin: task.estMin ?? null }],
    selected: [{ taskId: task.id, bucket: "must", plannedMin: 25 }],
  },
});
if (reply.draft) {
  // 用户确认后才落库；plan_chat_send 永不写计划。
  await ipc.planSetItems(today, reply.draft.items);
}
```

**错误处理示例**

```ts
try {
  await ipc.planChatSend(req);
} catch (error) {
  // 统一经 lib/errors 取 messageKey 文案；不要解析 detail。
  const appError = toAppError(error);
  if (appError.code === "E010" && appError.messageKey === "consent.cloud_llm_disabled") {
    // 已同意但开关关闭：再弹同意卡无法打开开关（同意不会改开关），必须引导到设置页。
    toast(t("consent.cloud_llm_disabled"));
    openWindow("settings");
  } else if (appError.code === "E010") {
    openConsent(appError.consentId ?? "cloud_llm");
  } else if (appError.code === "E011") openCrisis();
  else if (["E006", "E007", "E014", "E008"].includes(appError.code)) showRetry();
}
```

---

## 8. 命令总数与契约测试

| 项 | 值 |
|----|----|
| 命令总数 | 36 → **42** |
| 新增命名空间 | `llm`（4 条）、`plan_chat`（2 条） |
| 后端清单 | `src-tauri/src/commands.rs::COMMAND_NAMES: [&str; 42]` |
| 前端清单 | `src/lib/ipc.ts::IPC_COMMAND_NAMES`（42 条，`as const`） |
| 一致性测试 | `src-tauri/src/commands.rs::tests::ipc_ts_command_list_matches_handlers`（逐字比对，数量不同即失败） |
| 构建清单 | `src-tauri/build.rs::APP_COMMANDS`（42 条） |
| 能力清单 | `capabilities/main.json`（+2）、`capabilities/settings.json`（+4） |

**6 条新命令（与 `COMMAND_NAMES` 完全一致）**

```text
llm_profile_save
llm_profile_delete
llm_profile_activate
llm_test_connection
plan_chat_status
plan_chat_send
```

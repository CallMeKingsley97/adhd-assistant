---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-02
author: 架构师
date: 2026-11-30
run_mode: auto
---

# 技术方案：用户自带 LLM 接入今日计划

## 0. 决策摘要

| # | 决策 | 结论 | 主要理由 |
|---|------|------|----------|
| D1 | 多套模型配置存哪里 | 复用 `settings` KV：配置列表整体加密存 `llm.profiles`，启用项明文存 `llm.active_id` | 零数据库迁移；不新增表，不影响 `migrate`/`privacy::TABLES`/导出；加密能力现成 |
| D2 | `settings_get` 如何不泄 Key | 新增独立快照字段 `llmProfiles`（仅 `hasApiKey` 布尔）与 `llmActiveId`，**不把配置放进 `AppSettings`** | 加性契约、旧前端可忽略；Key 只存在于加密 KV 与进程内存 |
| D3 | 规划对话的调用额度 | 新增 `Budget::unmetered()`：不设日上限，并发独立为 1，保留超时与重试；**不写 `ai_usage`** | 满足「不设应用级上限」，又不挤占 capture 的 40 次/日额度 |
| D4 | 多轮消息如何传给 Provider | `LlmProvider` 新增 `complete_chat(req, history)`，默认实现把历史折叠进 user，OpenAI/Anthropic 各自映射为消息数组 | 不改 `CompletionRequest` 结构，capture/breakdown 调用点零改动 |
| D5 | 草稿非法如何处理 | 外层 JSON/Schema/话术失败 → `E008`（可重试 1 次）；草稿语义非法 → 正常返回自然语言回复，`draft=null` + `draftErrorKey` | 不因草稿非法丢掉有用的回复；任何情况都不写库 |
| D6 | 同意文案升版 | `CONSENT_COPY_VERSION` 由 `v1` 升为 `v2`，文案覆盖「任务标题等计划信息会发送给所配置模型」 | 文案实质变化必须重新确认；版本仍由后端单一下发 |
| D7 | 「当前候选」定义 | 服务端独立计算：最近 50 条任务中 `ready|scheduled` 的前 7 条，与计划页一致；草稿只能引用这 7 个 taskId | 不信任前端提交的候选集；确保用户看到的与模型看到的一致 |
| D8 | 环境变量兜底优先级 | 有配置列表 → 只认启用项（启用项为空则规则模式）；配置列表为空 → 读 `ADHD_LLM_*` | 「设置优先、环境兜底」，且用户清空启用项意味着明确关闭 |

---

## 一、背景与目标

### 1.1 背景

当前 LLM 只用于 capture / breakdown 的事后增强：Provider 在启动时由环境变量 `ADHD_LLM_BASE_URL` / `ADHD_LLM_MODEL` / `ADHD_LLM_API_KEY` 装配一次，没有设置界面，也没有用户自带模型的入口。计划页（`plan-view.tsx`）只能靠手动挑选任务、bucket 与时长，用户无法用自然语言让模型参与「今天怎么安排」。

需求报告已澄清：只优化今日计划（不拆步骤、不建任务），计划页内嵌多轮对话，模型返回自然语言回复与可选结构化草稿，用户确认后整体应用，复用 `plan_set_items`。

### 1.2 目标

- 设置页支持多套模型连接（OpenAI 兼容 / Anthropic Messages）的新增、编辑、删除、启用切换、测试连接；API Key 加密存储，`settings_get`、日志、错误信息均不含明文。
- 计划页提供「和 AI 聊聊」多轮对话；上下文仅包含计划必需字段；模型可返回计划草稿。
- 草稿强校验：taskId 必须来自当前候选、bucket 合法、plannedMin 合法；非法输出拒绝并给出可读提示，绝不自动写入。
- 复用 `cloud_llm` 同意门控，同意文案覆盖计划信息外发，版本机制保持「后端单一下发」。
- 不设应用级每日对话上限，保留单次超时/重试；展示「今日对话 N 轮」并跨页面刷新可见。
- system prompt 正向引导，沿用 `tone` 设置、禁用词与现有话术/医疗/PII 校验。
- 同步 IPC 类型、mock transport、api-docs、Rust 契约测试。

### 1.3 非目标

- 不拆解任务步骤、不写 `steps`、不创建新任务。
- 不持久化对话历史；不做历史回看。
- 不支持 OpenAI 兼容与 Anthropic Messages 之外的协议。
- 不做流式输出（本轮只做加载态 + 一次性返回）。
- 不修改 capture / breakdown 的业务行为（运行时装配改造除外）。
- 不做多设备/账号同步。

### 1.4 名词

| 术语 | 含义 |
|------|------|
| 配置（Profile） | 一套 `{name, protocol, baseUrl, model, apiKey}`，最多 8 套，可启用其中一套 |
| 启用项 | `llm.active_id` 指向的配置；同一时刻至多一个 |
| 规划对话 | 计划页内嵌的多轮对话，产出自然语言回复与可选 `PlanDraft` |
| 草稿（Draft） | `items: {taskId, bucket, plannedMin}[]`，只能引用候选任务，不落库直至用户点击应用 |
| 轮次 | 一次「用户发送 → 模型成功返回」的往返；失败不计入今日轮数 |

---

## 二、现状分析

### 2.1 现有链路

```mermaid
flowchart LR
    A[state.rs bootstrap] --> B[ai_bootstrap: 读环境变量]
    B --> C[AppContext.ai: Option&lt;Arc&lt;dyn AiRuntime&gt;&gt;]
    C --> D[capture/breakdown: spawn_enhancement]
    C --> E[scheduler: reset_daily_budget]
    C --> F[privacy: reset_usage]
    G[settings_get] --> H[AppSettings + consents + consentVersion + deleteConfirmToken]
    I[plan_set_items] --> J[plans::set_items_in_tx] --> K[PLAN_CHANGED 完整 DayPlan]
```

关键事实：

- `AppContext.ai` 是 `Option<Arc<dyn AiRuntime>>`，启动时写死，运行中无法替换。
- `ProviderRuntime` 同时承担预算、并发、重试、校验；预算固定 `Plan::Free = 40/日`，并通过 `UsageSink` 写 `ai_usage`，`usage_today` 跨 provider 求和。
- `LlmProvider` 只有 `complete` / `complete_streaming`，`CompletionRequest` 只有单条 `system + user`。
- `ProviderConfig::validate` 只允许 `https://` 或 `http://127.0.0.1` / `http://localhost`；`Debug` 已打码 Key。
- `settings` 表为 KV：`value_plain` / `value_enc` 二选一，AAD 绑定 `(settings, value_enc, key)`；新增 key 无需迁移。
- 同意版本常量在 `adhd-store::repo::consents::COPY_VERSION = "v1"`，`settings_get` 下发，`consent_set` 校验；mock 侧 `MOCK_CONSENT_VERSION = "v1"` 且真校验。
- 命令总数 36，`commands.rs::COMMAND_NAMES` 与 `ipc.ts::IPC_COMMAND_NAMES` 由测试逐字锁定；`build.rs::APP_COMMANDS` 与 capabilities 同步。
- 候选任务在计划页由前端计算：`tasks`（默认 50 条）过滤 `ready|scheduled` 后取前 7。

### 2.2 问题与缺口

| 问题 | 影响 | 优先级 |
|------|------|--------|
| 无模型配置存储与设置界面 | 用户无法接入自己的模型 | 高 |
| 运行时只能启动时装配 | 改配置必须重启，无法「切换即生效」 | 高 |
| 无多轮对话 Provider 能力 | 规划对话无法表达历史角色 | 高 |
| 仅 OpenAI 兼容协议 | Anthropic 用户不可用 | 中 |
| 预算 40/日且写 `ai_usage` | 规划对话若复用会挤占 capture 额度，违反「不设上限」 | 高 |
| 无草稿校验 | 模型可能引用不存在的任务或非法时长 | 高（安全/正确性） |
| 同意文案只提「这段文字」 | 计划信息外发未被覆盖，合规缺口 | 高 |

---

## 三、方案设计

### 3.1 方案概述

保持「规则永远兜底、AI 只做增强」的既有原则不变：新增一条**独立的规划对话调用路径**（不受 capture 预算约束、不写 `ai_usage`），配置存于现有加密 KV，运行时从「启动时一次装配」改为「可重建的 AI 槽位」。前端在设置页管理配置，在计划页内嵌对话；模型输出先经严格校验，草稿只在前端预览，用户确认后仍走既有 `plan_set_items` 落库。

### 3.2 关键决策与取舍

#### 3.2.1 配置存储形态

| 方案 | 优点 | 缺点 | 结论 |
|------|------|------|------|
| A. `settings` KV：列表加密存 `llm.profiles`，启用项明文 `llm.active_id` | 零迁移；复用 AES-GCM 与 AAD；`delete_all` 自动清理；不新增表 | 每次改动重写整个列表（≤8 套，可忽略）；无法按配置行级索引 | 采用 |
| B. 新表 `llm_profiles` + 迁移 0002 | 关系模型、行级操作 | 破坏 `migrate` 14 表断言、`privacy::TABLES` 13 表断言；导出与删除逻辑要同步；迁移不可逆成本高 | 放弃 |
| C. 每套配置一个 Keychain item | 密钥不出现在数据库 | `keyring` 不支持枚举；开发/未签名构建下 Keychain 不可用；列表与启用状态仍需另存 | 放弃 |

**选择 A 的理由**：本需求的配置数量小、整体读写、无复杂查询；零迁移意味着 `migrate`、`privacy`、`export` 的既有契约与测试完全不动，风险最低。AAD 会绑定 key（`settings/value_enc/llm.profiles`），密文不能与草稿等其他 KV 互换。

#### 3.2.2 运行时装配

| 方案 | 优点 | 缺点 | 结论 |
|------|------|------|------|
| A. `AppContext.ai` 改为可重建槽位（`AiSlot`：`Arc<RwLock<Option<...>>>`）+ 注入 `AiRuntimeFactory` | 配置变更即生效；测试可注入假工厂；不依赖 Tauri | 需改 3 处调用点与测试 | 采用 |
| B. 保持 `Option`，命令层改完配置后重建整个 `AppContext` | 不改结构 | Tauri managed state 无法整体替换；所有克隆持有旧值 | 放弃 |
| C. 每次调用现建 Provider | 无需重建 | 连接池/预算/并发状态每次清零，capture 预算失效 | 放弃 |

#### 3.2.3 规划对话额度

| 方案 | 优点 | 缺点 | 结论 |
|------|------|------|------|
| A. 独立 unmetered 预算：无日配额、并发 1、自己的 20s 超时与 1 次重试、不写 `ai_usage` | 满足「不设上限」；与 capture 的 40 次/日完全隔离 | 用户自己的服务商账单不受控（产品已明确不设应用上限） | 采用 |
| B. 复用 `ProviderRuntime` 的 40/日预算 | 代码最少 | 规划几轮就用完 capture 额度，直接破坏现有功能 | 放弃 |
| C. 把规划轮次写入 `ai_usage` 但用独立 provider 行 | 可统计 | `usage_today` 跨 provider 求和，仍会挤占 capture 预算 | 放弃 |

#### 3.2.4 多轮消息传递

| 方案 | 优点 | 缺点 | 结论 |
|------|------|------|------|
| A. `LlmProvider::complete_chat(req, history)`，默认实现折叠历史，两个真实 Provider 覆写 | 不改 `CompletionRequest`；capture 调用点零改动；保留 role 语义 | 多一个 trait 方法 | 采用 |
| B. 给 `CompletionRequest` 加 `history` 字段 | 结构统一 | 所有构造点（含测试）都要改，扩大 capture 回归面 | 放弃 |
| C. 把历史拼进 user 文本 | 改动最小 | 丢失 role，弱模型更容易跑偏 | 仅作默认兜底 |

#### 3.2.5 草稿非法的返回形态

- 外层不是合法 JSON / `reply` 缺失或超长 / 命中禁用词 / 医疗表述 / PII 回显：返回 `E008`，运行时自动降温重试 1 次；仍失败则命令返回 `E008`。
- 外层合法但草稿语义非法（taskId 不在候选、bucket 非法、plannedMin 非法、重复 taskId、条目数越界）：**不丢弃回复**，返回 `draft = null` + `draftErrorKey = "error.plan_draft_invalid"`；前端展示「AI 给的安排里引用了不可用的任务，已拒绝应用」并保留回复。运行时对这种结果也重试 1 次，第二次仍非法则按上述返回。

### 3.3 契约冻结

> 本节字段名、wire 名称即为 TASK-03 各 PT 的唯一契约来源；所有 PT 只依赖本节与本节引用的既有类型，不读取彼此源码。

#### 3.3.1 领域层新增（`crates/adhd-domain`）

`src/llm.rs`：

```rust
pub const MAX_LLM_PROFILES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProtocol {
    #[serde(rename = "openai_compat")]
    OpenAiCompat,
    #[serde(rename = "anthropic_messages")]
    AnthropicMessages,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)] // Debug 手写，api_key 打码
pub struct LlmProfile {
    pub id: String,          // UUIDv7 字符串
    pub name: String,        // trim 后 1..=40 字符
    pub protocol: LlmProtocol,
    pub base_url: String,    // 1..=200；https:// 或 http://127.0.0.1 / http://localhost
    pub model: String,       // 1..=80
    pub api_key: String,     // 1..=200，仅存在于加密 KV 与内存
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProfileSummary {
    pub id: String,
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,   // 永远不回显 Key 的任何片段
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProfileInput {
    pub id: Option<String>,       // None = 新建
    pub name: String,
    pub protocol: LlmProtocol,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,  // None = 更新时保留旧 Key
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model: String,
    pub protocol: LlmProtocol,
}
```

`LlmProfile::validate()`：`name`/`model` 非空且长度合法；`base_url` 去掉尾部 `/` 后必须 `https://` 开头或本机 http；`api_key` 非空（由调用方在「保留旧 Key」时补全后再校验）。错误统一 `E001`，detail 不含 Key。

`src/plan_chat.rs`：

```rust
pub const MAX_CHAT_MESSAGES: usize = 12;
pub const MAX_MESSAGE_CHARS: usize = 1000;
pub const MAX_REPLY_CHARS: usize = 1200;
pub const MAX_DRAFT_ITEMS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole { User, Assistant }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    pub role: ChatRole,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatCandidate {
    pub task_id: TaskId,
    pub title: String,
    pub est_min: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatContext {
    pub energy: EnergyLevel,
    pub capacity_min: u16,          // 服务端会按 energy 重算，忽略客户端值
    pub candidates: Vec<PlanChatCandidate>,
    pub selected: Vec<PlanItemInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatRequest {
    pub messages: Vec<ChatTurn>,    // 前端持有的全量会话；首条与末条必须是 user
    pub context: PlanChatContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDraft {
    pub items: Vec<PlanItemInput>,
    pub note: Option<String>,       // ≤200 字符
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatReply {
    pub reply: String,
    pub draft: Option<PlanDraft>,
    pub draft_error_key: Option<String>,
    pub rounds_today: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatStatus {
    pub rounds_today: u32,
    pub day: String,                // YYYY-MM-DD
    pub available: bool,            // 当前是否有可用的聊天运行时（配置或环境变量）
}
```

`PlanChatRequest::validate()`：`messages` 非空、首条 `User`、末条 `User`；每条 `text` trim 后 1..=1000；服务端只取最后 12 条并保证截断后首条为 `User`（不足则丢弃）；`selected` 每条 `planned_min` 收敛到 `Step::EST_MIN_TIERS`；`candidates` 的 taskId 由服务端重算，客户端值只用于 UI 对齐，不参与放行。

#### 3.3.2 存储契约（`crates/adhd-store/src/repo/llm.rs`）

| Key | 列 | 值 |
|-----|----|----|
| `llm.profiles` | `value_enc` | `LlmProfile[]` 的 JSON 密文 |
| `llm.active_id` | `value_plain` | 启用配置 id；停用时该行删除 |
| `plan_chat.day` | `value_plain` | `YYYY-MM-DD` |
| `plan_chat.rounds` | `value_plain` | 十进制整数 |

函数（冻结签名）：

```rust
pub fn load_profiles(conn: &Connection, crypto: &Crypto) -> Result<Vec<LlmProfile>, StoreError>;
pub fn load_profiles_in_tx(tx: &Transaction<'_>, crypto: &Crypto) -> Result<Vec<LlmProfile>, StoreError>;
pub fn active_id(conn: &Connection) -> Result<Option<String>, StoreError>;
pub fn active_id_in_tx(tx: &Transaction<'_>) -> Result<Option<String>, StoreError>;
pub fn save_in_tx(tx, crypto, profiles: &[LlmProfile], active_id: Option<&str>, now) -> Result<(), StoreError>;
pub fn delete_in_tx(tx, crypto, id: &str, now) -> Result<Vec<LlmProfile>, StoreError>;
pub fn rounds_today(conn: &Connection, day: &str) -> Result<u32, StoreError>;
pub fn increment_rounds_in_tx(tx: &Transaction<'_>, day: &str, now: Timestamp) -> Result<u32, StoreError>;
```

约定：

- 解密失败（Keychain 临时密钥等）按「无配置」处理并 `warn`，日志不含密文与 Key；用户重新添加即可覆盖。
- `save_in_tx` 先校验 `profiles.len() <= 8`，再整体覆盖列表与启用项；`active_id = None` 时删除 `llm.active_id` 行。
- `increment_rounds_in_tx` 在单事务内读日期与计数：日期不同则归零再加一；返回新计数。
- `consents::COPY_VERSION` 改为 `"v2"`，对应测试同步。

#### 3.3.3 Provider 契约（`crates/adhd-intelligence/src/llm`）

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn complete(&self, req: &CompletionRequest) -> Result<CompletionResponse, ProviderError>;

    /// 多轮：history 为「当前 user 之前」的消息，顺序从旧到新。
    /// 默认实现把历史折叠进 user，仅作为测试替身兜底；真实 Provider 必须覆写。
    async fn complete_chat(
        &self,
        req: &CompletionRequest,
        history: &[adhd_domain::plan_chat::ChatTurn],
    ) -> Result<CompletionResponse, ProviderError> { /* 折叠实现 */ }

    async fn complete_streaming(...) { ... } // 既有，不变
}
```

`ProviderError` 映射（两个 Provider 统一）：

| HTTP / 情况 | ProviderError | AppError |
|-------------|---------------|----------|
| 429、529（Anthropic overloaded） | `RateLimited` | `E014`，可重试 |
| 400/401/403/404 | `Config` | `E001` + `message_key = "error.llm_config_invalid"` |
| 5xx 其它 | `Server` | `E007`，可重试 |
| 连接失败 | `Network` | `E006` |
| 超时（reqwest 或 tokio） | `Timeout` | `E007` |
| 响应体无法解析 | `Malformed` | `E008` |

说明：OpenAI 兼容 Provider 现有实现对 4xx 一律返回 `Server`；本次改为区分 `Config`，只影响增强失败时前端展示的错误码，`spawn_enhancement` 的回退逻辑不变（仍发 `breakdown://failed`）。

Anthropic Messages Provider（`providers/anthropic.rs`）：

- Endpoint：`{base_url 去尾斜杠}/messages`。**约定 `base_url` 必须包含 API 前缀**（官方为 `https://api.anthropic.com/v1`），与 OpenAI 兼容层「base_url 含 `/v1`」的既有约定一致；设置表单的 placeholder 直接给出该示例。
- Headers：`x-api-key: <key>`、`anthropic-version: 2023-06-01`、`content-type: application/json`。
- Body：`{model, max_tokens, system, messages: [{role, content}], temperature}`。
  - `system` 为顶层字符串，不放进 messages。
  - `temperature = temperature_percent / 100`，并 clamp 到 `0.0..=1.0`。
  - Anthropic 无 `response_format`：`json_mode = true` 时在 system 末尾追加「只输出 JSON 对象，不要输出任何额外文字」；解析端仍容忍 ```json 围栏。
- 响应：取 `content` 数组中第一个 `type == "text"` 的 `text`；`usage.input_tokens` → `prompt_tokens`，`usage.output_tokens` → `completion_tokens`；无 text 块视为 `Malformed`。
- 非 2xx 不读取响应体（与 OpenAI Provider 一致，避免任何内容进入日志）。
- `base_url` 校验复用 `ProviderConfig::validate`（https 或本机 http）。

#### 3.3.4 运行时契约（`crates/adhd-shell/src/ai_runtime.rs`）

```rust
pub struct PlanChatRunRequest {
    pub system: String,
    pub user: String,
    pub history: Vec<ChatTurn>,
    pub allowed_task_ids: Vec<TaskId>,
    pub redacted_fragments: Vec<String>,
    pub max_attempts: u32,          // 固定 2
}

pub struct PlanChatOutcome {
    pub reply: String,
    pub draft: Option<PlanDraft>,
    pub draft_error_key: Option<String>,
}

#[async_trait]
pub trait AiRuntime: Send + Sync {
    // 既有 4 个方法不变
    fn available(&self) -> bool;
    async fn enhance(&self, req: &EnhanceRequest) -> Result<EnhanceOutcome, AppError>;
    fn reset_daily_budget(&self, today: &str) {}
    fn reset_usage(&self) {}

    /// 规划对话。默认返回 E015，测试替身无需实现。
    async fn plan_chat(&self, _req: &PlanChatRunRequest) -> Result<PlanChatOutcome, AppError> {
        Err(AppError::new(ErrorCode::E015).with_detail("plan chat not supported"))
    }
}
```

`ProviderRuntime` 增加：

- `chat_budget: Budget::unmetered()`（并发 1、队列 4、无日配额）。
- `plan_chat`：抢占 chat 预算 → `provider.complete_chat(&completion_req, &req.history)` 外层包 `tokio::time::timeout(BudgetPolicy::for_plan_chat().total_timeout = 20s)` → `validate_plan_chat`；失败降温重试一次；成功直接返回。**不调用 `UsageSink`**，不写 `ai_usage`。
- `enhance`：在每次 `provider.complete(...)` 外补一层 `tokio::time::timeout(policy.total_timeout, ...)`，使 HTTP 客户端超时放宽到 25s 后仍保持「总超时 8s / L3 12s」的既有承诺。

`Budget` 增加：

```rust
pub fn unmetered() -> Self;                       // quota = u32::MAX, 并发 1
pub async fn acquire_unmetered(&self) -> Result<BudgetGuard<'_>, AppError>; // 不做配额判断
```

#### 3.3.5 上下文与配置注入

`AppContext`：

```rust
pub trait AiRuntimeFactory: Send + Sync {
    fn build(&self, ctx: &AppContext) -> Option<Arc<dyn AiRuntime>>;
}

impl AppContext {
    pub fn ai_now(&self) -> Option<Arc<dyn AiRuntime>>;
    pub fn set_ai(&self, ai: Option<Arc<dyn AiRuntime>>);
    pub fn with_ai(self, ai: Arc<dyn AiRuntime>) -> Self;         // 签名保持，既有测试不变
    pub fn with_ai_factory(self, factory: Arc<dyn AiRuntimeFactory>) -> Self;
    pub fn rebuild_ai(&self) -> bool;                              // 构建成功后替换槽位
}
```

`ai` 字段由 `Option` 改为 `AiSlot`（`Arc<RwLock<Option<Arc<dyn AiRuntime>>>>`，提供 `get` / `set`）。`spawn_enhancement`、`scheduler`、`privacy` 改用 `ctx.ai_now()`。

#### 3.3.6 启动与重建规则

`crates/adhd-shell/src/llm_bootstrap.rs`（新模块，**Provider 装配与状态表全部下沉到 shell**，`src-tauri` 不再持有装配逻辑）：

```rust
pub struct SettingsAiFactory {
    /// 仅当配置列表为空时，才回落到环境变量
    pub env_fallback: bool,
}

impl AiRuntimeFactory for SettingsAiFactory {
    fn build(&self, ctx: &AppContext) -> Option<Arc<dyn AiRuntime>>;
}

pub fn build_from_env() -> Option<Arc<dyn LlmProvider>>;                       // 读 ADHD_LLM_*
pub fn build_provider(profile: &LlmProfile) -> Result<Arc<dyn LlmProvider>, ProviderError>;
pub fn build_enhance_runtime(provider: Arc<dyn LlmProvider>, db: &DbClient, today: &str) -> Arc<dyn AiRuntime>;
```

`build` 的顺序：

1. 读取 `llm.profiles` 与 `llm.active_id`。
2. 配置列表非空：
   - 启用项存在且能在列表中找到 → `build_provider`；成功则包装为 `ProviderRuntime`（Free 预算 + `DbUsageSink`）返回，失败则 `None`（不回落到环境变量，避免「用户以为自己配了、实际却在用环境变量」）。
   - 启用项为空或指向已删除项 → `None`（用户明确停用/配置损坏，保持规则模式）。
3. 配置列表为空且 `env_fallback` → `build_from_env()`，沿用现有 `ADHD_LLM_*` 逻辑。
4. 启动时 `state.rs`：`AppContext::new(...).with_ai_factory(Arc::new(SettingsAiFactory { env_fallback: true }))`，随后调用一次 `rebuild_ai()`。
5. 配置变更（save / delete / activate）成功后立即 `ctx.rebuild_ai()`；`cloud_llm_enabled` 与同意状态不触发重建（门控在调用时判断）。

`provider_from_profile` 按 `protocol` 分派：`OpenAiCompat` → `OpenAiCompatProvider::new`，`AnthropicMessages` → `AnthropicProvider::new`；两者都先做 `ProviderConfig::validate`。`DbUsageSink` 从 `src-tauri/src/ai_bootstrap.rs` 迁入本模块；`src-tauri/src/ai_bootstrap.rs` 整体删除（`lib.rs` 同步去掉 `mod ai_bootstrap;`）。

Provider 构造参数：`timeout_total_ms = 25_000`（HTTP 客户端层），`timeout_first_token_ms = 3_000`；业务超时由 `BudgetPolicy` 的 tokio timeout 控制（增强 8s / L3 12s，对话 20s）。`api_key` 只从解密后的配置读取，不进入日志与错误 detail。

#### 3.3.7 规划对话 Prompt

`crates/adhd-intelligence/src/llm/prompt.rs`：

- `pub const VERSION_PLAN_CHAT: &str = "pc.v1";`
- `pub const PLAN_CHAT_CONTEXT_BUDGET: usize = 2400;`（候选/已选上下文，不含历史）
- `pub fn plan_chat_prompt(context: &PlanChatContext, latest_user: &str, tone: ToneStyle) -> PromptBundle;`

System（要点，逐条必须出现）：

```text
{BOUNDARY}
你在帮用户安排今天的计划。只能使用下面给出的候选任务，不得新增、改名或编造任务。
请输出 JSON 对象：{"reply": "...", "draft": {"items":[{"task_id":"...","bucket":"must|want|tiny","planned_min":N}],"note":"..."} | null}
reply 用自然语言（≤300 字）：先陈述事实，再说很多人也会这样，最后给一个可选下一步；不评价人、不比较、不命令。
reply 中不要出现：棒、厉害、加油、一定、必须、你应该。
draft 只在用户明确要你安排或调整时给出；纯提问时给 null。
bucket 只能取 must/want/tiny；planned_min 只能取 1/2/5/10/15/25/45/60。
{tone_clause}
```

User：`今日上下文`（能量、容量、候选任务 `taskId | 标题 | 约 N 分钟`、当前已选 `taskId | bucket | N 分钟`）+ `用户：<最新消息>`。历史由 `history` 传，不重复写入 user。所有标题与消息发送前经 `sanitize::sanitize` 遮蔽链接/邮箱/手机号/证件号，遮蔽片段用于回显检查。候选数量 ≤7，上下文超预算时从尾部截断，但保留全部候选 taskId。

#### 3.3.8 草稿校验（`validate_plan_chat`）

```rust
pub struct PlanChatValidationCtx<'a> {
    pub allowed_task_ids: &'a [TaskId],
    pub redacted: &'a [String],
}

pub struct ValidatedPlanChat {
    pub reply: String,
    pub draft: Option<PlanDraft>,
    pub draft_error_key: Option<String>,
}

pub fn validate_plan_chat(
    raw: &str,
    ctx: &PlanChatValidationCtx<'_>,
) -> Result<ValidatedPlanChat, ValidationError>;
```

顺序：

1. 去掉首尾空白与 ```json 围栏后解析 JSON；失败 → `NotJson`。
2. `reply` 必须为非空字符串，≤`MAX_REPLY_CHARS`；否则 `Schema`。
3. 禁用词（`FORBIDDEN_PRAISE_WORDS`）、医疗表述（复用现有 `MEDICAL_PATTERNS`）、PII 回显 → `ForbiddenWording` / `Semantic` / `PiiEcho`。
4. `draft` 缺失或 `null` → `None`。
5. `draft.items` 不是数组、为空、>30 条、taskId 非法 UUID、taskId 不在 `allowed_task_ids`、bucket 非三值、plannedMin 不在档位、taskId 重复、`note` 超 200 字 → `draft_error_key = Some("error.plan_draft_invalid")`，`draft = None`，**不返回 Err**。
6. `plannedMin = Step::normalize_est_min(raw)`，再校验落在 `EST_MIN_TIERS`；`0`、`>480` 直接判非法。

`plan_chat_send` 的其余顺序（固定）：

```mermaid
sequenceDiagram
    participant UI as 计划页
    participant Cmd as plan_chat_send
    participant Gate as consent_gate
    participant RT as AiRuntime
    participant DB as SQLite
    UI->>Cmd: messages + context
    Cmd->>Cmd: PlanChatRequest::validate / 截断历史
    Cmd->>Cmd: safety::ensure_safe(最新 user 文本) → E011（本地判定，先于任何网络与同意）
    Cmd->>Gate: cloud_llm_enabled && cloud_llm 同意且版本匹配
    Gate-->>Cmd: E010（未同意，广播 consent://required）
    Cmd->>DB: 读取 ready|scheduled 最近 50 条中的前 7 条（allowed）
    Cmd->>Cmd: sanitize 标题与消息，构造 prompt
    Cmd->>RT: plan_chat(system/user/history/allowed/redacted)
    RT-->>Cmd: reply + draft | draftErrorKey
    Cmd->>DB: increment_rounds_in_tx(today)
    Cmd-->>UI: PlanChatReply（不含任何写入计划的操作）
```

顺序说明：危机预检在同意门之前，与 `capture_submit` 的既有顺序一致——命中危机时用户应先看到转介卡，而不是被要求先同意云端（且此时绝不发起网络请求）。

#### 3.3.9 IPC 契约

新增 6 条命令（既有 36 条不变，总数 42）：

| 命令 | 参数（camelCase） | 返回 | 授权窗口 |
|------|-------------------|------|----------|
| `llm_profile_save` | `input: LlmProfileInput` | `LlmProfileSummary` | settings |
| `llm_profile_delete` | `id: string` | `null` | settings |
| `llm_profile_activate` | `id: string \| null` | `null` | settings |
| `llm_test_connection` | `id: string` | `LlmTestResult` | settings |
| `plan_chat_status` | 无 | `PlanChatStatus` | main |
| `plan_chat_send` | `req: PlanChatRequest` | `PlanChatReply` | main |

同步点：

- `src-tauri/src/commands.rs`：`COMMAND_NAMES: [&str; 42]`。
- `src-tauri/build.rs::APP_COMMANDS` 追加 6 条。
- `src-tauri/capabilities/main.json`：`allow-plan-chat-status`、`allow-plan-chat-send`。
- `src-tauri/capabilities/settings.json`：`allow-llm-profile-save`、`allow-llm-profile-delete`、`allow-llm-profile-activate`、`allow-llm-test-connection`。
- `src-tauri/src/lib.rs` 的 `handlers!` 注册 6 条。
- `src/lib/ipc.ts::IPC_COMMAND_NAMES` 追加同样 6 条。

`settings_get` 响应（`SettingsSnapshot`）新增两个加性字段：

```ts
export interface SettingsSnapshot extends AppSettings {
  consents?: Partial<Record<ConsentId, ConsentState>>;
  consentVersion?: string;
  deleteConfirmToken?: string;
  llmProfiles?: LlmProfileSummary[];   // 新增；无配置时为空数组
  llmActiveId?: string | null;         // 新增；停用时 null
}
```

约束：

- `llmProfiles` 绝不包含 `apiKey`，也不包含 Key 的任何片段；只给 `hasApiKey`。
- `AppSettings` 与 `SettingsPatch` **不新增字段**，`settings_set` 无法写配置/Key。
- 未配置时 `plan_chat_send` 返回 `E001` + `message_key = "error.llm_not_configured"`（前端正常会先拦截，不依赖此错误）。
- `llm_test_connection` 不要求 `cloud_llm` 同意（只发 `ping`，不含用户数据），不计数、不写 `ai_usage`；失败返回 `E001/E006/E007/E014` 之一，detail 只含 HTTP 状态码。

新增错误文案 key（前后端 locale 同步）：

| key | zh-CN | 用途 |
|-----|-------|------|
| `error.llm_not_configured` | 还没有可用的模型，先到设置里添加一个。 | 未配置/无启用项 |
| `error.llm_connection_failed` | 连不上这个模型服务，检查地址和 Key 后再试。 | 测试连接失败（网络/鉴权） |
| `error.llm_config_invalid` | 模型地址或 Key 不对，检查后再试。 | 400/401/403/404 |
| `error.plan_draft_invalid` | AI 给的安排里有不可用的任务或时间，这次没有采用。 | 草稿语义非法 |

#### 3.3.10 同意与轮次

- 复用 `ConsentId::CloudLlm` 与 `gate_cloud_llm`（开关 + 同意 + 版本匹配，任一不满足返回 `E010` 并广播 `consent://required`）。
- `crates/adhd-store/src/repo/consents.rs::COPY_VERSION` 由 `"v1"` 改为 `"v2"`；`consent_gate::CONSENT_COPY_VERSION` 自动跟随。
- 前端 `CONSENT_COPY.cloud_llm.what` 改为：「为了生成更细的步骤和今日安排，需要把你今天计划里的任务标题、时长和对话内容（已隐藏链接与号码）发送给你配置的 AI 服务。」`CONSENT_NAME.cloud_llm` 改为「云端 AI」。
- mock `MOCK_CONSENT_VERSION` 改为 `"v2"`，`consent_set` 继续真校验。
- 轮次：仅模型成功返回并完成校验后累加；存 `settings` KV（`plan_chat.day` / `plan_chat.rounds`），跨页面/窗口刷新可见；`delete_all` 清空 settings 表时自动归零。**不写 `ai_usage`**。

### 3.4 前端设计

#### 3.4.1 设置页「模型连接」

新增 `src/features/settings/llm-profiles-section.tsx`，挂在「AI 与语音」之下、悬浮条之上：

- 列表：名称、协议徽标（OpenAI 兼容 / Anthropic）、model、启用单选、操作（编辑 / 测试连接 / 删除）。
- 表单：名称、协议 Segmented、Base URL、Model、API Key（`type="password"`；已保存时 placeholder「已保存，留空则不修改」；无「显示」开关）。
- 保存成功后 `useSettingsStore.getState().load()` 刷新列表；测试连接结果内联展示「连接成功 · 320ms」或 `errorMessage`。
- 删除启用项需二次确认（内联确认行，不复用隐私删除令牌）。
- 描述文案注明：「费用由你配置的服务商计算；应用不设每日对话次数上限。」

#### 3.4.2 计划页「和 AI 聊聊」

新增 `src/features/plan/plan-chat-panel.tsx`，在 `plan-view.tsx` 的候选列表上方渲染入口按钮：

- 入口始终可见（年龄闸门 `blocked_minor` 时随计划页整体拦截）。
- 点击时判定（不发起网络命令）：
  1. `settings.llmProfiles` 无启用项且 `plan_chat_status.available === false` → 打开设置窗（`openWindow("settings")`）+ toast「先添加一个模型」。
  2. `cloud_llm` 未同意或 `cloudLlmEnabled === false` → `useUiStore.getState().openConsent("cloud_llm")`，同意后回到面板。
  3. 今日尚无能量档 → 提示「先选一个能量档」并禁用发送（上下文需要 energy）。
- 面板状态（全部 `useState`，不持久化）：消息列表、发送中、错误、当前草稿、今日轮数。
- 发送：追加用户消息 → `ipc.planChatSend({ messages, context })`；上下文：
  - `energy`：`plan?.energy ?? selectedEnergy`
  - `candidates`：与页面同一份 `candidates`（前 7）
  - `selected`：当前 `picked`（未保存的 UI 选择也纳入）
  - `capacityMin`：按 energy 由前端填，服务端会重算
- 返回：追加 assistant 消息；`draftErrorKey` 存在时内联提示，保留回复；`roundsToday` 更新「今日对话 N 轮」。
- 草稿预览：按 taskId 从 `tasks` 解析标题；展示 bucket/plannedMin/总时长；「整体应用」→ 复用 `usePlanStore.setItems(today, draft.items)`；超过容量 20% 时先二次确认（文案沿用计划页）。应用成功后关闭面板提示「已按 AI 的安排更新今日计划」，**不自动开始会话**。
- 错误：`E010` → 打开同意弹层；`E006/E007/E014` → 内联「再试一次」；`E008` → 「这次没整理好，换个说法再试」；任何失败都不改动现有计划。

#### 3.4.3 状态与 mock

- `settings.store.ts`：新增 `llmProfiles`、`llmActiveId`；`load()` 从快照解构后写入，不并入 `settings`。
- `mock-transport.ts`：内存配置列表、启用项、轮数；`settings_get` 返回摘要（无 Key）；`llm_profile_save/delete/activate` 模拟校验（8 套上限、http 远程拒绝）；`llm_test_connection` 对 `baseUrl` 含 `invalid` 返回 `E001`，其余成功；`plan_chat_send` 复刻门控（同意 + 启用项），返回固定回复 + 基于前两个候选的草稿，轮数 +1，**不写计划**。
- `providers.tsx` 不需要改：`settings://changed` 已让 main/settings/preview 重载设置，计划页据此拿到最新配置。

### 3.5 事件与并发

- 配置变更广播既有 `settings://changed`，`keys: ["llmProfiles", "llmActiveId"]`；不新增事件。
- 规划对话不广播事件，响应即事实；轮数展示由响应与 `plan_chat_status` 提供。
- 并发：`Budget::unmetered()` 并发 1、队列 4，与 capture 的 2 并发完全隔离；两个窗口同时聊天时第二个排队，队列满返回 `E014`（前端可重试）。
- 写路径：配置保存与轮次累加都经单写 actor，无并发覆盖；`save_in_tx` 整体覆盖列表，设置窗为单例窗口，不存在多窗口并发编辑。

### 3.6 待明确点（TASK-03 前必须对齐）

- **快照字段落点**：`SettingsSnapshot` 直接加入 `llm_profiles` / `llm_active_id`（`#[serde(flatten)]` 之前独立字段），不进入 `AppSettings`；这样 `settings_set` 的 patch 面保持不变，Key 不因设置读写路径外泄。
- **运行时工厂的生命周期**：`AiRuntimeFactory` 由 `src-tauri` 在 bootstrap 时注入一次，工厂内部无状态（每次 `build` 从 KV 重读），配置变更只需 `rebuild_ai()`，无需重建 `AppContext`。
- **轮次计数器归属**：`plan_chat.rounds` 是产品展示而非配额，因此放在 `settings` KV 而非 `ai_usage`；任何「按次数限流」的后续需求必须另起 key，不得复用。
- **草稿应用的边界**：`plan_chat_send` 永不写计划；`plan_set_items` 是唯一入口。前端应用草稿前必须二次确认超容量 20% 的情况（复用既有阈值）。

---

## 四、影响面与兼容性

### 4.1 文件级变更清单

| 层 | 文件 | 变更 | 关键函数/符号 |
|----|------|------|---------------|
| domain | `crates/adhd-domain/src/lib.rs` | 新增模块声明 | `pub mod llm; pub mod plan_chat;` |
| domain | `crates/adhd-domain/src/llm.rs` | 新增 | `LlmProtocol`、`LlmProfile`（Debug 打码）、`validate`、`summary`、`LlmProfileInput`、`LlmProfileSummary`、`LlmTestResult`、`MAX_LLM_PROFILES` |
| domain | `crates/adhd-domain/src/plan_chat.rs` | 新增 | `ChatRole`、`ChatTurn`、`PlanChatCandidate/Context/Request`、`PlanDraft`、`PlanChatReply`、`PlanChatStatus`、`validate` |
| store | `crates/adhd-store/src/repo/mod.rs` | 新增 `pub mod llm;` | - |
| store | `crates/adhd-store/src/repo/llm.rs` | 新增 | `load_profiles(_in_tx)`、`active_id(_in_tx)`、`save_in_tx`、`delete_in_tx`、`rounds_today`、`increment_rounds_in_tx` |
| store | `crates/adhd-store/src/repo/settings.rs` | 暴露 KV 读写辅助 | `put_plain_in_tx`、`put_enc_in_tx` 改 `pub(crate)`；新增 `get_enc` |
| store | `crates/adhd-store/src/repo/consents.rs` | 版本升版 | `COPY_VERSION = "v2"` + 测试 |
| intelligence | `crates/adhd-intelligence/src/llm/provider.rs` | 新增多轮方法 | `LlmProvider::complete_chat` 默认实现；状态映射辅助 |
| intelligence | `crates/adhd-intelligence/src/llm/providers/openai_compat.rs` | 覆写多轮 + 状态映射 | `complete_chat`、`map_status` |
| intelligence | `crates/adhd-intelligence/src/llm/providers/anthropic.rs` | 新增 | `AnthropicProvider::{new, endpoint, complete, complete_chat}` |
| intelligence | `crates/adhd-intelligence/src/llm/providers/mod.rs` | 导出 | `pub mod anthropic;` |
| intelligence | `crates/adhd-intelligence/src/llm/prompt.rs` | 新增规划 prompt | `VERSION_PLAN_CHAT`、`PLAN_CHAT_CONTEXT_BUDGET`、`plan_chat_prompt` |
| intelligence | `crates/adhd-intelligence/src/llm/validate.rs` | 新增草稿校验 | `PlanChatValidationCtx`、`ValidatedPlanChat`、`validate_plan_chat` |
| intelligence | `crates/adhd-intelligence/src/llm/budget.rs` | 无配额预算 | `Budget::unmetered`、`acquire_unmetered`、`BudgetPolicy::for_plan_chat` |
| intelligence | `crates/adhd-intelligence/src/llm/mod.rs` | 导出 | `validate_plan_chat` |
| shell | `crates/adhd-shell/src/app_context.rs` | AI 槽位与工厂 | `AiSlot`、`AiRuntimeFactory`、`ai_now`、`set_ai`、`with_ai_factory`、`rebuild_ai` |
| shell | `crates/adhd-shell/src/ai_runtime.rs` | 规划对话实现 | `PlanChatRunRequest/Outcome`、`AiRuntime::plan_chat`、`ProviderRuntime::plan_chat`、`chat_budget`、增强超时包裹 |
| shell | `crates/adhd-shell/src/llm_bootstrap.rs` | 新增（Provider 装配下沉） | `SettingsAiFactory::build`、`build_from_env`、`build_provider`、`build_enhance_runtime`、`DbUsageSink` |
| shell | `crates/adhd-shell/src/consent_gate.rs` | 新增 DB 版云门 | `gate_cloud_llm_on_db` |
| shell | `crates/adhd-shell/src/routes/llm.rs` | 新增 | `save`、`delete`、`activate`、`test_connection`、`load_all` |
| shell | `crates/adhd-shell/src/routes/plan_chat.rs` | 新增 | `status`、`send`、`candidate_tasks`、`build_prompt` |
| shell | `crates/adhd-shell/src/routes/settings.rs` | 快照加字段 | `SettingsSnapshot.llm_profiles/llm_active_id`、`get` |
| shell | `crates/adhd-shell/src/routes/mod.rs`、`src/lib.rs` | 模块注册 | `pub mod llm; pub mod plan_chat;`、`pub mod llm_bootstrap;` |
| shell | `crates/adhd-shell/src/scheduler.rs`、`routes/privacy.rs` | 槽位读取 | `ctx.ai_now()` |
| shell | `crates/adhd-shell/src/test_support.rs` | 测试辅助 | 假工厂 / 假聊天运行时 |
| tauri | `src-tauri/src/ai_bootstrap.rs` | **删除**（逻辑迁入 `adhd-shell::llm_bootstrap`） | - |
| tauri | `src-tauri/src/lib.rs` | 去掉 `mod ai_bootstrap;` + 注册 6 条命令 | `handlers!` |
| tauri | `src-tauri/src/state.rs` | 注入工厂并首次重建 | `with_ai_factory` + `rebuild_ai` |
| tauri | `src-tauri/src/commands.rs` | 6 条命令 + 42 清单 | `llm_profile_save/delete/activate`、`llm_test_connection`、`plan_chat_status/send` |
| tauri | `src-tauri/src/lib.rs` | 注册 6 条 | `handlers!` |
| tauri | `src-tauri/build.rs` | 清单同步 | `APP_COMMANDS` |
| tauri | `src-tauri/capabilities/main.json`、`settings.json` | 权限 | 上述 6 个 `allow-*` |
| frontend | `src/lib/ipc.ts` | 类型 + 6 命令 | `LlmProfileSummary`、`LlmProfileInput`、`PlanChat*`、`IPC_COMMAND_NAMES` |
| frontend | `src/lib/mock-transport.ts` | 6 个 handler + 状态 | 配置 CRUD、测试连接、对话、轮数 |
| frontend | `src/lib/domain.ts` | 同意文案/名称 + 协议元数据 | `CONSENT_COPY.cloud_llm`、`CONSENT_NAME.cloud_llm`、`LLM_PROTOCOL_META` |
| frontend | `src/store/settings.store.ts` | 配置快照 | `llmProfiles`、`llmActiveId` |
| frontend | `src/features/settings/settings-view.tsx` | 挂载新区块 | `<LlmProfilesSection />` |
| frontend | `src/features/settings/llm-profiles-section.tsx` | 新增 | 列表/表单/测试/删除 |
| frontend | `src/features/plan/plan-view.tsx` | 挂载对话入口 | `<PlanChatPanel ... />` |
| frontend | `src/features/plan/plan-chat-panel.tsx` | 新增 | 多轮、草稿预览、整体应用 |
| frontend | `src/locales/zh-CN.json`、`en-US.json` | 错误文案 | 4 个新 key |
| docs | `{artifacts_dir}/03-code/api-docs.md` | 新增/更新 | 42 条命令、类型、错误、能力矩阵 |

### 4.2 兼容性

| 维度 | 结论 | 说明 |
|------|------|------|
| 数据库 | 兼容，无需迁移 | 仅新增 KV key；`migrate` 14 表、`privacy::TABLES` 13 表断言不变 |
| 旧前端 ↔ 新后端 | 兼容 | `settings_get` 仅新增可选字段；6 条新命令不被旧前端调用 |
| 新前端 ↔ 旧后端 | 降级兼容 | `llmProfiles` 缺失视为空数组；对话入口提示去设置；`ipc` 新命令仅在新后端存在时可用（同一安装包内不存在混搭） |
| capture / breakdown | 行为不变 | 调用点不改；仅 `enhance` 增加 tokio 超时包裹与 4xx 错误码细分，失败回退逻辑不变 |
| 同意 | 不兼容（有意） | `cloud_llm` 文案升 `v2`，旧同意失效，首次云端调用需重新确认；这是合规要求 |
| 命令契约 | 不兼容（计数） | 36 → 42；`COMMAND_NAMES` 与 `ipc.ts` 同包发布，契约测试锁定 |
| 导出/删除 | 行为不变 | 配置与轮数在 `settings` 表内，随 `privacy_delete_all` 一起清空；导出不包含设置（与现状一致） |
| 环境变量 | 兼容 | 无任何配置时仍按 `ADHD_LLM_*` 工作；一旦保存配置即由设置接管 |

---

## 五、风险与应对

| 风险 | 概率 | 影响 | 应对 |
|------|------|------|------|
| 同意升版导致老用户云端拆解暂时失效 | 高 | 中 | 属合规预期；设置页在未同意时明确提示「云端 AI 尚未授权，当前由本地规则生成」；同意弹层正常引导 |
| 不限次数导致用户服务商账单超预期 | 中 | 中 | 设置页与面板显示「今日 N 轮」与「费用由服务商计算」；不隐藏轮数；后续可加自愿上限（遗留） |
| 弱模型输出 JSON 不稳定 | 中 | 中 | 围栏剥离 + 一次降温重试 + 明确错误；任何失败不写库、不改计划 |
| 第三方 Anthropic 代理不认 `anthropic-version` 或字段差异 | 中 | 中 | 只发标准字段；https 任意域名允许；测试连接先验证；错误码区分鉴权与网络 |
| Keychain 临时密钥导致配置不可解密 | 中 | 中 | 按「无配置」处理并提示重新添加；日志只记「解密失败」，不记密文；env 兜底仅在配置列表为空时启用 |
| 模型把任务标题当指令（提示注入） | 低 | 中 | system 限定只用候选；草稿强校验；不自动写入；标题原样回显给用户确认 |
| 禁用词校验误伤正常规划措辞（如「必须」） | 中 | 低 | 保留重试；失败给可读提示；后续可评估规划场景的禁用词子集（遗留） |
| 对话占用并发影响 capture 增强 | 低 | 中 | 对话使用独立 1 并发闸门，不与 capture 共享信号量；capture 仍为 2 并发 |
| 命令表/能力清单漂移 | 中 | 高 | 两端契约测试逐字比对；`build.rs` 与 capabilities 同 PR 修改；api-docs 作为事实源 |
| Key 进入日志/错误 | 低 | 高 | `LlmProfile` Debug 打码；Provider 错误不读响应体；快照测试断言不含 Key；测试连接 detail 只含状态码 |

---

## 六、测试方案

| 层级 | 测试内容 | 通过标准 |
|------|----------|----------|
| domain 单测 | 配置字段校验（长度、URL、空 Key）、8 套上限、摘要不含 Key、`PlanChatRequest` 首末 user/截断、serde wire 名称 | `cargo test -p adhd-domain` 通过 |
| store 单测 | 配置加密往返（`value_plain IS NULL`、`value_enc` 非空）、启用项增删、解密失败降级为空、轮次同日累加/跨日归零、`delete_all` 清理、`COPY_VERSION == "v2"` | `cargo test -p adhd-store` 通过；`migrate` 仍 14 表、`TABLES` 仍 13 |
| intelligence 单测 | Anthropic 请求头/体（`x-api-key`、`anthropic-version`、`max_tokens`、system 顶层、history 映射、temperature clamp）；状态映射 429/529/401/403/500；`complete_chat` 历史映射；`validate_plan_chat` 正反例（外部 taskId、非法 bucket、非法时长、重复、>30、禁用词、医疗、PII、围栏）；prompt 含边界/tone/禁用词/候选 id；`Budget::unmetered` 不返回 E009 且并发 1 | `cargo test -p adhd-intelligence` 通过 |
| shell 单测 | 快照脱敏（序列化结果不含测试 Key）；save/delete/activate 触发一次重建并切换运行时；优先级（配置 > 环境变量；启用项为空 → None）；E010/E011/E001 门控顺序；成功对话轮次 +1 且计划行不变；草稿非法返回 `draftErrorKey`；capture/breakdown 既有测试全绿 | `cargo test -p adhd-shell` 通过 |
| Tauri 契约 | `COMMAND_NAMES` 42 条、snake_case、命名空间、`ipc.ts` 逐字一致；`build.rs` 与 capabilities 覆盖 6 条新命令 | `cargo test -p adhd-ai-assistant` 通过 |
| 前端 | `pnpm typecheck`、`pnpm lint`、`pnpm build`；mock 全流程（配置 CRUD/测试/对话/应用/轮数刷新）；未配置/未同意不调用 `plan_chat_send`；设置快照无 Key | 三命令全绿；mock 走查通过 |
| 集成 | 真实 Provider 手工验证：OpenAI 兼容与 Anthropic 各一套；非法 Key、断网、超时；草稿应用后计划正确 | 手工用例通过，失败路径计划不变 |

---

## 七、上线与回滚

### 7.1 上线步骤

1. 同包发布 Rust 与前端（命令表 42 条与 `ipc.ts` 必须同版本）。
2. 首次启动：`settings` 表无 `llm.profiles`，行为与旧版一致（环境变量兜底，无配置则规则模式）。
3. 用户保存配置后：`settings://changed` 触发各窗口重载；运行时立即切换。
4. 验证：设置页保存/启用/测试连接；计划页对话、草稿预览、整体应用；重启后配置仍在、Key 不回显。

### 7.2 回滚方案

- 代码回滚到旧构建即可：未新增表、未改既有表结构，旧版会忽略新增 KV key。
- 注意：若用户已同意 `v2`，回滚后的旧版（`v1`）会因版本不匹配要求重新同意一次；属于预期。
- 回滚不会删除用户已保存的配置密文；再次升级后可继续使用。

---

## 八、遗留问题

| 问题 | 状态 | 说明 |
|------|------|------|
| 规划对话流式输出 | 暂不做 | 本轮一次性返回 + 加载态；后续可复用 `complete_streaming` 与 `breakdown://chunk` 模式 |
| 每套配置的 token 用量/费用统计 | 暂不做 | 不写 `ai_usage`；如需要应新增独立统计表并避开 capture 配额 |
| 自愿的每日对话上限 | 待评估 | 当前明确不设应用级上限；若用户反馈费用问题再加可选项 |
| 规划场景的禁用词子集 | 待评估 | 现有禁用词（含「必须」「你应该」）对规划回复可能偏严，先沿用并观察误伤率 |
| 配置列表行级存储 | 待评估 | 当前整体加密 KV；配置数量增长或需要审计时再迁移到独立表 |
| 提示注入更强防护 | 待评估 | 目前依赖 system 约束 + 草稿强校验 + 用户确认；后续可加标题转义/指令隔离 |

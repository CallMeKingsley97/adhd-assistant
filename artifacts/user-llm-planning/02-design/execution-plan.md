---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-02
author: 架构师
date: 2026-11-30
run_mode: auto
---

# 执行计划：用户自带 LLM 接入今日计划

> 切分依据是层与职责边界，不是时间顺序。所有 PT 共享 `tech-design.md` §3.3 冻结的契约（类型、wire 名称、函数签名、命令表），彼此不读取对方源码；单 PT 编译失败在合并后由集成验收统一校验。PT 之间无依赖，`files_whitelist` 全局互斥。

```yaml
task_slug: user-llm-planning
parallel_tasks:
  - id: PT-01
    title: 冻结领域契约：模型配置、规划对话请求/响应、协议枚举与校验
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/llm.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/plan_chat.rs
    pseudocode: |
      1. lib.rs 增加 `pub mod llm;` 与 `pub mod plan_chat;`，保持无 glob 重导出，避免与 settings/task 同名符号冲突。
      2. llm.rs 定义 LlmProtocol（serde rename 为 openai_compat / anthropic_messages）、LlmProfile、LlmProfileInput、LlmProfileSummary、LlmTestResult 与 MAX_LLM_PROFILES = 8。
      3. 手写 impl Debug for LlmProfile：base_url/model/protocol 正常输出，api_key 固定输出 "<redacted>"（对齐 ProviderConfig 的既有约束）。
      4. LlmProfile::validate：name trim 后 1..=40、model 1..=80、base_url 去尾斜杠后 1..=200 且以 https:// 或 http://127.0.0.1 / http://localhost 开头、api_key 1..=200；错误统一 E001，detail 只允许出现字段名与长度。
      5. LlmProfile::summary(active: bool) 生成 LlmProfileSummary，has_api_key = !api_key.is_empty()，不输出 Key 的任何字符片段。
      6. plan_chat.rs 定义 ChatRole、ChatTurn、PlanChatCandidate、PlanChatContext、PlanChatRequest、PlanDraft、PlanChatReply、PlanChatStatus，以及 MAX_CHAT_MESSAGES=12 / MAX_MESSAGE_CHARS=1000 / MAX_REPLY_CHARS=1200 / MAX_DRAFT_ITEMS=30。
      7. PlanChatRequest::validate：messages 非空、首条与末条必须 User、每条 trim 后 1..=1000；selected 的 planned_min 先用 Step::normalize_est_min 归一化再校验落在 EST_MIN_TIERS；capacity_min 只接受服务端重算，不在 domain 做信任判断。
      8. 单测覆盖：wire 名称、Debug 打码、URL 四类取值、长度边界、请求校验正反例（首条 assistant / 末条 assistant / 空消息 / 超长 / 非法 planned_min）。
    acceptance:
      - "cargo test -p adhd-domain 通过，且新增模块无 clippy 警告"
      - "LlmProfile 的 Debug 输出不含 api_key 明文，且包含 <redacted>"
      - "LlmProtocol 序列化为 \"openai_compat\" 与 \"anthropic_messages\" 两个字面量"
      - "PlanChatRequest::validate 对首条/末条为 assistant、空消息、超过 1000 字的消息均返回 E001"
      - "planned_min 为 3 时归一化为 2，为 0 或 481 时返回 E001"

  - id: PT-02
    title: 存储层：模型配置加密 KV、启用项、每轮计数与同意版本升版
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/mod.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/llm.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/settings.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/consents.rs
    pseudocode: |
      1. repo/mod.rs 增加 `pub mod llm;`。
      2. settings.rs 把 put_plain_in_tx / put_enc_in_tx 提升为 pub(crate)，并新增 pub(crate) get_enc(conn 或 tx, crypto, key) 供 llm.rs 复用；不改变现有 apply_patch_in_tx 行为。
      3. repo/llm.rs 定义 keys：LLM_PROFILES = "llm.profiles"（value_enc）、LLM_ACTIVE_ID = "llm.active_id"（value_plain）、PLAN_CHAT_DAY = "plan_chat.day"、PLAN_CHAT_ROUNDS = "plan_chat.rounds"；全部 ≤64 字符。
      4. load_profiles / load_profiles_in_tx：读取并解密 llm.profiles；解密失败或 JSON 解析失败按空列表处理并 tracing::warn（只记 key 名，不记密文与内容）。
      5. save_in_tx(tx, crypto, profiles, active_id, now)：先校验 profiles.len() <= 8 且每条 LlmProfile::validate，再整体覆盖 llm.profiles 与 llm.active_id；active_id 为 None 时执行 DELETE 而不是写入空串。
      6. delete_in_tx(tx, crypto, id, now)：加载 → 移除 → 若被删项是启用项则把 active_id 置 None → 调 save → 返回剩余列表；id 不存在时返回 E001。
      7. rounds_today(conn, day) 读 plan_chat.day/rounds，日期不符返回 0；increment_rounds_in_tx 在同一事务内判断日期，跨日先归零再 +1，返回新计数。
      8. consents.rs 的 COPY_VERSION 由 "v1" 改为 "v2"，同步更新该文件内断言；不改表结构、不改 migrations。
      9. 单测：加密往返（value_plain 为 NULL、value_enc 非空）、启用项增删、解密失败降级为空、同日累加与跨日归零、第 9 套配置被拒。
    acceptance:
      - "cargo test -p adhd-store 通过"
      - "写入配置后 settings 表中 llm.profiles 行 value_plain 为 NULL 且 value_enc 非空"
      - "删除启用项后 llm.active_id 行不存在，剩余配置仍可解密读取"
      - "同日第二次 increment_rounds_in_tx 返回 2，传入不同 day 返回 1"
      - "COPY_VERSION == \"v2\"；migrate 仍建出 14 张表、privacy::TABLES 仍为 13 项"

  - id: PT-03
    title: 智能层：多轮 Provider 能力、Anthropic Messages Provider、规划 Prompt、草稿校验与无配额预算
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/mod.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/provider.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/providers/mod.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/providers/openai_compat.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/providers/anthropic.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/prompt.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/validate.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence/src/llm/budget.rs
    pseudocode: |
      1. provider.rs 新增 LlmProvider::complete_chat(req, history) 默认实现：把 history 按 "用户：/助手：" 前缀折叠进 user，再调用 complete；真实 Provider 必须覆写，默认实现只服务测试替身。
      2. provider.rs 增加 status_to_error(status) 辅助：429 与 529 → RateLimited；400/401/403/404 → Config；5xx → Server；其余非 2xx → Server；错误文本只含状态码，不读响应体。
      3. openai_compat.rs 覆写 complete_chat：messages = [system] + history 映射 + 当前 user；并把 4xx 从 Server 改走 status_to_error，其余行为与现状一致。
      4. providers/anthropic.rs 新增 AnthropicProvider：endpoint = {base_url 去尾斜杠}/messages；headers 为 x-api-key 与 anthropic-version: 2023-06-01；body 为 {model, max_tokens, system, messages, temperature}，temperature 取 temperature_percent/100 并 clamp 到 0..=1。
      5. AnthropicProvider 的 json_mode 处理：Anthropic 无 response_format，在 system 末尾追加「只输出 JSON 对象，不要输出任何额外文字」；响应取 content 数组中第一个 type == "text" 的 text，usage.input_tokens/output_tokens 映射为 prompt_tokens/completion_tokens，缺失 text 块视为 Malformed。
      6. prompt.rs 新增 VERSION_PLAN_CHAT = "pc.v1"、PLAN_CHAT_CONTEXT_BUDGET = 2400 与 plan_chat_prompt(context, latest_user, tone)：system 带 BOUNDARY、候选任务约束、JSON 形状与禁用词，user 由能量/容量/候选/已选 + 最新消息组成，超预算从尾部截断但保留全部候选 taskId。
      7. validate.rs 新增 validate_plan_chat(raw, ctx) 与 PlanChatValidationCtx / ValidatedPlanChat：剥 ```json 围栏 → 解析 → reply 长度与禁用词/医疗/PII 检查 → draft 缺失返回 None → 草稿语义非法时返回 draft=None + draft_error_key="error.plan_draft_invalid" 而不是 Err。
      8. validate_plan_chat 的草稿规则：items 为空、非数组、>30 条、taskId 非法 UUID、taskId 不在 allowed_task_ids、bucket 非 must/want/tiny、planned_min 不在 EST_MIN_TIERS、taskId 重复、note 超 200 字 → 全部判为草稿非法。
      9. budget.rs 新增 Budget::unmetered()（quota = u32::MAX、并发 1、队列 4）与 acquire_unmetered()（不判配额、只抢并发），以及 BudgetPolicy::for_plan_chat() 返回 total_timeout = 20s、max_retries = 1。
      10. llm/mod.rs 导出 validate_plan_chat 与 PlanChatValidationCtx；单测覆盖请求头/体、429/529 映射、history 映射、草稿全部非法分支与围栏解析。
    acceptance:
      - "cargo test -p adhd-intelligence 通过"
      - "AnthropicProvider 请求包含 x-api-key 与 anthropic-version: 2023-06-01，且 system 为顶层字段、messages 中不含 system"
      - "HTTP 429 与 529 均映射为 RateLimited，401/403 映射为 Config"
      - "validate_plan_chat 对引用候选外 taskId、bucket=later、planned_min=7、重复 taskId、31 条草稿均返回 draft=None 且 draft_error_key 非空"
      - "validate_plan_chat 对 response_schema 式围栏 ```json ... ``` 能正常解析"
      - "Budget::unmetered 连续 acquire 100 次不返回 E009，且第 2 个并发请求排队"

  - id: PT-04
    title: 应用层与装配：可重建 AI 槽位、配置/对话路由、快照脱敏、6 条 Tauri 命令与 ACL
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/app_context.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/llm_bootstrap.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/consent_gate.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/mod.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/llm.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/settings.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/privacy.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/scheduler.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/test_support.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/ai_bootstrap.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/state.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/commands.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/build.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/capabilities/main.json
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/capabilities/settings.json
    pseudocode: |
      1. app_context.rs 新增 AiSlot（Arc<RwLock<Option<Arc<dyn AiRuntime>>>>，提供 get/set）与 AiRuntimeFactory trait；AppContext.ai 字段改为 AiSlot，提供 ai_now()/set_ai()/with_ai()/with_ai_factory()/rebuild_ai()，with_ai 保持原签名以兼容既有测试。
      2. ai_runtime.rs 新增 PlanChatRunRequest / PlanChatOutcome 与 AiRuntime::plan_chat 默认实现（返回 E015）；ProviderRuntime 增加 chat_budget = Budget::unmetered()。
      3. ProviderRuntime::plan_chat：acquire_unmetered → complete_chat → tokio::time::timeout(20s) → validate_plan_chat；失败降温重试 1 次；不调用 UsageSink、不写 ai_usage。
      4. ProviderRuntime::enhance 在每次 provider.complete 外补 tokio::time::timeout(policy.total_timeout, ...)，保持 8s / L3 12s 的既有承诺；spawn_enhancement、scheduler、privacy 改用 ctx.ai_now()。
      5. llm_bootstrap.rs 新增 SettingsAiFactory（实现 AiRuntimeFactory）、build_from_env、build_provider（按 protocol 分派 OpenAI / Anthropic）、build_enhance_runtime 与从 src-tauri 迁入的 DbUsageSink；build 规则：有配置列表时只认启用项、失败或停用一律 None，配置列表为空且 env_fallback 时才读 ADHD_LLM_*。
      6. routes/llm.rs 实现 save/delete/activate/test_connection/load_all：save 用 LlmProfileInput 组装（id 为空则生成 UUIDv7，api_key 为 None 时沿用旧 Key），落库后 rebuild_ai 并广播 settings://changed keys = ["llmProfiles","llmActiveId"]；test_connection 只发 ping 文本，不要求 cloud_llm 同意、不计数。
      7. routes/plan_chat.rs 实现 status 与 send：send 顺序为 validate → safety::ensure_safe(最新 user 文本) → gate_cloud_llm_on_db（新增于 consent_gate.rs，复用 gate_on_db 口径）→ 服务端重算候选（最近 50 条 ready|scheduled 取前 7）→ sanitize 标题与消息 → ai.plan_chat → increment_rounds_in_tx → 返回 PlanChatReply；全程不调用 plans::set_items_in_tx。
      8. routes/settings.rs 的 SettingsSnapshot 增加 llm_profiles: Vec<LlmProfileSummary> 与 llm_active_id: Option<String>，get 中读取配置并标记 active；AppSettings 与 SettingsPatch 不新增字段。
      9. commands.rs 新增 6 条薄封装并把 COMMAND_NAMES 改为 [&str; 42]；lib.rs 的 handlers! 注册 6 条并删除 mod ai_bootstrap；build.rs 的 APP_COMMANDS 追加 6 条；main.json 加 allow-plan-chat-status/send，settings.json 加 allow-llm-profile-save/delete/activate 与 allow-llm-test-connection。
      10. state.rs 改为 AppContext::new(...).with_ai_factory(Arc::new(SettingsAiFactory { env_fallback: true })) 并调用 rebuild_ai()；删除 src-tauri/src/ai_bootstrap.rs。
      11. 单测：快照序列化不含测试 Key；保存/启用/删除后运行时切换一次；未同意返回 E010、危机返回 E011 且不调用 provider；成功对话轮次 +1 且 day_plans/plan_items 行数不变。
    acceptance:
      - "cargo test -p adhd-shell -p adhd-ai-assistant 通过（含既有 capture/breakdown 全量回归）"
      - "settings_get 序列化结果不含任何测试 Key 子串，llmProfiles[].hasApiKey 为 true"
      - "COMMAND_NAMES.len() == 42，且 ipc_ts_command_list_matches_handlers 通过"
      - "保存配置后 ctx.ai_now() 切换到新 Provider，删除启用项后为 None，且环境变量仍存在时不回落"
      - "plan_chat_send 在未同意时返回 E010 并广播 consent://required，命中危机时返回 E011 且不调用 AiRuntime::plan_chat，危机优先于同意返回"
      - "plan_chat_send 成功返回后 day_plans/plan_items 数据未变化，plan_chat.rounds 加 1，且 ai_usage 未新增行"
      - "build.rs APP_COMMANDS 与 capabilities 覆盖 6 条新命令，cargo check 无 ACL 缺失告警"

  - id: PT-05
    title: 前端：设置页模型连接、计划页对话面板、IPC 类型、mock 与文案
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/ipc.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/mock-transport.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/domain.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/store/settings.store.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/settings/settings-view.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/settings/llm-profiles-section.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-view.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/plan/plan-chat-panel.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/locales/zh-CN.json
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/locales/en-US.json
    pseudocode: |
      1. ipc.ts 新增 LlmProfileSummary / LlmProfileInput / LlmProtocol / LlmTestResult / ChatTurn / PlanChatCandidate / PlanChatContext / PlanChatRequest / PlanDraft / PlanChatReply / PlanChatStatus，SettingsSnapshot 增加可选 llmProfiles 与 llmActiveId。
      2. ipc.ts 的 IPC_COMMAND_NAMES 追加 llm_profile_save、llm_profile_delete、llm_profile_activate、llm_test_connection、plan_chat_status、plan_chat_send（共 42 条），并在 ipc 对象中提供对应方法。
      3. mock-transport.ts 增加内存配置列表、启用项与轮数；settings_get 返回摘要（无 apiKey）；llm_profile_save 校验 8 套上限与远程 http 拒绝；llm_profile_delete/activate 维护启用项；llm_test_connection 对 baseUrl 含 invalid 返回 E001、否则成功；plan_chat_send 复刻同意与启用项门控，返回固定回复 + 基于前两个候选的草稿，轮数 +1，不改 state.plans。
      4. mock 的 fail 辅助增加第三个参数 messageKey，用于返回 error.llm_not_configured / error.llm_config_invalid / error.plan_draft_invalid 等新 key。
      5. domain.ts 的 CONSENT_COPY.cloud_llm.what 改为覆盖「任务标题、时长与对话内容会发送给你配置的 AI 服务」，CONSENT_NAME.cloud_llm 改为「云端 AI」；新增 LLM_PROTOCOL_META（openai_compat / anthropic_messages 的标签与说明）。
      6. settings.store.ts 增加 llmProfiles 与 llmActiveId 状态，load() 从快照解构写入，不并入 settings，避免给 AppSettings 塞非设置字段。
      7. llm-profiles-section.tsx 实现列表（名称/协议/model/启用单选/编辑/测试/删除）与表单（名称、协议 Segmented、Base URL、Model、API Key type=password，已保存时 placeholder「已保存，留空则不修改」）；保存与删除后调用 load() 刷新，测试结果显示耗时或 errorMessage，删除启用项需内联二次确认。
      8. settings-view.tsx 在「AI 与语音」Section 内挂载 <LlmProfilesSection />，并保留既有云端开关与同意引导逻辑不变。
      9. plan-chat-panel.tsx 实现入口与面板：未配置或未启用时打开设置窗并 toast；未同意时调用 openConsent("cloud_llm")；无能量档时禁用发送；发送调用 planChatSend，追加消息并更新「今日对话 N 轮」；草稿按 taskId 解析标题展示，整体应用复用 usePlanStore.setItems，超容量 20% 先二次确认，应用后不自动开始会话。
      10. plan-view.tsx 在候选列表上方渲染 <PlanChatPanel candidates={candidates} picked={picked} energy={energyChoice} capacity={capacity} />，不改动既有 energy/pick/overview 流程。
      11. plan-chat-panel.tsx 的错误分支：E010 打开同意弹层、E006/E007/E014 内联「再试一次」、E008 提示换个说法、draftErrorKey 存在时展示提示但保留回复；任何失败都不调用 setItems。
      12. locales/zh-CN.json 与 en-US.json 增加 error.llm_not_configured / error.llm_connection_failed / error.llm_config_invalid / error.plan_draft_invalid 四条文案；不新增事件、不改 providers.tsx。
    acceptance:
      - "pnpm typecheck、pnpm lint、pnpm build 均通过"
      - "IPC_COMMAND_NAMES 为 42 条且与后端 COMMAND_NAMES 逐字一致"
      - "mock 下完成配置新增/启用/测试/删除、对话两轮、草稿应用与轮数刷新，且 mock 的 settings_get 结果不含 apiKey 字段"
      - "未配置或未同意时点击入口不会调用 plan_chat_send（mock 计数器为 0）"
      - "草稿引用候选外 taskId 时展示提示并保留回复，plan store 的 plan 未被修改"
      - "CONSENT_COPY.cloud_llm.what 文本包含「任务标题」与「对话内容」"

  - id: PT-06
    title: 生成 API 接口文档（api-docs.md）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/user-llm-planning/03-code/api-docs.md
    pseudocode: |
      1. 读取本需求全部新增/修改的 handler 与命令注册：commands.rs、routes/llm.rs、routes/plan_chat.rs、routes/settings.rs、ipc.ts。
      2. 在既有 api-docs 结构上追加：模型配置 4 条命令、规划对话 2 条命令的完整契约（参数、返回、错误码、授权窗口）。
      3. 补充 SettingsSnapshot 新字段 llmProfiles/llmActiveId 的字段表与「永不回显 Key」约束。
      4. 补充 settings_get 与 consent_set 的版本变化（v1 → v2）、同意文案覆盖范围与失效后果。
      5. 补充错误码映射表新增条目（llm_not_configured / llm_connection_failed / llm_config_invalid / plan_draft_invalid），并逐条对上代码中的 error return 路径。
      6. 更新窗口授权矩阵：main 增加 plan_chat_status/plan_chat_send，settings 增加 4 条 llm_* 命令。
      7. 更新命令总数说明（36 → 42）与契约测试位置（commands.rs 的 COMMAND_NAMES / ipc_ts_command_list_matches_handlers）。
      8. 为 6 条新命令各写请求/响应 JSON 示例，示例中的 Key 一律用 "sk-***"，不得出现真实或测试用 Key。
    acceptance:
      - "api-docs.md 存在且非空"
      - "文档中 6 条新命令的名称与 commands.rs 的 COMMAND_NAMES 完全一致，无多余无遗漏"
      - "所有请求/响应字段与 domain struct 字段一一对应（camelCase），无自造字段"
      - "错误响应覆盖代码中所有 error return 路径：E001/E006/E007/E010/E011/E014/E015 均有说明"
      - "文档中不出现任何形如 sk- 后接真实字符的密钥，示例统一为 sk-***"
```

## 自检（Step 5.3）

| 检查项 | 结果 | 说明 |
|--------|------|------|
| Step A：files_whitelist 全局互斥 | PASS | 6 个 PT 的路径集合两两无交集；`ipc.ts` 只属于 PT-05，`settings.rs`（shell）只属于 PT-04，store 的 `repo/settings.rs` 与 shell 的 `routes/settings.rs` 是不同文件 |
| Step B：PT 数量 ≤ max_parallel_sub_developers（6） | PASS | 6 个 PT |
| Step C：每个 PT 的 pseudocode ≥ 5 行 | PASS | PT-01 8 行、PT-02 9 行、PT-03 10 行、PT-04 11 行、PT-05 12 行、PT-06 8 行 |
| Step D：API 文档 PT 存在 | PASS | PT-06，acceptance 含「api-docs.md 存在且非空」；本需求新增 6 条 IPC 命令（等价 HTTP API 契约变更），必须包含 |
| Step E：未指向 04-e2e/ 或 05-knowledge/ | PASS | 唯一 artifact 路径为 `03-code/api-docs.md` |

## 白名单覆盖核对（相对 tech-design §4.1）

| 层 | tech-design 列出的变更文件 | 对应 PT |
|----|---------------------------|---------|
| domain | `lib.rs`、`llm.rs`、`plan_chat.rs` | PT-01 |
| store | `repo/mod.rs`、`repo/llm.rs`、`repo/settings.rs`、`repo/consents.rs` | PT-02 |
| intelligence | `llm/mod.rs`、`provider.rs`、`providers/mod.rs`、`providers/openai_compat.rs`、`providers/anthropic.rs`、`prompt.rs`、`validate.rs`、`budget.rs` | PT-03 |
| shell | `app_context.rs`、`ai_runtime.rs`、`llm_bootstrap.rs`、`consent_gate.rs`、`lib.rs`、`routes/mod.rs`、`routes/llm.rs`、`routes/plan_chat.rs`、`routes/settings.rs`、`routes/privacy.rs`、`scheduler.rs`、`test_support.rs` | PT-04 |
| tauri | `ai_bootstrap.rs`（删除）、`state.rs`、`commands.rs`、`lib.rs`、`build.rs`、`capabilities/main.json`、`capabilities/settings.json` | PT-04 |
| frontend | `lib/ipc.ts`、`lib/mock-transport.ts`、`lib/domain.ts`、`store/settings.store.ts`、`features/settings/settings-view.tsx`、`features/settings/llm-profiles-section.tsx`、`features/plan/plan-view.tsx`、`features/plan/plan-chat-panel.tsx`、`locales/zh-CN.json`、`locales/en-US.json` | PT-05 |
| docs | `03-code/api-docs.md` | PT-06 |

未进入白名单且**确认不需要改动**的文件：`crates/adhd-domain/Cargo.toml`（无新依赖）、`crates/adhd-store/src/migrate.rs` 与 `migrations/0001_init.sql`（不新增表）、`crates/adhd-intelligence/src/llm/sanitize.rs`（复用）、`src/app/providers.tsx`（复用既有 `settings://changed`）、`src/lib/errors.ts`（新文案经后端下发的 `messageKey` 生效，`errorMessage` 已支持）、`src-tauri/tauri.conf.json`（不新增窗口）、`src/dev/preview-page.tsx`（新组件随既有 `SettingsView` / `MainShell` 渲染）。

## 合并后集成验收（不属于任一 PT）

1. `cargo test --workspace` 全绿；`cargo check --workspace` 无警告级 ACL 缺失。
2. `pnpm typecheck && pnpm lint && pnpm build` 全绿。
3. 契约三方一致：`commands.rs::COMMAND_NAMES`（42）== `ipc.ts::IPC_COMMAND_NAMES`（42）== `build.rs::APP_COMMANDS`（42），capabilities 覆盖 6 条新命令。
4. 手工走查：设置页配置两套（OpenAI 兼容 + Anthropic）→ 切换启用 → 测试连接 → 计划页对话 → 草稿预览 → 整体应用 → 重启后配置仍在且 Key 不回显。

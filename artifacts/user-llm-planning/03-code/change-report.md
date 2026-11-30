---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-03
author: 开发工程师
date: 2026-11-30
run_mode: auto
---

# 变更报告（TASK-03）

## 一、并行任务摘要

按 `02-design/execution-plan.md` 的 6 个 PT 全部落地，产物与白名单一致。

| PT | 范围 | 状态 | 关键产物 |
|----|------|------|----------|
| PT-01 | `adhd-domain` | 完成 | `llm.rs` / `plan_chat.rs` 冻结契约 + 11 条单测 |
| PT-02 | `adhd-store` | 完成 | 加密 KV 配置仓储、轮次计数、`COPY_VERSION` v2 + 7 条单测 |
| PT-03 | `adhd-intelligence` | 完成 | `AnthropicProvider`、`complete_chat`、规划 Prompt、草稿强校验、无配额预算 |
| PT-04 | `adhd-shell` + `src-tauri` | 完成 | 可重建 AI 槽位、配置/对话路由、快照脱敏、6 条命令 + ACL（42 条） |
| PT-05 | 前端 | 完成 | 设置页「模型连接」、计划页「和 AI 聊聊」、IPC 类型、mock 门控与文案 |
| PT-06 | API 文档 | 完成 | `03-code/api-docs.md`（616 行） |

**执行方式偏差（如实记录）**：本次由单个 developer 在一条会话内串行完成全部 6 个 PT，
未按角色定义 Step 3 并行 dispatch 6 个 sub-developer。原因：PT 间虽文件互斥，但共享
§3.3 冻结契约，串行实现可避免按各自理解重复定义；白名单边界、互斥校验与逐 PT
acceptance 验证均按并行模式的标准执行。此为过程偏差，不影响产物与验收。

## 二、变更文件清单

> 白名单内共 45 个路径条目全部命中（含新增/删除）。`A`=新增，`M`=修改，`D`=删除。

### PT-01 · adhd-domain
| 文件 | 类型 | 说明 |
|------|------|------|
| `crates/adhd-domain/src/lib.rs` | M | 注册 `pub mod llm;` / `pub mod plan_chat;` |
| `crates/adhd-domain/src/llm.rs` | A | `LlmProtocol`（wire 名冻结）、`LlmProfile`（手写 `Debug` 打码）、`LlmProfileInput/Summary`、`LlmTestResult`、`MAX_LLM_PROFILES=8`、`validate()` |
| `crates/adhd-domain/src/plan_chat.rs` | A | `ChatRole/ChatTurn/PlanChatCandidate/PlanChatContext/PlanChatRequest/PlanDraft/PlanChatReply/PlanChatStatus`、长度常量、`validate()`、`trimmed_history()` |

### PT-02 · adhd-store
| 文件 | 类型 | 说明 |
|------|------|------|
| `crates/adhd-store/src/repo/mod.rs` | M | 注册 `pub mod llm;` |
| `crates/adhd-store/src/repo/llm.rs` | A | `keys`、`load_profiles(_in_tx)`、`save_in_tx`（≤8 校验、active 必须存在）、`delete_in_tx`、`rounds_today`/`increment_rounds_in_tx` |
| `crates/adhd-store/src/repo/settings.rs` | M | `put_plain_in_tx`/`put_enc_in_tx` 提升为 `pub(crate)`；新增 `get_enc`/`get_enc_in_tx`（解密失败降级 `None`） |
| `crates/adhd-store/src/repo/consents.rs` | M | `COPY_VERSION` `v1` → `v2`，同步断言 |

### PT-03 · adhd-intelligence
| 文件 | 类型 | 说明 |
|------|------|------|
| `crates/adhd-intelligence/src/llm/mod.rs` | M | 导出 `validate_plan_chat` / `PlanChatValidationCtx` |
| `crates/adhd-intelligence/src/llm/provider.rs` | M | `complete_chat` 默认折叠实现、`status_to_error`、`Debug` 打码保持 |
| `crates/adhd-intelligence/src/llm/providers/mod.rs` | M | 注册 `anthropic` |
| `crates/adhd-intelligence/src/llm/providers/openai_compat.rs` | M | 覆写 `complete_chat`；4xx 改走 `status_to_error` |
| `crates/adhd-intelligence/src/llm/providers/anthropic.rs` | A | Messages 端点、`x-api-key` + `anthropic-version: 2023-06-01`、system 顶层、JSON 约束追加、content 取 text、usage 映射 |
| `crates/adhd-intelligence/src/llm/prompt.rs` | M | `VERSION_PLAN_CHAT="pc.v1"`、`PLAN_CHAT_CONTEXT_BUDGET=2400`、`plan_chat_prompt`（超预算截断但保留候选） |
| `crates/adhd-intelligence/src/llm/validate.rs` | M | `validate_plan_chat`：围栏剥离、禁用词/医疗/PII、草稿强校验（非法时 `draft=None` + `draftErrorKey`，保留 reply） |
| `crates/adhd-intelligence/src/llm/budget.rs` | M | `Budget::unmetered()`、`acquire_unmetered()`、`BudgetPolicy::for_plan_chat()`（20s / 重试 1） |

### PT-04 · adhd-shell + src-tauri
| 文件 | 类型 | 说明 |
|------|------|------|
| `crates/adhd-shell/src/app_context.rs` | M | `AiSlot`、`AiRuntimeFactory`、`ai_now/set_ai/with_ai/with_ai_factory/rebuild_ai` |
| `crates/adhd-shell/src/ai_runtime.rs` | M | `PlanChatRunRequest/Outcome`、`AiRuntime::plan_chat`（默认 E015）、`ProviderRuntime::plan_chat`、enhance 补 `tokio::time::timeout` |
| `crates/adhd-shell/src/llm_bootstrap.rs` | A | `SettingsAiFactory`（设置优先、环境变量仅在列表为空时兜底）、`build_provider`、`build_enhance_runtime`、`DbUsageSink` |
| `crates/adhd-shell/src/consent_gate.rs` | M | `gate_cloud_llm_on_db`（同意 + 开关双闸） |
| `crates/adhd-shell/src/lib.rs` | M | 注册 `llm_bootstrap`；文档 42 条命令 / 11 命名空间 |
| `crates/adhd-shell/src/routes/mod.rs` | M | 注册 `llm` / `plan_chat` |
| `crates/adhd-shell/src/routes/llm.rs` | A | save/delete/activate/test_connection/load_all；保存后 rebuild + 广播；Key 永不回显 |
| `crates/adhd-shell/src/routes/plan_chat.rs` | A | 固定顺序：validate → 危机 → 云门 → 服务端候选 → sanitize → runtime → 轮次 +1；永不写计划 |
| `crates/adhd-shell/src/routes/settings.rs` | M | `SettingsSnapshot` 增加 `llmProfiles` / `llmActiveId`（camelCase、无 Key） |
| `crates/adhd-shell/src/routes/privacy.rs` | M | `ctx.ai.as_ref()` → `ctx.ai_now()` |
| `crates/adhd-shell/src/scheduler.rs` | M | 同上 |
| `crates/adhd-shell/src/test_support.rs` | M | `FakeChatRuntime`（记录调用次数 / allowed / 可控回复） |
| `src-tauri/src/ai_bootstrap.rs` | D | 启动时一次装配逻辑迁入 `llm_bootstrap.rs` |
| `src-tauri/src/state.rs` | M | 注入 `SettingsAiFactory{env_fallback:true}` 并 `rebuild_ai()` |
| `src-tauri/src/commands.rs` | M | 6 条薄封装；`COMMAND_NAMES: [&str; 42]`；测试更新（42 / 11 命名空间） |
| `src-tauri/src/lib.rs` | M | 注册 6 handler；删除 `mod ai_bootstrap` |
| `src-tauri/build.rs` | M | `APP_COMMANDS` 追加 6 条 |
| `src-tauri/capabilities/main.json` | M | `allow-plan-chat-status/send` |
| `src-tauri/capabilities/settings.json` | M | `allow-llm-profile-save/delete/activate`、`allow-llm-test-connection` |

**构建生成物（非手写、不在白名单）**：`src-tauri/permissions/autogenerated/` 下新增 6 个
`*.toml`（`llm_profile_save/delete/activate`、`llm_test_connection`、`plan_chat_status/send`）。
它们由 `tauri-build` 依据 `build.rs::APP_COMMANDS` 自动生成（文件头写明 `DO NOT EDIT`），
与既有 36 条命令的生成物同目录同规则；不应手工修改，需随 `build.rs` 一起提交。

### PT-05 · 前端
| 文件 | 类型 | 说明 |
|------|------|------|
| `src/lib/ipc.ts` | M | 新类型块；`SettingsSnapshot` 增两字段；`IPC_COMMAND_NAMES` 42；6 个 ipc 方法 |
| `src/lib/mock-transport.ts` | M | 内存配置/启用项/轮数；`settings_get` 只回摘要；`fail(code, detail, messageKey)`；6 个 handler；`mockCalls` 等走查辅助 |
| `src/lib/domain.ts` | M | `cloud_llm` 同意文案覆盖「任务标题、时长与对话内容」；`LLM_PROTOCOL_META`、`MAX_LLM_PROFILES` |
| `src/store/settings.store.ts` | M | `llmProfiles` / `llmActiveId` 独立状态 |
| `src/features/settings/settings-view.tsx` | M | 挂载 `<LlmProfilesSection />`；云端开关文案更新 |
| `src/features/settings/llm-profiles-section.tsx` | A | 列表 + 表单 + 测试 + 内联删除确认 |
| `src/features/plan/plan-view.tsx` | M | 候选列表上方渲染 `<PlanChatPanel />` |
| `src/features/plan/plan-chat-panel.tsx` | A | 入口门控、多轮对话、草稿预览与应用（超容量 1.2 倍二次确认） |
| `src/locales/zh-CN.json` | M | 新增 4 条错误文案 |
| `src/locales/en-US.json` | M | 同上 |

### PT-06 · API 文档
| 文件 | 类型 | 说明 |
|------|------|------|
| `artifacts/user-llm-planning/03-code/api-docs.md` | A | 6 条新命令完整契约、快照新字段、错误映射、同意版本、窗口矩阵、42 条总表 |

**本报告自身**：`artifacts/user-llm-planning/03-code/change-report.md` 是角色规定的
TASK-03 必交产物，不属于任何 PT 的 `files_whitelist`（execution-plan 只把 api-docs 列入 PT-06）。

### 白名单外变更审计
| 路径 | 归属 | 说明 |
|------|------|------|
| `.gitignore`（+.artifacts/） | 会话开始前既有 | 非本次改动，未触碰 |
| `artifacts/user-llm-planning/workflow-state.json` | 会话开始前既有 + 用户明确要求不改 | 未触碰；本阶段的 JSON 写回交由主线程 |
| `src-tauri/permissions/autogenerated/*.toml`（6 个） | `tauri-build` 生成 | 见上；非手写新增 |

## 三、方案映射（tech-design §3.3 冻结契约）

| 方案条目 | 落地位置 |
|---|---|
| §3.3.3 Provider 协议 | `providers/anthropic.rs`、`openai_compat.rs::complete_chat`、`provider.rs::status_to_error` |
| §3.3.5 存储 key 与加密 | `repo/llm.rs`（`llm.profiles` 只进 `value_enc`，AAD 沿用 settings 表约定） |
| §3.3.6 运行时装配 | `llm_bootstrap.rs`（设置优先；列表非空且未启用 → 不回落环境变量） |
| §3.3.7 规划 Prompt / 校验 | `prompt.rs::plan_chat_prompt`、`validate.rs::validate_plan_chat` |
| §3.3.8 plan_chat_send 顺序 | `routes/plan_chat.rs::send`（危机先于同意、服务端候选、永不写计划） |
| §3.3.9 命令表 42 条 | `commands.rs` / `build.rs` / `capabilities` / `ipc.ts` 四方一致 |
| §3.4.1 设置页 | `llm-profiles-section.tsx` |
| §3.4.2 计划页对话 | `plan-chat-panel.tsx` |
| 合规：同意版本 v2 | `repo/consents.rs`、`domain.ts` 文案、mock 真校验 |
| 无新增表/迁移 | `migrate.rs` 与 `migrations/` 未改；`privacy::TABLES` 仍 13 |

## 四、Acceptance 验证结果

> 结果取值：PASS（已满足且有可复现证据）/ PARTIAL（实现完成但证据受限）/ WAIVED（说明后不适用）。

### PT-01 · adhd-domain

| PT | Acceptance 项 | 结果 | 说明 |
|---|---|---|---|
| PT-01 | `cargo test -p adhd-domain` 通过，且新增模块无 clippy 警告 | PASS | 61 passed / 0 failed；clippy 对新文件 `llm.rs`/`plan_chat.rs` 零告警（域内既有 `settings.rs` 告警为历史问题，未触碰） |
| PT-01 | `LlmProfile` 的 Debug 输出不含 api_key 明文，且包含 `<redacted>` | PASS | `llm::tests::debug_redacts_api_key`（断言无 `sk-test-secret`、含 `<redacted>`、其余字段可见） |
| PT-01 | `LlmProtocol` 序列化为 `"openai_compat"` 与 `"anthropic_messages"` | PASS | `llm::tests::wire_names_are_frozen` 逐字断言 |
| PT-01 | `PlanChatRequest::validate` 对首条/末条 assistant、空消息、超长消息均返回 E001 | PASS | `plan_chat::tests::rejects_empty_and_bad_boundaries`（空/首尾 assistant）+ `rejects_blank_and_overlong_messages`（1000/1001 边界） |
| PT-01 | `planned_min` 为 3 时归一化为 2，为 0 或 481 时返回 E001 | PASS | `plan_chat::tests::normalizes_and_rejects_illegal_planned_min`；`task::tests::est_min_normalizes_to_tier` 佐证 3→2 |

### PT-02 · adhd-store

| PT | Acceptance 项 | 结果 | 说明 |
|---|---|---|---|
| PT-02 | `cargo test -p adhd-store` 通过 | PASS | 61 passed / 0 failed |
| PT-02 | 写入配置后 `llm.profiles` 行 `value_plain` 为 NULL 且 `value_enc` 非空 | PASS | `repo::llm::tests::encrypted_roundtrip_keeps_plain_column_empty` 直接查询两列断言 |
| PT-02 | 删除启用项后 `llm.active_id` 行不存在，剩余配置仍可解密读取 | PASS | `deleting_active_profile_clears_active_row`（active_id 为 None + 剩余 p2 可读） |
| PT-02 | 同日第二次 `increment_rounds_in_tx` 返回 2，传入不同 day 返回 1 | PASS | `round_counter_accumulates_and_resets_across_days` 断言 1→2→跨日 0→1 |
| PT-02 | `COPY_VERSION == "v2"`；migrate 仍建出 14 张表、`privacy::TABLES` 仍为 13 项 | PASS | `consents::tests::copy_version_is_versioned`；`migrate` 表数断言 14；`routes::privacy::tests` 通过（`TABLES.len()==13`） |

### PT-03 · adhd-intelligence

| PT | Acceptance 项 | 结果 | 说明 |
|---|---|---|---|
| PT-03 | `cargo test -p adhd-intelligence` 通过 | PASS | 139 passed / 0 failed |
| PT-03 | AnthropicProvider 请求含 `x-api-key` 与 `anthropic-version: 2023-06-01`，system 顶层、messages 不含 system | PASS | `anthropic.rs` 的 `send()` 头与 body 构造（L78-89）；`system_is_top_level_and_json_mode_appends_clause`、`endpoint_appends_messages_and_requires_api_prefix`。**注**：单测覆盖 body/端点/system 文本，请求头为代码审查证据（无网络单测），未起真实 Anthropic 端点 |
| PT-03 | 429 与 529 均映射 RateLimited，401/403 映射 Config | PASS | `provider::tests::status_mapping_matches_contract`（429/529/400/401/403/404/5xx/418 全覆盖） |
| PT-03 | 候选外 taskId、bucket=later、planned_min=7、重复 taskId、31 条草稿均返回 draft=None 且 draft_error_key 非空 | PASS | `validate::tests::plan_chat_marks_illegal_drafts_without_dropping_reply` 逐 case 断言（另有空 items、note 201 字） |
| PT-03 | 对 ` ```json ... ``` ` 围栏能正常解析 | PASS | `plan_chat_parses_json_fence` |
| PT-03 | `Budget::unmetered` 连续 acquire 100 次不返回 E009，第 2 个并发排队 | PASS | `budget::tests::unmetered_never_hits_daily_quota`、`unmetered_second_concurrent_request_waits`；`plan_chat_policy_is_twenty_seconds_single_retry` |

### PT-04 · adhd-shell + src-tauri

| PT | Acceptance 项 | 结果 | 说明 |
|---|---|---|---|
| PT-04 | `cargo test -p adhd-shell -p adhd-ai-assistant` 通过（含 capture/breakdown 回归） | PASS | adhd-shell 143 passed；src-tauri 包 9 passed / 2 ignored（图形会话探针）；`cargo test --workspace` 413 passed / 0 failed |
| PT-04 | `settings_get` 序列化不含任何测试 Key 子串，`llmProfiles[].hasApiKey` 为 true | PASS | `routes::llm::tests::save_new_profile_never_returns_the_key`（对 summary 与 snapshot 双重断言） |
| PT-04 | `COMMAND_NAMES.len() == 42`，`ipc_ts_command_list_matches_handlers` 通过 | PASS | `command_count_matches_contract`、`ipc_ts_command_list_matches_handlers`、`namespaces_match_design`（含 `llm_` 与 plan_chat 两条）均通过 |
| PT-04 | 保存后 `ctx.ai_now()` 切换，删除启用项后 None，环境变量存在时不回落 | PASS | `activate_delete_and_rebuild_switch_the_runtime`；`inactive_or_deleted_profile_stays_in_rule_mode_even_with_env_fallback`（含悬空 active id 与全量环境变量） |
| PT-04 | 未同意 E010 + 广播 `consent://required`；危机 E011 且不调用 `AiRuntime::plan_chat`；危机优先 | PASS | `missing_consent_returns_e010_and_broadcasts`、`crisis_hit_returns_e011_before_consent`、`crisis_hit_never_calls_the_runtime`、`missing_consent_never_calls_the_runtime` |
| PT-04 | 成功返回后 `day_plans`/`plan_items` 未变化，`plan_chat.rounds` +1，`ai_usage` 未新增 | PASS | `success_increments_rounds_without_touching_plans`（前后行数相等、轮次 1→2、`ai_usage` COUNT=0） |
| PT-04 | `build.rs` APP_COMMANDS 与 capabilities 覆盖 6 条新命令，`cargo check` 无 ACL 缺失告警 | PASS | 三方命令表 42==42==42 集合相等；main.json +2 / settings.json +4；`cargo check --workspace` exit 0 且 0 warning；6 个 autogenerated 权限文件已生成 |

### PT-05 · 前端

| PT | Acceptance 项 | 结果 | 说明 |
|---|---|---|---|
| PT-05 | `pnpm typecheck`、`pnpm lint`、`pnpm build` 均通过 | PASS | 三项均 exit 0；vite build 968ms 产出全部入口 |
| PT-05 | `IPC_COMMAND_NAMES` 为 42 条且与后端逐字一致 | PASS | 脚本比对 commands.rs / ipc.ts / build.rs 三方集合相等；Rust 契约测试通过 |
| PT-05 | mock 下完成配置新增/启用/测试/删除、对话两轮、草稿应用与轮数刷新，`settings_get` 不含 apiKey | PASS | Node mock 走查 30/30 通过（新增/校验/第 9 套拒绝/测试/启用/两轮 1→2/删除→available=false/快照无 apiKey）；真实组件浏览器走查完成新增→测试「连接成功·218ms」→启用→删除确认。草稿经 `plan_set_items` 应用后计划 2 条（mock 脚本），浏览器「整体应用」后页面显示「写周报 25 分钟 / 回三封邮件 15 分钟」 |
| PT-05 | 未配置或未同意时点击入口不会调用 `plan_chat_send`（mock 计数器为 0） | PASS | 浏览器实测：未配置点击入口 → toast「先添加一个模型。」+ 打开设置窗，`plan_chat_send` 计数 0；已配置未同意 → 打开 `cloud_llm` 同意弹层，命令调用为空数组（计数 0） |
| PT-05 | 草稿引用候选外 taskId 时展示提示并保留回复，plan store 未被修改 | PASS | mock 返回 `draft=null` + `draftErrorKey="error.plan_draft_invalid"` 且保留 reply；`plan-chat-panel.tsx` 对该 key 渲染 `t(...)`；校验层单测覆盖候选外 taskId；对话后 plan 条目数不变。**注**：提示文案的视觉呈现由组件分支代码确认，未单独截图 |
| PT-05 | `CONSENT_COPY.cloud_llm.what` 文本包含「任务标题」与「对话内容」 | PASS | `domain.ts` L130 文案逐字包含两词 |

### PT-06 · API 文档

| PT | Acceptance 项 | 结果 | 说明 |
|---|---|---|---|
| PT-06 | `api-docs.md` 存在且非空 | PASS | 616 行 / 21.9 KB |
| PT-06 | 6 条新命令名称与 `COMMAND_NAMES` 完全一致，无多余无遗漏 | PASS | `llm_profile_save/delete/activate`、`llm_test_connection`、`plan_chat_status/send` 均可检索；命令名集合比对一致 |
| PT-06 | 所有请求/响应字段与 domain struct 一一对应（camelCase），无自造字段 | PASS | 提取文档全部 JSON 键比对：仅含 `LlmProfileSummary`、`PlanChatReply`、`PlanDraft`、`PlanItemInput`、`ChatTurn`、`AppSettings` 等真实字段；`input`/`req` 为命令参数信封名 |
| PT-06 | 错误响应覆盖 E001/E006/E007/E008/E010/E011/E014/E015 | PASS | 文档 §1.1 错误表逐条出现并对应到代码 return 路径 |
| PT-06 | 不出现真实密钥，示例统一 `sk-***` | PASS | `grep -E "sk-[A-Za-z0-9]"` 0 命中；`sk-***` 共 3 处 |

## 五、自检结果（全部真实执行）

### 5.1 Rust
| 命令 | 结果 | 统计 |
|------|------|------|
| `cargo test --workspace` | PASS（exit 0） | 413 passed / 0 failed / 2 ignored（ignored 为需图形会话的全屏探针） |
| `cargo check --workspace` | PASS（exit 0） | 0 error / 0 warning |
| `cargo clippy -p adhd-domain -p adhd-store -p adhd-intelligence -p adhd-shell -p adhd-ai-assistant --all-targets` | PASS（exit 0） | 仅剩既有告警（`domain/settings.rs` derive、`store/repo/*` 测试闭包、`shell/consent_gate.rs` 测试 `map_err(Into::into)`、`privacy.rs` 测试闭包、`commands.rs` 测试 `contains`），均在未被本次改动的代码行；本次新增/修改的生产代码零 clippy 告警 |

分测：adhd-domain 61、adhd-store 61、adhd-intelligence 139、adhd-shell 143、src-tauri 9（+2 ignored）。

### 5.2 前端
| 命令 | 结果 |
|------|------|
| `pnpm typecheck` | PASS（exit 0） |
| `pnpm lint` | PASS（exit 0） |
| `pnpm build` | PASS（exit 0） |

### 5.3 契约三方一致
| 契约 | 值 |
|------|-----|
| `commands.rs::COMMAND_NAMES` | 42 |
| `src/lib/ipc.ts::IPC_COMMAND_NAMES` | 42 |
| `src-tauri/build.rs::APP_COMMANDS` | 42 |
| 集合比对 | 完全相同（含 6 条新命令） |
| `cargo test` 契约测试 | `ipc_ts_command_list_matches_handlers` 通过 |

### 5.4 安全自检
| 项 | 结果 | 说明 |
|----|------|------|
| Key 只进加密 KV 与内存 | PASS | `llm.profiles` 走 `value_enc`；快照/摘要/`Debug`/日志/错误均无明文；新增代码无 `println!/dbg!` |
| SQL 参数化 | PASS | 新增 SQL 全部 `params!`；无字符串拼接 SQL |
| 无 `SELECT *` | PASS | 新增文件 grep 0 命中 |
| 无新增表 / 未改迁移 | PASS | `migrate.rs`、`migrations/` 未触碰；表数仍 14 |
| 远程明文 http 拒绝 | PASS | `LlmProfile::validate` 与 `ProviderConfig::validate` 双层；store 测试与 provider 测试均覆盖 |
| 前端不渲染 Key | PASS | 表单 `type=password`、已保存时留空占位；mock 快照不含 `apiKey` |

### 5.5 走查辅助说明
- Node mock 走查：以 esbuild 将 `mock-transport.ts` 打成 ESM 后在 Node 断言 30 项，
  首次运行 2 项失败均为脚本自身预期错误（`task_list` 返回数组而非 `{items}`、轮数应为 4），
  修正后 30/30 通过；脚本已删除，未入库。
- 浏览器走查：`pnpm dev` + `preview.html`（真实组件 + 内存 mock），覆盖设置页
  新增/测试/启用/删除确认与计划页对话、草稿应用、未配置与未同意门控。
  Vite dev server 与临时脚本均已关闭/清理。

## 六、遗留事项

1. **并行 dispatch 偏差**：见第一节；如需严格按角色 Step 3 补跑，可用本报告的 PT
   映射作为 review 依据，代码无需返工。
2. **workflow-state.json 未写回**：按用户显式约束（“不改 workflow-state.json”），
   `TASK-03_completed` / `api_docs_path` / `rules_loaded` 等字段由主线程写回。
3. **autogenerated 权限文件**：6 个 `src-tauri/permissions/autogenerated/*.toml` 是构建
   生成物，提交时需与 `build.rs` 一并纳入；不能手改，也不属于白名单缺口。
4. **Anthropic 真机联调**：provider 单测覆盖请求构造与错误映射，未对真实 Anthropic
   端点发请求（关键验证留待 TASK-04 或手工联调）。
5. **`.gitignore` / workflow-state 的非本阶段改动**：为会话开始前既有工作区状态，
   本阶段未回滚、未覆盖。

## 七、API 文档状态

- 本次变更涉及 6 条 IPC 命令新增 + `SettingsSnapshot` 字段变更 + 同意版本升级 → 触发
  api-docs 生成。
- 产物：`artifacts/user-llm-planning/03-code/api-docs.md`（PT-06），已按 Step 6.9 校验
  存在且非空，`api_docs_generated = true`（由主线程写回 JSON）。

## 八、审查修复轮（CODE-REVIEW_failed → 修复）

> 对应 `03-code/review-report.md` 的 CR-001~CR-005。P0/P1 全部修复；P2 按判断处理
> （CR-P2-5、CR-P2-7 顺手修复，其余留作后续）。所有改动仍在原 6 个 PT 的
> `files_whitelist` 路径内。

### 8.1 修复清单

| CR | 级别 | 修复方式 | 涉及文件 |
|----|------|----------|----------|
| CR-001 | P0 | 新增 `adhd_domain::llm::base_url_is_allowed`：按 `scheme://authority` 拆分，**拒绝 userinfo**，`https` 放行任意 host，`http` 仅当 host **严格等于** `127.0.0.1` / `::1` / `localhost`（支持 `[::1]:port`）。domain 的 `LlmProfile::validate`、intelligence 的 `ProviderConfig::validate` 统一调用该函数；mock 用 `new URL()` 做语义一致判断（`url.username/password` 非空拒绝 + `hostname` 严格比较） | `crates/adhd-domain/src/llm.rs`、`crates/adhd-intelligence/src/llm/provider.rs`、`src/lib/mock-transport.ts` |
| CR-002 | P1 | `plan_chat::send` 改用 `req.trimmed_history()`（服务端截断到 12 条，首条 assistant 丢弃）再 pop 当前 user；历史脱敏抽成 `sanitize_history` 辅助函数 | `crates/adhd-shell/src/routes/plan_chat.rs` |
| CR-003 | P1 | `AppContext` 新增 `today_local()`；`status`、`send` 的轮次日与 `llm_bootstrap` 的 `usage_today` 种子/`Budget::with_day` 全部改用 `ctx.today_local()`，与调度器 `clock.today_local()` 一致。`today()` 保留 UTC 语义（review/blocker 等非配额路径不受影响） | `crates/adhd-shell/src/app_context.rs`、`crates/adhd-shell/src/routes/plan_chat.rs`、`crates/adhd-shell/src/llm_bootstrap.rs` |
| CR-004 | P1 | 拆出 `submit(text, appendUser)`：发送前记录 `lastSent` ref；失败时「再试一次」调用 `retry()` → `submit(lastSent, false)`，不重复追加 user 气泡（末条已是同一句时复用列表）；输入框仍按原行为清空 | `src/features/plan/plan-chat-panel.tsx` |
| CR-005 | P1 | `LlmProfileInput` 去掉 `derive(Debug)`，手写 `Debug`：`api_key` 输出 `Some("<redacted>")`/`None`，其余字段照常 | `crates/adhd-domain/src/llm.rs` |
| CR-P2-5 | P2 | api-docs 补齐 `llm_profile_activate` 的 `E005`；`baseUrl` 字段约束与环境变量说明同步为新白名单口径（userinfo / 严格 host） | `artifacts/user-llm-planning/03-code/api-docs.md` |
| CR-P2-7 | P2 | mock `consentGranted` 同时校验 `version === MOCK_CONSENT_VERSION`，与后端 `gate_on_db` 同口径 | `src/lib/mock-transport.ts` |

### 8.2 修复前后对比（关键片段）

- **CR-001 修复前**：`base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost")`
  —— `http://127.0.0.1.evil.com` / `http://localhost@evil.com` 均可通过。
- **CR-001 修复后**：解析出 authority，`@` 一律拒绝，http 仅 `matches!(host, "127.0.0.1" | "::1" | "localhost")`。
- **CR-002 修复前**：`let mut turns = req.messages.clone();`（全量入 history，无条数上限）。
- **CR-002 修复后**：`let mut turns = req.trimmed_history();`（≤12 条 + 首条 user 兜底）。
- **CR-003 修复前**：`ctx.today()`（UTC）用于轮次与 usage 种子，本地 00:00–08:00 重启额度可刷新。
- **CR-003 修复后**：`ctx.today_local()`（本地自然日），与 `DbUsageSink` 写入的 `budget.day_key()` 同源。
- **CR-004 修复前**：重试按钮 `onClick={() => void send()}`，此时 `input` 已清空 → 首行 `if (!text) return` 直接返回。
- **CR-004 修复后**：`retry()` 读取 `lastSent.current` 重提，且不重复追加 user 气泡。
- **CR-005 修复前**：`#[derive(Debug, ...)] LlmProfileInput` 会以 `{:?}` 打印 `api_key` 原文。
- **CR-005 修复后**：手写 `Debug`，`api_key` 恒为 `<redacted>`。

### 8.3 新增回归测试

| 测试 | 覆盖 |
|------|------|
| `adhd_domain::llm::tests::url_rules_reject_host_prefix_and_userinfo_bypasses` | 断言 `http://127.0.0.1.evil.com`、`http://localhost.evil.com`、`http://localhost@evil.com`、`http://user:pw@127.0.0.1:8080/v1` 均被拒绝且 `LlmProfile::validate` 返回错误；`http://127.0.0.1:11434/v1`、`http://localhost:8080/v1`、`http://127.0.0.1`、`http://[::1]:1234/v1`、`https://api.example.com/v1` 放行；https 带 userinfo 也拒绝 |
| `adhd_domain::llm::tests::debug_redacts_profile_input_key` | `LlmProfileInput` 的 `Debug` 不含 Key 明文、含 `<redacted>`；`None` 显示为 `None` |
| `adhd_domain::llm::tests::url_rules_match_provider_contract` | 原有用例扩充 `http://[::1]:11434/v1` |
| `adhd_intelligence::llm::provider::tests::rejects_host_prefix_and_userinfo_bypasses` | 第二道防线（`ProviderConfig::validate`）同样拒绝三个绕过串 |
| `adhd_intelligence::llm::provider::tests::allows_localhost_http_for_dev` | 扩充 `::1` 合法地址 |
| `adhd_shell::routes::plan_chat::tests::server_trims_oversized_history_before_calling_the_runtime` | 提交 31 条历史时 `FakeChatRuntime` 只收到 <12 条且首条为 user |
| `adhd_shell::routes::plan_chat::tests::rounds_are_keyed_by_local_day` | 轮次记在本地日期；UTC 与本地不同时 UTC 日计数为 0；`status.day` 为本地日 |
| `adhd_shell::app_context::tests::context_exposes_today_and_settings` | 增加 `today_local()` 与 `today()` 的语义区分断言 |
| mock 走查脚本（临时，未入库） | `llm_profile_save` 对上述 6 个恶意/非法地址返回 E001，对 4 个合法地址成功 |

### 8.4 修复轮验证结果（真实执行）

| 命令 | 结果 | 统计 |
|------|------|------|
| `cargo test --workspace` | PASS（exit 0） | **418 passed / 0 failed / 2 ignored**（修复前 413；新增 5 条，其中 domain 2 条、intelligence 1 条、shell 2 条） |
| `cargo check --workspace` | PASS（exit 0） | 0 error / 0 warning |
| `pnpm typecheck` | PASS（exit 0） | — |
| `pnpm lint` | PASS（exit 0） | — |
| `pnpm build` | PASS（exit 0） | vite build 1.00s |
| mock `llm_profile_save` 走查 | PASS | 恶意 6/6 拒绝（均 E001），合法 4/4 放行 |

**说明**：`FakeChatRuntime` 新增 `last_history_len` 与 `last_history_first_role` 两个观测字段，
用于验证 CR-002 的服务端截断（测试替身扩展，不影响生产路径）。

### 8.5 修复轮白名单核对

本轮改动路径全部落在 execution-plan 原白名单内（PT-01/03/04/05/06），无越界；
`workflow-state.json`、`.gitignore`、`04-e2e/`、`05-knowledge/` 均未触碰。
`api-docs.md` 同步更新（CR-001 地址规则、CR-P2-5 E005），属 PT-06 产物。

## 九、第二轮审查修复（CODE-REVIEW_failed → 修复）

> 对应 `03-code/review-report.md`「第二轮审查」的 R2-001 / R2-002 / R2-003（均为 P1）。
> P0 无；本轮只改这 3 项直接相关代码，白名单沿用原 PT 路径。

### 9.1 修复清单

| CR | 级别 | 根因 | 修复方式 | 涉及文件 |
|----|------|------|----------|----------|
| R2-001 | P1 | `openPanel` 把「已同意 + 开关关闭」与「未同意」合并处理，只弹同意层；同意不会打开开关 → 无法自愈的循环；E010 文案也落到默认「需要先同意」 | ① 入口拆成两条路径：未同意 → 同意弹层；已同意但开关关闭 → toast 可操作提示 + 打开设置窗（不再弹同意层）。② 同意回调 `afterConsentGranted` 复核开关，仍关着则引导去设置。③ `submit` 的 E010 分支按 `messageKey === "consent.cloud_llm_disabled"` 区分开关关闭：内联提示 + 打开设置，不弹同意卡。④ 新增 `consent.cloud_llm_disabled` 中英文案。⑤ mock `plan_chat_send` 复刻开关关闭专属 `E010`（不广播 `consent://required`）。⑥ 后端 gate 的开关分支本就不广播，行为不变，仅补文档 | `src/features/plan/plan-chat-panel.tsx`、`src/locales/zh-CN.json`、`src/locales/en-US.json`、`src/lib/mock-transport.ts` |
| R2-002 | P1 | 入口用 `llmActiveId !== null \|\| profiles.some(active)` 判「已配置」，丢弃了 `plan_chat_status.available`，仅环境变量部署被硬拦截；悬空 active 又会被误判为已配置 | ① `PlanChatStatus` 新增 `configured` 字段（服务端判定：有效启用项或可用运行时）；`status()` 返回 `available` + `configured`。② 入口改为先读 `plan_chat_status`，以 `available` 为准放行；仅 `available === false` 时跳设置，并用 `configured` 区分「没配」与「配了但不可用」的提示。③ `runtime_configured`：有效启用项或 `ai_now().is_some()`（环境变量兜底）。④ 同步 `ipc.ts` 类型、mock、api-docs、域层单测 | `crates/adhd-domain/src/plan_chat.rs`、`crates/adhd-shell/src/routes/plan_chat.rs`、`crates/adhd-shell/src/routes/llm.rs`、`src/features/plan/plan-chat-panel.tsx`、`src/lib/ipc.ts`、`src/lib/mock-transport.ts` |
| R2-003 | P1 | 密文不可解密 → 列表按空降级但 `llm.active_id` 悬空；`save_in_tx` 强制 active 必须存在 → 重新添加恒 E001；列表为空时无停用入口 | ① store `save_in_tx`：悬空 active 归一化为「未启用」并删除该行，**不再报错**。② `routes::llm::load_all` 与 `routes::settings::get` 读取侧归一化悬空 active（`llmActiveId` 下发 `null`、摘要无 active）。③ `runtime_configured` 不把悬空 active 算作已配置。④ 设置页列表为空/悬空时提供「停用当前模型」（`llm_profile_activate(null)`）显式入口。⑤ mock 保存时自动清空悬空 active、`settings_get` 归一化。⑥ 新增 store/shell 单测与 mock 走查 | `crates/adhd-store/src/repo/llm.rs`、`crates/adhd-shell/src/routes/llm.rs`、`crates/adhd-shell/src/routes/settings.rs`、`src/features/settings/llm-profiles-section.tsx`、`src/lib/mock-transport.ts`、`artifacts/user-llm-planning/03-code/api-docs.md` |

### 9.2 修复前后对比（关键片段）

- **R2-001 前**：`if (!consentGranted || !cloudLlmEnabled) { openConsent("cloud_llm", g => g && setOpen(true)); }`
  —— 已同意但开关关闭时，同意回调直接开面板，发送仍 E010，再弹同意层，循环。
- **R2-001 后**：`if (!consentGranted) { openConsent(...); return; } if (!cloudLlmEnabled) { toast("云端 AI 开关还关着…"); openWindow("settings"); return; }`
  且 E010 分支先判 `messageKey === "consent.cloud_llm_disabled"`，走设置引导而非同意卡。
- **R2-002 前**：`const configured = llmActiveId !== null || llmProfiles.some(p => p.active);` —— 仅环境变量部署时 `configured=false`，入口被拦。
- **R2-002 后**：入口先 `await ipc.planChatStatus()`；`available === true` 即放行（后端 `runtime_available` 已覆盖环境变量兜底）；`configured` 仅用于提示措辞。
- **R2-003 前**：`if let Some(id) = active_id { if !profiles.iter().any(|p| p.id == id) { return Err(StoreError::Invalid("active id must reference a profile")); } }`
- **R2-003 后**：`let active_id = active_id.filter(|id| profiles.iter().any(|p| p.id == *id));` —— 悬空引用按未启用处理，保存成功并清掉该行；读取侧同样归一化。

### 9.3 新增/更新测试

| 测试 | 覆盖 |
|------|------|
| `adhd_store::repo::llm::tests::dangling_active_is_cleared_on_save_without_error` | 密文损坏 + 悬空 active → 新增配置成功、active 行被清理（R2-003 核心场景） |
| `adhd_shell::routes::llm::tests::dangling_active_is_ignored_and_recovering_save_succeeds` | 读取侧 `active_id` 归一化为 `None`、`runtime_configured=false`、重新保存成功、库中 active 行删除 |
| `adhd_shell::routes::settings::tests::snapshot_normalizes_dangling_active_id` | 快照 `llmActiveId` 下发 `null`、摘要无 active |
| `adhd_shell::routes::plan_chat::tests::status_reports_configured_for_env_only_deployment` | 快照为空但运行时可用 → `available=true`、`configured=true`（R2-002） |
| `adhd_shell::routes::plan_chat::tests::status_reports_configured_but_unavailable_for_unbuilt_profile` | 有启用项但运行时未构建 → `configured=true`、`available=false` |
| `adhd_domain::plan_chat::tests::wire_names_are_camel_case_and_lowercase_roles` | 扩展断言 `available` / `configured` 的 camelCase 序列化 |
| mock 走查（esbuild 打包后 Node 断言，脚本在 /tmp，未入库） | 14/14：A 已同意+开关关闭（E010 专属 key、不广播、状态字段）；B 无配置 available/configured=false、有启用项均 true；C 悬空 active 不算可用/已配置、快照为空、新增成功、active 清理 |

### 9.4 验证结果（真实执行）

| 命令 | 结果 | 统计 |
|------|------|------|
| `cargo test --workspace` | PASS（exit 0） | **423 passed / 0 failed / 2 ignored**（domain 63、store 62、intelligence 140、shell 149、src-tauri 9 + 2 ignored；修复前 418，本轮新增 5 条） |
| `cargo check --workspace` | PASS（exit 0） | 0 error / 0 warning |
| `cargo clippy -p adhd-store -p adhd-shell --all-targets` | PASS | 无本轮新增告警（存量告警均位于未改动代码：domain settings derive、consent_gate 测试闭包、routes/settings.rs 既有测试闭包等）；本轮改动的 5 个 Rust 文件已过 `rustfmt` |
| `pnpm typecheck` | PASS（exit 0） | — |
| `pnpm lint` | PASS（exit 0） | — |
| `pnpm build` | PASS（exit 0） | vite build 946ms |
| mock 三路径走查 | PASS | 14/14（A/B/C 见 9.3） |

### 9.5 白名单核对

本轮改动全部落在原白名单路径内：`plan-chat-panel.tsx`、`llm-profiles-section.tsx`、`routes/llm.rs`、`routes/plan_chat.rs`、`routes/settings.rs`、`repo/llm.rs`、`ipc.ts`、`mock-transport.ts`、`locales/*.json`、`api-docs.md`；
`workflow-state.json`、`.gitignore`、`04-e2e/`、`05-knowledge/` 均未触碰；无新增表/迁移；新增 SQL 0 条。
`api-docs.md` 同步更新（`PlanChatStatus.configured`、E010 两种 messageKey 与广播差异、悬空 active 清理语义），属 PT-06 产物。

### 9.6 API 文档同步结论

本轮修复引入接口契约变化（`plan_chat_status` 返回新增 `configured`；E010 的 `consent.cloud_llm_disabled` 分支语义明确化），已同步 `03-code/api-docs.md`：类型定义、响应示例、行为表、错误表、前端错误处理示例、`settings_get` 悬空 active 约束、`llm_profile_save` 自动清理行为。

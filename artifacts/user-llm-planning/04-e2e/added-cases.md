---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-04
author: 测试工程师
date: 2026-11-30
run_mode: auto
---

# 新增/修改测试用例清单（TASK-04）

> 全部变更位于既有 `#[cfg(test)] mod tests` 内，未改生产代码、未新增文件到仓库、未引入依赖。
> 基线 423 → 补测后 453（+30 条 Rust 用例），另有 48 条 mock 走查断言（临时脚本，未入库）。

## 一、修改文件总览

| 文件 | 层级 | 新增用例数 | 说明 |
|------|------|-----------|------|
| `crates/adhd-domain/src/llm.rs` | 单元 | 2 | base_url 边界、空白字段 |
| `crates/adhd-domain/src/plan_chat.rs` | 单元 | 2 | 历史截断边界、selected 逐条校验 |
| `crates/adhd-store/src/repo/llm.rs` | 单元（DB） | 4 | 停用删行/重现、坏密文覆盖、删除非启用项、脏计数 |
| `crates/adhd-intelligence/src/llm/budget.rs` | 单元 | 1（重写 1） | unmetered 守卫 drop 语义 + capture 仍限流 |
| `crates/adhd-intelligence/src/llm/validate.rs` | 单元 | 4 | reply 长度边界、draft null 变体、候选外 id、PII 回显 |
| `crates/adhd-intelligence/src/llm/prompt.rs` | 单元 | 2 | 候选块不叠加、空候选显式 |
| `crates/adhd-intelligence/src/llm/providers/anthropic.rs` | 单元 + HTTP 合同 | 3 | 本机 HTTP 实测请求头/体/解析、无 text 块、错误不泄体 |
| `crates/adhd-shell/src/ai_runtime.rs` | 单元（运行时） | 7 | `ProviderRuntime::plan_chat` 全路径（此前无测试） |
| `crates/adhd-shell/src/routes/plan_chat.rs` | 单元（路由） | 2 | 开关关闭不广播、草稿透传不写库 |
| `crates/adhd-shell/src/routes/llm.rs` | 单元（路由） | 3 | 六出口密钥不泄、三写路径广播、路由层 URL 拒绝 |
| **合计** | | **30** | |

## 二、场景覆盖矩阵

### 2.1 adhd-domain

| 用例 | 场景 | 断言要点 |
|------|------|----------|
| `llm::tests::base_url_whitelist_handles_case_ipv6_and_empty_authority` | URL 白名单边界 | `HTTP://LOCALHOST`/`HTTPS://API...` 大小写放行；`https://`、`http://`、`http:///v1`、`//host`、`[::1]x.evil.com`、`localhost..evil.com` 拒绝 |
| `llm::tests::whitespace_only_fields_are_rejected` | 名称/模型/地址全空白 | 三者均 E001 |
| `plan_chat::tests::trimmed_history_boundaries_are_exact` | 12 条整、13 条截断、首条 assistant、仅 assistant | 12 条原样；13 条→11 条且首条 user；单 assistant→空 |
| `plan_chat::tests::rejects_invalid_selected_at_any_index` | selected 第 2 条越界 | E001 且 detail 含 `selected[1]` |

### 2.2 adhd-store

| 用例 | 场景 | 断言要点 |
|------|------|----------|
| `repo::llm::tests::saving_without_active_deletes_the_row_and_stays_recoverable` | 停用→重新启用 | active 行物理删除（非空串）；重新启用可写回 |
| `repo::llm::tests::corrupt_ciphertext_roundtrip_is_not_recoverable_but_save_overwrites` | 坏密文后保存 | 列表被新配置整体覆盖，可正常读取 |
| `repo::llm::tests::delete_non_active_profile_keeps_active` | 删除非启用项 | 剩余列表正确，active 不变 |
| `repo::llm::tests::rounds_survive_reopen_and_ignore_garbage_values` | 计数脏值 | `not-a-number` 读作 0；下次累加从 1 起算不 panic |

### 2.3 adhd-intelligence

| 用例 | 场景 | 断言要点 |
|------|------|----------|
| `budget::tests::unmetered_guard_refund_is_quota_path_only` | 无配额守卫 drop | 用量保持 0；对照 `Budget::new(Free)` 第 41 次 E009 |
| `validate::tests::plan_chat_reply_length_boundary` | reply 1200/1201 | 1200 通过；1201 为 `Schema` |
| `validate::tests::plan_chat_draft_null_variants_are_treated_as_absent` | draft 缺失/null/多余 note | 均 draft=None 且无 error key |
| `validate::tests::plan_chat_rejects_task_id_outside_allowed_even_if_well_formed` | 合法 UUID 但不在候选 | draft=None + `error.plan_draft_invalid`，回复保留 |
| `validate::tests::plan_chat_redacted_fragment_echo_is_hard_rejected` | 原文回显 / 空片段 | 原文→`PiiEcho`；空片段不误伤 |
| `prompt::tests::plan_chat_prompt_candidate_ids_appear_and_block_is_single` | 正常/超预算路径 | 每个候选 id 必现；补回块恰 1 份（记录 CR-P2-2 偏差） |
| `prompt::tests::plan_chat_prompt_empty_candidates_is_explicit` | 无候选 | 「（暂无候选）」「（尚未选择）」，system 含禁止编造 |
| `anthropic::tests::http_contract_headers_body_and_text_parsing` | 本机 HTTP 200 | `x-api-key` 携带 Key、`anthropic-version: 2023-06-01`、system 顶层、messages 无 system 角色、取首个 text 块、usage 12/34 |
| `anthropic::tests::http_response_without_text_block_is_malformed` | 仅 tool_use | `Malformed` |
| `anthropic::tests::http_error_does_not_leak_response_body` | 401 且 body 含 Key | `Config`；错误串不含 Key/提示词，含 401 |

### 2.4 adhd-shell

| 用例 | 场景 | 断言要点 |
|------|------|----------|
| `ai_runtime::tests::plan_chat_returns_validated_reply_and_draft` | 合法草稿全链路 | draft 返回、无 error key、调用 1 次 |
| `ai_runtime::tests::plan_chat_invalid_draft_keeps_reply_without_retry` | 草稿语义非法 | draft=None + error key、回复保留、**不重试** |
| `ai_runtime::tests::plan_chat_retries_invalid_json_with_cooler_temperature` | 非 JSON→合法 | 调用 2 次，温度 `[50, 30]` |
| `ai_runtime::tests::plan_chat_exhausted_retries_returns_e008` | 两次都坏 | E008，调用 2 次 |
| `ai_runtime::tests::plan_chat_config_error_is_not_retried` | 401 | E001 + `error.llm_config_invalid`，只调用 1 次 |
| `ai_runtime::tests::plan_chat_maps_rate_limit_and_network_errors` | 429/网络/超时/5xx | 分别 E014/E006/E007/E007 |
| `ai_runtime::tests::plan_chat_never_consumes_capture_quota_or_usage_sink` | 成功对话 | UsageSink 0 次；`remaining_quota()==40` |
| `routes::plan_chat::tests::cloud_switch_off_is_e010_without_broadcast` | 已同意+开关关 | E010 + `consent.cloud_llm_disabled`，不广播，不调运行时 |
| `routes::plan_chat::tests::successful_draft_is_passed_through_without_writing` | 合法草稿透传 | 草稿原样返回；`day_plans`/`plan_items` 行数不变 |
| `routes::llm::tests::key_never_leaks_through_json_debug_or_error_detail` | 六种出口 | summary/profile/snapshot 的 Debug + JSON + 错误 detail 均不含 Key |
| `routes::llm::tests::save_delete_activate_broadcast_settings_changed` | 三条写路径 | 各自广播 `settings://changed` 且 keys 含 `llmProfiles` |
| `routes::llm::tests::save_rejects_userinfo_and_host_prefix_bypasses` | 路由层三层绕过串 | 均 E001，库中无残留 |

### 2.5 mock 走查（临时脚本，未入库）

脚本：`/tmp/adhd_t04/walk.mjs`（由 `node_modules/.pnpm/node_modules/.bin/esbuild` 打包 `src/lib/mock-transport.ts` 为 ESM 后导入）。48 条断言分 7 组：

| 组 | 覆盖 | 条数 |
|----|------|------|
| A | 未配置时 `available/configured=false` 且不调用 `plan_chat_send` | 3 |
| B | 配置 CRUD、绕过地址拒绝（4）/放行（3）、8 套上限、快照无 `apiKey`、测试连接成功/invalid 失败 | 17 |
| C | 启用后 status/快照一致 | 3 |
| D | 门控顺序：危机 E011（+事件）> 未同意 E010 > 开关关专属 key（不广播）> 旧版本同意被拒 | 7 |
| E | 悬空 active：不算可用/已配置、快照 null、可重新添加且被清理 | 5 |
| F | 两轮累加、草稿只引用候选、非法草稿保留回复、对话不写计划、无启用项 E001+key、末条非 user 被拒 | 11 |
| G | 删除成功 / 删除不存在 E002 | 2 |

## 三、运行前提与隔离性

1. Rust 用例全部使用 `test_support::fixture()` 的**独立内存库**（`file:adhd_shell_test_<uuid>?mode=memory&cache=shared`），互不影响；固定密钥 `[9u8; KEY_LEN]`，无真实凭据。
2. 三个 Anthropic HTTP 用例在 `127.0.0.1:0` 动态端口起一次性服务（只 accept 一次、`Connection: close`），不依赖外网；用 `Once` 设置 `NO_PROXY=127.0.0.1,localhost,::1` 避免系统代理截走请求。
3. mock 走查脚本不写仓库、不启动 dev server；`createMockTransport()` 每次调用重置内存状态，`mockResetCalls()` 可清调用记录。
4. 未使用任何真实 Key；测试内出现的 `sk-` 字面量仅为断言样本（如 `sk-very-secret`），与 api-docs 的 `sk-***` 约定一致。

## 四、未新增测试的说明

| 变更 | 理由 |
|------|------|
| `src/*.tsx` 组件渲染细节（草稿提示、再试一次按钮文案） | 项目无组件测试框架；新增会引入重型依赖（违反 Rule 2）。已用「mock 命令级断言 + 既有浏览器走查」覆盖行为契约，UI 分支由代码审查确认。 |
| `permissions/autogenerated/*.toml`（6 个） | tauri-build 生成物（`DO NOT EDIT`），由 `build.rs::APP_COMMANDS` 驱动；契约测试已锁 42 条一致。 |
| `capabilities/*.json` 新增 allow 项 | 同上，属声明式配置，无行为可测；已由 `commands.rs` 契约测试与 `cargo check` 无 ACL 告警验证。 |
| `locales/*.json` 新增 4 条文案 | 纯文案；`typecheck`/`lint` 保证键名合法，mock 断言覆盖 `error.plan_draft_invalid` / `error.llm_config_invalid` / `error.llm_not_configured` 实际返回。 |
| `api-docs.md` | 文档；三轮审查已核对字段一致性。 |
| `.gitignore` | 与本需求无关的既有改动，未触碰。 |

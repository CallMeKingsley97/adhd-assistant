---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-01
author: 主线程
date: 2026-11-30
run_mode: auto
---

# 需求报告：用户自带 LLM 接入今日计划

## 1. 原始需求

接入用户自己的 LLM API：让用户可以设置自己的大模型，然后用户用自然语言的形式跟大模型对话，大模型根据用户自己今天的一个大致安排，规划出一个更精细的安排出来，然后把 LLM 规划的结果接入到计划页面去。并且 LLM 的 system prompt 要给用户积极引导。

## 2. AI 代码/上下文分析（explorer 调研摘要）

- AI 基础设施已存在：`crates/adhd-intelligence/src/llm/`（provider 抽象、`providers/openai_compat.rs`、prompt、validate、budget、cache、sanitize）；`crates/adhd-shell/src/ai_runtime.rs` 提供 `AiRuntime` / `ProviderRuntime`（预算、重试、输出校验）。
- 装配：`src-tauri/src/ai_bootstrap.rs` 仅在启动时读取环境变量 `ADHD_LLM_BASE_URL` / `ADHD_LLM_MODEL` / `ADHD_LLM_API_KEY` 构建一次 `ctx.ai`；注释已预留「base_url/model 入设置表、api_key 入 Keychain」。当前无测试。
- AI 仅用于 capture / breakdown；`enhancement_allowed = cloudLlmEnabled + cloud_llm 同意 + allowCloud`。计划链路（`routes/plan.rs`）无 AI。
- 设置：`AppSettings` / `SettingsPatch` typed、camelCase；`adhd-store/src/repo/settings.rs` 为 KV 表，`value_plain` 与 `value_enc` 双列；`settings_get` 返回完整设置。新增 key 无需数据库迁移。
- 意见门控：`consent_gate` 已实现 `cloud_llm` 前置检查。
- 前端：`settings-view.tsx` 的 Section/Field 表单模式；`plan-view.tsx` 通过 `plan_set_items` 提交；`ipc.ts` 手写命令表；`mock-transport.ts` 内存模拟 settings/plan。
- 测试：Rust 路由内嵌单测 + `test_support::fixture`；前端无独立测试框架，依赖 typecheck/lint/build 与 mock 验证。

## 3. 澄清 Q&A

| # | 问题 | 用户结论 |
|---|------|----------|
| 1 | 「更精细安排」落到哪一层？ | 只优化今日计划：复用 DayPlan（任务选择、bucket、plannedMin），不拆步骤 |
| 2 | 对话在哪里进行？ | 计划页内嵌多轮对话 |
| 3 | 建议如何应用？ | 预览后整体应用；不自动写入 |
| 4 | 允许发送哪些数据？ | 仅计划必需字段：能量、容量、候选任务标题与预计时长、已选项、对话内容 |
| 5 | 支持哪些协议？ | OpenAI 兼容 + Anthropic 原生 |
| 6 | AI 能否创建任务？ | 不能，只安排已有任务 |
| 7 | 配置管理？ | 支持保存多套配置并切换 |
| 8 | 对话是否留存？ | 仅当前会话内存，不持久化 |
| 9 | 未配置/未同意时？ | 显示入口并引导到设置；不发请求 |
| 10 | 调用次数限制？ | 不设应用级上限；保留单次超时与重试；界面显示「今日对话 N 轮」 |

## 4. 收敛结论

在计划页提供内嵌多轮对话入口。用户可在设置页配置多套 LLM 连接（OpenAI 兼容 / Anthropic），切换当前启用配置并测试连接。对话以上下文（今日能量、容量、候选任务标题与预计时长、当前已选及 bucket、用户消息）调用模型；模型返回自然语言回复与可选计划草稿。草稿只能引用现有任务，经 taskId/bucket/plannedMin 校验后展示摘要，用户确认后整体写入今日计划（复用 `plan_set_items`）。未配置或未同意 `cloud_llm` 时入口可见但点击引导配置，不发起网络请求。规划对话不设每日次数上限，但展示今日对话轮数。system prompt 采用正向引导风格，遵循现有语气设置与禁用词约束。

## 5. 纳入范围

1. 设置页「模型连接」：多套配置的新增、编辑、删除、启用切换、测试连接；API Key 安全存储（具体方案由架构决定），`settings_get` 只返回掩码状态，日志永不输出 Key。
2. 计划页「和 AI 聊聊」入口与对话面板：多轮消息、加载/错误状态、草稿预览、整体应用。
3. 新增后端 AI 规划命令与请求/响应契约；模型输出严格校验（任务必须来自候选、时长合法、bucket 合法），非法输出拒绝并提示。
4. Anthropic Messages API provider（与 OpenAI 兼容 provider 并存），配置带协议类型字段。
5. 运行时装配改造：设置优先、环境变量兜底；配置变更后重建/切换 AI 运行时。
6. `cloud_llm` 同意门控复用于规划调用；同意文案需覆盖「任务标题等计划信息会发送给所配置模型」。
7. 今日对话轮数计数与展示（具体存储由架构决定，需跨页面刷新可见）。
8. IPC 类型、mock transport、api-docs 同步。
9. 失败与降级：超时、网络错误、非 JSON/校验失败均明确提示，现有计划不被修改。

## 6. 排除范围

- 任务步骤拆解与写入 steps。
- AI 创建新任务。
- 对话历史持久化与回看。
- OpenAI 兼容与 Anthropic 之外的协议（Gemini 等）。
- 多设备/账号同步。
- 语音输入规划。
- 自动写入或覆盖计划（必须用户确认）。
- 修改现有 capture/breakdown AI 行为（除运行时装配改造外）。

## 7. 成功标准

1. 设置页可保存多套配置并切换启用；测试连接对成功与失败均有明确反馈。
2. `settings_get` 与前端状态中不出现 API Key 明文；日志与错误信息不含 Key。
3. 未同意 `cloud_llm` 或未配置启用模型时，规划入口给出配置引导，且不发起网络请求。
4. 计划页对话可多轮进行；模型返回的草稿只能引用候选任务，非法 taskId/bucket/时长被拒绝并提示，不写入数据库。
5. 用户确认应用后，今日计划按草稿持久化，计划页与回看链路显示正确；任何失败路径下原计划保持不变。
6. 界面显示今日对话轮数，跨页面刷新后仍在（同日）。
7. system prompt 输出通过现有正向话术约束（无空洞赞美/比较/命令式表达）。
8. `cargo test`、`tsc`、`lint`、`vite build` 全绿；新增命令进入 ipc 契约测试与 api-docs。

## 8. 风险与待确认问题（交 TASK-02 决策）

- 多套配置存储形态：settings KV（`value_enc` 存 Key）vs 新表 vs Keychain；需支持列表、启用标记、删除。
- `settings_get` 掩码契约变更可能影响现有设置快照与 mock；需保持向后兼容。
- 现有 `ProviderRuntime` 有 40 次/日预算；规划对话要求不设上限，需要独立调用路径或额度参数化，避免误伤 capture/breakdown。
- Anthropic Messages API 的请求/响应、错误码、流式能力与 OpenAI 兼容层的差异。
- 弱模型结构化输出不稳定：需要 JSON 提取、一次重试与明确失败提示。
- Keychain 在开发环境/未签名构建下的可用性；失败时的用户可见降级。
- 今日对话轮数的持久化位置（内存 vs `ai_usage`）与跨窗口一致性。
- 同意文案版本与 `CONSENT_VERSION` 变更流程（同意版本单一来源约束）。

## 9. 用户确认

2026-11-30，用户确认上述边界、纳入/排除范围与成功标准，批准进入 TASK-02 技术方案。

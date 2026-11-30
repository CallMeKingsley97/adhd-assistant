---
task_id: TASK-ADHD-USER-LLM-20261130
stage: PHASE-0
author: 主线程
date: 2026-11-30
run_mode: auto
---

# Phase 0 扫描与规模判定

## 原始需求

接入用户自己的 LLM API：让用户可以设置自己的大模型，用自然语言与大模型对话；大模型根据用户今天的大致安排，规划出更精细的安排，并接入计划页面；system prompt 需积极引导用户。

## 代码扫描摘要

### 相关模块与文件
- LLM 能力已存在：`crates/adhd-intelligence/src/llm/`（provider.rs、providers/openai_compat.rs、prompt.rs、validate.rs、budget.rs、cache.rs、sanitize.rs）。
- 运行时装配：`src-tauri/src/ai_bootstrap.rs` 仅从环境变量 `ADHD_LLM_BASE_URL` / `ADHD_LLM_MODEL` / `ADHD_LLM_API_KEY` 注入 `ProviderRuntime`；注释明确「MVP 阶段没有可用的模型设置页，接入正式供应商后可迁到设置表 + Keychain」。
- 设置模型：`crates/adhd-domain/src/settings.rs` 仅有 `cloud_llm_enabled` 开关，无 provider/base_url/model 字段；设置写入经 `settings_set` → `routes::settings::set`。
- 前端设置页：`src/features/settings/settings-view.tsx`（AI 与语音区）、`consent-flow.tsx`、`privacy-view.tsx`。
- 计划域：`crates/adhd-domain/src/plan.rs`（DayPlan / PlanItem / PlanItemInput / PlanSuggestion）、`src/store/plan.store.ts`、`src/features/plan/plan-view.tsx`、命令 `plan_get` / `plan_set_energy` / `plan_set_items` / `plan_replan`。
- 安全基础：workspace 已含 `keyring`、AES-GCM（adhd-store crypto）、同意门禁 `consent_gate`、配额表 `ai_usage`。

### 影响面
- Rust：domain（设置字段与序列化）、store（迁移/设置持久化、keyring 封装）、intelligence（对话与规划 prompt、结构化输出校验）、shell（新路由命令、同意门禁、AI runtime 动态重建）、Tauri（命令注册、ACL 清单）。
- 前端：设置页新增「模型连接」表单与连通性测试；计划页新增对话式规划入口与结果应用；IPC 契约与类型。
- 安全/合规：API Key 必须存 OS Keychain（禁止明文落盘/日志）；调用前需 `cloud_llm` 同意；网络请求只允许用户配置的 HTTPS/本机地址。
- 文档：api-docs.md 需新增/变更命令契约。

### 技术约束与风险
- 既有 `ProviderConfig::validate` 要求 https 或 localhost；允许用户填任意 http 会降低安全基线，需明确。
- 用户自带模型能力差异大：是否强制 JSON 结构化输出、失败如何降级到规则规划。
- 计划结果必须落到既有 `plan_items` 契约（taskId/bucket/plannedMin），自然语言结果需要映射校验，不能直接写库。
- 敏感信息：Keychain 访问失败、用户切换模型后的缓存/配额处理。
- 前端对话形态（在计划页内嵌聊天 vs 独立设置+生成按钮）影响面大，需要在需求澄清中定稿。

### 初步实现方向
1. 设置页新增 Provider 配置（base_url/model/api_key + 测试连接），api_key 存 Keychain，其余存 settings；AI runtime 支持运行时重建。
2. 新增「AI 精细规划」命令：输入今日候选任务与能量/容量 + 用户自然语言补充，调用 LLM 输出结构化计划（JSON），经校验后返回前端；用户确认后复用 `plan_set_items` 落库。
3. system prompt 采用积极引导风格（事实、共同人性、可选下一步），复用现有 sanitize/validate 约束。

## 规模判定

- `size_class = large`
- 理由：跨 domain/store/intelligence/shell/Tauri/前端五个层次；新增设置与对话两条 UI 链路；涉及密钥安全存储、云端同意、结构化输出校验与计划落库契约；需同步 API 文档与测试。
- 路由：`workflow_initialized`（large）→ 主线程执行 TASK-01 需求澄清（superpowers:brainstorming），再进入 TASK-02。

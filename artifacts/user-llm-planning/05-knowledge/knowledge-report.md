---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-05
author: 知识沉淀师
date: 2026-12-01
run_mode: auto
---

# 知识沉淀报告（TASK-05）

## 一、输入与执行方式

| 项 | 内容 |
|----|------|
| 流程 | 调用 `knowledge-distillation` skill（Step 1 信息收集 → Step 2 筛选提炼 → Step 3 分类 → Step 4 结构化输出 + 写入规则） |
| 上游产物 | `01-requirement/requirement-report.md`、`02-design/tech-design.md`、`03-code/change-report.md`（含 §八/§九 修复轮）、`03-code/review-report.md`（三轮）、`03-code/api-docs.md`、`04-e2e/test-report.md` |
| 代码核验 | 抽查 `adhd-domain/src/llm.rs`、`adhd-intelligence/src/llm/budget.rs`、`prompt.rs`、`adhd-shell/src/consent_gate.rs`、`routes/plan_chat.rs`、`routes/llm.rs`、`llm_bootstrap.rs`、`adhd-store/src/repo/llm.rs`、`src/features/plan/plan-chat-panel.tsx`、`src/lib/mock-transport.ts`，确认知识点与实现一致 |
| 输出 | 全局知识库 `artifacts/knowledge/user-llm-planning.md`（新建，15 个章节）；本阶段报告 `05-knowledge/knowledge-report.md` |

## 二、重复检测

`artifacts/knowledge/` 在此次执行前不存在（`artifacts/adhd-assistant/05-knowledge/` 为空目录）。按重复检测规则比对既有标题 token 无可合并项，全部作为新章节写入；同文件内按「三层校验」「日期口径」等主题合并了相邻结论，避免碎片化。

## 三、沉淀章节（15 个）

### 技术方案决策（5）

1. base_url 白名单不能前缀匹配，必须解析 authority，domain / intelligence / mock 三层共用同一判定。
2. 「配置了但不可用」与「未配置」用 `available` / `configured` 两个布尔量表达，前端以 `available` 为放行事实源。
3. 未配置上限的规划对话使用 `Budget::unmetered()` 并与 capture 的 40 次/日额度完全隔离，不写 `ai_usage`；`refund()` 仅适用于配额路径。
4. 多套模型配置复用 `settings` KV（`llm.profiles` 整体加密 + `llm.active_id` 明文），零数据库迁移；快照用加性字段暴露，`settings_set` 无法写 Key。
5. 草稿语义非法时保留自然语言回复，返回 `draft=null` + `draftErrorKey`，绝不因草稿非法丢掉回复。

### 改造模式（2）

6. 加密 KV 解密失败降级后，悬空 `active_id` 必须写入侧清理 + 读取侧归一化 + UI 显式停用入口三重自愈。
7. 前端重试拆出 `submit(text, appendUser)` + `lastSent` ref，避免清空输入导致重试为空操作。

### 踩坑记录（7）

8. 同一 E010 覆盖「未同意」与「开关关闭」，必须用 `messageKey` 区分，否则同意弹层死循环。
9. 手写 URL 解析与 reqwest 解析需按 fail-closed 对齐（非法端口段 `127.0.0.1:80.evil.com`）。
10. 配额/计数链路必须统一 `today_local()`，UTC 只留给审计时间戳，否则跨日额度可被重启刷新。
11. `plan_chat` 的 20s 是每次尝试超时，重试后最坏约 40s+退避，文档不宜表述为「总超时」。
12. 服务端不得信任客户端提交的历史条数与候选集，必须 `trimmed_history()` + 服务端重算候选。
13. 含密钥的入参 DTO（`LlmProfileInput`）同样要手写 `Debug`，`derive(Debug)` 会打印 Key 原文。
14. `prompt::plan_chat_prompt` 的超预算补回块只在截断分支追加，否则正常路径重复下发候选。

### E2E 经验（2）

15. mock 门控保真度决定走查有效性：同意需校验 `granted && version`，开关关闭需返回专属 messageKey 且不广播；mock 默认 `cloudLlmEnabled=false` 与后端不一致需显式打开。
16. 无本地 mock HTTP 服务时用 `std::net::TcpListener` + 线程测 Provider HTTP 合同；本机代理环境需 `NO_PROXY`。

### 流程改进（1）

17. api-docs 中的行为承诺（12 条截断、本地日轮次）应进入 PT acceptance，否则文档与实现漂移只能靠审查兜底。

## 四、质量自检

| 检查项 | 结论 |
|--------|------|
| 可复用 / 具体明确 / 结论导向 / 精简 | 全部含模块名、函数名或配置项，每条 1~3 句结论 |
| 是否大段复制原始产物 | 无，均为提炼后的结论 |
| 分类准确性 | 按 skill 五类组织，无内容类别归入「业务知识」（本需求无新增业务规则） |
| 追加不覆盖 | 新建文件，未改动任何既有知识条目 |
| 是否越权 | 未修改 01~04 阶段产物、代码、`.gitignore`、`workflow-state.json` |

## 五、遗留与交接

- 按派发约束，本阶段**未**写回 `workflow-state.json`。建议主线程写入：
  - `stages.TASK-05.status = "completed"`、`artifact_path = "{artifacts_dir}/05-knowledge/knowledge-report.md"`、`completed_at`
  - `current_stage = "TASK-05"`、`last_event = "TASK-05_completed"`、`next_target = "leader"`
  - `rules_loaded["knowledge-engineer"] = ["global", "knowledge-engineer"]`
- 全局知识文件路径：`artifacts/knowledge/user-llm-planning.md`（跨需求可查阅，后续同 slug 沉淀应追加）。
- 建议后续优先复用的两条：E010 双 messageKey 区分、悬空 active 双侧自愈——二者均属「可降级读取 + 存在性引用」的通用失效模式。

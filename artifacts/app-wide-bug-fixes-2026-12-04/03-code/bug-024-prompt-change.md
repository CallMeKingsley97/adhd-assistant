---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师（prompt 辅助）
date: 2026-12-05
run_mode: manual
---

# BUG-024 规划提示词约束同步

仅修改 `crates/adhd-intelligence/src/llm/prompt.rs`。依据 `02-design/bug-024-candidate-integration.md` 的集合、草稿合并及预算要求实施；未改 validator、IPC/runtime 契约、状态文件、review 或后续阶段产物。未提交、未全仓格式化，未调用真实 AI 或业务数据库。

## 变更与方案映射

| 位置 | 变更 | 设计要求 |
|---|---|---|
| `VERSION_PLAN_CHAT` | `pc.v1` → `pc.v2` | 提示词版本进入缓存 key，避免取回旧语义结果 |
| `plan_chat_prompt` system | 当前已选含已有计划和本次选择；草稿是增量，遗漏已有计划不删除 | `context.selected=B=E∪S`，合并只自动保留 E，避免承诺全部 S 都被保留 |
| 同上 | Active/Done 旧项由服务端自动保留原 bucket/min，无需模型回显；旧 17 分钟可省略，不要求改档 | 同快照旧计划锁定恢复；模型输出继续档位约束 |
| 同上 | `draft.items` 1..30、ID 唯一；合并后的旧项也计入 30 项 | 与现 validator/服务端容量检查一致 |
| user 组装 | 候选块只出现一次，预算不足只裁标题 | 全部候选 ID、预计分钟、已选 ID/桶/分钟、能量/容量和最新消息始终保留 |

已与 `fix024_backend` 确认：后端 `context.selected=B`，草稿合并仅保留 E；Active/Done 使用同一快照的 E 恢复原桶和分钟。上下文没有 status 标记，因此仅给通用锁定说明，未新增字段，也未向模型声明可以辨认某个 ID 的状态。

## 预算权衡与边界

2400 字符改为软预算：先保留完整结构与最新消息，再将剩余字符平均分配给候选标题。候选最多 37 项（E∪S≤30 加新候选≤7），已选最多 30 项。结构本身超过预算时标题为空，必要字段仍不截断。

回归输入为 37 个 UUID 候选、30 个 `want/17` 已选项和 900 字符最新消息；去掉全部标题后的 user 仍为 **4491 字符**，硬性 2400 无法同时保留所需信息。保留任务身份和桶/分钟优先于标题完整度。请求现有最新消息上限是 1000 字符，本次没有修改该上限；最新消息始终完整追加，仅沿用首尾 `trim()`，不裁剪内容，回归尾部指令“只调整回邮件，其他已有计划保留。”完整保留。

锁定、增量和档位规则放在 system 中，user 的标题裁剪不会挤掉这些规则。真实模型理解完整度没有用真实 AI 验证，执行安全依赖服务端事实与合并校验。

## Acceptance 验证

| 验收项 | 结果 | 证据 |
|---|---|---|
| 旧项遗漏不删除、锁定项无需回显、合并 30 项限制进入提示词 | PASS | `plan_chat_prompt_has_boundary_candidates_and_rules` |
| 37 候选、30 已选、900 字符最新消息在超预算时仍完整保留身份和已选事实 | PASS | `plan_chat_prompt_keeps_all_selected_facts_when_required_context_exceeds_budget`；旧 17 分钟未转档 |
| 较小上下文只裁标题且 user≤2400 | PASS | `plan_chat_prompt_keeps_candidates_when_over_budget` |
| 候选列表仅一块，空候选/空已选明确显示 | PASS | 现有对应 prompt 回归 |
| 输出仍按 allowed/去重/标准分钟档位/30 项检查 | PASS | 现有 10 个 planning validator 测试；无需修改 `validate.rs` |

## 自检与 source diff

- `cargo test -p adhd-intelligence llm::prompt::tests -- --nocapture`：13 passed，0 failed；新增有实际指令的边界测试后再次通过。
- `cargo test -p adhd-intelligence llm::validate::tests::plan_chat -- --nocapture`：10 passed，0 failed。
- `cargo check -p adhd-intelligence`：PASS。
- `git diff --check -- crates/adhd-intelligence/src/llm/prompt.rs`：PASS。
- 已逐段核对 `git diff -- crates/adhd-intelligence/src/llm/prompt.rs`：仅规划版本/软预算注释、规划 system/user 组装和对应 prompt 回归；其他提示词函数和 validator 无变更。

规则已读：`.codex/rules/global.mdc`、`developer.mdc`；`lang-golang.mdc` 与 `sql-standard.mdc` 已核对适用范围，本子任务无 Go/SQL 修改。角色引用的 `.codex/runtime/runtime-adapter.md` 不存在，已向主线程记录；已有运行时契约足以执行本次局部变更，未新增或补造该文件。

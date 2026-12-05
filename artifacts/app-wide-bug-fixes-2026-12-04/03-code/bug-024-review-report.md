---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 代码审查员
date: 2026-12-05
run_mode: manual
---

# BUG-024 代码审查报告

## 审查结论

- **结果：PASSED**。
- **审查文件数：6**；问题总数：0（P0：0，P1：0，P2：0）。
- 本结论仅覆盖 BUG-024。BUG-001–023 的累计工作副本改动不重新归入本项，也不据此改变既有闭环结论。
- 已将一名只读辅助对三个前端文件的复核结果与本报告作者的源码检查合并。辅助未写文件、未执行测试，正式结论由本报告作者负责。

## 范围与前置门禁

已读取最新 `workflow-state.json` 的 task/slug/artifacts/run_mode/current_bug、BUG-024 的 TASK-02/TASK-03/CODE-REVIEW 状态和 last_error；当前为 BUG-024 CODE-REVIEW，TASK-03 已完成且无 last_error。依据主线程派发，本角色唯一写入本文，状态及 rules_loaded 的记录由主线程统一处理。

已加载 `.codex/agents/code-reviewer.md`、`global.mdc`、`code-review.mdc`、`sql-standard.mdc`、`gate-code-review.md`、`gate-task-03.md` 与工作流状态规范。无 Go 变更，lang-golang 规则不适用。前端为只读审查，已核对本项既有 Modern Web Guidance forms/js 使用记录与 Safari fallback，不引入新实现或依赖。

| 门禁 | 结论 | 依据 |
|---|---|---|
| 本项白名单与实际范围 | PASS | `02-design/bug-024-candidate-integration.md` 为本项具体设计；原 `execution-plan.md` 仍记载 BUG-004，未将其旧白名单误套到 BUG-024。汇总所列六个实际生产文件全部属于 BUG-024 设计白名单；未使用可选 validator/plan route。 |
| 精准差异与当前源码一致 | PASS | backend patch 仅含 domain/route 两文件，frontend patch 仅含前端/mock 三文件；只读执行两份 `git apply --reverse --check` 均退出 0。prompt 的局部 git diff 仅含 pc.v2、规划 prompt 组装及对应回归。 |
| Acceptance 完成度 | PASS | 本项设计验收在汇总报告的 11 行 Acceptance 表均有 PASS 与验证来源，backend/frontend/prompt 子报告分别补足边界说明。 |
| 产物完整性 | PASS | 汇总、三个子报告、两份精准 patch、前端验证脚本及后端测试/check 日志存在且非空。 |
| HTTP API 文档 | 不适用 | 无 HTTP handler/API 增删改；IPC/runtime 请求响应形状保持原有契约，仅调整既有命令内部校验、上下文与合并行为。 |

## 六文件审查

| 文件 | 审查结果 |
|---|---|
| `crates/adhd-domain/src/plan_chat.rs` | selected 长度≤30、ID 唯一、分钟 1..480；保留非模型档位的既有 17 分钟。首末 user、消息长度、历史裁剪仍在；桶和任务 ID 由强类型反序列化约束。 |
| `crates/adhd-shell/src/routes/plan_chat.rs` | E 取本地今日全部旧项，E 原序＋S 补项组成 B；B>30 明确 E001。任务标题、预计分钟和状态重读 DB；不存在、Captured/Archived、非 E 的 Active/Done 被拒。可编辑同 ID 采用 S，Active/Done 取 E，客户端不能解锁。Ready/Scheduled 各取 `7+|E|` 后按创建时间/ID 倒序混排，排除 E 后取 7；context/allowed 同源，context≤37。 |
| `crates/adhd-intelligence/src/llm/prompt.rs` | pc.v2 说明增量、遗漏旧项保留、Active/Done 自动保留和合并30上限。只裁候选标题；全部 taskId、selected 桶/分钟及最新消息保留，规则位于 system。必要结构超过2400时采用软预算与设计一致；没有要求模型回显非档位锁定分钟。 |
| `src/features/plan/plan-view.tsx` | 按 E、picked、跨状态混排新增前7去重；掉出新增窗口的 picked 继续展示。缺 selected 任务引用阻断保存；既有项完整展示承接 BUG-016。 |
| `src/features/plan/plan-chat-panel.tsx` | selected 独立从 picked 构造，发送前校验引用/状态/桶/分钟及合并30上限。统一合并函数保 E 原序、锁定原桶/分钟、新项草稿顺序；预览标题取任务 store，Done 分钟计容量。应用前重读当前目标日 plan/tasks，确认 key 绑定合并条目、容量、计划 updatedAt 与任务状态，变化后重新确认；同步 ref 防重复应用。保留020世代和021 day/revision 守卫。 |
| `src/lib/mock-transport.ts` | 同步内存快照复现 E∪S∪A、合法状态及 DB 事实口径；草稿合并保旧项/锁定/30边界。在途跨日拒旧结果且不计轮次。plan_set_items 保留17/30原分钟、派生 done/doneCount、拒31且不改旧计划；移除的 Scheduled 恢复 Ready。 |

后端 `candidate_snapshot` 中 plan、批量 E∪S facts 和两状态候选查询位于同一显式 Deferred 事务，事务提交后才调用 AI；正常最多5条查询，无逐项 taskGet/N+1。IN 的动态内容仅为 `?` 占位符数量，ID 全部经 `params_from_iter` 绑定；新增投影明确列出字段，ID 查询使用 tasks 主键，状态候选复用既有 status/created_at 索引并有≤37限制。没有新增写事务、迁移、凭证或敏感日志。

模型草稿仍先经现有 validator 的 allowed、唯一、合法桶、标准分钟档位及30项检查；route 再增量合并 E，可编辑项同 ID 更新，锁定项恢复原值，遗漏项补回，新增按草稿序追加。合并31仅拒草稿并保留回复；历史超30不截断、不写计划。危机预检、云门、授权 epoch、脱敏和聊天不写计划的原顺序保持，Provider 前后日期检查使用同一个采样日。

Safari 两处新增校验均使用 `Object.prototype.hasOwnProperty.call`（panel 的桶校验与 mock 的能量校验），可拒原型键且不依赖 Safari 15.0–15.3 缺失的 `Object.hasOwn`。

## 证据核对与验证边界

本角色没有重跑测试。已只读核对 shell 测试日志25 passed、all-target check 日志，以及三个子报告记录的 domain9、prompt13、validator10、typecheck、定向lint与diff成功结果。前端43场景脚本确实加载完整生产 TSX 和公开 mock，覆写 hooks/store、墙钟和等待；只读附加快照入口用于集合断言，不是生产测试出口。缺 API 兼容27场景在宿主与 TSX VM 中禁用 `Object.hasOwn`，覆盖五能量档、三桶和原型键拒绝；脚本覆盖并发计划新增后再次确认、30/31、锁定17/30、Done容量及020/021陈旧回调。旧源码负对照失败记录与其首个断言相符。

真实 GUI、真实模型、用户数据库未验证。请求未携带 targetDay，发起前旧日识别依赖前端 day/revision；后端采样日期无法观察 A→B→A 中间时钟跳变。应用前重读的是当前 store，跨窗口最终 DB 保存仍沿用既有 IPC/store 事务语义，没有新增比较交换保证。这些限制已由设计及变更报告明确，未发现本项可证实的新增 P0/P1。软预算极限时标题可能被完全裁掉，真实模型的理解质量仍需与执行安全区分；执行安全由权威 allowed 和合并校验承担。

## 问题与交接

P0、P1、P2 均无。建议按路由交给 test-engineer 完成正式 TASK-04 定向回归；本文不代替测试阶段，不修改源码、测试、workflow-state 或前序产物。

`event=CODE-REVIEW_passed`，`stage=CODE-REVIEW`，`status=passed`，`next_target=test-engineer`。

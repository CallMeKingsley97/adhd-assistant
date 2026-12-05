---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: summary
author: 最终汇总员
date: 2026-12-05
run_mode: manual
status: completed
---

# 全应用 24 项缺陷修复汇总

原审查的 **24 项已全部闭环（5 个 P0、19 个 P1）**。用户持续授权按优先级逐项推进，每项分别完成设计、实现、独立复核和针对性验证，自身回归先纠正再进入下一项；后续“继续”延续全部修复范围。最终结果以逐项状态和实际报告为准，需求中 BUG-001 的首项启动描述不代表最终范围。

安全方面，临时密钥统一阻断敏感持久写入，危机预检处理 UTF-8 边界，中文邻接证件号及 Unicode 数字边界脱敏保持完整片段。清库移除旧 AI 运行时，授权世代与发送准入临界区共同阻断尚未准入的旧请求、排队与重试。

计时与证据方面，完成步骤、任务和计划状态在同事务中推进；启动缓冲取消不入账。本地日查询统一半开 UTC 区间，暂停独立锚、运行段单调计时与可信检查点消除暂停漂移、墙钟跳变及离线补算，ETA 使用实时样本。全部导出包含长期历史，45 分钟提醒接入调度。新增三次追加迁移：`0002_session_paused_at.sql`、`0003_session_checkpoint.sql`、`0004_checkpoint_segment.sql`；原迁移保持不变。

计划与镜像方面，既有条目完整保留、任务分状态分页并按 ID 补齐引用；会话原子切段解决卡点启动冲突。清库世代、本地日期 revision 和请求守卫覆盖旧成功、旧失败及后续副作用；设置竞争通过权威重读收敛。AI 以同一只读快照统一旧项、已选项和混排候选，草稿增量合并保留遗漏旧项及 Active/Done 锁定值，预览、容量确认和提交共用当前结果。mock 拆解契约、捕获交接复位、本地细粒度步骤及 Safari 15 自有属性校验也已修复。

各项最终独立复核均通过；审查回流问题已在对应最终报告关闭。下表采用状态中的真实最终路径，BUG-005 为 Unicode 回修报告，BUG-016 为上限增量复核。BUG-001–003 的早期索引已依据既有报告补齐；BUG-002 未单独保留实现报告，因此不补造链接或阶段时间。

| ID · 优先级 | 问题与修复结果 | 独立证据 |
| --- | --- | --- |
| BUG-001 · P0 | 临时密钥加密写入统一拒绝并返回 E005 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-001-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-001-test-report.md) |
| BUG-002 · P0 | 预检窗口对齐字符边界，避免 UTF-8 切片崩溃 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-002-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-002-test-report.md) |
| BUG-003 · P0 | 清库同步移除旧 AI runtime/provider | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-003-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-003-test-report.md) |
| BUG-004 · P0 | 授权世代与准入锁阻断撤回后的排队、重试发送 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-004-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-004-test-report.md) |
| BUG-005 · P0 | 显式数字边界脱敏，保留完整回显检查片段 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-005-unicode-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-005-unicode-test-report.md) |
| BUG-006 · P1 | 同事务完成步骤、任务并派生计划完成状态 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-006-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-006-test-report.md) |
| BUG-007 · P1 | 以本地日两端 UTC 半开区间统一证据查询 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-007-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-007-test-report.md) |
| BUG-008 · P1 | 独立暂停锚固定时间轴终点，延长不移动 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-008-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-008-test-report.md) |
| BUG-009 · P1 | 启动缓冲取消零时长、零证据并恢复任务 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-009-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-009-test-report.md) |
| BUG-010 · P1 | 启动屏障冻结到可信检查点，离线不计时 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-010-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-010-test-report.md) |
| BUG-011 · P1 | 全量导出包含长期历史，敏感开关继续生效 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-011-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-011-test-report.md) |
| BUG-012 · P1 | 45 分钟单调提醒接入调度，双开关防重复 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-012-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-012-test-report.md) |
| BUG-013 · P1 | 运行段共享单调计时，检查点校验所属段 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-013-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-013-test-report.md) |
| BUG-014 · P1 | 本地细粒度步骤足量、动作明确且收尾在末 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-014-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-014-test-report.md) |
| BUG-015 · P1 | 成功交接后清结果并收回 64px，失败可重试 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-015-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-015-test-report.md) |
| BUG-016 · P1 | 完整保留旧计划集合，新增 30 项上限防越界 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-016-limit-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-016-test-report.md) |
| BUG-017 · P1 | 分状态完整分页，按 ID 水合与释放业务引用 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-017-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-017-test-report.md) |
| BUG-018 · P1 | 预期活动 ID 校验及原子切段，避免启动冲突 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-018-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-018-test-report.md) |
| BUG-019 · P1 | ETA 使用剩余秒与实时样本，暂停不造截止点 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-019-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-019-test-report.md) |
| BUG-020 · P1 | 清库世代贯穿 IPC、组件与副作用，拒收旧回包 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-020-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-020-test-report.md) |
| BUG-021 · P1 | 本地日期 revision 绑定编辑、请求与目标日 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-021-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-021-test-report.md) |
| BUG-022 · P1 | mock 同步返回拆解对象并复用异步结果 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-022-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-022-test-report.md) |
| BUG-023 · P1 | 全窗订阅设置，竞争以权威重读收敛 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-023-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-023-test-report.md) |
| BUG-024 · P1 | 统一旧项、已选与候选事实，增量合并锁定项 | [审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md) · [验证](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/bug-024-test-report.md) |

整体回归为 **599 passed、0 failed、2 ignored**；`pnpm build`（含类型检查及生产构建）、全量 `pnpm lint`、`git diff --check` 均通过。首次 Cargo 回归的本机 TCP 绑定失败已按权限流程原样完整复跑，三项 HTTP 替身合同测试恢复通过，正式计数来自完整原始日志。本汇总未重新测试或审查。

仍需按实际环境验证的边界：

- 两个全屏探测 ignored 测试需要真实图形会话与窗口；真实原生 GUI/WebView、多窗口旅程、Windows 和真实服务/系统集成未运行，未宣称已安装或运行真实 App。
- 前端陈旧结果拒收不能取消已进入后端的写命令；跨窗口最终数据库保存沿用已有事务语义，未新增数据库比较交换保证。后端日期采样无法观察中间 A→B→A 跳变。
- 旧记录缺少暂停历史或检查点，只能保守兼容，不能重建丢失时段；真实模型对裁短标题的理解质量未测，执行安全由权威事实与校验承担。

知识沉淀提炼 12 条可追溯经验，包括单调计时与运行段 owner、世代/revision 全链路、完整候选集合、设置竞争、Safari 兼容、负对照及精确增量审计。本轮未提交、发布，未对真实用户数据、系统钥匙串或真实 AI 服务执行操作。

产物索引：[原审查](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/bug-review-report.md) · [需求确认](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/01-requirement/requirement-report.md) · [逐项预案](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/02-design/remaining-fix-plan.md) · [最终设计](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/02-design/bug-024-candidate-integration.md) · [初期执行计划](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/02-design/execution-plan.md) · [最终实现](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-change-report.md) · [最终单项复核](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md) · [整体回归与原始日志索引](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/final-regression-report.md) · [知识沉淀（全局报告）](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/knowledge/app-wide-bug-fixes-2026-12-04.md) · [逐项状态](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/workflow-state.json) · [修复进度](/Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-fixes-2026-12-04/fix-progress.json)。未生成 HTTP API 文档；最终单项未增删 HTTP API，已有产物中的 IPC 契约说明按各实现报告追溯。

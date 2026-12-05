---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-006
---

# BUG-006 变更报告

已实现“做完了”在同一结束事务内完成关联步骤并推进任务；计划读取、导出和结束事件同步显示真实完成状态。已读取 workflow-state、原 BUG-006、remaining-fix-plan、developer 角色及 global/developer/sql-standard 规则。本轮只完成开发与自检，独立 CODE-REVIEW/TASK-04 由主线程继续调度。

## 变更文件与关键逻辑

| 文件 | 实际变更 |
|---|---|
| `crates/adhd-store/src/repo/sessions.rs` | 保留 finished 幂等早返。仅 Completed 调用既有步骤完成函数，按剩余未完成步骤数选择 Ready/Done；无关联步骤直接 Done。其他结束保持步骤未完成并返回 Ready。关联步骤、任务、会话及证据均在同一事务内；错误传播以整体回滚。 |
| `crates/adhd-store/src/repo/plans.rs` | get/list_all JOIN 权威 tasks.status，只有 Done 派生 item.done=true，重新计算 done_count。新增 list_by_task，以两次批量查询载入全部引用计划及其完整条目，避免逐计划查询；条目按 bucket/created_at 排序，与 get 一致。 |
| `crates/adhd-shell/src/routes/session.rs` | 写事务返回 Session、真实 TaskStatus 和完整引用计划，提交成功后广播 TASK_CHANGED、每份完整 PLAN_CHANGED、结束心跳。修改旧 Completed 无步骤测试预期为 Done，保留原测试。 |
| `src/lib/mock-transport.ts` | 同步关联步骤/无关联步骤/其他结束的完成契约，保留首次步骤完成时间，finished 重复结束直接返回，更新引用计划 done/doneCount 并发送完整计划事件。只涉及完成契约，未改其他 mock 功能。 |

本轮编辑仅以上四个源文件和本报告。累计工作区 15 个已修改源文件是前五项的 11 个文件加本项 4 个文件；未回滚他人修改，未执行包级 cargo fmt，未写 workflow-state、generic 报告或后续阶段产物。没有新增或删除 HTTP 接口；IPC 方法/参数/返回类型未变，本报告记录其完成行为与事件修正。

## Acceptance 验证结果

| 验收项 | 结果 | 证据 |
|---|---|---|
| 两步逐步推进，末步 Done | PASS | 新增 store 两步回归：首步时间写入、下一步仍未完成且任务 Ready；末步时间写入且任务 Done。shell 同时验证 Ready/Done 广播。 |
| Completed 无关联步骤 Done | PASS | 增强旧 store 事务测试及修改旧 shell 测试预期；mock 公共 transport 对照使用越界步骤索引制造无关联步骤。 |
| partial/其他结束不完成步骤 | PASS | store 覆盖 UserStop/Switch/TimeUp；shell 和 mock 检查 Partial 结束后步骤仍未完成、任务 Ready。 |
| 重复 finish 幂等 | PASS | 既有 store/shell 幂等测试保留；新增两步测试检查重复结束不改首次结果、完成时间及证据数。mock 检查重复结束不修改任务或再发计划事件，Running 首次结束增加一条证据、重复不再增加。 |
| 事务失败整体回滚 | PASS | 增强旧注入失败测试：收尾后注入无效 SQL，检查会话仍 Starting、无结束原因、证据零条、步骤未完成、任务仍 Active。 |
| 计划读取/导出 done 与 done_count | PASS | 新增计划测试覆盖六种任务状态，仅 Done 为完成；修改权威任务状态后重新读取与导出立即同步；跨 bucket 比较 get/list_all 结果。 |
| 引用计划完整事件 | PASS | store 检查所有引用计划、其他任务条目及无关计划过滤；shell 检查两份引用计划的完整 DayPlan、真实 done_count、与读取一致，以及无关计划不广播。 |

## 执行验证

| 命令 | 结果 |
|---|---|
| `cargo test -p adhd-store sessions --locked --offline` | 14 passed，0 failed。 |
| `cargo test -p adhd-store plans --locked --offline` | 2 passed，0 failed；最终条目排序变更后再次通过。 |
| `cargo test -p adhd-shell routes::session --locked --offline` | 12 passed，0 failed；最终计划查询变更后再次通过。 |
| `cargo check -p adhd-shell --all-targets --locked --offline` | 通过。 |
| `npm run typecheck` | 通过。 |
| `node /private/tmp/bug006-mock-check.cjs` | PASS；用已安装 TypeScript 临时转换模块，通过公共 invoke/listen 验证两步、末步、无关联步骤、Partial、幂等、计划读取和完整事件。未修改仓库测试配置。 |
| `git diff --check` | 通过。 |

测试使用内存数据库、测试密钥和 Noop 平台；未触及真实用户数据库或 Keychain，没有安装依赖或调用 AI/外部业务服务。

## 技能使用与执行限制

客户端 TypeScript 修改前检查了 modern-web-guidance。首次误用 `pnpx --offline`，该参数被 pnpx 解析为包名并触发 registry DNS 失败；立即中止，无下载。随后直接运行本地已缓存 CLI 完成离线搜索；返回进度组件/滚动同步等低相关结果，没有适用于任务完成契约的指南，未引入其 UI/API 建议。所有有效编译、测试和 mock 对照均使用现有本地依赖。

BUG-006 已完成本阶段实现与自检；Starting 取消、暂停锚、其他 mock 差异按后续独立 BUG 的既定边界留待对应阶段，未宣称已修复。

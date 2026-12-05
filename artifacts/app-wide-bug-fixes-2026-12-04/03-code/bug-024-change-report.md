---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师（汇总）
date: 2026-12-05
run_mode: manual
---

# BUG-024 候选与草稿整合变更报告

本项已实现六个白名单生产文件，并完成 TASK-03 自检：较新 Scheduled 与 Ready 使用相同候选排序，窗口外已选任务继续展示和提交；AI 草稿按增量合并保留旧计划，并恢复 Active/Done 的原桶和分钟。预览、容量确认与提交共用合并结果，应用前再次按当前目标日计划校验。汇总发现的 Safari 15 `Object.hasOwn` 兼容问题已由前端角色修正，并通过缺少该 API 的 27 个场景；主线程根据最终子报告补齐本汇总。

## 实现摘要与文件边界

本项按 `02-design/bug-024-candidate-integration.md` 统一今日已有计划 E、本次已选 S 和新增候选 A。服务端只信数据库事实，在同一只读快照内形成 E∪S 和统一排序候选，模型草稿经原 validator 后与 E 增量合并；遗漏旧项继续保留，Active/Done 恢复旧桶和分钟。提示词同步为 pc.v2。

| 白名单源码文件 | 所属子任务 | 变更 |
|---|---|---|
| `crates/adhd-domain/src/plan_chat.rs` | 后端 | selected≤30、ID 唯一、分钟 1..480，保留既有 17 分钟原值 |
| `crates/adhd-shell/src/routes/plan_chat.rs` | 后端 | 权威集合/参数化批量水合、Deferred 快照、混排候选、增量合并锁定、发送过程跨日拒收 |
| `crates/adhd-intelligence/src/llm/prompt.rs` | 提示词 | pc.v2、增量/锁定/30 项约束、保留完整 ID 和已选事实的软预算裁剪 |
| `src/features/plan/plan-view.tsx` | 前端 | Ready/Scheduled 同序，补入旧项与 picked，掉出七项窗口仍展示，缺 selected 引用明确阻断 |
| `src/features/plan/plan-chat-panel.tsx` | 前端 | selected 独立构造、预览与应用前合并、锁定恢复、30 项/容量检查、确认绑定当前内容与状态、同步在途保护 |
| `src/lib/mock-transport.ts` | 前端 | 权威内存快照、同序候选与请求校验、锁定合并、跨日拒旧结果、保存原分钟及 done/doneCount 派生 |

现有 `validate.rs` 无需修改；未使用可选 `routes/plan.rs` 白名单。后端精确 patch 仅含两个文件，前端精确 patch 仅含三个文件，加提示词文件共六个生产文件；汇总代码/产物来源仅限本阶段，保留 BUG-001–023 既有工作副本改动。没有依赖、迁移或通用仓储改动。

## 关键逻辑与设计映射

- E 按今日计划原序、S 按请求顺序补项；S 只覆盖 Ready/Scheduled 旧项，Active/Done 取 E。E∪S≤30。A 排除 E，对 Ready/Scheduled 按 `created_at DESC,id DESC` 混排取前 7；context.candidates 按 E、S、A 去重，最多 37，allowed 与 context 同源。
- selected 长度/重复/分钟先经 domain 校验。route 在一个 `db.read` 内显式开启 Deferred 只读事务，读取本地今日计划、参数化 IN 批量任务事实和两状态各 `7+|E|` 条候选；完成后 commit，再调用 AI。正常最多 5 条查询，避免逐项查询。不存在、Captured/Archived 或不属于 E 的 Active/Done 返回 E001；标题/预计分钟取 DB，容量由请求 energy 重算。
- 模型草稿继续经过现有 allowed、重复、标准档位与 30 项检查。route 合并时保留 E 原序，可编辑同 ID 更新，锁定项恢复原桶/分钟，新增按草稿顺序追加；17/30 分钟旧项不强制转档。合并超过 30 项仅拒绝草稿并保留有效回复；历史 31 项不截断、不写计划。
- pc.v2 不扩上下文状态字段，准确说明 selected 同时含已有计划和本次选择，仅已有计划遗漏项由服务器保留；Active/Done 旧桶/分钟自动保留，无需模型回显。模型输出仍限标准档位和 30 项。
- 2400 字符为软预算，只裁候选标题，完整保留所有 taskId、已选桶/分钟及最新消息，锁定和合并规则在 system 中。37 候选＋30 selected＋900 字符最新消息去掉全部标题后仍为 4491 字符，必要结构优先；最新消息仅沿用首尾 trim，不删实际指令。现有消息上限仍为 1000。
- 前端候选按 E、picked、混排新增前七项去重；selected 独立从 picked 构造，不以七项候选窗口截断。发送前检查长度、任务引用、状态和参数；应用前读取目标日当前 plan 与 tasks store，重新合并并拒绝缺引用、非法状态、重复与 31 项结果。
- 预览标题取任务 store，总分钟包括 Done，容量按 energy 重算。预览、分钟合计、20% 超容量确认与提交使用同一合并逻辑；确认绑定合并条目、容量、计划更新标记和任务状态，计划改变需再次确认，新草稿清除旧确认。同步在途保护避免重复应用，成功后不启动会话。
- mock 使用单次同步内存快照，复现 E∪S∪A、数据库事实口径、状态校验和锁定合并。`plan_set_items` 严格 30 项且保存原分钟，从任务状态派生 done/doneCount，非法保存不修改旧计划；被移除的 Scheduled 恢复 Ready。
- 请求没有 targetDay，IPC/runtime 不扩字段。后端采样 `today_local`，Provider await 前后核对日期并用采样日记轮次；前端继承 BUG-021 targetDay/revision 及 BUG-020 数据世代 guard，发送/应用的陈旧回调不发起 IPC。mock 在等待后拒绝跨日旧结果且不累加轮次。

## Acceptance 验证结果

| 验收项 | 结果 | 证据与边界 |
|---|---|---|
| 较新 Scheduled＋7 旧 Ready、同时间跨状态 ID 倒序 | PASS | Provider 替身收到生产 prompt，Scheduled 草稿经生产 validator 放行；公开 mock task_list/快照及完整 PlanView handler 同序 |
| 候选窗口外 selected/已有项完整保留、E∪S≤30/context≤37 | PASS | ProviderRuntime 集成链、30/37 边界；PlanView 刷新后保留掉窗 picked，contextOf 独立携带 selected/原 17 分钟 |
| 伪造 ID、重复、非法状态与 31 项拒绝 | PASS | 后端 E001，假运行时调用计数 0；公开 mock transport 与完整 TSX submit/apply 拒绝非法状态、分钟/桶和 31 项 |
| 同一 Deferred 快照和参数化批量查询 | PASS | 后端精准 source diff；计划、任务事实、候选、allowed、锁定状态同源 |
| 草稿遗漏旧项、Active/Done 改桶分钟恢复、17/30 原值保留 | PASS | 生产 route/validator、mock handler 及完整 TSX 预览/提交断言；旧项原序和新增草稿序 |
| 合并 30/31、历史 >30 不截断 | PASS | 后端 30 通过、31 保留回复拒草稿、历史 31 条仍完整保存在隔离数据库；前端 apply/submit 与 mock 保存拒绝 31 项且旧计划不变 |
| Done 分钟计容量、预览/确认/提交使用当前重合并、20% 容量确认 | PASS | 17＋30＋25=72 分钟统一预览/提交，45 分钟容量先确认；计划并发新增项后再次确认并保留该项 |
| 跨日、日期 revision、世代拒收 | PASS | Provider 替身推进一天，旧回复 E001，旧/新日轮次均 0；mock 在途跨日不计轮次，完整组件 day/revision/generation 陈旧 apply/send 回调均拒收 |
| pc.v2 与预算裁剪不丢 ID/锁定/实际消息 | PASS | 13 个 prompt 测试，含 37/30/900 边界与尾部真实指令 |
| 聊天不写计划与原有安全门保持 | PASS | 后端集成前后 day_plans/plan_items 数量一致；危机、同意、授权 epoch 与脱敏旧回归保持 |
| Safari 15 缺少 `Object.hasOwn` 时的前端/mock 校验 | PASS | 两处调用已改为 `Object.prototype.hasOwnProperty.call`；27 个禁用该 API 的 mock/完整 TSX 场景通过，包含五能量档、三合法桶及原型键拒绝 |

## 实际验证与素材

汇总过程没有重复运行测试，下表记录子任务已实际执行的命令与结果，不内联完整日志。

| 实际命令 | 结果 | 证据 |
|---|---|---|
| `cargo test -p adhd-domain plan_chat -- --nocapture` | 9 passed，0 failed | 后端子报告及对应工具记录 |
| `cargo test -p adhd-shell routes::plan_chat -- --nocapture` | 25 passed，0 failed | [shell 测试日志](bug-024-backend-shell-test.log)；含 9 个新增回归、保留 16 个旧测试 |
| `cargo check -p adhd-shell --all-targets` | PASS | [后端检查日志](bug-024-backend-check.log) |
| `cargo test -p adhd-intelligence llm::prompt::tests -- --nocapture` | 13 passed，0 failed | 提示词子报告及对应工具记录 |
| `cargo test -p adhd-intelligence llm::validate::tests::plan_chat -- --nocapture` | 10 passed，0 failed | 提示词子报告及对应工具记录 |
| `cargo check -p adhd-intelligence` | PASS | 提示词子报告及对应工具记录 |
| 局部 `git diff --check`、后端精准 patch `git apply --reverse --check` | PASS | 两个后端白名单和 prompt 的局部检查，后端精准 patch |
| `node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-frontend-validation.cjs` | 43 项检查 PASS，退出码 0 | [完整 TSX/公开 mock 验证脚本](bug-024-frontend-validation.cjs)与前端子报告、对应工具记录 |
| 同脚本 `--compat-only` | 27 项检查 PASS，退出码 0 | 宿主和 TSX VM 均禁用 `Object.hasOwn`，修正后未重复既有 43 场景；最终 typecheck/lint/diff 再次通过 |
| `BUG024_BASELINE=/tmp/bug024-frontend-baseline node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-024-frontend-validation.cjs` | 负对照按预期失败，退出码 1 | 子任务修改前源码基线；首项捕获旧 mock 将 17/30 分钟 normalize 成 15/25 |
| `pnpm typecheck` | PASS，退出码 0 | 前端子报告与最终工具记录 |
| `pnpm exec eslint --config src/dev/eslint.config.mjs src/features/plan/plan-view.tsx src/features/plan/plan-chat-panel.tsx src/lib/mock-transport.ts` | PASS，退出码 0 | 三个前端白名单定向检查，前端子报告与最终工具记录 |
| `git diff --check` | PASS，退出码 0 | 前端最终检查记录；精确子任务 patch 为三个白名单文件 |

子报告：[后端](bug-024-backend-change.md)、[前端/mock](bug-024-frontend-change.md)、[提示词](bug-024-prompt-change.md)。源码证据：[后端精准增量 patch](bug-024-backend-source-diff.patch)、[前端精准增量 patch](bug-024-frontend-source-diff.patch)（485 行、三个文件）；提示词子报告已逐段记录局部 source diff。精准 patch 的基线均为对应子任务接手时工作副本，避免包含此前 BUG-020/021 等累计改动。

## 接口、限制与阶段交接

本项没有 HTTP handler/API 增删改，无需生成 HTTP `api-docs.md`。IPC 名称、请求/响应字段、runtime 契约保持原有形状；变化为原命令的请求校验、权威上下文和草稿合并行为。

后端验证使用隔离内存数据库、假时钟及 Provider/Runtime 替身；前端验证加载完整生产 TSX 组件与公开 mock transport，替换 React hooks/store、墙钟及等待，并向编译后的 mock 附加只读快照入口辅助断言，生产源码没有增加测试出口。未访问用户数据库、真实模型或原生 Tauri GUI，不宣称已完成真实可见交互验收。前端已检索 forms/js Modern Web Guidance，沿用现有编译目标与交互。

真实 AI 对裁短标题的理解完整度没有验证；执行安全依赖后端事实与合并校验。请求未携带 targetDay，发起前日期校验由前端负责；后端当前时钟契约无法观察 A→B→A 的中间日期跳变。跨窗口应用时的数据库事务并发语义仍沿用既有 IPC/store 架构，应用前重读 store 不新增数据库比较交换事务。

TASK-03 自检通过；Safari 15 缺 API 兼容项已关闭。本汇总不代替 CODE-REVIEW 或正式 TASK-04，阶段状态仍由主线程负责。汇总与主线程最终合并仅写本文档，未修改业务源码、未重复测试，也未提交。

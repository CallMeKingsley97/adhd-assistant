---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 后端开发子代理
date: 2026-12-05
run_mode: manual
---

# BUG-024 后端与 domain 实现记录

本次源码只修改 `crates/adhd-domain/src/plan_chat.rs`、`crates/adhd-shell/src/routes/plan_chat.rs`。以进入任务时的当前工作副本为基线生成精准增量 patch，保留此前 BUG-001–023 改动；未写 workflow-state、review 或 04-e2e。已读取最新 state、BUG-024 设计、developer 角色与 global/developer/sql-standard 规则。按父线程指示不再派发子代理。

## 实现与方案映射

| 设计约束 | 实现 |
|---|---|
| E∪S 完整保留，统一排序 | E 按今日计划原序，S 补项随后；可编辑旧项使用 S 的桶/分钟，Active/Done 使用 E。A 为排除 E 后 Ready/Scheduled 按 `created_at DESC,id DESC` 混排前 7；最终 candidates 按 E、S、A 去重。 |
| 请求校验 | domain 拒绝 selected 超 30、重复 ID 和 1..480 外分钟，17 分钟原值允许。服务端批量重读 E∪S，ID 不存在、Captured/Archived、非 E 的 Active/Done 返回 E001。标题和预计分钟来自 DB，容量按请求 energy 重算。 |
| 单次快照与批量查询 | 一个 `db.read` 中显式 `Transaction::new_unchecked(Deferred)`，计划、selected 参数化 IN 水合、两状态各 `7+|E|` 足量候选均在事务内完成；只读查询后 commit，再调用 AI。正常最多 5 条查询，不随 selected 数量逐项查询。allowed、context.selected 与锁定状态共用这份快照。 |
| 30/37 上限 | E∪S 超 30 返回明确 E001；历史 31 项不截断、不写计划。candidates 最大为 30+7=37。 |
| 草稿增量合并 | 生产 validator 先检查模型档位/allowed/重复/30 项；route 再按 E 原序保留旧项、更新可编辑同 ID、恢复锁定项原桶/分钟，新项按草稿序追加。合并后超 30 返回 `draft=null`、`error.plan_draft_invalid`，保留有效回复。 |
| 日期与既有安全边界 | 采样 `today_local` 生成快照，Provider await 前后检查仍为同一本地日；跨日 E001，轮次始终使用采样日。保留危机预检、同意/开关门、授权 epoch、脱敏、历史裁剪与不写计划契约。 |

## Acceptance 验证

| 验收项 | 结果与证据 |
|---|---|
| 较新 Scheduled + 7 旧 Ready | PASS；Provider 替身接收真实生产 prompt，生产 validator 放行 Scheduled 草稿；伪造客户端标题未发送。相同 created_at 的混合状态按 ID 倒序。 |
| 候选窗口外 S、E 保留 | PASS；窗口外 S 经 `send → ProviderRuntime → validator` 生成合法草稿；快照包含全部 E、S 与 7 新候选。 |
| 伪造 ID、非法状态、重复、31 项 | PASS；E001 且假运行时调用计数为 0。Active/Done 只允许属于 E，客户端改桶/分钟不会解锁。 |
| 草稿遗漏旧项、锁定恢复、17/30 分钟 | PASS；遗漏旧项保持 17 分钟；Active/Done 被模型改成其他档位后恢复原桶与 17/30 分钟；保留 E 原序和新增草稿序。Done 分钟计入完整总量。 |
| 合并 30/31 与历史 >30 | PASS；30 项通过，31 项只拒绝草稿保留回复；历史 31 项完整拒绝且数据库仍有 31 条。 |
| 跨日拒收 | PASS；Provider 替身推进一天，旧回复返回 E001，旧日和新日轮次均为 0。 |
| 聊天不写计划 | PASS；Provider 集成链前后 day_plans/plan_items 行数一致。 |

实际执行：

- `cargo test -p adhd-domain plan_chat -- --nocapture`：9 passed，0 failed。
- `cargo test -p adhd-shell routes::plan_chat -- --nocapture`：25 passed，0 failed；含本项 9 个新回归，保留原有 16 个测试。
- `cargo check -p adhd-shell --all-targets`：通过。
- 两个白名单文件 `git diff --check`：通过。
- 精准 patch `git apply --reverse --check`：通过。

验证均使用隔离内存数据库、假时钟与 Provider/Runtime 替身，未访问真实模型或用户数据库。日志为 [shell test](bug-024-backend-shell-test.log)、[all-target check](bug-024-backend-check.log)，源码增量为 [backend patch](bug-024-backend-source-diff.patch)。domain 测试输出见任务工具记录（9 passed）。

## 边界

请求没有 targetDay；按父线程确认，本项不扩 IPC/runtime。发起前识别客户端旧日仍依赖 BUG-021 的前端 targetDay/revision 守卫，后端负责发送过程日期变化的拒收。服务端只采样日期，无法观察 A→B→A 的中间时钟变化；沿用现有时钟契约。

无已知阻塞。最终应用时的当前计划重合并和 020/021 前端守卫由前端子任务负责；本记录不替代独立 CODE-REVIEW 或正式 TASK-04。

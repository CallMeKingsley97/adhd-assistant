---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-018
---

# BUG-018 变更报告

卡点开始动作改为带预期活动 ID 的原子切段。旧段进展、证据、任务状态和新段共同提交；新段创建失败保留旧段及其单调计时锚。普通 start 仍在有活动段时返回 E003，未引入新命令或权限。实现依据 `02-design/bug-018-session-switch-design.md` 和 remaining-fix-plan 的 BUG-018；已读取当前 workflow-state、global/developer/sql-standard 规则及 BUG-006/009 的完成、取消契约。

## 变更文件

| 白名单文件 | 关键逻辑 |
|---|---|
| `crates/adhd-store/src/repo/sessions.rs` | 新增 `start_with_expected_in_tx`；同事务校验活动 ID、目标合法性，复用 Switch/PartialProgress 收尾或 Starting 取消，再插入 `continue_of=旧ID` 的新段。失败整体回滚。新增主键冲突触发的新段 INSERT 失败测试，验证会话、任务与证据回滚。 |
| `crates/adhd-shell/src/routes/session.rs` | 保留原四参 start wrapper，新入口接收可选 expected。持有 SessionOps→DB，取同一 mono 样本；卡点关联目标首个未完成步骤，提交后才 register 新锚。去重读取旧、新任务及完整引用计划，广播最终状态；同任务只播 Active。start/extend/finish/pause/resume 立即发布包含权威秒数的 tick 与 bar。旧 finished ID 重试读取真实 active，clear(oldId) 保留新锚。新增六个定向测试。 |
| `crates/adhd-shell/src/scheduler.rs` | 活动 tick 增加 plannedSec/actualSec；idle 增加两个 0 字段，保留原状态推进、检查点和提醒逻辑。 |
| `src-tauri/src/commands.rs` | session_start 增加 `Option<SessionId>`，转调新 shell 入口；其他调用方继续使用四参 wrapper。 |
| `src/lib/ipc.ts` | sessionStart 第四参数为 `expectedActiveId?: SessionId \| null`；SessionTick 增加可选 plannedSec/actualSec，保留旧后端兼容。 |
| `src/lib/mock-transport.ts` | 公共 session_start 先校验并准备全部对象，再同步提交切段；不串调 finish/start。复刻取消、证据、首个未完成步骤、continuedOf、最终任务/完整计划事件；旧 finish 重试发布当前活动 tick，extend 即时带权威秒数。 |
| `src/store/session.store.ts` | start 透传 expected；hydrate 用请求序号与镜像修订拒收迟到响应；clear 作废在途 hydrate/start。finish 仅清请求 ID。applyTick 先更新计划秒再使用累计秒或兼容估值；保留 Starting 迟到保护。extend 返回保留已收到的较新累计秒，避免 DB 基数覆盖即时 tick。 |
| `src/app/providers.tsx` | 空镜像和不同 ID 均合并水合，保留最新 tick，水合后核对 ID 再应用；按请求序号拒绝旧水合回调。idle 从有镜像转空时清除并刷新任务/当日计划一次，后续 idle 无查询。 |
| `src/features/blocker/blocker-flow.tsx` | 两个开始入口共用同步 busyRef；点击捕获当前 ID，模板/替代项共用合法时长；按钮明确“记下当前进展，开始这 N 分钟”，第三轮固定 2 分钟。失败保留解药并 hydrate 当前段。 |

本轮仅修改以上九个源文件和 BUG-018 两份产物。未修改 workflow-state、锁文件、迁移、依赖、权限、其他已完成差异或后续阶段产物；未执行包级格式化，没有开始 BUG-019。

## Acceptance 验证结果

| 验收项 | 结果 | 证据 |
|---|---|---|
| Running/Paused/Overtime/Starting 原子切换 | PASS | shell 参数化四态测试验证 old finished/switch、正确 actual、Starting 零入账，new planned=120、continue_of 正确；公共 mock 对照四态。 |
| 首步已完成、目标首个未完成步骤 | PASS | shell 三步夹具预先完成第一步，旧关联第三步，切换后关联第二步；公共 mock 同样验证。 |
| 跨任务与完整计划事件 | PASS | shell 验证旧 Ready、新 Active，两份引用计划完整且共享计划只发一次；同任务测试只发一条 Active。公共 mock 校验跨任务和包含两条目的完整计划。 |
| 普通 start 和 expected 冲突 | PASS | 既有普通 start E003 保持；新增无活动/ID 不匹配零写入测试；public mock 覆盖缺省与 null 仍保持普通 start。 |
| 双击与同 expected 并发单赢家 | PASS | shell 双线程真实共享 SessionOps 竞争只创建一段、一条证据，另一请求 E003；production Blocker 同一渲染双击和两个入口竞争只请求一次；public mock Promise.allSettled 对照。 |
| 新段失败回滚与旧锚继续 | PASS | store 用重复主键在旧收尾后制造新 INSERT 失败；shell 用 INSERT trigger 失败，核对旧会话不变、旧 Active/目标 Ready、证据零条、无成功事件，继续 15 秒仍从原单调锚累计。mock 公共入口覆盖无效参数、目标缺失及 ID 分配异常，全部保持旧会话/证据，后续计时继续。 |
| 旧 ID finish 不清新段 | PASS | shell 断言重试仍返回旧 Switch，tick/bar 指向新 ID 且累计秒正确，后续锚继续；production store 在旧 finish pending 期间切入新段，迟到返回保留新段；mock 对照。 |
| 新 ID 与跨窗 extend 镜像 | PASS | production Providers 合并同 ID 多条 tick，一次 hydrate 后应用最新值；不同新 ID 两次请求乱序返回保留最新段；store 接受新 plannedSec/actualSec，旧 payload 可估值；extend 迟到返回不抹去新 tick 累计。 |
| idle 一次刷新、迟到水合拒收 | PASS | production Providers 连续两个 idle 仅刷新一次任务/计划；pending hydrate 遇 idle 后返回不能复活旧镜像；store 并发 hydrate、新 start/clear 之后旧响应均拒收。 |
| 模板/替代项/第三轮 2 分钟/失败恢复 | PASS | production TSX handler 验证模板 180 秒显示和请求均为 3 分钟、替代项为 4 分钟、第三轮 2 分钟；冲突保留解药并水合真实 ID，下次重试使用最新 ID。 |

## 执行验证

| 命令 | 结果 |
|---|---|
| `cargo test -p adhd-store sessions --locked --offline` | 27 passed。 |
| `cargo test -p adhd-shell routes::session --locked --offline` | 25 passed。 |
| `cargo test -p adhd-shell scheduler --locked --offline` | 18 passed。 |
| `cargo check -p adhd-shell --all-targets --locked --offline` | 通过。 |
| `cargo check -p adhd-ai-assistant --lib --locked --offline` | 通过，含 Tauri 新可选参数签名。 |
| `npm run typecheck` | 通过。 |
| `npm run lint` | 通过。 |
| `node /private/tmp/bug018-frontend-check.cjs` | 19 个场景通过；临时转换并运行真实 Zustand store、Providers 与 BlockerFlow 组件处理器，控制 Promise 返回顺序。 |
| `node /private/tmp/bug018-mock-check.cjs` | 7 组公共 invoke/listen 场景通过，含四态循环、事务前校验/分配失败、并发、旧 finish、跨任务计划和 extend tick。 |
| `node /private/tmp/bug009-mock-check.cjs` | 既有缓冲取消/时钟顺序回归通过。 |
| `node /private/tmp/bug006-mock-check.cjs` | 既有完成步骤/任务/计划/幂等回归通过。 |
| `git diff --check` | 通过。 |

所有测试使用隔离内存库、固定测试密钥、Noop 平台及已有本地 TypeScript 依赖，未访问真实用户 DB、Keychain、网络或 AI 服务。前端处理器测试验证实际生产代码的状态和请求边界，未宣称已完成真人浏览器走查。后续独立 CODE-REVIEW/TASK-04 由主线程调度。

## Modern Web Guidance

本轮使用缓存 CLI 离线检索 React 异步水合与迟到响应协调；返回身份认证、跨文档过渡等低相关指南，没有适用于本次 IPC/Promise 状态协调的具体指南，因此未引入其 API 或依赖。

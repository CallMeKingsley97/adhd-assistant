---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-02
author: 架构师
date: 2026-12-04
run_mode: manual
bug: BUG-018
---

# BUG-018：卡点原子切段

018 当前仅准备设计，待 017 闭环后实施。现状是卡点再次 start 触发 E003；此外新 ID 心跳被 store 拒收、idle 心跳被 Providers 忽略，旧 ID 重复 finish 会误播 idle。

## 契约与事务

`session_start` 增加 `expectedActiveId?: SessionId`，返回仍为 Session，无新命令或权限。未传（兼容 null）保持普通 start，有活动仍 E003；不引入 null 表示“必须空闲”的第三态。传 ID 必须等于事务内真实 active.id，无活动或不匹配均 E003、零写入。保留 shell 四参 start 包装，commands 调用新增带预期值的内部入口，避免修改其他调用点。

持有 `SessionOps → DB`，取同一 mono 样本，在一个写事务内校验预期、按旧会话自身 task 结束、插入目标 task 新段。复用 finish：`Switch + PartialProgress + note=None`，actual 取单调累计；Starting 复用 009 的零入账取消。新段 `continue_of=旧ID`、`planned_sec=N*60`，按目标 task 的步骤顺序关联首个未完成步骤，无则空；普通 start 保留 stepIndex。重复旧 expected 的请求冲突，不能结束已经创建的新段；无需新增重放协议。

插入或校验失败整体回滚，旧段、证据、任务及旧锚保持；只有 committed 成功才 register 新锚。提交未知仍沿用现有恢复屏障。提交后读取去重的旧/新 task 最终状态及关联计划：同 task 只播最终 Active，跨 task 各播真实状态，不能拿目标 task 冒充旧段所属任务。

## 前端与事件

两个卡点开始入口共用同步 `busyRef`，点击时捕获当前镜像 ID；无会话不传。模板/替代项统一计算合法 N，按钮写“记下当前进展，开始这 N 分钟”，请求同一 N，第三轮固定 2；失败保留解药并同步当前会话。

切换只播新段一次 tick，附当前 ID、plannedSec、actualSec，并立即调用现有 publish_bar_state。start/extend/finish 与 scheduler 使用一致字段；TS 新字段可选。finish 在同一 SessionOps 下读取真实 active，旧 finished ID 重试仍返回旧记录，但 tick/bar 指向真实活动段，clear(oldId) 不退役新锚。

Providers 遇空镜像或不同 ID 要合并 hydrate，不能直接丢弃；保留最新待处理 tick，水合后核对 ID 再应用，以请求序号拒收迟到返回。store 的 finish 返回也须核对请求 ID，不能清除期间切入的新段。idle 仅在有镜像→无会话时 clear 并刷新任务/当日计划，后续 idle 不重刷。同 ID 先更新 plannedSec 再更新累计秒，支持跨窗 extend；保留迟到 Starting guard。

## 文件白名单与验收

源码根路径均为仓库根：

- `crates/adhd-store/src/repo/sessions.rs`
- `crates/adhd-shell/src/routes/session.rs`
- `crates/adhd-shell/src/scheduler.rs`（仅补心跳计划秒/累计秒）
- `src-tauri/src/commands.rs`
- `src/lib/ipc.ts`
- `src/lib/mock-transport.ts`
- `src/store/session.store.ts`
- `src/app/providers.tsx`
- `src/features/blocker/blocker-flow.tsx`

另写 `03-code/bug-018-{change-report,ipc-contract}.md`；mock 同步校验、先验证后变更，复刻 switch/取消/事件语义，不串调两个 handler。

目标用例：Running/Paused/Overtime/Starting；第三轮 2 分钟；首步已完成；跨 task；普通 start 冲突；双击及同 expected 并发仅一新段/一证据；插入失败全部回滚且旧锚继续；旧 ID finish 不清新段；新 ID/跨窗 extend 水合正确；idle 只刷新一次、迟到 hydrate 不覆盖新段。复用内存 repo fixture、独立墙钟/mono 测试与事件订阅，运行 sessions/session/scheduler 过滤测试、受影响 crate check、前端 typecheck/lint 和 mock 行为验证。本阶段未运行测试、未改源码/状态/既有计划。

已查询 modern-web-guidance 的异步协调 `js` 指导；本设计沿用现有 IPC 与 Promise，没有新增适用的 Web API。

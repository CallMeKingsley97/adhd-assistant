---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 修复开发
date: 2026-12-04
run_mode: manual
---

# BUG-019 变更报告

## 范围与结果

仅修改 `src/lib/time.ts`、`src/features/timer/timer-view.tsx`、`src/store/session.store.ts` 与必要的 `src/app/providers.tsx`；未修改持久计时、后端 clock、工作流状态、锁文件或其他 BUG。

- `formatEndTime(sampledAt, remainingSec)` 以采样墙钟（毫秒或 ISO）加权威剩余秒计算结束时间，跨日比较采样日与结束日。修正注释与 Timer 调用点，避免使用 startedAt 加全段 plannedSec。
- 会话镜像新增 `tickReceivedAt`，初始为 null；水合、接受的 tick、pause/resume/start 操作响应建立对应采样，finish/clear 清除。该字段只服务展示，不参与 actualSec 或持久时长计算。
- Timer 使用固定采样与剩余秒配对渲染 ETA，重渲染不重新取当前时间；未取得采样时不显示错误 ETA，暂停和 Overtime 保留原有状态文案。
- 保持 BUG-018 的会话 ID、revision 与迟到响应保护。start 若沿用同 ID 较新 tick，也沿用该采样；extend 若合并采用较新 actualSec，沿用它的采样，避免把等待响应的墙钟时间重复加入 ETA。响应包含更大 actualSec 时才建立对应新采样。
- Providers 仅增加最新 tick 接收时刻的 ref，并把它传给新会话 ID 水合后应用的排队 tick；避免异步水合/任务刷新延迟改变原始 tick 的截止时间。

## 实际验证

- `node /private/tmp/bug019-eta-check.cjs`：15 个场景通过。真实 React SSR 渲染生产 TimerView，执行生产 Zustand SessionStore 与 time helper，IPC 使用 stub。
- 覆盖：10 分钟已做 4 分钟，10:10 恢复显示 10:16；外部恢复 tick 同结果；重复渲染稳定；延长 5/10 分钟时较新 actualSec 的采样保持；响应带更大 actualSec 的新采样；新 ID 与迟到 start/hydrate；跨午夜及跨日标记；暂停/超时不显示固定 ETA；未采样不显示；finish/clear 清理；显式传入排队 tick 原接收时刻；无效 ID/Starting 旧 tick 不改变采样。
- `node /private/tmp/bug018-frontend-check.cjs`：19 个生产 SessionStore / Providers / BlockerFlow 场景通过。
- `pnpm typecheck`、四文件定向 ESLint、`git diff --check`：通过。

## 边界与指南

未操作真实主窗或悬浮条，跨入口一致性通过其共用权威 tick 路径验证。墙钟接收时刻只用于预计时间，不能纠正已在传输前产生的任意网络延迟；下一权威 tick 会更新显示。未改变实际计时和持久化语义。

沿用本轮已检索的 Modern Web Guidance `js`。生产代码继续使用既有日期与 React/store 结构，未新增 Temporal、polyfill 或依赖。

## CR 回流：数据库累计基数不能建立实时 ETA

独立复核发现 P1：真实 `sessionActive` 返回的是持久 actualSec 基数，运行 4 分钟时仍可能为 0。原 fixture 使用实时 actualSec=240，掩盖了水合用 `Date.now()+600秒` 显示错误 ETA 的情况。

本次仅增量修改 `session.store.ts`，修正上文的水合/延长采样描述：水合始终将 `tickReceivedAt` 置 null，等待真实 tick 建立 ETA；extend 若没有可信旧采样，或者采用了没有对应实时采样的较大数据库基数，也保持 null。resume 回包的冻结实际秒仍可作为恢复起点；若期间已有更晚 Running/Overtime tick，则保留其配对采样与剩余事实，不让迟到回包重新取样。没有修改 Providers、后端计时或持久化字段。

原 15 个 SSR/store/time 场景按“水合先无 ETA，实时 tick 后才显示”更正，新增 5 个确定性场景后共 20 个通过：DB base=0 且已运行 4 分钟先无 ETA、tick 后 10:10；两种无可信旧采样的延长回包先无 ETA、实时 tick 后 10:15；resume 期间收到 live tick 后迟到回包仍保留 10:16；新 ID 水合 base=0 后应用排队 tick 原接收时刻仍为 10:10。typecheck、单文件 ESLint 与 diff 检查通过，未重复其他旧脚本。

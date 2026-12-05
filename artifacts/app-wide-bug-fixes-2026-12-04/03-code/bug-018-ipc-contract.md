---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-018
---

# BUG-018 IPC 契约

沿用现有 Tauri 命令和权限；没有新增 HTTP API、IPC 命令或 capability。

## session_start

```ts
ipc.sessionStart(
  taskId: TaskId,
  stepIndex: number,
  plannedMin: number,
  expectedActiveId?: SessionId | null,
): Promise<Session>
```

命令名 `session_start`，wire 参数为 `{ taskId, stepIndex, plannedMin, expectedActiveId? }`。
Rust Tauri 参数为 `task_id: TaskId, step_index: u16, planned_min: u16, expected_active_id: Option<SessionId>`。
shell 保留 `start(ctx, task_id, step_index, planned_min)`；Tauri 调用 `start_with_expected(..., expected_active_id)`。

| 参数 | 必填 | 约束与语义 |
|---|---|---|
| taskId | 是 | 有效任务 ID，任务必须存在且非 Done/Archived。 |
| stepIndex | 是 | u16（0..65535）。普通 start 按已排序步骤索引关联，越界关联为空；提供 expectedActiveId 时忽略索引选择，关联目标任务首个未完成步骤，无未完成步骤则为空。 |
| plannedMin | 是 | u16 且大于 0；换算为秒后按既有 Session 范围收敛为 60..21600 秒。卡点按钮时长为 1..360 的整数分钟，第三轮固定 2。 |
| expectedActiveId | 否 | 缺省或 null 都表示普通 start，有活动段仍 E003；提供 ID 表示原子切换，必须匹配同一事务内真实 active.id，无活动或不匹配均 E003 且零写入。null 不代表“预期空闲”。 |

```ts
// 普通开始：有活动段时返回 E003。
await ipc.sessionStart(taskId, 0, 10);

// 卡点切段：ID 来自点击时的镜像；不能在客户端先 finish 再 start。
await ipc.sessionStart(taskId, 0, 2, currentSession.id);
```

成功仍返回既有完整 `Session`。切段新段 `state="starting"`、`actualSec=0`、`plannedSec=N*60`、`continueOf=旧ID`。旧段结束为 `endedReason="switch"`，正常段写一条 `partial_progress`，暂停排除暂停时间；仍 Starting 的旧段取消为 `actualSec=0`，不写证据、不完成步骤。新段插入/验证失败整个事务回滚旧会话、证据和任务；旧计时锚保持。只有提交成功才登记新段单调计时锚。

成功事件按事务最终状态发送：去重旧/新 `task://changed`、引用任务的完整去重 `plan://changed`、新段唯一 `session://tick` 和即时 `bar://state`。同任务仅发最终 Active；跨任务分别使用旧/新真实 taskId 和最终状态。并发请求使用相同 expected ID 时，至多一个成功，后续返回 E003，不能继续结束赢家的新段。

| 错误码 | 触发条件 |
|---|---|
| E001 | plannedMin=0、无效 ID/参数反序列化或其他参数校验失败。 |
| E002 | 目标任务不存在；普通 start 关联步骤不存在等仓储 NotFound。 |
| E003 | 普通 start 时已有活动段；expected ID 与真实活动段不匹配或已经空闲；目标任务 Done/Archived 等状态冲突。 |
| E004 | SQLite 写入、事务或计时恢复屏障失败；不会把失败报告为切换成功。 |

未知事务提交结果沿用现有 SessionOps 恢复屏障，阻止继续推进直到恢复，不增加自动重试或重放协议。

## session://tick

```ts
interface SessionTick {
  hasSession?: boolean;
  sessionId?: SessionId | null;
  plannedSec?: number;  // 本次新增，可缺省以兼容旧生产者
  actualSec?: number;   // 本次新增，可缺省以兼容旧生产者
  remainingSec: number;
  overtimeSec: number;
  state: SessionState;
}
```

活动后端 tick（start、pause/resume、extend、finish 后真实 active、scheduler）包含 plannedSec/actualSec，actualSec 为同一单调样本累计；remainingSec=max(0,plannedSec-actualSec)，overtimeSec=max(0,actualSec-plannedSec)。活动 state 为 `starting/running/paused/overtime`。空闲 tick `hasSession=false`、计划/累计/剩余/超时均为 0；sessionId/state 沿用现有空闲可省略的 wire 行为，消费者先判 hasSession=false。

store 同 ID tick 先更新计划秒，再使用 actualSec；两个新字段缺省时兼容用 remainingSec/overtimeSec 估值。不同 ID 或空镜像先 hydrate，合并期间最新 tick，水合后核对 ID 再应用。请求序号/修订拒收迟到 hydrate；迟到 Starting 不覆盖已经离开准备期的同一会话。

## session_finish 与 session_extend

两条命令的参数和返回类型不变。重复 finish 旧 finished ID 仍返回旧 Session，不再强播 idle；tick 和 bar 使用锁内读取的真实活动段，clear(oldId) 不移除新锚。前端等待旧 finish 返回期间若已切入新 ID，只返回旧结果并保留新镜像。

extend 成功立即发送包含新 plannedSec 和当前实际累计秒的 tick/bar；前端保留已收到的较新累计秒，不让随后返回的 Session 数据库累计基数覆盖它。idle 由有镜像转空时清理镜像并刷新任务/当日计划一次，持续 idle 不周期查询。

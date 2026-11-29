---
task_id: TASK-ADHD-ASSISTANT-20261128
stage: TASK-03
author: 开发工程师（PT-05 前端）
date: 2026-11-29
run_mode: auto
---

# 前端对 Rust/Tauri 侧的契约需求

> **状态（2026-11-29 TASK-03 收尾）：全部 6 项 P0、5 项 P1 已落地。**
> 落地位置见 `03-code/change-report.md` §3.3。本文件保留为历史诉求记录，
> 不再代表未完成事项。

> PT-05 只改 `src/**` 与根前端配置，未修改 `crates/**`、`src-tauri/**`。以下为真实联调前需要 PT-04 / 技术方案补齐的点；当前 mock 模式下前端功能完整，但部分调用超出 tech-design §3.10.1 的窗口 capability。

## 一、P0：不处理会导致真实后端联调失败

### 1. 捕获窗高度固定 64，结果卡与危机卡会被裁切

`capture.html` 当前窗口 560×64、`resizable:false`。界面实际有三态：

| 状态 | 内容高度（约） |
|------|----------------|
| 输入 | 64 |
| 解析结果（标题 + 下一步 + 三按钮） | 150–170 |
| 危机转介卡 | 300–340 |

前端无法改变原生窗口尺寸。建议由 Rust 在 `window_show("capture")`、`capture_submit` 返回结果、E011 危机命中、`capture_draft_*` 退出时切换高度；或提供受控的 resize 命令。至少需要在结果/危机出现时临时加高，关闭或回到输入态时恢复 64。

### 2. `window_show` 的跨窗口调用与 capability 不一致

前端实际调用：

- main → `window_show("capture")`、`window_show("settings")`
- capture → `window_show("main")`（开始/改一下/去主窗）
- bar → `window_show("main")`、`window_show("capture")`

tech-design §3.10.1 对 capture/bar 标的是 `window_show(self)`，按字面会拒绝以上跨窗口请求。请在 PT-04 明确允许这些目标 label（仍由 Rust 校验），或提供等价命令；同时 `window_show("capture")` 必须 focus 捕获输入框，`window_show("main")` 后主窗需被前置。

### 3. 捕获窗「开始做」需要 `session_start`

结果页第一个按钮直接开始计时，当前从 capture 调用 `session_start(taskId, 0, plannedMin)`；capture capability 未包含该命令。两种可选方案：

1. 将 `session_start` 加入 capture capability（推荐，保持一步开始）；
2. 改为只展示主窗，由主窗根据 handoff 再调用 `session_start`（会多一步）。

### 4. 捕获窗「改一下」需要把 taskId 交给主窗

当前 Tauri 路径只能 `window_show("main")`，无法携带「为哪条任务打开拆解面板」。浏览器演示用 `?demoBreakdown=` 只是开发兜底。需要 PT-04 提供一种 handoff（例如 `window_show` 的附加 payload、内部事件或主窗可见的 pending 状态），否则真实应用点「改一下」只会回到主窗下一步，用户需再点一次「拆小一点」。

### 5. 悬浮条暂停/继续需要活跃会话 id

bar capability 没有 `session_active`。前端已改为从 `bar://state` 读取 `sessionId`：

```ts
interface BarState {
  // ...原有字段
  sessionId?: string | null;
}
```

请在 Rust 的 BarState 序列化中加入 `sessionId`（idle 时为 null），并在 bar 窗口创建/显示时立即推送一次 `bar://state`。`session://tick` 只含剩余/超时/状态，前端已单独订阅用于每秒刷新，但无法从中获得 id。

### 6. 轻量窗口需要只读设置

capture/bar 也需要主题、字号、减少动效，当前通过 `settings_get` 读取；但 capability 未授权。设置窗也需要 `settings_get`，已从 Providers 移除 tasks/session/plan 的跨窗读取。

建议：给 capture/bar 增加只读 `settings_get`（或把外观字段随窗口初始化注入）。前端在命令被拒绝时会保留系统默认外观，不会崩，但用户设置无法同步到小窗。

### 7. capture 若触发同意流程需要 `consent_set`

`capture_submit` 返回 E010（例如敏感健康信息同意缺失）时，前端会打开同意卡并调用 `consent_set`；capture capability 未包含。可选：首次启动时预收该同意、把 `consent_set` 加入 capture capability，或改为捕获窗提示用户去主窗完成授权。

## 二、P1：契约字段补充（前端已做兼容）

### 1. `settings_get` 返回授权状态

36 条命令里没有 `consent_get`。前端 `SettingsSnapshot` 期望：

```ts
interface SettingsSnapshot extends AppSettings {
  consents?: Partial<Record<ConsentId, ConsentState>>;
}
```

Rust 的 `settings_get` 建议在 AppSettings 平铺基础上额外序列化 `consents`。缺失时前端保持空授权表，隐私页会显示「尚未请求」，重启后可能重复询问。

### 2. E010 直接带 `consentId` / `version`

前端错误类型新增可选字段：

```ts
interface AppErrorShape {
  code: string;
  messageKey: string;
  retryable: boolean;
  detail?: string | null;
  consentId?: "sensitive_health" | "cloud_llm" | "cloud_asr" | "telemetry" | null;
  version?: string | null;
}
```

旧后端只在 `detail` 文本中包含 id 时仍可降级解析；推荐显式字段。E011 无需带原文。

### 3. `task_list` / `task_get` 附带 `steps`

`Task.steps` 为可选字段；前端缺少 steps 时只剩标题和兜底文案，无法恢复「下一步」。请在任务查询结果中附带步骤列表（或明确提供批量步骤接口，但不要新增第 37 条命令）。

### 4. `plan_get` 无计划时返回 `null`

前端按 `DayPlan | null` 处理；请勿返回空对象或抛 E002。

### 5. 主窗发现“外部开始”的会话

Tauri 下捕获窗调用 `session_start` 后只 `window_show("main")`，主窗 store 没有本地会话。前端会在收到第一条 `session://tick` 时补调一次 `session_active`；请确保主窗能收到该 tick（设计已写明），且 `session_active` 返回完整 Session（含 taskId/stepId/plannedSec/startedAt/actualSec）。

### 6. 浏览器演示限制

浏览器多页面各自持有独立 mock 实例，捕获窗→主窗用 `?demoStart=` / `?demoBreakdown=` 查询参数交接，仅用于视觉/交互验收；Tauri 模式不使用该路径。真实跨窗状态必须依赖 Rust 事件与命令。

## 三、P2：窗口行为与体验约定

1. `capture_submit` 结果状态关闭/隐藏后，再次显示捕获窗应回到输入态；当前前端不会收到「窗口被隐藏」事件，需 Rust 在 hide 时重置或重建 capture WebView。
2. capture 的 `window.close()` 在 Tauri WebView 中是否可用需验证；不可用时请由 Rust 提供隐藏 capture 的路径，并确保「先收着」已保存草稿。
3. bar 的 `data-tauri-drag-region` 需要窗口拖动权限；请确认 `capabilities/bar.json` 允许拖动，且不因透明/置顶配置导致点击穿透。
4. `settings_get` 返回的 `fontScale` 前端限制在 0.9–1.3；若后端允许其他值，请同步调整校验。
5. 隐私导出结果前端展示 `path` 与 `bytes`；请返回真实绝对路径与写入后的字节数。`privacy_delete_all` 的 `DELETE-ALL` 令牌前端已强制校验，后端仍需二次校验。

## 四、当前前端已覆盖的 36 条命令

`src/lib/ipc.ts` 与 `IPC_COMMAND_NAMES` 完整镜像 tech-design §3.3.4 的 36 条命令，统一经 `src/lib/transport.ts` 注入；组件层无直接 `invoke`、无业务 localStorage。mock 模式实现全部命令与 11 类事件，可直接 `pnpm dev:mock` 走查。

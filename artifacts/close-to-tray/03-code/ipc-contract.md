---
task_id: TASK-ADHD-CLOSE-TO-TRAY-20261201
stage: TASK-03
author: 开发工程师
date: 2026-12-02
run_mode: auto
---

# IPC 契约：关闭主窗口后的托盘/菜单栏可达性

> 本文档是 TASK-03 的契约冻结件，字段名、命令名、事件名、文案以
> `02-design/tech-design.md` §5–§8 为准。本文档只描述契约，不修改生产代码。
>
> 本需求**无 HTTP API 变更、无数据库迁移、无新增前端依赖**。新增的是 Tauri IPC
> 命令 1 条、窗口定向事件 1 类、设置字段 1 个、托盘菜单与图标行为。

## 1. 通用约定

| 项 | 约定 |
|----|------|
| 命令名 | snake_case（`window_close_action`） |
| 参数键 / 设置字段 | camelCase（`closeBehavior`、`remember`） |
| 枚举值 | snake_case（`ask` / `minimize_to_tray` / `quit`） |
| 返回 | 统一 `Result<T, AppError>`；无返回值的命令为 `null` |
| 窗口定向事件 | `window.emit(...)` 只发给目标窗口，不经 `adhd_shell::EventBus` |
| EventBus 事件 | `settings://changed` 等广播事件，所有窗口可见 |
| ACL | 每条命令必须在 `src-tauri/build.rs` 的 `APP_COMMANDS` 与对应 `capabilities/*.json` 中登记，否则 invoke 被 ACL 拒绝 |

命令总数：`COMMAND_NAMES`（Rust）/ `IPC_COMMAND_NAMES`（TS）由 43 条变为 **44 条**，
命名空间仍为 12 个；`window_close_action` 归入 `system` 组（不统一前缀）。

## 2. 命令：`window_close_action`

### 2.1 基本信息

| 项 | 值 |
|----|----|
| 命令名 | `window_close_action` |
| 调用窗口 | 仅 `main`（`capabilities/main.json`） |
| 前端方法 | `ipc.windowCloseAction(action, remember)` |
| 参数 | `action: "minimize_to_tray" \| "quit"`；`remember: boolean` |
| 返回 | `null`（Rust `Result<(), AppError>`） |
| ACL 权限名 | `allow-window-close-action` |
| 构建清单 | `src-tauri/build.rs::APP_COMMANDS` 必须包含 `window_close_action` |

`action` 使用独立枚举 `WindowCloseAction`，类型层面排除 `ask`——确认框回传
`ask` 没有语义（会再次触发询问），因此不做运行时兜底。真实后端遇到非法枚举值
时由 Tauri 反序列化直接拒绝（不是 `AppError` 形状）；mock 后端对非法值返回
`E001`，便于前端走查错误分支。

### 2.2 请求示例

```json
{
  "action": "minimize_to_tray",
  "remember": true
}
```

```json
{
  "action": "quit",
  "remember": false
}
```

### 2.3 执行顺序

1. `action` 映射为 `CloseBehavior::MinimizeToTray` / `CloseBehavior::Quit`。
2. 若 `remember === true`：调用 `routes::settings::set(ctx, { closeBehavior })`
   持久化；**失败只记录 `tracing::warn!`，不阻断动作**，下次关闭按旧设置继续。
3. `minimize_to_tray`：
   - 托盘可用 → `ctx.platform.hide_window(WindowLabel::Main)`；
   - 托盘不可用 → `app.exit(0)`（绝不隐藏到不存在入口的托盘）。
4. `quit` → `app.exit(0)`。

### 2.4 错误响应

| 错误码 | 触发条件 | 说明 |
|--------|----------|------|
| `E015` | 隐藏主窗失败（平台层错误） | 记录 warn 并返回 `AppError`；持久化已成功时设置仍保留 |
| — | 「记住我的选择」持久化失败 | **不返回错误**，只记录 warn，动作继续执行 |
| — | `action` 非法 | Tauri 反序列化拒绝（mock 为 `E001`） |

### 2.5 调用示例

```ts
import { ipc } from "./lib/ipc";

// 收进托盘/菜单栏，并记住选择
await ipc.windowCloseAction("minimize_to_tray", true);

// 退出程序，不修改设置
await ipc.windowCloseAction("quit", false);
```

## 3. 事件：`window://close-requested`

| 项 | 值 |
|----|----|
| 事件名 | `window://close-requested` |
| 方向 | Rust → `main` WebView（窗口定向） |
| payload | `null` |
| 触发 | `WindowEvent::CloseRequested(main)` 且 `closeBehavior === "ask"`，且已调用 `prevent_close()` |
| 消费方 | `src/app/providers.tsx` 在 `windowKind === "main"` 时挂载的 `CloseConfirmDialog` |
| 前端登记 | `EVENTS.closeRequested` + `AppEventMap["window://close-requested"]` |

**为什么不走 EventBus**：这是只对主窗有意义的模态触发。走总线会广播到
`capture` / `bar` / `settings`，每个窗口都要过滤；语义上也不属于「事实变化通知」。

**发送失败回退**：`emit` 失败时，托盘可用则隐藏主窗，否则 `app.exit(0)`，
并记录 `tracing::warn!`。事件发送成功但前端无响应时，主窗保持打开（安全，
不会丢可达性）。

## 4. 设置契约

### 4.1 类型

```rust
// crates/adhd-domain/src/settings.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    Ask,
    MinimizeToTray,
    Quit,
}
```

| 层 | 字段 / 键 | 形状 |
|----|-----------|------|
| Rust `AppSettings` | `close_behavior: CloseBehavior` | 序列化为 `closeBehavior` |
| Rust `SettingsPatch` | `close_behavior: Option<CloseBehavior>` | patch 省略表示不改 |
| 存储 KV | key `close_behavior` | 明文 `ask` / `minimize_to_tray` / `quit` |
| 前端 `AppSettings` | `closeBehavior: CloseBehavior` | `"ask" \| "minimize_to_tray" \| "quit"` |
| 前端 `SettingsPatch` | Pick 列表包含 `"closeBehavior"` | 同上 |

### 4.2 线上 JSON 形状

`settings_get` 快照（节选）：

```json
{
  "closeBehavior": "minimize_to_tray"
}
```

`settings_set` 补丁（节选）：

```json
{ "closeBehavior": "quit" }
```

### 4.3 持久化与回退

- 老数据库没有 `close_behavior` 键 → `load()` 返回 `CloseBehavior::Ask`，**无迁移**。
- 未知字面量 → `StoreError::Corrupt`（与 `theme` / `motion` 一致），不静默兜底。
- `apply_patch_in_tx` 写入明文；`changed_keys` 返回 `["close_behavior"]`。
- `settings::set` 成功后缓存、数据库、`settings://changed` 广播三者一致；
  广播 payload 的 `keys[0] === "close_behavior"`。
- mock 默认 `closeBehavior: "ask"`；`settings_set` 收到三值之外的值返回 `E001`；
  mock 的 `window_close_action` 在 `remember === true` 时更新设置并广播
  `settings://changed`（mock 沿用 camelCase keys 约定，如 `barVisible`）。

### 4.4 三态语义

| 值 | 含义 |
|----|------|
| `ask`（默认） | 每次关闭主窗时弹出确认框 |
| `minimize_to_tray` | 关闭主窗时隐藏到托盘/菜单栏 |
| `quit` | 关闭主窗时退出整个应用 |

## 5. 托盘契约

| 项 | 约定 |
|----|------|
| 图标 id | `main-tray` |
| 图标资源 | `app.default_window_icon()`（复用 bundle icon；macOS 由 tray-icon 等比缩放） |
| 创建时机 | `setup` 中、`TauriState` bootstrap 之后创建一次 |
| 幂等 | 创建前 `app.tray_by_id("main-tray")`，已存在直接返回 |
| 失败处理 | 不阻断启动；`TrayAvailability { available: false }`；关闭策略降级 |
| 左键 | 显示并聚焦主窗（先 `unminimize`、必要时重建） |
| 右键 | 弹出菜单 |
| Windows | `show_menu_on_left_click(false)`：左键发 `TrayIconEvent::Click`，右键菜单 |
| macOS | 左键恢复主窗，右键菜单；另处理 `RunEvent::Reopen`（无可见窗口时恢复主窗） |

### 5.1 菜单项

| 顺序 | id | 中文文案 | 英文文案 | 行为 |
|------|----|----------|----------|------|
| 1 | `tray-open` | 打开主窗口 | Open Main Window | 显示并聚焦主窗 |
| 2 | `tray-settings` | 设置 | Settings | 打开设置窗 |
| 3 | —（分隔线） | — | — | `PredefinedMenuItem::separator` |
| 4 | `tray-quit` | 退出程序 | Quit | `app.exit(0)` |

菜单文案在启动时按 `AppSettings.locale` 固定一次：`zh*` → 中文，`en*` → 英文，
其他（含空串）→ 中文兜底。`SettingsPatch` 不含 `locale`，运行时不重建菜单。

### 5.2 托盘不可用时的降级矩阵

| closeBehavior | 托盘可用 | `CloseRequested` 动作 |
|---------------|----------|------------------------|
| `ask` | true / false | `Prompt`（确认框仍可让用户退出） |
| `minimize_to_tray` | true | `Hide` |
| `minimize_to_tray` | false | `Quit`（记录 warn，绝不 Hide） |
| `quit` | true / false | `Quit` |

`window_close_action(action = "minimize_to_tray")` 在托盘不可用时同样降级为
`app.exit(0)` 并记录 warn。

## 6. 平台文案对照

### 6.1 位置与动作

| 概念 | Windows | macOS | 其他（兜底） |
|------|---------|-------|--------------|
| 图标位置 | 系统托盘（任务栏右下角） | 菜单栏（屏幕顶部右侧） | 系统托盘 |
| 收进动作（选项） | 收进托盘 | 收进菜单栏 | 收进托盘 |
| 收进动作（弹窗主按钮） | 收进系统托盘 | 收进菜单栏 | 收进托盘 |
| 设置说明 | 收进系统托盘后，可在任务栏右下角找到图标并重新打开。 | 收进菜单栏后，可在屏幕顶部右侧找到图标并重新打开。 | 收进托盘后，可在系统托盘区域找到图标并重新打开。 |
| 确认框说明 | 选择「收进系统托盘」后，可在任务栏右下角找到图标并重新打开；选择「退出程序」会结束本次使用。 | 选择「收进菜单栏」后，可在屏幕顶部右侧找到图标并重新打开；选择「退出程序」会结束本次使用。 | 选择「收进托盘」后，可在系统托盘区域找到图标并重新打开；选择「退出程序」会结束本次使用。 |

前端单一来源：`src/lib/tray-copy.ts` 的 `TRAY_COPY` / `trayCopy()`。
平台判定：`navigator.userAgent` 匹配 `/Macintosh|Mac OS X/` → `macos`，
`/Windows/` → `windows`，其余 → `other`。

### 6.2 关闭确认框交互

| 元素 | 文案 / 行为 |
|------|-------------|
| 标题 | 关闭主窗口后要做什么？ |
| 主按钮（右，`primary`） | 收进系统托盘 / 收进菜单栏 / 收进托盘 |
| 次按钮（左，`secondary`） | 退出程序 |
| 勾选项 | 记住我的选择（**每次打开默认勾选**） |
| 补充说明 | 之后可以随时在设置里修改。 |
| 取消 | 右上角关闭 / Esc / 遮罩：只关闭弹窗，**不调用** `window_close_action`，主窗保持打开 |
| 主按钮行为 | `window_close_action("minimize_to_tray", remember)` |
| 次按钮行为 | `window_close_action("quit", remember)` |

### 6.3 设置页

- 分区标题：`关闭与托盘`
- 选项：`询问我` / `收进托盘`（macOS 为 `收进菜单栏`）/ `退出程序`
- 分区说明使用 §6.1 的「设置说明」文案
- 保存路径：`settings_set({ closeBehavior })`

## 7. 变更边界声明

- 无 HTTP API 变更（本需求全部为 Tauri IPC / 设置 / 托盘行为）。
- 无数据库迁移：`close_behavior` 是 KV 新增键，缺键回退默认值。
- 无新增前端依赖：弹窗复用现有 Radix `Dialog` 与 `Button`。
- 不修改 `tauri.conf.json`、`src/locales/*`、`src/lib/i18n.ts`。
- `Cargo.toml` 仅启用已有 `tauri` 的 `tray-icon` feature（`Cargo.lock` 已含
  `tray-icon 0.25.1`，不引入新的外部下载依赖）。

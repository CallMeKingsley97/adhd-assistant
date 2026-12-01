---
task_id: TASK-ADHD-CLOSE-TO-TRAY-20261201
stage: TASK-02
author: 架构师
date: 2026-12-01
run_mode: auto
---

# 技术方案：关闭主窗口后应用可达性（托盘/菜单栏 + 关闭行为）

## 1. 背景与目标

### 1.1 问题

Windows 安装版点击主窗右上角关闭按钮后，主窗只是被隐藏；进程因 `capture` / `bar` / `settings` 三个常驻隐藏窗口继续存活，但系统托盘没有任何入口，用户找不到正在运行的应用。

### 1.2 目标

1. Windows 通知区域（任务栏右下角）与 macOS 菜单栏（屏幕顶部右侧）常驻托盘图标。
2. 新增 `closeBehavior` 三态设置：`ask`（默认）/ `minimize_to_tray` / `quit`。
3. 首次关闭且为 `ask` 时，弹出应用内确认框：收进托盘/菜单栏、退出程序、记住我的选择（默认勾选）。
4. 托盘左键恢复并聚焦主窗；右键菜单：打开主窗口 / 设置 / 退出程序。
5. macOS 补齐 `RunEvent::Reopen`：无可见窗口时点 Dock 图标恢复主窗。
6. 设置页新增「关闭与托盘」分区，文案按平台区分。
7. 老用户升级无迁移成本；托盘图标不重复创建；记住选择后不再弹框。

### 1.3 非目标

- 不做托盘快捷操作（快速记念头、开始/暂停计时等）。
- 不做 Linux 专属托盘文案与行为。
- 不额外发送系统通知。
- 不引入新的前端测试框架或重型依赖。
- 不重构与关闭行为无关的窗口生命周期。

## 2. 现状分析（已核实）

| 位置 | 现状 | 对本需求的影响 |
|------|------|----------------|
| `src-tauri/src/lib.rs:112-120` | 主窗 `CloseRequested` 无条件 `prevent_close()` + `hide()` | 需要按 `closeBehavior` 分流；`ask` 要弹前端确认框 |
| `src-tauri/src/lib.rs:71-123` | `Builder::default()...run(tauri::generate_context!())` | 需改为 `build(...).run(callback)` 以接收 macOS `Reopen` |
| 全仓 `tray` 检索 | 无任何托盘实现 | 从零接入 Tauri 2 tray |
| `Cargo.toml`（workspace） | `tauri = { version = "2", features = [] }` | 需启用 `tray-icon` feature |
| `src-tauri/src/platform.rs:86-100` | `show_window` 只 `show` + `set_focus`，不 `unminimize` | 托盘左键恢复最小化窗口时需要补 |
| `crates/adhd-domain/src/settings.rs:81-145` | `AppSettings` 无关闭行为字段 | 新增 `CloseBehavior` |
| `crates/adhd-store/src/repo/settings.rs:92-143` | KV 读取，缺键回退默认值 | 新增字段零迁移 |
| `crates/adhd-shell/src/routes/settings.rs:81-138` | `settings_set` 通用补丁 + 广播，`bar_visible` 有平台联动先例 | `closeBehavior` 只需落库/缓存/广播，无需平台联动 |
| `src-tauri/src/commands.rs:1,441-485` | 43 条命令；`COMMAND_NAMES` 与 `ipc.ts` 契约测试 | 新增 1 条命令后需同步 44 条 |
| `src-tauri/build.rs:9-64` | `APP_COMMANDS` 生成 `allow-<command>` 权限 | 漏加会导致新命令被 ACL 拒绝 |
| `src-tauri/src/bridge.rs` | EventBus → 所有窗口广播 | 关闭确认必须走窗口定向事件，不能广播 |
| `src/lib/ipc.ts` / `mock-transport.ts` | 手写契约 + mock，`Record<IpcCommandName, ...>` 强制补 handler | 新命令/新字段必须三处同步 |
| `src/app/providers.tsx` | 应用级装配，已挂同意/危机弹层 | 关闭确认弹窗挂这里 |
| `src/lib/events.ts` | 12 类前端事件注册表 | 新增 `window://close-requested` |
| `src/features/settings/settings-view.tsx:312-325` | 「悬浮条」分区 | 在其后新增「关闭与托盘」分区 |

补充事实：

- 主窗外还有三个隐藏窗口常驻，关闭主窗不会退出进程；`quit` 必须显式 `AppHandle::exit(0)`。
- 单实例插件已实现「再次启动 exe → 显示主窗」，可作为兜底入口，但不能替代托盘。
- `Cargo.lock` 已包含 `tray-icon 0.25.1`，启用 feature 不引入新的外部下载依赖。
- `tauri 2.12.7` / `tray-icon 0.25.1` 已验证：`show_menu_on_left_click(false)` 时左键发 `TrayIconEvent::Click`，右键仍弹菜单；`RunEvent::Reopen` 仅在 macOS 编译存在。

## 3. 关键决策与取舍

### D1：首次关闭确认框采用「前端应用内弹窗」，不用原生 dialog 插件

**推荐方案**：Rust 在 `CloseRequested` 中 `emit` 窗口定向事件，主窗 React 用现有 Radix `Dialog` 渲染；用户选择后调用新命令回传。

理由：

1. 产品文案需要平台差异、与设置页措辞一致，应用内弹窗可直接复用 `Button` / `Dialog` / 主题令牌。
2. 不新增 `tauri-plugin-dialog` 依赖与 capability。`lib.rs:85-87` 明确记录过 dialog/fs/clipboard 插件因无用被移除，重新引入会与既有收窄攻击面的决策冲突。
3. Radix Dialog 已在同意卡、危机卡、拆解面板中使用，键盘/无障碍行为现成。
4. 前端不可用时有明确回退：事件发送失败 → 托盘可用则隐藏，否则退出（见 §8）。

**不采用原生 dialog 的理由**：需要新增插件、权限与平台差异处理；原生按钮顺序/文案无法与设置页保持同一套产品语言；mock/预览无法走查。

### D2：`CloseBehavior` 数据契约

- Rust 枚举 `CloseBehavior { Ask, MinimizeToTray, Quit }`，`#[serde(rename_all = "snake_case")]`，`Default = Ask`。
- `AppSettings.close_behavior`，序列化为 `closeBehavior`。
- `SettingsPatch.close_behavior: Option<CloseBehavior>`。
- store key `close_behavior`，值 `ask` / `minimize_to_tray` / `quit`。
- 缺键回退 `Ask`，**无 DB 迁移**。
- 未知字面量按既有 codec 约定返回 `StoreError::Corrupt`（与 `theme` / `motion` / `asr_mode` 一致），不静默兜底。

默认 `Ask` 的产品含义：老用户升级后第一次关闭会看到说明，不会静默消失；`minimize_to_tray` / `quit` 只在用户主动选择（含勾选记住）后写入。

### D3：新增命令 `window_close_action`，不复用 `window_show`

签名（wire）：

```json
{ "action": "minimize_to_tray" | "quit", "remember": true }
```

- `action` 使用独立枚举 `WindowCloseAction`，在类型层面排除 `ask`，避免「确认框回传 ask」的歧义。
- 不复用 `window_show`：后者语义是「显示某窗口 + 可选交接」，不携带关闭策略，也不该承担 `AppHandle::exit`。
- 命令同时负责「记住选择」的持久化与执行动作，避免前端拆成两次调用产生中间态（例如设置已存但窗口未隐藏）。

### D4：托盘创建位置与生命周期

- 在 `setup` 中、`TauriState` bootstrap 之后创建**一次**，`TrayIconBuilder::with_id("main-tray")`。
- 创建前检查 `app.tray_by_id("main-tray")`，已存在直接返回，保证幂等。
- 图标复用 `app.default_window_icon()`（来自 `tauri.conf.json` 的 bundle icon），macOS 由 tray-icon 按 18pt 高度等比缩放；先不做模板图。
- `show_menu_on_left_click(false)`：
  - Windows：左键发 `TrayIconEvent::Click`，右键弹菜单；
  - macOS：左键恢复主窗，右键弹菜单。
- 菜单项 id：`tray-open` / `tray-settings` / `tray-quit`，退出项前加分隔线。
- 菜单文案在 Rust 侧按 `AppSettings.locale` 选择中/英（见 D7）。
- 托盘创建失败不阻断启动，记录 `TrayAvailability { available: false }`（见 D6）。

### D5：macOS `Reopen` 改造方式

把末尾的：

```rust
.run(tauri::generate_context!())
.expect("error while running tauri application");
```

改为：

```rust
let app = tauri::Builder::default()
    // ... setup / invoke_handler 不变
    .build(tauri::generate_context!())
    .expect("error while building tauri application");

app.run(|app_handle, event| {
    #[cfg(target_os = "macos")]
    if let tauri::RunEvent::Reopen { has_visible_windows, .. } = event {
        if !has_visible_windows {
            tray::reveal_main(app_handle);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app_handle, event);
});
```

- 只把 `run` 换成 `build + run`，`setup`、插件、`invoke_handler` 全部保持不变。
- `RunEvent::Reopen` 在 Tauri 2 中仅 macOS 编译存在，必须 `#[cfg(target_os = "macos")]`。
- 判定条件用 `!has_visible_windows`，符合「无可见窗口时点 Dock 恢复主窗」；有其他窗口可见时交回系统默认激活行为。

### D6：托盘不可用时的降级策略

不采用「托盘创建失败仍隐藏主窗」的做法，否则会复刻本需求要修的「应用不可达」问题。

`close_request_action(behavior, tray_available)`：

| closeBehavior | 托盘可用 | 动作 |
|---------------|----------|------|
| Ask | true / false | `Prompt`（确认框仍可让用户退出） |
| MinimizeToTray | true | `Hide` |
| MinimizeToTray | false | `Quit`（记录 warn） |
| Quit | true / false | `Quit` |

`window_close_action(action=minimize_to_tray)` 在托盘不可用时同样降级为 `app.exit(0)`，并记录 warn。

### D7：文案与语言策略

- **前端**：新增 `src/lib/tray-copy.ts` 作为平台文案单一来源；用 `navigator.userAgent` 判定 `macos` / `windows` / `other`，导出 `trayCopy()` 与纯函数 `platformFromUserAgent(ua)`。
  - 不新增 locales 键：`src/lib/i18n.ts` 目前只装载 `zh-CN`，设置页现有文案也是硬编码；只加字典不接线会制造「看似 i18n、实际不生效」的假象。
- **Rust 托盘菜单**：启动时读取 `AppSettings.locale`。`locale` 以 `zh` 开头 → 中文；以 `en` 开头 → 英文；其他 → 中文（产品默认）。
  - `SettingsPatch` 当前不包含 `locale`，运行时无法通过设置页改语言，因此菜单文案在启动时固定一次即可；未来若开放语言切换，再重建 tray menu（本需求不做）。
- 两端称呼对齐：Windows 统一「系统托盘（任务栏右下角）」，macOS 统一「菜单栏（屏幕顶部右侧）」。完整对照见 §7。

### D8：关闭确认事件使用窗口定向事件，不走 EventBus

- 新事件 `window://close-requested`，payload 为 `null`。
- 由 `CloseRequested` 回调直接 `window.emit(...)` 发给 main 窗口，**不**经过 `adhd_shell::EventBus` / `bridge::spawn_bridge`。
- 原因：这是只对主窗有意义的模态触发；走总线会广播到 `capture` / `bar` / `settings`，每个窗口都要过滤，且语义上不属于「事实变化通知」。
- Rust 侧常量放在 `src-tauri/src/tray.rs`（`EVENT_CLOSE_REQUESTED`），前端登记在 `src/lib/events.ts`。

## 4. 最终架构

### 4.1 模块职责

```text
┌──────────────────────────── src-tauri ────────────────────────────┐
│ lib.rs        Builder / setup / CloseRequested 分流 / Reopen        │
│ tray.rs       托盘创建、菜单、左键恢复、关闭策略纯函数、窗口恢复    │
│ platform.rs   TauriPlatform::show_window（main 补 unminimize）      │
│ commands.rs   44 条命令；window_close_action 适配器                 │
│ build.rs      APP_COMMANDS 增加 window_close_action                 │
└──────────────┬────────────────────────────────────────────────────┘
               │ ctx.platform / routes::settings::set
┌──────────────▼──────────── adhd-shell ─────────────────────────────┐
│ routes::settings::set  通用补丁：落库 → 缓存 → settings://changed   │
└──────────────┬────────────────────────────────────────────────────┘
               │
┌──────────────▼──────────── adhd-store / adhd-domain ───────────────┐
│ settings KV：close_behavior；缺键回退 Ask；无迁移                   │
└────────────────────────────────────────────────────────────────────┘

前端 main 窗口：
  window://close-requested → CloseConfirmDialog
    ├─ 收进托盘/菜单栏 → ipc.windowCloseAction("minimize_to_tray", remember)
    ├─ 退出程序       → ipc.windowCloseAction("quit", remember)
    └─ 取消（X/Esc）  → 仅关闭弹窗，主窗保持
```

### 4.2 关闭链路

```text
用户点主窗关闭
  → WindowEvent::CloseRequested(main)
  → close_request_action(settings_now.close_behavior, tray_available)
      ├─ Hide   : prevent_close + window.hide()
      ├─ Quit   : prevent_close + app.exit(0)
      └─ Prompt : prevent_close + window.emit("window://close-requested")
                   → 前端弹窗
                   → window_close_action(action, remember)
                       ├─ remember: settings_set({ closeBehavior })
                       ├─ minimize: tray 可用 → platform.hide_window(Main)
                       │             tray 不可用 → app.exit(0)
                       └─ quit: app.exit(0)
```

### 4.3 托盘与 Dock 链路

```text
托盘左键 / 菜单「打开主窗口」 / macOS Dock Reopen
  → platform.show_window(Main)
  → ensure_window(Main)（必要时重建）
  → unminimize → show → set_focus

托盘菜单「设置」
  → platform.show_window(Settings) → show → set_focus

托盘菜单「退出程序」
  → app.exit(0)
```

## 5. 数据与设置契约

### 5.1 Rust 类型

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

pub struct AppSettings {
    // ...
    pub close_behavior: CloseBehavior,
}

pub struct SettingsPatch {
    // ...
    pub close_behavior: Option<CloseBehavior>,
}
```

### 5.2 存储

```rust
// crates/adhd-store/src/repo/settings.rs
pub mod keys {
    pub const CLOSE_BEHAVIOR: &str = "close_behavior";
}

// codec::close_behavior::to_str / from_str
// load() 缺失键 → CloseBehavior::default()（Ask）
// apply_patch_in_tx() 写入明文 "ask" / "minimize_to_tray" / "quit"
// changed_keys() 返回 "close_behavior"
```

无 DDL 变更、无迁移；`privacy::TABLES`、导出/删除逻辑不动。

### 5.3 前端类型与 mock

```ts
// src/lib/ipc.ts
export type CloseBehavior = "ask" | "minimize_to_tray" | "quit";
export type CloseAction = "minimize_to_tray" | "quit";

export interface AppSettings {
  // ...
  closeBehavior: CloseBehavior;
}

export type SettingsPatch = Partial<Pick<AppSettings,
  // ...
  | "closeBehavior"
>>;
```

mock 默认设置 `closeBehavior: "ask"`；`settings_get` 原样下发；`settings_set` 对非法枚举返回 `E001`；`window_close_action` 在勾选记住时更新 mock 设置并广播 `settings://changed`。

### 5.4 线上 JSON 形状

```json
{
  "closeBehavior": "minimize_to_tray"
}
```

`SettingsPatch` 形状：

```json
{ "closeBehavior": "quit" }
```

## 6. IPC 契约

### 6.1 新命令

| 项 | 值 |
|----|----|
| 命令名 | `window_close_action` |
| 调用窗口 | 仅 `main` |
| 参数 | `action: "minimize_to_tray" \| "quit"`；`remember: boolean` |
| 返回 | `null`（`Result<(), AppError>`） |
| 错误 | 隐藏窗口失败 → `E015`；持久化失败不返回错误（记录 warn 后继续动作） |
| ACL | `capabilities/main.json` 增加 `allow-window-close-action` |
| 构建清单 | `src-tauri/build.rs` 的 `APP_COMMANDS` 增加 `window_close_action` |

命令执行顺序：

1. `action` 映射为 `CloseBehavior::MinimizeToTray` / `Quit`。
2. 若 `remember == true`：调用 `routes::settings::set(ctx, { closeBehavior })`；失败仅 `tracing::warn!`，不阻断动作。
3. `minimize_to_tray`：托盘可用 → `ctx.platform.hide_window(WindowLabel::Main)`；不可用 → `app.exit(0)`。
4. `quit`：`app.exit(0)`。

### 6.2 新事件

| 项 | 值 |
|----|----|
| 事件名 | `window://close-requested` |
| 方向 | Rust → main WebView（窗口定向，不经 EventBus） |
| payload | `null` |
| 触发 | `CloseRequested(main)` 且 `closeBehavior == ask`，且 `prevent_close()` 已调用 |
| 消费 | `src/app/providers.tsx` 挂载的 `CloseConfirmDialog` |

### 6.3 命令数量

`COMMAND_NAMES` / `IPC_COMMAND_NAMES` 从 43 → **44**；命名空间仍为 12 个，`window_close_action` 归入 system 组（不统一前缀）。现有 `ipc_ts_command_list_matches_handlers` 测试继续锁定前后端逐字一致。

## 7. 平台差异与文案

### 7.1 位置与动作

| 概念 | Windows | macOS | 其他（兜底） |
|------|---------|-------|--------------|
| 图标位置 | 系统托盘（任务栏右下角） | 菜单栏（屏幕顶部右侧） | 系统托盘 |
| 收进动作（选项） | 收进托盘 | 收进菜单栏 | 收进托盘 |
| 收进动作（弹窗主按钮） | 收进系统托盘 | 收进菜单栏 | 收进托盘 |
| 设置说明 | 收进系统托盘后，可在任务栏右下角找到图标并重新打开。 | 收进菜单栏后，可在屏幕顶部右侧找到图标并重新打开。 | 收进托盘后，可在系统托盘区域找到图标并重新打开。 |
| 确认框说明 | 选择「收进系统托盘」后，可在任务栏右下角找到图标并重新打开；选择「退出程序」会结束本次使用。 | 选择「收进菜单栏」后，可在屏幕顶部右侧找到图标并重新打开；选择「退出程序」会结束本次使用。 | 选择「收进托盘」后，可在系统托盘区域找到图标并重新打开；选择「退出程序」会结束本次使用。 |

### 7.2 确认框结构

- 标题：`关闭主窗口后要做什么？`
- 主按钮：`收进系统托盘` / `收进菜单栏` / `收进托盘`
- 次按钮：`退出程序`
- 勾选项：`记住我的选择`（每次打开默认勾选）
- 取消：右上角关闭或 Esc，主窗保持打开
- 补充说明：`之后可以随时在设置里修改。`

### 7.3 托盘菜单

- 中文：`打开主窗口` / `设置` / `退出程序`
- 英文：`Open Main Window` / `Settings` / `Quit`
- 分隔线放在「退出程序」之前。
- 左键：显示并聚焦主窗；右键：菜单。

### 7.4 设置页

- 分区标题：`关闭与托盘`
- 选项：`询问我` / `收进托盘`（macOS 为 `收进菜单栏`）/ `退出程序`
- 分区说明使用 §7.1 的「设置说明」文案。

## 8. 错误处理与回退矩阵

| 场景 | 行为 | 可观测性 |
|------|------|----------|
| `minimize_to_tray` 且托盘可用 | `prevent_close` + `hide` | 无错误 |
| `minimize_to_tray` 且托盘不可用 | `app.exit(0)` | `tracing::warn!` |
| `quit` | `app.exit(0)` | 无错误 |
| `ask` 且事件发送成功 | `prevent_close` + 前端弹窗 | 无错误 |
| `ask` 且 `emit` 失败、托盘可用 | `prevent_close` + `hide`（需求指定回退） | `tracing::warn!` |
| `ask` 且 `emit` 失败、托盘不可用 | `app.exit(0)` | `tracing::warn!` |
| 弹窗选 `minimize_to_tray`、托盘可用 | 持久化（若勾选）→ 隐藏 | 持久化失败 warn |
| 弹窗选 `minimize_to_tray`、托盘不可用 | 持久化（若勾选）→ 退出 | warn |
| 弹窗选 `quit` | 持久化（若勾选）→ 退出 | 持久化失败 warn |
| 弹窗取消 / X / Esc | 不做任何事，主窗保持 | 无 |
| 事件已入队但前端无响应 | 主窗保持打开（安全，不丢可达性） | 无 |
| 托盘创建失败 | 启动继续；`TrayAvailability.available = false`；关闭策略降级 | `tracing::warn!` |
| 主窗在 `TauriState` 尚未 manage 时被关闭 | `prevent_close`；托盘可用则隐藏，否则退出 | `tracing::warn!` |
| 持久化「记住选择」失败 | 记录 warn，仍然执行用户选择；下次关闭按旧设置继续 | `tracing::warn!` |

## 9. 影响面

| 文件 | 变更 |
|------|------|
| `Cargo.toml` | workspace `tauri` 启用 `tray-icon` feature |
| `src-tauri/src/tray.rs`（新增） | 托盘创建/菜单/左键恢复/关闭策略/文案/`TrayAvailability` |
| `src-tauri/src/lib.rs` | `mod tray`、setup 创建托盘、`CloseRequested` 分流、`build + run` + macOS `Reopen`、单实例恢复补 `unminimize` |
| `src-tauri/src/platform.rs` | `show_window(Main)` 增加 `unminimize` |
| `src-tauri/src/commands.rs` | `window_close_action`、`COMMAND_NAMES` 44 条、测试更新 |
| `src-tauri/build.rs` | `APP_COMMANDS` 增加 `window_close_action` |
| `src-tauri/capabilities/main.json` | 增加 `allow-window-close-action` |
| `crates/adhd-domain/src/settings.rs` | `CloseBehavior`、`AppSettings.close_behavior`、`SettingsPatch.close_behavior` |
| `crates/adhd-store/src/codec.rs` | `close_behavior` 编解码 |
| `crates/adhd-store/src/repo/settings.rs` | key、读取、写入、`changed_keys`、测试 |
| `crates/adhd-shell/src/routes/settings.rs` | 新增持久化/广播测试（生产逻辑复用） |
| `crates/adhd-shell/src/lib.rs` | 命令数注释 43 → 44 |
| `src/lib/ipc.ts` | `CloseBehavior` / `CloseAction`、`AppSettings.closeBehavior`、命令方法、44 条 |
| `src/lib/events.ts` | `window://close-requested` 事件登记 |
| `src/lib/tray-copy.ts`（新增） | 平台判定与三套文案 |
| `src/features/main/close-confirm-dialog.tsx`（新增） | 关闭确认弹窗 |
| `src/app/providers.tsx` | main 窗口挂载 `CloseConfirmDialog` |
| `src/features/settings/settings-view.tsx` | 「关闭与托盘」分区 |
| `src/lib/mock-transport.ts` | 默认值、`window_close_action`、44 条/13 类事件 |
| `artifacts/close-to-tray/03-code/ipc-contract.md`（新增） | 本次 IPC/设置/托盘契约文档 |

不改：`tauri.conf.json`、数据库迁移、`src/locales/*`、`crates/adhd-shell/src/routes/system.rs`、`src/lib/windows.ts`。

## 10. 风险

| 风险 | 等级 | 应对 |
|------|------|------|
| macOS 菜单栏彩色 app 图标在深浅色下可读性一般 | 中 | 本需求先复用 `default_window_icon`（tray-icon 等比缩放到 18pt），真机确认；后续替换专用模板图（记入后续项） |
| 托盘创建失败导致 `minimize_to_tray` 不可用 | 中 | 策略降级为退出，绝不隐藏主窗；日志可追踪 |
| WebView 不可用导致确认框不出现 | 中 | `emit` 失败时隐藏到托盘/退出；事件成功但前端无响应时主窗保持打开（安全） |
| 前后端契约漂移（命令/字段/事件） | 高 | `ipc_ts_command_list_matches_handlers` 继续兜底；`ipc-contract.md` 冻结字段与错误码 |
| `.run()` 改 `.build().run(callback)` 影响启动 | 低 | setup/插件/命令注册完全不动；`Reopen` 用 `cfg(target_os = "macos")` 隔离 |
| macOS 左键/右键菜单行为依赖 tray-icon 实现 | 中 | 使用 `show_menu_on_left_click(false)` + `TrayIconEvent::Click(Left, Up)`；Windows/macOS 真机验证 |
| 退出时未完成的后台写入丢失 | 低 | 「记住选择」在退出前 await 落库；其余写命令本来就 await；无新增不等待写入 |
| 前端在首帧尚未订阅事件时关闭 | 低 | 窗口保持打开，不会隐藏或退出；再次关闭即可 |

## 11. 测试计划

### 11.1 Rust 单元/集成

- `adhd-domain`：默认值、serde 形状、`SettingsPatch::apply_to` 只改提供字段。
- `adhd-store`：缺键回退 `Ask`；`apply_patch_in_tx` 往返；`changed_keys` 含 `close_behavior`；未知字面量返回 `Corrupt`。
- `adhd-shell`：`settings::set` 持久化 + 缓存 + 广播 `["close_behavior"]`。
- `src-tauri`：`close_request_action` 五组合；`labels_for_locale` 中/英/兜底；`COMMAND_NAMES` 44 条、无重复、snake_case、system 组 5 条；`ipc_ts_command_list_matches_handlers`（与前端合并后）。
- 命令：`cargo test --workspace`、`cargo check --workspace`。

### 11.2 前端静态检查

- `pnpm typecheck`：新类型、mock handler、事件 map、组件 props。
- `pnpm lint`、`pnpm build`。
- 人工核对 `trayCopy()` 三个平台分支与 tech-design §7.1 文案逐字一致。

### 11.3 真机验证（TASK-04 / 人工）

Windows：

1. 首次关闭 → 确认框；主按钮文案「收进系统托盘」；勾选记住 → 主窗隐藏、右下角出现图标。
2. 左键图标 → 主窗恢复并聚焦；右键 → 打开主窗口 / 设置 / 退出程序。
3. 托盘「设置」→ 设置窗打开；托盘「退出程序」→ 进程结束、图标消失。
4. 设置页切换「询问我 / 收进托盘 / 退出程序」并重启，行为保持。
5. 再次启动 exe → 不重复创建托盘，主窗恢复。

macOS：

1. 确认框与设置说明使用「菜单栏（屏幕顶部右侧）」。
2. 菜单栏图标左键恢复主窗；右键菜单三项可用。
3. 关闭主窗到菜单栏后，点 Dock 图标恢复主窗（无其他可见窗口）。
4. 托盘「退出程序」进程结束；重启后设置仍生效。

回归：

- 捕获窗、悬浮条、设置窗的显示/隐藏不受影响。
- 单实例唤起路径仍可用。
- 老 DB（无 `close_behavior` 键）升级后首次关闭为询问。

## 12. 后续项（本需求不做）

1. macOS 专用模板图标（`icon_as_template(true)` + 单色图标资源）。
2. 语言切换后动态重建托盘菜单。
3. Linux 托盘文案与行为专项。
4. 退出前统一等待 DB 写队列 drain 的优雅关闭机制。

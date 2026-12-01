---
task_id: TASK-ADHD-CLOSE-TO-TRAY-20261201
stage: TASK-02
author: 架构师
date: 2026-12-01
run_mode: auto
---

# 执行计划：关闭主窗口后应用可达性（托盘/菜单栏 + 关闭行为）

> 切分依据是层与职责边界，不是时间顺序。所有 PT 共享 `tech-design.md` §3/§5/§6/§7 冻结的契约
> （类型名、字段名、命令名、事件名、文案、回退策略），彼此不读取对方源码；单 PT 编译失败在
> 合并后由 TASK-03 集成验收统一校验。PT 之间无依赖，`files_whitelist` 全局互斥。

```yaml
task_slug: close-to-tray
parallel_tasks:
  - id: PT-01
    title: 设置契约：CloseBehavior 枚举、settings KV 持久化、settings_set 广播与测试
    name: 设置契约：CloseBehavior 枚举、settings KV 持久化、settings_set 广播与测试
    group: backend-settings
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain/src/settings.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/codec.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store/src/repo/settings.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/settings.rs
    pseudocode: |
      1. `adhd-domain/src/settings.rs`：新增 `CloseBehavior { Ask, MinimizeToTray, Quit }`，derive `Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize`，`#[serde(rename_all = "snake_case")]`，`#[default]` 放在 `Ask`；文档注释写明「默认 Ask：首次关闭询问，用户记住后写入具体值」。
      2. 同文件 `AppSettings` 增加 `pub close_behavior: CloseBehavior`（放在 `hide_bar_on_fullscreen` 之后、`age_gate` 之前），`Default` 增加 `close_behavior: CloseBehavior::Ask`；`SettingsPatch` 增加 `pub close_behavior: Option<CloseBehavior>`，`apply_to` 用 `set_if_some!(close_behavior)`。
      3. `adhd-store/src/codec.rs`：`use` 列表加入 `CloseBehavior`；新增 `pub mod close_behavior { to_str: ask/minimize_to_tray/quit；from_str: 三个字面量，未知返回 Err(unknown("close_behavior", raw)) }`，与 `theme` / `motion` 同结构。
      4. `adhd-store/src/repo/settings.rs`：`keys` 增加 `pub const CLOSE_BEHAVIOR: &str = "close_behavior";`；新增 `fn read_close_behavior(conn) -> Result<CloseBehavior, StoreError>`（缺失键 → `CloseBehavior::default()`，存在 → `codec::close_behavior::from_str`）；`load()` 的 `AppSettings` 字面量补 `close_behavior`。
      5. 同文件 `apply_patch_in_tx`：`if let Some(v) = patch.close_behavior { put_plain_in_tx(tx, keys::CLOSE_BEHAVIOR, codec::close_behavior::to_str(v), now)?; }`；`changed_keys` 在 `hide_bar_on_fullscreen` 之后补 `close_behavior`。
      6. 同文件末尾新增 `#[cfg(test)] mod tests`，使用 `crate::test_support::fixture()`：缺键 load 返回 Ask；`SettingsPatch { close_behavior: Some(Quit) }` 写入后重新 load 为 Quit，且 `value_plain` 为 `"quit"`；`changed_keys(&patch) == vec![keys::CLOSE_BEHAVIOR]`；手工写入 `"bogus"` 后 `load` 返回 `StoreError::Corrupt`。
      7. `adhd-shell/src/routes/settings.rs`：生产逻辑不改（`validated` → `apply_patch_in_tx` → 缓存替换 → `SETTINGS_CHANGED` 广播已通用）；在 `#[cfg(test)] mod tests` 增加 `close_behavior_persists_and_broadcasts`：订阅 bus → `set(ctx, { close_behavior: Some(MinimizeToTray) })` → 返回值与缓存为 MinimizeToTray → 广播 topic 为 `settings://changed` 且 `payload["keys"][0] == "close_behavior"` → `repo::load` 回读一致。
      8. 不新增数据库迁移、不修改 `privacy::TABLES`、不修改 `locale` 相关字段与 `SettingsSnapshot` 结构（`#[serde(flatten)]` 自动带出新字段）。
    acceptance:
      - "cargo test -p adhd-domain -p adhd-store -p adhd-shell 通过"
      - "AppSettings::default().close_behavior == CloseBehavior::Ask；close_behavior 序列化为 camelCase 键 closeBehavior，枚举值为 ask / minimize_to_tray / quit"
      - "settings KV 无 close_behavior 键时 load() 返回 Ask；写入 Quit 后重新 load 返回 Quit"
      - "codec::close_behavior::from_str(\"bogus\") 返回 StoreError::Corrupt，不静默兜底"
      - "changed_keys 对 close_behavior 补丁返回 [\"close_behavior\"]"
      - "settings::set 写入 closeBehavior 后缓存、数据库、settings://changed 广播三者一致"
      - "未新增迁移文件；migrate 的表数断言保持不变"

  - id: PT-02
    title: 托盘与窗口生命周期：tray-icon、CloseRequested 分流、window_close_action、macOS Reopen
    name: 托盘与窗口生命周期：tray-icon、CloseRequested 分流、window_close_action、macOS Reopen
    group: backend-window
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/Cargo.toml
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/build.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/commands.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/lib.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/platform.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/src/tray.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri/capabilities/main.json
    pseudocode: |
      1. `Cargo.toml` workspace 依赖改为 `tauri = { version = "2", features = ["tray-icon"] }`；不改 `src-tauri/Cargo.toml`（tauri 走 workspace 继承）。
      2. 新建 `src-tauri/src/tray.rs`：常量 `TRAY_ID = "main-tray"`、`MENU_OPEN = "tray-open"`、`MENU_SETTINGS = "tray-settings"`、`MENU_QUIT = "tray-quit"`、`EVENT_CLOSE_REQUESTED = "window://close-requested"`；`TrayAvailability { pub available: bool }`；`TrayLabels { open, settings, quit, tooltip }` 与 `labels_for_locale(locale)`（zh 开头 → 中文，en 开头 → 英文，其他 → 中文）。
      3. 同文件定义 `CloseRequestAction { Prompt, Hide, Quit }` 与纯函数 `close_request_action(behavior: CloseBehavior, tray_available: bool) -> CloseRequestAction`：Ask → Prompt；MinimizeToTray + 可用 → Hide；MinimizeToTray + 不可用 → Quit；Quit → Quit。定义 `#[derive(Deserialize)] #[serde(rename_all = "snake_case")] WindowCloseAction { MinimizeToTray, Quit }` 与 `as_behavior()`。
      4. 同文件 `create_tray(app: &AppHandle, locale: &str) -> tauri::Result<()>`：先 `app.tray_by_id(TRAY_ID)` 幂等返回；`MenuItem::with_id` 建三项 + `PredefinedMenuItem::separator` + `Menu::with_items`；`TrayIconBuilder::with_id(TRAY_ID).icon(app.default_window_icon().cloned().ok_or(tauri::Error::AssetNotFound)?).menu(&menu).show_menu_on_left_click(false).tooltip(labels.tooltip).on_tray_icon_event(...).on_menu_event(...).build(app)?`。
      5. 托盘事件：`TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }` → `reveal_main(tray.app_handle())`；菜单 `MENU_OPEN` → reveal_main，`MENU_SETTINGS` → reveal_window(Settings)，`MENU_QUIT` → `app.exit(0)`。`reveal_window` 优先 `app.try_state::<TauriState>()` 克隆 `ctx.platform` 后 spawn `show_window(label)`，state 缺失时直接 `get_webview_window(label)` 做 unminimize/show/set_focus。
      6. `platform.rs` 的 `show_window`：在 `show()` 前对 `WindowLabel::Main` 执行 `let _ = win.unminimize();`，保证最小化的主窗被托盘/Dock 恢复；capture/bar 行为不变。
      7. `lib.rs`：增加 `mod tray;`、`use tauri::Emitter;`；`setup` 在 bootstrap 后读取 `state.ctx.settings_now().locale`，调用 `tray::create_tray`（失败仅 `tracing::warn!`），`app.manage(tray::TrayAvailability { available })`，再 `app.manage(state)`；单实例回调补 `w.unminimize()`。
      8. `lib.rs` 的 `on_window_event`：仅处理 `label == "main"`；读取 `try_state::<TauriState>()` 与 `try_state::<TrayAvailability>()`，按 `close_request_action(settings_now().close_behavior, available)` 分流：Prompt → `api.prevent_close()` + `window.emit(EVENT_CLOSE_REQUESTED, ())`，emit 失败时托盘可用则 hide、否则 `app.exit(0)`；Hide → prevent + hide；Quit → prevent + `app.exit(0)`；state 缺失时 prevent +（托盘可用 hide / 否则 exit）。
      9. `lib.rs` 末尾改为 `let app = builder.build(tauri::generate_context!()).expect("error while building tauri application"); app.run(|app_handle, event| { ... })`；`#[cfg(target_os = "macos")]` 内匹配 `RunEvent::Reopen { has_visible_windows, .. }`，`!has_visible_windows` 时 `tray::reveal_main(app_handle)`；非 macOS 分支 `let _ = (app_handle, event);` 消除未使用警告。
      10. `commands.rs`：新增 `#[tauri::command] pub async fn window_close_action(app: tauri::AppHandle, state: State<'_, TauriState>, action: crate::tray::WindowCloseAction, remember: bool) -> Result<(), AppError>`：remember 时 `routes::settings::set` 写 closeBehavior（失败仅 warn）；MinimizeToTray 在托盘可用时 `ctx.platform.hide_window(WindowLabel::Main)`、不可用或出错时 `app.exit(0)`；Quit 直接 `app.exit(0)`；import 补 `tauri::Manager` 与 `CloseBehavior`。
      11. `commands.rs` 的 `handlers!` 注册新命令；`COMMAND_NAMES` 改为 `[&str; 44]` 并追加 `window_close_action`；测试数量断言 44、system 组命令列表补 `window_close_action`（5 条）；文件头「43 条」改「44 条」。
      12. `src-tauri/build.rs` 的 `APP_COMMANDS` 在 system 组追加 `window_close_action`；`capabilities/main.json` 追加 `allow-window-close-action`；`crates/adhd-shell/src/lib.rs` 命令数注释 43 → 44。
      13. `tray.rs` 单测：`close_request_action` 五组合；`labels_for_locale("zh-CN")` 中文、`"en-US"` 英文、`""`/`"fr-FR"` 中文兜底；`WindowCloseAction::as_behavior` 两个映射。
    acceptance:
      - "cargo check -p adhd-ai-assistant 通过（PT-01 合并后；单 PT 阶段由 TASK-03 集成验收统一校验）"
      - "COMMAND_NAMES.len() == 44 且包含 window_close_action；system 组断言含 crisis_check / bar_toggle / window_show / window_close_action / telemetry_event"
      - "src-tauri/build.rs 的 APP_COMMANDS 含 window_close_action，capabilities/main.json 含 allow-window-close-action"
      - "close_request_action 五组合与 tech-design §D6 一致：MinimizeToTray + 托盘不可用返回 Quit，绝不在无托盘时 Hide"
      - "labels_for_locale 对 zh-CN / en-US / 空串与未知 locale 分别返回中文 / 英文 / 中文"
      - "create_tray 通过 tray_by_id 幂等检查，重复调用不创建第二个图标"
      - "macOS Reopen 代码位于 cfg(target_os = \"macos\")，非 macOS 编译无 Reopen 引用；默认路径 !has_visible_windows 才恢复主窗"
      - "window_close_action 的 remember 持久化失败只记录 warn，不阻断隐藏/退出动作"
      - "CloseRequested 的 ask 分支只向 main 窗口 emit window://close-requested，不经过 EventBus 广播"
      - "show_window(Main) 会先 unminimize；capture/bar 的 show/hide 行为不变"

  - id: PT-03
    title: 前端：关闭确认弹窗、设置分区、平台文案、IPC 契约与 mock 同步
    name: 前端：关闭确认弹窗、设置分区、平台文案、IPC 契约与 mock 同步
    group: frontend
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/ipc.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/events.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/mock-transport.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/lib/tray-copy.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/main/close-confirm-dialog.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/app/providers.tsx
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src/features/settings/settings-view.tsx
    pseudocode: |
      1. `src/lib/ipc.ts`：新增 `export type CloseBehavior = "ask" | "minimize_to_tray" | "quit";` 与 `export type CloseAction = "minimize_to_tray" | "quit";`；`AppSettings` 增加 `closeBehavior: CloseBehavior`（放在 `hideBarOnFullscreen` 后）；`SettingsPatch` 的 Pick 列表补 `"closeBehavior"`。
      2. 同文件 `IPC_COMMAND_NAMES` 追加 `"window_close_action"`（共 44 条），`ipc` 对象在 `windowShow` 附近新增 `windowCloseAction: (action: CloseAction, remember: boolean) => call<void>("window_close_action", { action, remember })`；文件头「43 条命令」改「44 条命令」。
      3. `src/lib/events.ts`：`EVENTS` 增加 `closeRequested: "window://close-requested"`；`AppEventMap` 增加 `"window://close-requested": null`。
      4. `src/lib/tray-copy.ts`（新增）：`export type TrayPlatform = "macos" | "windows" | "other"`；`platformFromUserAgent(ua: string)` 用 `/Macintosh|Mac OS X/` 与 `/Windows/` 判定，其余 other；`trayCopy()` 读取 `navigator.userAgent`；导出 `TRAY_COPY` 三套文案，字段 `location` / `minimizeOption` / `minimizeAction` / `settingsDescription` / `dialogDescription`，内容逐字采用 tech-design §7.1/§7.2。
      5. `src/features/main/close-confirm-dialog.tsx`（新增）：`useAppEvent(EVENTS.closeRequested, ...)` 打开 Radix `Dialog`；每次打开 `setRemember(true)`；主按钮调用 `ipc.windowCloseAction("minimize_to_tray", remember)`，次按钮调用 `("quit", remember)`；调用前先 `setOpen(false)`，失败用 `useUiStore.showToast(errorMessage(caught))`；X/Esc/`onOpenChange(false)` 等同取消，不调用命令。
      6. 弹窗结构：标题「关闭主窗口后要做什么？」，description 用 `trayCopy().dialogDescription`，原生 checkbox「记住我的选择」默认勾选，补充说明「之后可以随时在设置里修改。」；按钮使用现有 `Button`（次按钮 `secondary` 放左、主按钮 `primary` 放右），不新增依赖。
      7. `src/app/providers.tsx`：import `CloseConfirmDialog`，在 `windowKind === "main"` 时挂载（与 CrisisDialog/ConsentDialog 同级），preview/settings/capture/bar 不挂载。
      8. `src/features/settings/settings-view.tsx`：在「悬浮条」Section 之后新增 `Section title="关闭与托盘" description={copy.settingsDescription}`；`Segmented<CloseBehavior>` 选项 `ask` →「询问我」、`minimize_to_tray` → `copy.minimizeOption`、`quit` →「退出程序」；`value={settings.closeBehavior ?? "ask"}`；`onChange={(next) => void save({ closeBehavior: next })}`；下方 `t-micro` 说明重新打开位置与退出含义。
      9. `src/lib/mock-transport.ts`：`defaultSettings()` 增加 `closeBehavior: "ask"`；import `CloseBehavior`；`settings_set` 对 `patch.closeBehavior` 校验只接受三值，非法返回 `E001`；新增 `window_close_action` handler（Record 强制）：remember 且有 action 时更新 `state.settings.closeBehavior` 并 `emit(EVENTS.settingsChanged, { keys: ["closeBehavior"] })`（沿用 mock 现有 camelCase keys 约定，如 `barVisible`；真实后端广播的是 store key `close_behavior`，消费方目前只读 `reason`，不读 `keys`，此处不做跨端统一），minimize/quit 只打 `console.debug` 不真正关窗。
      10. mock 文件头「43 条命令与 11 类事件」改为「44 条命令与 13 类事件」；不修改其他 43 条 handler 行为；不新增 locales 键、不修改 `src/lib/i18n.ts`。
    acceptance:
      - "pnpm typecheck、pnpm lint、pnpm build 均通过"
      - "IPC_COMMAND_NAMES 为 44 条且包含 window_close_action；ipc.windowCloseAction 的 wire 参数为 { action, remember }"
      - "EVENTS.closeRequested === \"window://close-requested\" 且 AppEventMap 已登记"
      - "mock defaultSettings().closeBehavior === \"ask\"；mock 的 window_close_action 在 remember=true 时更新设置并广播，在 remember=false 时不改设置"
      - "settings_set 收到非法 closeBehavior 时返回 E001"
      - "trayCopy() 在 macOS 返回「菜单栏（屏幕顶部右侧）/ 收进菜单栏」，在 Windows 返回「系统托盘（任务栏右下角）/ 收进系统托盘」，other 返回通用文案；字符串与 tech-design §7 逐字一致"
      - "CloseConfirmDialog 每次收到关闭事件时「记住我的选择」重置为勾选；取消（X/Esc）不调用 window_close_action"
      - "设置页「关闭与托盘」分区可选择询问我 / 收进托盘（macOS 收进菜单栏）/ 退出程序，并保存 closeBehavior"
      - "未修改 locales 字典与 i18n.ts；未引入新前端依赖"

  - id: PT-04
    title: 生成 IPC 契约文档（03-code/ipc-contract.md）
    name: 生成 IPC 契约文档（03-code/ipc-contract.md）
    group: docs
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/close-to-tray/03-code/ipc-contract.md
    pseudocode: |
      1. 读取本任务 `02-design/tech-design.md` §5/§6/§7/§8，以其中冻结的字段名、命令名、事件名、文案为准，不自行发明接口。
      2. 写入「通用约定」：命令名 snake_case、参数/字段 camelCase、枚举 snake_case、窗口定向事件与 EventBus 事件的区别。
      3. 写入 `window_close_action` 完整契约：调用窗口 main、参数 `action` 与 `remember`、返回 `null`、错误码（隐藏失败 E015；持久化失败不报错）、ACL 权限名、`build.rs` 命令清单要求。
      4. 写入 `window://close-requested` 事件：payload `null`、触发条件（closeBehavior=ask 且主窗关闭）、消费方（CloseConfirmDialog）、不经 EventBus 的原因。
      5. 写入设置契约：`CloseBehavior` 三值、`AppSettings.closeBehavior` / `SettingsPatch.closeBehavior`、store key `close_behavior`、缺键默认 Ask、无迁移、mock 默认值。
      6. 写入托盘契约：图标位置（Windows 系统托盘 / macOS 菜单栏）、左键行为、右键菜单三项与 id、中英文案、托盘不可用时的降级矩阵。
      7. 写入平台文案对照表与关闭确认框交互（主/次按钮、记住复选框默认勾选、取消语义），与 tech-design §7 逐字一致。
      8. 明确声明：本需求无 HTTP API 变更、无数据库迁移、无新增前端依赖；文档只写契约，不改生产代码。
    acceptance:
      - "artifacts/close-to-tray/03-code/ipc-contract.md 存在且非空"
      - "文档中的命令名 window_close_action、事件名 window://close-requested、字段 closeBehavior 与 tech-design 及代码契约逐字一致"
      - "window_close_action 的参数、返回、错误码与 ACL 权限名全部覆盖"
      - "托盘菜单 id/文案、平台文案对照表、关闭确认框交互全部覆盖"
      - "明确写明无 HTTP API 变更与无数据库迁移"
      - "未修改任何生产代码或配置文件"
```

## 自检

- [x] PT 数量 4 ≤ max_parallel_sub_developers（6）
- [x] files_whitelist 全局互斥：20 个路径无重复
- [x] 每个 PT 的 pseudocode ≥ 5 行
- [x] 无 PT 把产物写入 04-e2e/ 或 05-knowledge/
- [x] 本需求无 HTTP API 变更；IPC/设置/托盘契约由 PT-04 写入 03-code/ipc-contract.md（G6.4 允许）
- [x] PT 之间无依赖：跨 PT 的接口由 tech-design §3/§5/§6/§7 冻结，单 PT 编译失败在合并后统一校验

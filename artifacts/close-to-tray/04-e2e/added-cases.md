---
task_id: TASK-ADHD-CLOSE-TO-TRAY-20261201
stage: TASK-04
author: 测试工程师
date: 2026-12-02
run_mode: auto
---

# 新增测试用例清单：关闭主窗口后应用可达性

## 1. 新增文件

| 文件 | 类型 | 说明 |
|------|------|------|
| `src/dev/verify-close-to-tray.mjs` | 前端脚本化验证（Vite SSR） | 沿用 `verify-mock-time.mjs` 模式，加载真实 `src/lib/*.ts`，56 条断言 |
| `crates/adhd-domain/src/settings.rs` | Rust 单测（追加到既有 `mod tests`） | +1 用例 |
| `crates/adhd-store/src/codec.rs` | Rust 单测（追加到既有 `mod tests`） | +1 用例 |
| `src-tauri/src/tray.rs` | Rust 单测（追加到既有 `mod tests`） | +3 用例 |

未修改任何生产逻辑；仅在既有 `#[cfg(test)] mod tests` 内追加断言。

## 2. Rust 新增用例

### 2.1 `adhd-domain::settings::tests::close_behavior_patch_wire_shape_and_apply`

- 行为：`SettingsPatch` 的线上 wire 形状与补丁应用语义。
- 断言：
  - `{"closeBehavior":"minimize_to_tray"}` 可反序列化，`patch.close_behavior == Some(MinimizeToTray)`；
  - `apply_to` 后目标字段变更，未提供的 `tone` / `locale` 保持不变；
  - `{"closeBehavior":"bogus"}` 被 serde 拒绝。
- 覆盖风险：前后端字段名/枚举值漂移、非法值静默兜底。

### 2.2 `adhd-store::codec::tests::close_behavior_codec_roundtrips_all_values`

- 行为：KV 字面量与 `CloseBehavior` 三值双向映射。
- 断言：`ask` / `minimize_to_tray` / `quit` 的 `to_str` / `from_str` 往返一致。
- 覆盖风险：实现只测过 `Quit`，`MinimizeToTray` 字面量写错会导致读回 `Corrupt`。

### 2.3 `adhd_ai_assistant_lib::tray::tests::close_action_wire_values_exclude_ask`

- 行为：`window_close_action` 的 `action` 参数反序列化。
- 断言：`"minimize_to_tray"` / `"quit"` 可解析；`"ask"` 必须报错。
- 覆盖风险：确认框回传 `ask` 产生歧义（tech-design D3）。

### 2.4 `adhd_ai_assistant_lib::tray::tests::labels_tooltip_and_locale_normalization`

- 行为：托盘菜单文案与 locale 归一化。
- 断言：`en-US` / `en` → 英文 tooltip「ADHD Rescue」；`" EN-us "` 归一化后为英文；`zh-CN` / `zh` → 中文；`ja-JP` → 中文兜底 tooltip「ADHD 卡点救援」。
- 覆盖风险：大小写/空白 locale、未知语言兜底、tooltip 未被既有测试覆盖。

### 2.5 `adhd_ai_assistant_lib::tray::tests::close_event_name_matches_frontend_contract`

- 行为：Rust 事件常量与前端 `EVENTS.closeRequested` 的逐字契约。
- 断言：`EVENT_CLOSE_REQUESTED == "window://close-requested"`。
- 覆盖风险：事件名拼写漂移导致确认框永远不弹。

## 3. 前端脚本用例（`node src/dev/verify-close-to-tray.mjs`，56 checks）

### 3.1 平台判定（5 checks）

- `Macintosh` UA → `macos`；
- 仅 `Mac OS X` UA → `macos`；
- `Windows` UA → `windows`；
- Linux UA → `other`；
- 空串 → `other`。

### 3.2 三平台文案（16 字段 + 2 结构 checks）

- `TRAY_COPY` 仅含 `macos` / `windows` / `other`；
- 每平台 `location` / `minimizeOption` / `minimizeAction` / `settingsDescription` / `dialogDescription` 与 tech-design §7.1/§7.2 逐字一致；
- 每个平台字段集合固定，无多余/缺失字段。

### 3.3 事件名（2 checks）

- `EVENTS.closeRequested === "window://close-requested"`；
- `EVENTS.settingsChanged === "settings://changed"`。

### 3.4 mock 设置（9 checks）

- `settings_get` 默认 `closeBehavior === "ask"`；
- `settings_set` 对 `ask` / `minimize_to_tray` / `quit` 均接受、回显并持久化；
- 非法值 `"bogus"` 返回 `E001`，且不改变已存设置。

### 3.5 mock 关闭动作（8 checks）

- `window_close_action` 返回 `null`；
- `remember=false` 不修改设置、不广播；
- `remember=true` 写入 `closeBehavior` 并广播一次 `settings://changed`，`keys == ["closeBehavior"]`（mock camelCase 约定）；
- `action="ask"` 返回 `E001`。

### 3.6 IPC 契约（3 checks）

- `IPC_COMMAND_NAMES` 44 条且含 `window_close_action`；
- 将 transport 替换为记录器后，`ipc.windowCloseAction("quit", true)` 的 wire 为 `{ command: "window_close_action", args: { action: "quit", remember: true } }`。

### 3.7 命令表四方一致 + ACL（13 checks）

- `commands.rs::COMMAND_NAMES` / `ipc.ts::IPC_COMMAND_NAMES` / `build.rs::APP_COMMANDS` / `lib.rs` 的 `handlers!` 均 44 条；
- 四处均含 `window_close_action`；
- 四者命令集合两两一致；
- `capabilities/main.json` 含 `allow-window-close-action`。

## 4. 复用的既有用例（未重复新增）

| 用例 | 覆盖行为 |
|------|----------|
| `adhd-domain::settings::tests::defaults_match_product_requirements` | `AppSettings::default().close_behavior == Ask` |
| `...::close_behavior_serializes_as_snake_case_under_camel_case_key` | `closeBehavior` 键 + 三枚举值 |
| `...::patch_only_changes_provided_fields` | 补丁不误改未提供字段（通用） |
| `adhd-store::repo::settings::tests::missing_close_behavior_defaults_to_ask` | 缺键回退 |
| `...::close_behavior_patch_writes_plain_text_and_roundtrips` | 写入 `"quit"`、回读、`changed_keys` |
| `...::unknown_close_behavior_literal_is_corrupt` | 未知字面量 `Corrupt` |
| `adhd-shell::routes::settings::tests::close_behavior_persists_and_broadcasts` | 缓存 / DB / 广播 |
| `tray::tests::close_request_action_matches_fallback_matrix` | 五组合降级矩阵 |
| `tray::tests::labels_follow_locale` | 中/英/空串/未知 locale |
| `tray::tests::window_close_action_maps_to_behavior` | action → behavior |
| `commands::tests::{command_count_matches_contract, namespaces_match_design, ipc_ts_command_list_matches_handlers}` | 44 条、命名、前后端一致 |

## 5. 运行前提

- Rust：仓库根目录 `cargo test --workspace`；新增用例无额外 fixture / 环境变量。
- 前端脚本：
  - 依赖已安装（`pnpm install`）；
  - Node ≥ 20.19（`package.json` engines）；
  - 在仓库根目录执行 `node src/dev/verify-close-to-tray.mjs`；
  - 脚本用 Vite SSR 加载真实模块，不启动浏览器、不连接真实后端、不读写用户数据；
  - 退出码 0 = 全部通过，1 = 有断言失败。
- 真机项：见 `test-report.md` §5，需桌面会话与 Tauri 图形运行时。

---
task_id: TASK-ADHD-CLOSE-TO-TRAY-20261201
stage: TASK-04
author: 测试工程师
date: 2026-12-02
run_mode: auto
---

# 测试报告：关闭主窗口后应用可达性（托盘/菜单栏 + 关闭行为）

## 1. 结论摘要

- 新增 5 个 Rust 单测 + 1 个前端脚本（`src/dev/verify-close-to-tray.mjs`，56 条断言），全部通过。
- `cargo test --workspace`：**496 passed / 0 failed / 2 ignored**（基线 491，新增 5）。
- `cargo clippy --workspace --all-targets`：退出码 0，告警全部位于既有代码（约 30 处），本次新增代码无告警。
- `pnpm typecheck` / `pnpm lint` / `pnpm build` 全部通过；既有 `verify-mock-time.mjs` 回归 181/181 通过。
- 真机托盘 / 菜单栏 / Dock Reopen / 确认框交互**未运行**（当前为无界面环境，无法启动 Tauri 窗口），已给出人工复现步骤。
- 未发现生产缺陷；无 failed、无 blocked。剩余风险集中在真机交互与 macOS 菜单栏图标观感。

## 2. 测试范围与风险依据

| 风险点 | 测试层级 | 覆盖方式 | 结果 |
|--------|----------|----------|------|
| `CloseBehavior` 默认 Ask、serde 形状（camelCase 键 + snake_case 值） | Rust 单测 | 既有 domain 测试 + 新增 `close_behavior_patch_wire_shape_and_apply` | PASS |
| store 缺键回退 Ask、写入往返、未知值 `Corrupt`、`changed_keys` | Rust 单测 | 既有 3 个 store 测试（未重复新增） | PASS |
| `settings::set` 落库 / 缓存 / `settings://changed` 广播三者一致 | Rust 集成（shell 路由） | 既有 `close_behavior_persists_and_broadcasts` | PASS |
| `close_request_action` 五组合（含托盘不可用绝不 Hide） | Rust 单测 | 既有 `close_request_action_matches_fallback_matrix`（6 断言） | PASS |
| `WindowCloseAction` wire 值、类型层面排除 `ask` | Rust 单测 | 新增 `close_action_wire_values_exclude_ask` | PASS |
| 托盘菜单中/英文案与兜底、tooltip、locale 归一化 | Rust 单测 | 既有 `labels_follow_locale` + 新增 `labels_tooltip_and_locale_normalization` | PASS |
| `window://close-requested` 事件名逐字一致 | Rust 单测 | 新增 `close_event_name_matches_frontend_contract` | PASS |
| `window_close_action` → `CloseBehavior` 映射 | Rust 单测 | 既有 `window_close_action_maps_to_behavior` | PASS |
| 三平台 `platformFromUserAgent` 判定 | 前端脚本（Vite SSR） | 新增 `verify-close-to-tray.mjs` 5 条断言 | PASS |
| 三平台 `TRAY_COPY` 与 tech-design §7.1/§7.2 逐字一致 | 前端脚本 | 新增脚本 16 条字段断言 + 字段集合断言 | PASS |
| mock 默认 `closeBehavior = ask` | 前端脚本 | 新增脚本断言 `settings_get` | PASS |
| mock `settings_set` 接受三值、非法值 E001 | 前端脚本 | 新增脚本 7 条断言 | PASS |
| mock `window_close_action` remember 行为与广播 | 前端脚本 | 新增脚本 7 条断言（含 `keys` 形状） | PASS |
| 命令表 44 条在 commands.rs / ipc.ts / build.rs / `handlers!` 四方一致 | 前端脚本 + Rust 契约测试 | 既有 `ipc_ts_command_list_matches_handlers` + 新增脚本集合比对与 ACL 断言 | PASS |
| 托盘真实创建、左/右键、菜单、Dock Reopen、退出后图标消失 | 真机 E2E | 无界面环境无法执行 | **not-run** |
| `CloseConfirmDialog` 渲染与取消语义、设置页分段控件交互 | 组件/E2E | 项目无前端测试框架，未引入新框架 | **not-run**（静态检查覆盖类型与构建） |
| `create_tray` 幂等 / 菜单点击 / 启动失败降级 | 集成 | 需 Tauri 图形运行时，无法 headless 执行 | **not-run**（代码审查 + 纯函数单测覆盖策略） |

层级选择说明：设置与策略逻辑用最窄的 Rust 单测；mock 数据层用项目既有的 Vite SSR 脚本模式；真机项不机械转换为自动化 E2E。

## 3. 新增用例摘要

详见 `added-cases.md`：5 个 Rust 单测 + 1 个前端脚本（56 checks）。

## 4. 实际执行命令与结果

### 4.1 新增/受影响范围的最窄测试

| 命令 | 结果 |
|------|------|
| `cargo test -p adhd-domain close_behavior_patch_wire_shape_and_apply` | 1 passed / 0 failed |
| `cargo test -p adhd-store close_behavior_codec_roundtrips_all_values` | 1 passed / 0 failed |
| `cargo test -p adhd-ai-assistant tray::tests` | 6 passed / 0 failed（含 3 个新增） |
| `node src/dev/verify-close-to-tray.mjs` | **56/56 checks passed**，退出码 0 |

### 4.2 全量回归

| 命令 | 结果 |
|------|------|
| `cargo test --workspace` | **496 passed / 0 failed / 2 ignored**（adhd-ai-assistant 15+2 ignored、adhd-domain 79、adhd-intelligence 150、adhd-shell 177、adhd-store 75、doc-tests 0） |
| `cargo clippy --workspace --all-targets` | 退出码 0；告警均为既有代码（域枚举可 derive、测试字段赋值、`redundant closure`、`contains` 等，约 30 处），新增测试无告警 |
| `pnpm typecheck` | 通过 |
| `pnpm lint` | 通过（无输出） |
| `pnpm build` | 通过（2314 modules，1.02s） |
| `node src/dev/verify-mock-time.mjs`（回归） | 181/181 checks passed |
| `rustfmt --check`（本次改动文件） | `settings.rs`（domain）、`tray.rs` 干净；`codec.rs` 仅剩 HEAD 既有漂移（import 顺序、既有测试折行），新增块无漂移 |
| `git diff --check` | 通过，无空白错误 |

### 4.3 状态分类

| 状态 | 项 |
|------|-----|
| passed | 上述全部 Rust 单测 / 集成路由测试、前端脚本、typecheck、lint、build、既有 mock 回归 |
| failed | 无 |
| blocked | 无 |
| not-run | macOS 菜单栏真机项；Windows 系统托盘真机项；Dock Reopen；托盘创建失败降级；`CloseConfirmDialog` / 设置页组件交互；Tauri 托盘生命周期集成测试 |

> 静态检查（typecheck / lint / clippy）不计为集成或 E2E 通过。

## 5. 未覆盖项与人工复现步骤

当前环境为 macOS 无界面后台会话，无法启动 Tauri 窗口，以下真机项标记 **not-run**。建议主线程/用户在桌面会话中执行。

### 5.1 macOS

前置：`pnpm install`，桌面会话执行 `pnpm tauri dev`（或构建后的 app）。

1. 首次点主窗关闭：应出现应用内确认框，标题「关闭主窗口后要做什么？」，说明使用「菜单栏（屏幕顶部右侧）」，主按钮「收进菜单栏」，次按钮「退出程序」，「记住我的选择」默认勾选。
2. 保持勾选点「收进菜单栏」：主窗隐藏；屏幕顶部右侧出现图标；打开设置页确认 `closeBehavior = minimize_to_tray`。
3. 左键菜单栏图标：主窗显示并获得焦点；先将主窗最小化后再左键，应能 `unminimize` 恢复。
4. 右键图标：菜单为「打开主窗口 / 设置 / 退出程序」，分隔线位于退出项之前；三项分别验证。
5. 关闭到菜单栏后无其他可见窗口，点 Dock 图标：主窗恢复（`RunEvent::Reopen` + `!has_visible_windows`）。
6. 托盘菜单「退出程序」：进程结束、图标消失；重启后设置仍生效。
7. 设置页切换「询问我 / 收进菜单栏 / 退出程序」并分别关闭主窗，行为符合选择；「询问我」下取消（X/Esc）主窗保持。
8. 回归：捕获窗、悬浮条、设置窗显示/隐藏不受影响；单实例再次启动仍唤起主窗。
9. 老 DB（无 `close_behavior` 键）升级后首次关闭为询问。

### 5.2 Windows

1. 首次关闭出现确认框，主按钮「收进系统托盘」；勾选记住后主窗隐藏，任务栏右下角出现图标。
2. 左键图标恢复并聚焦主窗；右键菜单三项可用；「设置」打开设置窗；「退出程序」结束进程且图标消失。
3. 设置页三选项分别生效；重启后保持。
4. 再次启动 exe 不重复创建托盘，主窗恢复。
5. 模拟托盘创建失败（如临时移除默认窗口图标资源）时，`minimize_to_tray` 应降级退出而非隐藏；日志含 `tray icon unavailable` warn。

## 6. 生产缺陷

未发现。新增测试未暴露生产代码缺陷，无需打回 developer。

## 7. 剩余风险

1. **真机行为未验证**：托盘/菜单栏点击、Dock Reopen、退出后图标消失只能人工确认；Windows 未编译未运行。
2. **macOS 图标观感**：复用彩色 `default_window_icon`，深浅色菜单栏可读性需真机确认（tech-design 已列为后续模板图项）。
3. **托盘创建失败降级路径**：仅纯函数与代码审查覆盖，实际 `create_tray` 失败分支未执行。
4. **组件交互无自动化**：`CloseConfirmDialog` 的「每次重置勾选」「X/Esc 不调用命令」未由自动化断言覆盖；类型检查与代码审查通过，需人工走查。
5. **mock 与真实广播 keys 不统一**：mock 发 `["closeBehavior"]`，真实后端发 `["close_behavior"]`，属 PT-03 明确的设计取舍；当前消费方不读 `keys`，脚本按 mock 约定锁定，后续若消费 `keys` 需统一。

## 8. 结论

自动化可执行范围全部通过，未发现生产缺陷；真机项按 not-run 记录并附复现步骤。TASK-04 可标记完成并流转知识沉淀。

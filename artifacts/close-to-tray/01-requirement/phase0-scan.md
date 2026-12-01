---
task_id: TASK-ADHD-CLOSE-TO-TRAY-20261201
stage: PHASE-0
author: 主线程
date: 2026-12-01
run_mode: auto
---

# Phase 0 扫描：关闭主窗口后应用不可达

## 原始需求

Windows 安装后，点击主页面右上角关闭按钮，app 就找不到了。期望：

- Windows 任务栏最右侧（系统托盘/通知区域）能找到正在运行的 app。
- 或者让用户选择「关闭 = 最小化到菜单栏/托盘」还是「退出程序」。
- macOS 与 Windows 的提示语要不一样。

## 调研摘要（主线程只读）

### 相关模块与文件

| 位置 | 现状 |
|------|------|
| `src-tauri/src/lib.rs:113-119` | 主窗 `CloseRequested` → `prevent_close()` + `hide()`；**无托盘** |
| `src-tauri/src/platform.rs` | `TauriPlatform` 提供 `show_window` / `hide_window`，无托盘方法 |
| `src-tauri/tauri.conf.json` | 主窗默认可见；无 tray 配置 |
| `Cargo.toml`（workspace） | `tauri = { version = "2", features = [] }`，未启用 `tray-icon` |
| `crates/adhd-domain/src/settings.rs` | `AppSettings` / `SettingsPatch`，无关闭行为字段 |
| `crates/adhd-store/src/repo/settings.rs` | KV 读写，缺失键回退默认值（加字段无需迁移） |
| `crates/adhd-shell/src/routes/settings.rs` | `settings_set` 已有「平台联动」先例（bar_visible） |
| `src/features/settings/settings-view.tsx` | 通用设置页，可直接新增「关闭行为」分区 |
| `src/lib/ipc.ts` / `src/lib/mock-transport.ts` | 手写契约类型 + mock 默认值，需同步 |
| `src/locales/{zh-CN,en-US}.json` | 文案字典，平台差异化文案需新增 |

### 影响面

- 模块：`src-tauri`（窗口生命周期/托盘）、`adhd-domain`（设置模型）、`adhd-store`（设置持久化）、`adhd-shell`（设置路由平台联动）、前端设置页 + IPC + mock。
- 接口：`settings_get` / `settings_set` 的 `AppSettings` 契约新增字段；无新 HTTP 命令。
- 数据库：复用 settings KV 表，**无迁移**。
- 权限/依赖：需启用 `tauri` 的 `tray-icon` feature；托盘图标可复用 `src-tauri/icons/32x32.png`，或新增专用图标。

### 技术约束与风险

1. **Windows 系统托盘**：Tauri 2 必须启用 `tray-icon` feature；托盘菜单需处理「打开主窗口 / 设置 / 退出」。
2. **macOS**：托盘对应「菜单栏状态项」；关闭主窗后 Dock 图标仍在，但当前未处理 `RunEvent::Reopen`，点 Dock 无法恢复窗口，需一并补齐。
3. **退出路径**：若设置选择「退出程序」，`CloseRequested` 必须放行关闭并确保后台 DB actor 等资源正常收尾，不能只是隐藏窗口。
4. **存量升级**：新增设置字段走 KV 默认值回退，无需迁移；默认值决定老用户升级后的第一印象。
5. **文案**：Windows 用「系统托盘（任务栏右下角）」，macOS 用「菜单栏」；不能共用同一句话。
6. **Tauri 单实例**：再次启动 exe 会唤起主窗（已有逻辑），可作为兜底入口，但不能替代托盘。

## 大小判定

`size_class = medium`：跨 Rust 平台层 + 设置契约 + 前端设置页，新增 tray 能力与设置项；无数据库迁移、无网络/云服务改动。

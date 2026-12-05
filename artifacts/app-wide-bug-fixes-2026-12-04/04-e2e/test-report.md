---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 测试工程师
date: 2026-12-04
run_mode: manual
---

# BUG-003 验证报告

## 范围

本阶段只验证 BUG-003（删除全部数据后清理已挂载 AI runtime）。BUG-001 与 BUG-002 的验证报告分别保留在 [bug-001-test-report.md](./bug-001-test-report.md) 和 [bug-002-test-report.md](./bug-002-test-report.md)。本阶段未扩展到其他 bug，未新增或修改测试，未访问真实 AI、用户数据或 OS Keychain。

## 执行结果

| 检查 | 命令 | 结果 | 退出码 | 日志 |
| --- | --- | --- | ---: | --- |
| 隐私路由针对性单测 | `cargo test -p adhd-shell privacy --locked --offline` | 4 passed，0 failed，174 filtered | 0 | [cargo-test-privacy.log](./cargo-test-privacy.log) |
| crate 全目标编译检查 | `cargo check -p adhd-shell --all-targets --locked --offline` | 完成，无错误 | 0 | [cargo-check-shell.log](./cargo-check-shell.log) |
| 补丁空白检查 | `git diff --check` | 通过 | 0 | [git-diff-check-bug003.log](./git-diff-check-bug003.log) |
| 变更文件边界 | 对比 `git diff --name-only` 与三个已授权文件 | 通过；仅三个文件 | 0 | [change-boundary-bug003.log](./change-boundary-bug003.log) |

`cargo test` 记录的 wall time 约 0.44 秒；`cargo check` 记录的 wall time 约 3.27 秒，均使用本地已有构建缓存和离线依赖。

隐私路由测试包含：删除确认令牌校验、全部业务表清理、表清单与 schema 一致性，以及本次 BUG-003 的 `correct_token_clears_ai_runtime` 回归用例。该命令验证了删除操作成功后已挂载 AI runtime 被清理，且未引入隐私路由现有测试回归。

## 变更边界

当前 tracked diff 恰好包含三个已授权文件：

- BUG-001：`crates/adhd-store/src/crypto.rs`
- BUG-002：`crates/adhd-intelligence/src/rules/crisis.rs`
- BUG-003：`crates/adhd-shell/src/routes/privacy.rs`

边界检查、测试日志和本报告位于本任务 `artifacts/app-wide-bug-fixes-2026-12-04/04-e2e/`，属于验证产物，不计入应用代码变更。

## 未执行项

- 未运行全工作区测试、前端检查或桌面端 E2E；这些超出 BUG-003 的指定验证范围。
- 未连接真实 AI、读取真实用户数据、访问 OS Keychain 或执行真实“删除全部数据”操作；本次验证只使用项目内隔离测试夹具。
- 未修改源码、测试、配置、依赖、lockfile 或 workflow 状态。

## 结论

BUG-003 的指定隐私路由回归测试、`adhd-shell` 全目标检查、diff 空白检查和三个已授权文件的变更边界检查均通过。该结果仅覆盖上述离线命令与隔离测试条件，不替代真实桌面运行环境或真实数据清理验证。

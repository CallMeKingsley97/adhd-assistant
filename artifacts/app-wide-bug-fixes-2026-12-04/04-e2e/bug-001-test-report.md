---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 测试工程师
date: 2026-12-04
run_mode: manual
---

# BUG-001 验证报告

## 范围

本阶段只验证 BUG-001（`Crypto::encrypt` 在 Ephemeral 密钥下拒绝持久化加密）。未扩展到其他 bug、其他模块行为或全工作区测试。未新增或修改测试，未访问真实 Keychain、用户数据、云端服务或系统设置。

## 执行结果

| 检查 | 命令 | 结果 | 退出码 | 日志 |
| --- | --- | --- | ---: | --- |
| 加密针对性单测 | `cargo test -p adhd-store crypto --locked --offline` | 10 passed，0 failed，66 filtered | 0 | [cargo-test-crypto.log](./cargo-test-crypto.log) |
| crate 全目标编译检查 | `cargo check -p adhd-store --all-targets --locked --offline` | 完成，无错误 | 0 | [cargo-check-store.log](./cargo-check-store.log) |
| 补丁空白检查 | `git diff --check` | 通过 | 0 | [git-diff-check.log](./git-diff-check.log) |
| 变更文件边界 | 白名单 `crates/adhd-store/src/crypto.rs` 对比 `git diff --name-only` | 通过；仅该文件 | 0 | [change-boundary-check.log](./change-boundary-check.log) |

测试命令的记录耗时约 0.10 秒；crate 检查记录耗时约 0.12 秒（均为本地已有构建缓存条件下）。

针对性测试覆盖了 Ephemeral 拒绝、密钥持久化、随机 nonce、AAD 绑定、篡改密文、短密文、丢失密钥错误、恢复字段清理等 crypto 行为；其中 `ephemeral_key_rejects_persistent_encryption` 直接验证本次修复的核心回归场景。

## 未执行项

- 未运行 `cargo test --workspace`、`cargo check --workspace --all-targets` 或前端命令；它们超出 BUG-001 的指定验证范围。
- 未做真实 OS Keychain 故障注入、跨进程重启验证或桌面端 E2E；本次测试使用项目隔离的内存数据库/测试密钥，不能替代真实平台验证。
- 未修改测试文件、生产代码、配置、依赖或 lockfile。

## 变更边界

当前 tracked diff 仅包含 `crates/adhd-store/src/crypto.rs`，与 BUG-001 设计白名单一致；本报告和日志位于本任务 `04-e2e` 目录，属于审查产物，不计入应用变更边界。

## 结论

BUG-001 的指定本地回归检查通过，未发现该修复引入的编译或 crypto 单测回归。结果仅覆盖本次命令和隔离测试条件，不对真实 Keychain 不可用时的桌面运行行为作实测结论。

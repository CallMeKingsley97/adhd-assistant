---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
---

# BUG-001 实现报告

## 变更摘要

在 `Crypto::encrypt` 统一加密边界拒绝 `KeySource::Ephemeral`。钥匙串失败时仍允许应用启动和规则模式运行，但任何会进入持久数据库的敏感密文都返回 `StoreError::Crypto`，由现有错误映射产生 E005；错误详情不包含密钥或用户明文。`encrypt_str` 及所有仓储写入路径自动复用该保护。

在 `crypto.rs` 测试模块增加失败 `KeyStore` 隔离夹具，验证临时密钥来源、`encrypt` 与 `encrypt_str` 的失败结果、E005 映射和明文不出现在错误文本中。持久 MemoryStore 加解密测试保持原样。

## 变更文件

- `crates/adhd-store/src/crypto.rs`

未修改其他应用源码、配置、依赖、锁文件或测试文件。本次不涉及 HTTP API，因此不生成 API 文档。

## 方案映射

- 对应技术方案：`02-design/tech-design.md` 方案 A，在统一加密边界阻止临时密钥持久化。
- 对应执行计划：PT-01；无越界变更。

## Acceptance 验证结果

| Acceptance 项 | 结果 | 说明 |
|---|---|---|
| Ephemeral `Crypto::encrypt` 返回 `StoreError::Crypto`，错误码为 E005 | PASS | 新增 `ephemeral_key_rejects_persistent_encryption` 通过。 |
| Ephemeral `Crypto::encrypt_str` 不产生可提交密文且错误详情不含密钥或明文 | PASS | 同一隔离测试覆盖，结果为错误且错误文本不含测试明文。 |
| 持久密钥加解密、AAD、随机 nonce 和恢复测试保持通过 | PASS | `cargo test -p adhd-store crypto --locked --offline`：10 passed，0 failed。 |
| 失败 KeyStore 测试不访问真实钥匙串、磁盘、用户数据库或外部服务 | PASS | 使用本地 `FailingStore`，无外部 IO。 |
| 生产改动仅覆盖统一加密边界，不涉及其他 bug 或 HTTP API | PASS | `git diff` 仅含 `crates/adhd-store/src/crypto.rs`；无 API 文档需求。 |

## 自检与限制

- `git diff --check` 通过。
- 针对性加密测试使用本地已有依赖缓存和 `--offline`，未修改 `Cargo.lock`。
- 尚未运行完整 workspace 测试、桌面构建或跨平台 Keychain 实测；这些属于后续验证范围。
- BUG-001 修复只阻止临时密钥生成新敏感密文，不恢复此前已用临时密钥写入且已失效的密文，也不改变非敏感字段写入。

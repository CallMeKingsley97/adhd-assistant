---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
---

# BUG-001 修复代码审查

## 审查结论

- **结果**：PASSED
- **审查范围**：BUG-001「钥匙串降级时临时密钥仍可写入永久敏感字段」
- **实际业务变更文件**：1 个（`crates/adhd-store/src/crypto.rs`）
- **P0 问题**：0
- **P1 问题**：0
- **P2 建议**：0

## 前置门禁

- **白名单边界：通过。** execution-plan 的唯一生产/测试文件为 `crates/adhd-store/src/crypto.rs`；`git diff --name-only` 仅显示该文件。任务产物位于本任务 artifacts 目录，不属于应用变更。
- **Acceptance 完成度：通过。** `change-report.md` 逐项列出 5 个验收项且均为 PASS；报告记录 `cargo test -p adhd-store crypto --locked --offline` 为 10 passed、0 failed，以及 `git diff --check` 通过。
- **API 文档：不适用。** 本次没有 HTTP API、路由或请求/响应契约变更。

## 代码核查

### 临时密钥拦截位置正确

`Crypto::encrypt` 在生成 nonce 和调用 AES-GCM 之前检查 `is_ephemeral()`；Ephemeral 分支只返回 `StoreError::Crypto`，不会生成可落盘密文。`encrypt_str` 继续复用 `encrypt`，因此任务 `raw_input_enc`、证据 `note_enc`、设置 `value_enc`、AI 缓存响应和 LLM 配置等现有仓储路径都经过同一保护边界。事务内加密失败会沿现有 `StoreError` 传播，使包含敏感字段的写入失败并回滚，不会产生“保存成功”的假象。

### 错误传播和信息边界正确

`StoreError::Crypto` 仍由现有映射转换为 E005。新增错误详情为固定字符串，不包含 KeyStore 错误、密钥指纹、密钥内容或用户明文；新增测试也明确检查错误文本不包含测试明文。没有新增日志或敏感信息输出。

### 兼容路径未被误伤

持久 `MemoryStore` 通过 `try_from_store` 取得 `KeychainCreated` 密钥，显式测试/恢复路径的 `from_key_bytes` 仍使用非 Ephemeral 来源；它们继续允许加解密。现有 AAD 绑定、随机 nonce、密文解密、密钥丢失恢复测试未被改写。非敏感字段不经过 `Crypto::encrypt`，不会被本修复阻断。

### 回归测试隔离性足够

`FailingStore` 仅返回 `StoreError::Keychain`，用于在内存中构造 Ephemeral Crypto；测试覆盖 `encrypt`、`encrypt_str`、来源、E005 和明文不泄露，不访问真实 Keychain、磁盘、用户数据库或外部服务。开发报告中的 10 个加密测试结果与设计验收一致。

## P0 严重问题

无。

## P1 一般问题

无。

## P2 建议

无。当前修复与 BUG-001 的单一目标和最小改动边界一致；是否为用户提供更友好的“钥匙串不可用”提示属于后续产品/错误文案工作，不阻塞本次代码审查。

## 未执行项与剩余风险

- 本审查未操作真实操作系统 Keychain、真实用户数据库或云端服务。
- 本审查未重新运行测试；测试结果来自开发阶段报告，后续 TASK-04 仍应按工作流执行针对性和必要的 workspace 验证。
- 本修复阻止未来使用 Ephemeral 密钥生成新的敏感密文，不恢复此前已经用临时密钥写入且在重启后不可解密的字段；该限制符合设计边界。

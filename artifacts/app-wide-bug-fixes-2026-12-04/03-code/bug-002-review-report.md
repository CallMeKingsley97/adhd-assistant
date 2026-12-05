---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
---

# BUG-002 修复代码审查

## 审查结论

- **结果**：PASSED
- **审查范围**：BUG-002「危机预检的 UTF-8 上下文切片可能终止应用」
- **实际业务变更文件**：1 个（`crates/adhd-intelligence/src/rules/crisis.rs`；`crypto.rs` 是已完成 BUG-001 的前一项修复）
- **P0 问题**：0
- **P1 问题**：0
- **P2 建议**：0

## 前置门禁

- **白名单边界：通过。** BUG-002 执行计划只允许 `crates/adhd-intelligence/src/rules/crisis.rs`。相对 HEAD 的应用差异包含该文件和已完成 BUG-001 的 `crates/adhd-store/src/crypto.rs`，没有把此前误产生的其他规则/LLM 文件差异带入。
- **Acceptance 完成度：通过。** `change-report.md` 的 5 项验收均为 PASS；记录的危机模块测试为 19 passed、0 failed，`git diff --check` 通过。
- **API 文档：不适用。** 本次没有 HTTP API、IPC 或请求/响应契约变更。

## 代码核查

### 字符边界防护位于正确位置

`educational_context` 在对 `text[before_start..start]` 和 `text[end..after_end]` 切片前，分别将左窗口向左、右窗口向右移动到合法 `char_boundary`。`start` 和 `end` 来自 `str::find` 或正则匹配结果，本身是合法边界；修复没有改变匹配索引。`saturating_add` 和长度限制也避免了窗口计算溢出。

### 业务语义保持不变

修复继续使用原有约 24 字节窗口、教育词表和判定顺序，只扩大窗口到完整字符，不改词表、归一化、否定上下文、危机判定或转介文案。既有教育语境、否定语境和危机正例均由开发阶段测试覆盖并通过。

### 测试隔离与覆盖

新增测试只在进程内构造虚构字符串，使用 `catch_unwind` 验证多字节、混合 Unicode、ASCII、短文本和窗口边界不 panic；不访问网络、文件、Keychain、用户数据或系统状态。该测试与已有危机模块测试共同通过 `cargo test -p adhd-intelligence crisis --locked --offline`（19 passed、0 failed）。

## P0 严重问题

无。

## P1 一般问题

无。

## P2 建议

无。当前实现与 BUG-002 的单一目标和最小改动边界一致。

## 未执行项与剩余风险

- 未操作真实桌面、IPC、Keychain 或用户数据；测试结果来自隔离 Rust 单元测试。
- 未运行全 workspace 测试或跨平台 GUI 验证；这些不影响本次单文件边界复核。
- 本修复假设调用方传入的匹配 `start/end` 是合法 UTF-8 边界，这与当前词表查找和正则 API 的返回契约一致；不处理无法进入 Rust `&str` API 的非法字节序列。
- BUG-001 的历史复核报告保存在同目录 `bug-001-review-report.md`，本报告只对应 BUG-002。

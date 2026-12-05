---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
---

# BUG-003 修复代码审查

## 审查结论

- **结果**：PASSED
- **审查范围**：BUG-003「删除全部数据后同进程仍保留旧 AI 配置和凭据」
- **本 bug 业务变更文件**：1 个（`crates/adhd-shell/src/routes/privacy.rs`）
- **累计应用差异**：`crypto.rs`（BUG-001）、`crisis.rs`（BUG-002）、`privacy.rs`（BUG-003）
- **P0/P1/P2 问题**：0/0/0

## 前置门禁

- **白名单边界：通过。** BUG-003 execution-plan 仅允许 `privacy.rs`；当前相对基线的三个应用文件分别对应已完成的三个 bug，没有其他越界文件。
- **Acceptance 完成度：通过。** change-report.md 的验收项均为 PASS；开发阶段记录 `cargo test -p adhd-shell privacy --locked --offline` 为 4 passed、0 failed，`git diff --check` 通过。
- **API 文档：不适用。** 本项没有 HTTP API、IPC 请求/响应或错误码变更。

## 代码核查

### 清库成功后确实清空运行时

`delete_all` 先完成删除事务、VACUUM 和设置缓存重置，再调用 `ctx.set_ai(None)`。因此删除事务、压缩或缓存重置失败时会提前返回，不会把数据库仍有配置的状态与空 runtime 混在一起。`set_ai(None)` 是线程安全 slot 替换，不读取数据库，也不会继续持有旧 provider 的新入口。

实现没有调用 `rebuild_ai()`。这点是必要的：启动工厂开启环境变量兜底时，空数据库上的 rebuild 可能重新创建环境 provider，违背“删除全部数据”后必须重新配置才能使用云端的语义。

### 既有配置路径未被误伤

单项 LLM 保存/删除/启用仍通过既有 `rebuild_ai()` 路径，不受本项修改影响；`set_consent` 只持久化同意并关闭撤回后的开关，不会凭空重建 runtime。清库后重新授予同意仍会因为 slot 已为 `None` 保持规则模式，需重新保存/启用配置才能生成新的 provider。

本项不声称取消已经运行的网络请求。异步任务可能持有旧 runtime 的 `Arc`，该生命周期问题已在设计和 change-report 中明确交给 BUG-004；本项保证的是后续从 `AppContext::ai_now()` 获取不到旧 runtime。

### 测试隔离和错误路径

新增 `correct_token_clears_ai_runtime` 使用项目内存 fixture 与 `FakeChatRuntime`，不访问真实 AI、Keychain、用户数据库或网络。既有错误令牌、正确令牌清表和表清单测试仍在同一 privacy 过滤测试中执行。清库失败路径没有提前清槽的代码路径，符合事务后置清理要求。

## P0 严重问题

无。

## P1 一般问题

无。

## P2 建议

无。

## 未执行项与剩余风险

- 未重新运行测试；沿用开发阶段记录的 4 passed 结果。
- 未操作真实 AI、Keychain、用户数据或环境变量；环境变量兜底场景由源码路径审查确认，未做真实 provider 请求。
- 在途旧 `Arc` 的取消、重试和授权代际仍未处理，必须由 BUG-004 单独修复和验证。

---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
---

# BUG-003 实现报告

## 变更摘要

`privacy::delete_all` 在清库、VACUUM 和设置缓存重置成功后调用 `ctx.set_ai(None)`，立即移除当前进程持有的旧 AI runtime/provider。删除路径不调用 `rebuild_ai()`，因此空数据库和默认设置不会通过环境变量兜底重新装配 provider。已在隔离 privacy 测试中注入 `FakeChatRuntime`，验证正确令牌清库后 runtime 槽为空。

本项不处理已经持有旧 `Arc` 的在途请求；撤回授权、排队和重试的代际/取消机制属于 BUG-004。前两项修复的历史报告分别保存在 `bug-001-*` 和 `bug-002-*` 文件中。

## 变更文件

- `crates/adhd-shell/src/routes/privacy.rs`

未修改其他应用源码、配置、依赖、测试文件或锁文件。本次不涉及 HTTP API，因此不生成 API 文档。

## 方案映射

- 对应技术方案：`02-design/tech-design.md`，方案 A：清库后直接清空 AI slot。
- 对应执行计划：PT-01；严格限制在 `privacy.rs`。

## Acceptance 验证结果

| Acceptance 项 | 结果 | 说明 |
|---|---|---|
| `delete_all` 成功后 `AppContext::ai_now()` 返回 `None` | PASS | 新增 `correct_token_clears_ai_runtime` 注入隔离 `FakeChatRuntime` 后验证。 |
| 同进程重新授予 CloudLlm consent 不会重建旧 runtime | PASS（设计/实现） | 清库路径只调用 `set_ai(None)`，不调用 `rebuild_ai()`；重新同意函数本身不重建 runtime。 |
| 正确令牌清表、错误令牌拒绝和规则模式保持可用 | PASS | 原有 privacy 测试与新增 runtime 测试共 4 passed。 |
| 生产差异仅修改 `privacy.rs`，无 HTTP API/IPC 契约变更 | PASS | 当前本项差异仅为 `privacy.rs`；此前 BUG-001/BUG-002 文件属于已完成项。 |
| 测试使用内存 fixture/Fake runtime，不访问真实服务、Keychain 或用户数据 | PASS | 使用项目 `fixture()` 和 `FakeChatRuntime`，无外部 IO。 |

## 自检与限制

- `cargo test -p adhd-shell privacy --locked --offline`：4 passed，0 failed。
- `git diff --check`：通过。
- 未运行全 workspace 测试、桌面构建、真实 AI、真实 Keychain 或用户数据库操作。
- 旧异步任务若已克隆 provider `Arc`，本修复不主动取消；BUG-004 将单独处理请求授权代际和取消。

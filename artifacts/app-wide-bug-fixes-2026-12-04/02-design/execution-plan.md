---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-02
author: 架构师
date: 2026-12-04
run_mode: manual
---

```yaml
task_slug: app-wide-bug-fixes-2026-12-04
bug_id: BUG-004
mode: single-bug-fix
parallel_tasks:
  - id: PT-01
    title: 为 AI 请求加入授权代际并在撤回后阻止队列与重试发送
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/app_context.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/ai_runtime.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/llm_bootstrap.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/breakdown.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/capture.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/plan_chat.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/settings.rs
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell/src/routes/privacy.rs
    pseudocode: |
      1. 在 AppContext 增加克隆共享的 AiAuthorization 原子 epoch，并提供读取、失效和比较方法。
      2. 将 authorization_epoch 加入 EnhanceRequest/PlanChatRunRequest，ProviderRuntime 注入同一授权状态。
      3. spawn_enhancement 与 plan_chat::send 在云门附近生成票据，并在 runtime 调用前处理竞态。
      4. ProviderRuntime 在取得 permit 后、每次退避后、provider.complete 前后复核 epoch。
      5. CloudLlm 撤回、关闭开关和 delete_all 成功清库时递增 epoch；未发送失效请求释放预算。
      6. 以 Fake/Recording provider 覆盖拆解与聊天的队列、重试和已发送结果失效边界。
    acceptance:
      - 撤回/关闭后排队和退避中的请求不进入 provider，返回 E010 或后台 fallback。
      - enhance 与 plan_chat 均在 permit 后、重试后、发送前后复核授权 epoch。
      - delete_all 使旧 ProviderRuntime 的请求票据失效；单项 LLM 保存/删除/启用路径不回归。
      - 未发送失效请求正确释放预算；已发送请求不声称可追回且其失效结果不发布。
      - 生产差异只在列出的 Rust shell 文件，无 HTTP API/IPC 契约变化。
      - 测试只使用 Fake/Recording provider、内存 fixture 和虚构输入，不访问真实服务/用户数据/Keychain。
```

计划自检：单个 PT；白名单为绝对路径且无重复；伪代码 6 行；涉及已有 IPC 命令内部语义但不改变请求/响应结构，不生成 API 文档；正式测试产物由 TASK-04 写入 `04-e2e/`，不在本阶段白名单内。

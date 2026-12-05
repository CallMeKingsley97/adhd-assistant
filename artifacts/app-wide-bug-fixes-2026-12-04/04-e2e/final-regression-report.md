---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 测试工程师
date: 2026-12-05
run_mode: manual
status: passed
---

# 整体回归报告

TASK-04 整体回归结果：**passed**。24 项单项修复的状态均为 completed；最终 Rust 工作区回归为 **599 passed、0 failed、2 ignored**，前端构建、全量 lint 和 diff 检查均通过。本轮只补充整体执行证据和报告，未新增测试或修改生产代码；逐项回归覆盖见各 `bug-*-test-report.md`。

## 实际执行与证据

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `pnpm build` | passed，exit 0；包含 `tsc --noEmit` 与 Vite 生产构建，2746 模块转换 | [完整日志](final-regression-build.log)，原执行者工具结果由主线程确认；本轮未重复 |
| `pnpm lint` | passed，exit 0；执行全部 `src/**/*.{ts,tsx}` ESLint 检查 | [完整日志](final-regression-lint.log)，原执行者工具结果由主线程确认；本轮未重复 |
| `git diff --check` | passed，exit 0；无输出 | [原日志](final-regression-diff-check.log)，原执行者工具结果由主线程确认；本轮未重复 |
| `cargo test --workspace --locked --offline`，首轮沙箱执行 | failed，Anthropic HTTP 替身测试在绑定本机 TCP 端口时遇到 PermissionDenied；intelligence 163 passed、3 failed | [首轮完整日志](final-regression-cargo.log) |
| 同一 Cargo 命令，`require_escalated` 完整复跑 | passed，工具 session31014 最终 exit 0；599 passed、0 failed、2 ignored | [完整原始日志](final-regression-cargo-escalated.log) |
| `cargo test --workspace --locked --offline -- --quiet`，主线程补充复跑 | passed，`require_escalated` session75561 最终 exit 0；计数与完整复跑一致 | 主线程实际工具输出，仅用于一次交叉验证；正式计数依据上一行完整原始日志 |

首次失败发生于 `crates/adhd-intelligence/src/llm/providers/anthropic.rs:264` 的 `bind` 调用，错误为 `Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }`。完整复跑未更改或跳过测试，以下三项均恢复为 `ok`：`http_contract_headers_body_and_text_parsing`、`http_error_does_not_leak_response_body`、`http_response_without_text_block_is_malformed`。这是沙箱本机监听限制；本轮未发现代码测试失败。HTTP 合同测试使用本机虚构替身，无需真实 AI 服务或凭据。

## Rust 完整复跑计数

| 目标 | passed | failed | ignored |
| --- | ---: | ---: | ---: |
| Tauri `adhd_ai_assistant_lib` | 15 | 0 | 2 |
| Tauri `adhd_ai_assistant` main | 0 | 0 | 0 |
| `adhd_domain` | 80 | 0 | 0 |
| `adhd_intelligence` | 166 | 0 | 0 |
| `adhd_shell` | 234 | 0 | 0 |
| `adhd_store` | 104 | 0 | 0 |
| 合计 | **599** | **0** | **2** |

五个 crate 的 doc-test 目标均实际运行，结果均为 0 tests、0 failed。

## 未运行项与剩余验证范围

- **ignored**：`fullscreen::imp::probe::window_bounds_parse_to_real_rects`（`src-tauri/src/fullscreen.rs:163`）与 `fullscreen::tests::detect_reports_actual_environment`（同文件 `:277`）由现有测试标注需要真实图形会话及窗口。本轮未取消忽略或改动测试。可在具备图形会话的 macOS 环境分别运行 `cargo test -p adhd-ai-assistant window_bounds_parse_to_real_rects -- --ignored` 与 `cargo test -p adhd-ai-assistant detect_reports_actual_environment -- --ignored`。
- **not-run**：真实 Tauri GUI 用户旅程、Windows 平台运行与真实服务/系统集成（包括生产数据库、系统 Keychain、外部 AI）。构建与单元/本机合同测试的通过不代表这些场景已经通过。
- 本报告仅证明已执行的回归与静态检查；真实窗口全屏探测和跨平台行为保留为人工环境验证范围。

阶段交接建议：`TASK-04_completed`，后续路由至 knowledge-engineer。按主线程派发边界，本角色未写入 `workflow-state.json`，由主线程依据本报告更新状态。

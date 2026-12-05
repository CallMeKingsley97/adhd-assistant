---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-004
review_result: PASSED
---

# BUG-004 独立代码复核（修正版）

## 审查结论

**结果：PASSED。** 首轮 CR-004-01 的 P0 竞态已修复；没有发现新的 P0、P1 或 P2 问题。BUG-004 现在可以进入针对性验证阶段，完成后再进入 BUG-005。

本次复核只检查 BUG-004 的修正版，不修改源码、测试、状态或其他报告，也不访问真实 AI、用户数据或 Keychain。实现报告记录的 `cargo test -p adhd-shell ai_runtime --locked --offline` 为 21 passed、全 crate 为 185 passed，另有全目标检查通过；本次复核沿源码和测试结构核对，不把这些记录扩展成真实网络或桌面实测。

## CR-004-01 复核结果：已关闭

`AiAuthorization` 现在同时持有 epoch 和准入 mutex。`invalidate()` 取得该 mutex 后递增 epoch；`poll_authorized()` 在每次同步 `Future::poll` 前取得同一 mutex，先检查 epoch，再在锁内实际 poll provider future，随后释放锁并等待下一次唤醒。撤回不能插入“最终检查通过”和 provider 首次 poll 之间；已经完成首次 poll 的请求被视为已准入，后续 poll、重试和返回结果仍会再次检查 epoch。准入锁不跨网络 await。

增强路径在首次 provider poll 后才调用 `UsageSink`，且调用发生在准入锁外。尚未准入即失效的请求调用预算退款并不写 usage；已经准入的请求不退款，符合“请求可能已经交给底层 provider”的边界。聊天路径复用同一 poll gate，虽然不写捕获日配额，也会在 permit、重试和返回前后处理失效。

新增回归覆盖了：future 创建后撤回不能首次准入；撤回后不能继续 poll provider；UsageSink 阻塞时另一线程仍能完成撤回；以及已有的排队、退避、结果拒收和事件 fallback。该组合直接覆盖首轮报告指出的时序窗口。

## 其他核查

- CloudLlm 撤回、云开关从 true 变为 false、清库成功后均会递增共享 epoch；BUG-003 的 `set_ai(None)` 保持不变。
- ProviderRuntime 由真实工厂注入 AppContext 的共享授权状态；增强、捕获和规划请求都携带当前票据。请求/响应和 IPC 结构未改变。
- 失败/失效路径会释放尚未发送请求的预算；已发送路径不虚假退回用量。结果失效后不会发布增强成功事件，也不会继续完成规划轮次。
- BUG-004 变更仍限制在执行计划列出的 shell 文件；累计的 `crypto.rs` 和 `crisis.rs` 属于已完成的 BUG-001/002。
- `cargo fmt --package adhd-shell -- --check` 仍有既有及本项格式差异，但这不构成 BUG-004 的行为缺陷；本次没有运行格式化以免扩大白名单。

## 剩余边界

已经进入 provider 的底层 HTTP 请求无法追回；本修复只保证撤回成功后尚未进入 provider 的请求不会开始新的 poll，并保证失效结果不再被应用。未运行真实网络、真实桌面、全 workspace 或跨平台 Keychain 测试。

## 复核结论

BUG-004 的首轮 P0（CR-004-01）已由共享准入门、锁内实际 poll、锁外 usage 记录和确定性并发回归共同关闭。没有阻塞后续 BUG-005 修复的问题。

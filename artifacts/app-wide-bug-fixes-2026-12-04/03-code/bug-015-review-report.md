---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-015
review_result: PASSED
---

# BUG-015 独立复核：捕获交接复位

**结论：PASSED。P0/P1/P2均为0。** 已读取当前状态、change-report与capture-bar关键处理器及真实windows helper；仅新增本报告，不修改源码、状态或其他产物，未重跑测试。

| 检查 | 结论 |
| --- | --- |
| 成功交接才消费结果 | startNow/adjust先await moveToMain，成功后统一resetConsumedResult：输入态、result/text/error清空、重试引用清除、请求64px高度。windowShow失败不会进入reset，结果可供重试；sessionStart失败也不会消费结果。 |
| 部分成功重试 | startedTaskRef只有sessionStart成功才写；随后show失败时仍保留，下一次start只重试显示主窗，不重复启动会话。成功消费后清引用，不污染下一条捕获。 |
| 同轮重入 | beginAction使用同步busyRef在await前锁定，按钮、快捷键、Esc和submit都检查同一ref；finally恢复ref与React busy。没有只依赖尚未渲染的busy state阻止同事件循环连点。 |
| 统一复位与草稿 | keep、结果关闭和结果Esc复用reset；输入关闭/Esc仍按原语义保存未提交草稿并隐藏，不在focus时清稿。失败保存草稿的既有关闭语义未被本项更改。 |
| 实际窗口边界 | windows.ts先await主窗显示，再隐藏捕获窗；隐藏失败在原helper中被吞掉，属于已显示主窗后的成功交接，后续仍复位已消费结果。height API保持既有best-effort边界，未假称平台失败时绝对保证尺寸。 |

开发报告记录typecheck、定向lint、diff检查及执行生产TSX处理器的15个隔离场景通过；覆盖连续start/adjust、失败保留/重试、同轮点击、keep/close/Esc、草稿与hide失败。复核只阅读这些处理器和断言，未重新运行或启动真实Tauri WebView。

唯一源文件capture-bar.tsx在白名单，windows helper无改、新IPC/依赖无变化。没有扩展其他捕获缺陷；可正式验证后继续BUG-016。

---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 测试工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-005
result: passed
---

# BUG-005 Unicode 补回归验证

结论：passed，CR-005-C01关闭。核对[开发实测](../03-code/bug-005-unicode-change-report.md)及[独立复核](../03-code/bug-005-unicode-review-report.md)：同组回归修复前12通过/4失败；修后`cargo test --offline --locked -p adhd-intelligence llm::sanitize::tests --lib`为16通过/0失败，`cargo check --offline --locked -p adhd-intelligence --all-targets`退出0。

读取sanitize实现和五项新增断言，确认Nd候选与边界同类、按字符计数、完整原片段回显；覆盖全角/阿拉伯文/四字节及混合数字、X/x后接Nd、长串不截取、非Nd边界和手机号兼容。全部为合成输入，无数据库或外部服务。

本阶段实际运行`git diff --check`：退出0；只读确认sanitize修改时间早于修正版审查报告。复核后未发现新增源变化或未解决疑点，未重复同组测试、未新增测试。真实GUI/E2E为not-run；不声称覆盖所有PII。只新增本报告，保留旧005及FAILED历史报告，未修改源码或状态。

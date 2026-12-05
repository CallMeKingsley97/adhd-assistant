---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: developer
date: 2026-12-04
run_mode: manual
bug_id: BUG-005
status: implemented
---

# BUG-005 Unicode 十进制数字兼容性修复

针对 `bug-005-compatibility-review.md` 的 CR-005-C01，已恢复旧实现的 Unicode 十进制数字（Nd）保护范围，同时保留本轮中文邻接和完整数字串边界修复。开发验证通过，交由主线程独立复核；本报告不覆盖首轮 BUG-005 变更、审查和测试报告。

## 代码改动

唯一源码文件为 `crates/adhd-intelligence/src/llm/sanitize.rs`，包含实现及同文件测试。

- 完整候选从 `[0-9]+[Xx]?` 恢复为 `\d+[Xx]?`。正则继续先取得整段数字，不以 15/18 位上限截取，也不使用会与中文邻接冲突的 Unicode 词边界。
- 按 `raw.chars().count()` 判断 15/18 位，避免把 UTF-8 字节数当作字符数。15 位要求不带末尾 ASCII X/x；18 位候选允许 18 个 Nd 或 17 个 Nd 加 ASCII X/x。不要求真实证件校验和、日期或行政区合法。
- 前后相邻字符交给 `is_decimal_digit` 检查。该辅助函数将一个 Unicode 标量编码到固定四字节缓冲区，复用候选正则；单字符输入只有匹配 `\d` 才会成功，因而边界与候选使用完全相同的 Nd 类别，无额外分配，也未改用更宽的 `is_numeric`。
- 保留 `candidate.as_str()` 原文进入 `redacted_fragments`，未进行宽度或数字归一化；回显检查仍可识别被遮蔽的完整 Unicode 原片段。

## 针对性验证

新增五项测试，全部使用合成数字形态：

1. 全角、阿拉伯文、扩展阿拉伯文及四字节 Unicode 十进制数字，覆盖 15/18 位、17 位加 ASCII X/x、空格分隔、中文紧贴以及完整原片段回显。
2. ASCII/全角/阿拉伯文混合数字的 15/18 位和 X/x 结尾。
3. 长 Unicode 数字串、混合长串、错误长度加 X、非 ASCII Ｘ，以及 X/x 后紧邻 Unicode Nd 的反例，确认不截出伪证件片段。包含 `17 个 ASCII 2 + X + 阿拉伯文 ٢`，直接覆盖原边界回归。
4. 圈号、上标数字、罗马数字不作为 Nd；它们邻接合法 15 位 Nd 时，也不会错误扩大数字边界。
5. 保留原手机号正则中 Unicode `\d` 后缀的 11 位手机号行为。原有 ASCII 手机号、中文紧贴、X/x、多证件及长 ASCII 编号等十一项测试继续通过。

修复前，新增测试实测为 **12 passed / 4 failed**，分别复现全 Unicode 漏遮、混合数字漏遮、非十进制边界附近的 Unicode 漏遮、ASCII X 后紧邻 Unicode 数字的局部误遮。手机号兼容测试在修复前即通过。

修复后运行：

```text
cargo test --offline --locked -p adhd-intelligence llm::sanitize::tests --lib
16 passed; 0 failed; 143 filtered out

cargo check --offline --locked -p adhd-intelligence --all-targets
成功，exit 0

git diff --check
成功，exit 0
```

## 范围核对

相对于本线程进入时的快照，源码增量仅为 `sanitize.rs`。其余二十个已有改动的源码文件、`Cargo.lock` 和 `workflow-state.json` 的 SHA-256 均未变化。另新增本报告；没有覆盖旧 BUG-005 报告，没有修改状态文件、依赖或锁文件，没有执行包级格式化、真实网络请求或 Keychain 操作。

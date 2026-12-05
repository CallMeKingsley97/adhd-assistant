---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 后端开发工程师
date: 2026-12-04
run_mode: manual
bug_id: BUG-005
---

# BUG-005：完整证件候选脱敏

## 修改

只修改 `crates/adhd-intelligence/src/llm/sanitize.rs`。证件候选改为完整 ASCII 数字串及可选末尾 X/x，移除 Unicode `\b`。替换时校验完整候选长度为15位纯数字或18位数字/末尾Xx，并显式拒绝相邻数字；不会将较长编号截成15/18位的伪证件。中文、标点和首尾无需词边界，分隔符不被消耗。

完整候选整体替换为 `[证件]`，原片段加入 `redacted_fragments`，之后继续已有手机号替换。手机号、URL、邮箱规则与替换次序保持不变。

## Acceptance

| 验收 | 结果 | 证据 |
| --- | --- | --- |
| 中文邻接、首尾、15/18位、X/x整体遮蔽 | PASS | 新增格式矩阵覆盖中文、空边界、emoji/标点与ASCII标签 |
| 完整片段进入回显检查 | PASS | 每个格式样本断言完整fragments及echoes_pii |
| 多号码不消费分隔符、手机号不误吃 | PASS | 新增相邻多号码/手机用例及既有手机用例 |
| 更长数字串不截成伪证件 | PASS | 新增长度16、19、36、15位加X及X后继续数字的反例 |
| 仅单文件修改 | PASS | 本轮diff仅sanitize.rs，保留前四项累计修复，无依赖/锁文件改动 |

## 实际验证

- `cargo test -p adhd-intelligence llm::sanitize --locked --offline`：11 passed，0 failed，143 filtered，退出0。
- `cargo check -p adhd-intelligence --all-targets --locked --offline`：通过，退出0。
- `git diff --check`：通过。

没有读取真实个人资料、调用网络或访问Keychain，没有修改状态、配置、依赖或其他bug。格式样本均为虚构形态，测试不验证真实证件号码有效性。本项沿用形态脱敏职责，不做证件校验，不改变手机规则对其它数字串的既有行为。未执行GUI/真实provider验证；等待独立复核。

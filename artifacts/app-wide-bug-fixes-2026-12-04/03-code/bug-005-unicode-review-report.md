---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立兼容性复核员
date: 2026-12-04
run_mode: manual
bug_id: BUG-005
review_result: PASSED
---

# BUG-005 Unicode 修正版复核

**结论：PASSED。CR-005-C01 已关闭；新增P0/P1/P2均为0。** 已重新读取当前状态、Unicode变更报告与sanitize关键生产差异、五项新增测试断言；仅新增本报告，没有改源码、状态、旧复核报告或运行测试。

| 检查 | 独立结论 |
| --- | --- |
| 原数字保护范围 | `sanitize.rs:80`恢复默认Unicode `\d`，与锁定regex的Nd语义及旧HEAD相同，同时不恢复导致中文邻接遗漏的`\b`。全角、阿拉伯文、混合和四字节Nd重新进入完整候选。 |
| 字符长度与X/x | `:95`按chars数量判断，15位不允许末尾ASCII X/x，18位可为18个Nd或17个Nd加X/x。候选本身只包含Nd与可选ASCII X/x，因此无需再以字节/ASCII数字验证；没有要求真实证件有效性。 |
| 同类相邻数字边界 | is_decimal_digit把单个char编码到固定缓冲并使用同一候选正则。单字符X/x没有必需的前置Nd，不能单独匹配；只有Nd返回真。前后边界与候选类别一致，X/x后接Unicode数字不能被截成独立证件，未采用更宽的is_numeric。 |
| 完整原片段 | 候选没有宽度或数值归一化，替换时收集完整candidate.as_str()，Unicode原文可直接参与echoes_pii；分隔符拼接和多候选逻辑保持。 |
| 长串、非Nd与手机号兼容 | 整串匹配后判断长度，不从长Nd串取15/18位；圈号、上标和罗马数字不属于Nd，不混入候选或扩张边界。手机规则未改，既有Unicode数字后缀与ASCII手机测试都保留。 |

开发报告给出修复前新增测试12通过/4失败，修复后16通过/0失败以及全目标check/diff通过，提供了直接回归证据；本复核未重复执行。新增断言分别检查全Unicode、混合、X后Nd/长串、非Nd及手机后缀，覆盖上轮兼容补核指出的缺口。

旧 `bug-005-compatibility-review.md` 保留FAILED历史，本报告只关闭其CR-005-C01，不覆盖历史。修正版保留ASCII/中文邻接修复并恢复原Nd识别能力；不声称可识别所有PII。可由主线完成正式验证记录后继续原顺序。

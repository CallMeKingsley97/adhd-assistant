---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 主验证线程
date: 2026-12-04
run_mode: manual
---

# BUG-007 验证

实际开发验证及独立复核：helper 3、evidence 5、review 10、time 17、export 4全部通过；shell全目标check与git diff --check通过。使用独立TZ子进程覆盖正负偏移、纽约23/25小时日、圣保罗缺失午夜和Apia缺失整日；往返验证排除时区库伪有效午夜。专项仅Unix启用，Windows未实测；没有修改用户系统时区。详见 [变更报告](../03-code/bug-007-change-report.md)。

本地证据list/day/count/minutes、时间页和compassion同源；export仅修正本地日期两行兼容，全部导出超过一年问题留BUG011。新增源码范围为计划四文件加已明确授权的export兼容，不改依赖或锁文件。

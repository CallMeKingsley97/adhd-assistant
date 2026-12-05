---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-011
review_result: PASSED
---

# BUG-011 独立复核：证据全量导出

**结论：PASSED。P0/P1/P2 均为0。** 已读取当前状态、BUG-011 change-report和两个文件的关键生产路径/回归断言；原导出近365天截断已关闭。仅新增本报告，未改源码、状态或其他产物，未重跑测试。

| 核查 | 结论 |
| --- | --- |
| 全量查询 | evidence.rs:133新增list_all，显式COLUMNS、无日期WHERE、无LIMIT，按occurred_at DESC/id DESC排序；复用既有row转换及备注解密策略。不会把“去掉200上限”误作“去掉日期窗口”。 |
| 导出收集 | export.rs:177的collect没有DateRange，直接调用evidence::list_all；历史、当天和未来真实时间戳全部进入bundle，不因当前日期丢记录。 |
| 两种格式同源 | JSON序列化与Markdown渲染均使用collect的同一个ExportBundle，没有另设格式独有范围或截断。应用实际只提供JSON/Markdown，本项没有为了计划中的CSV误记新增格式。 |
| 敏感开关 | include_sensitive=false不读取任务原文；ExportEvidence构造将note置None，字段缺省序列化且Markdown只渲染Some备注。没有因为全量查询而输出关闭的敏感字段；手机/AI/密钥均不在本项修改中。 |
| 普通查询职责 | list_range/list_day仍用本地日期窗口及原LIMIT，list_range_all仍有范围但无条数上限。导出专用list_all没有被替换进普通账本调用。 |
| 记录与排序验证 | 205条fixture含800天前、当前及未来500天记录；仓储测试对相同时间按id排序，导出测试对两格式×两敏感开关的条目/时间序列及备注逐一断言，空库也有对应四组合。 |

开发报告记录evidence5、export6、store/shell全目标check及diff检查通过；本复核阅读上述断言而未重复执行。个人记录导出继续沿用既有内存收集方式，没有把未运行的大数据、真实数据库或桌面验证声称通过。

本项两个文件在白名单内，命令/格式/敏感开关外部结构不变，无新增依赖或API。可由主线完成正式验证后继续BUG-012。

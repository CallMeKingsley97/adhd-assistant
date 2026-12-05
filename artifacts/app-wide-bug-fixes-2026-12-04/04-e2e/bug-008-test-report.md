---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-04
author: 主验证线程
date: 2026-12-04
run_mode: manual
---

# BUG-008 验证

实际验证：迁移6、sessions17、time19全部通过；shell全目标check与diff检查通过。详见 [变更报告](../03-code/bug-008-change-report.md)。覆盖两段10+5分钟暂停、重复Pause、Extend、重复查询、关闭重开、旧库迁移幂等和失败回滚。

新记录使用独立paused_at；旧NULL记录无法精确恢复暂停历史，使用保守起点且不晚于查询时刻。保持既定进行中按query-day归属及跨午夜裁剪，不改变统计契约。没有真实用户数据或系统设置操作；review后无新差异，不无故重复检查。

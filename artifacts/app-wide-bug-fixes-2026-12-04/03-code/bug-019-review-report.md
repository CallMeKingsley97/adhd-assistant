---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-019
review_result: PASSED
---

# BUG-019 修正版独立复核

**结论：PASSED。CR-019-01已关闭，新增P0/P1/P2均为0。** 首轮P1为hydrate把真实后端持久段基数配当前墙钟，当作实时剩余样本显示错误ETA；修正版明确区分基数与实时tick。

仅增量重读store和回流报告/新增断言：hydrate始终保持tickReceivedAt=null，直到接受真实live tick；extend无可信旧采样或采用无配对的较大基数时也保持null，不制造截止时间。Resume回包仍以冻结累计建立新段恢复起点；若期间已有较晚Running/Overtime tick则保留其剩余/取样origin，避免迟到响应再次添加等待时间。新ID水合后排队tick继续沿用原接收时刻。没有改后端持久actual或计时事实。

原ETA取样加remaining、跨日比较、Paused/Overtime/缺样本不显示固定ETA、错ID/迟到Starting保护与finish/clear清理仍保持。开发报告20个SSR/store/time场景通过，新增真实base0运行4分钟、缺样本延长、迟到Resume和新ID排队origin回归直接覆盖首轮缺口；typecheck/lint/diff通过。本复核未重跑测试，不重新扩张传输延迟本质：接收墙钟展示仍是可声明的近似，下一实时tick会更新。

仅覆盖本复核报告并保留首轮回流说明，不修改源码、状态或其他产物。可正式验证后继续BUG-020。

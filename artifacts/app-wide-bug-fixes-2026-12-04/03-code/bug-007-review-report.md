---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-007
review_result: PASSED
---

# BUG-007 独立复核：本地日历日查询边界

**结论：PASSED。P0 0 项、P1 0 项、P2 0 项。** 本项把证据查询和时间页统一为本地日期展开的 UTC 半开窗口，原本地日期被按 UTC 午夜解释的根因已关闭。

读取了最新 workflow-state、BUG-007 change-report、预备方案及五个文件的实际差异：store 的 repo/mod.rs、repo/evidence.rs，shell 的 routes/review.rs、routes/time.rs、routes/export.rs。export.rs 的两行本地今天适配由主线程扩充白名单，仍保留一年导出范围待 BUG-011，未把后续修复提前计入。仅写本报告；未修改源码、状态或其他产物，未重跑测试。

## 源码核查

| 范围 | 裁定与依据 |
| --- | --- |
| 独立日期上下界 | `repo/mod.rs:88` 拒绝反向范围和终点溢出，分别解析 from 和 to 的下一日；没有固定加24小时或复用起点 UTC offset。多日范围还检查末日本身是否存在。 |
| 午夜跳变和往返验证 | `:70` 从当天午夜开始寻找最早可解析秒，重叠候选选择较早值；UTC→Local 回转必须与请求 naive datetime 一致，避免把不存在时间或整日映射到下一日。搜索有固定86400秒上界，整日无有效值返回 Invalid/E001，没有 UTC 午夜兜底。 |
| 五类证据查询 | evidence 的 list_range、list_range_all、list_day、count_day、total_minutes 全部调用 `local_range_strings`（`:193`），共享同一 helper。SQL 参数化且一致使用 `>=start AND <end`；证据落库/返回真实时间戳没有改写，列表原有条数上限未被暗中更改。 |
| 回顾与关怀轮换 | review_day 的列表和分钟聚合使用同源仓储窗口；`routes/review.rs:89` 的轮换日期改为 today_local，使本地午夜之后的新证据参与当天模板轮换。 |
| 时间页查询与裁剪 | `routes/time.rs:44` 查询与 `:209` 裁剪复用同一范围函数。build_time_session/clip_to_day 改为 Result，非法日期会传播 E001而非伪造边界；Date::MAX 保留原有显式防御。正常颜色块及时间归属规则未因 helper 替换变更。 |
| 导出调用兼容 | export collect 的范围使用同一本地今天，避免改用本地 list_range_all 后仍请求 UTC 日期而遗漏边缘记录。仅日期语义适配，不把“导出全部”一年截断问题声称已修好。 |
| 平台和测试隔离 | TZ 专项父测试与probe均有 cfg(unix)，以子进程 Command.env 设置时区，不污染父测试或用户系统。Windows保留通用测试和真实 Local 生产代码，未假定Windows遵循TZ，也未声称Windows时区专项已执行。 |

## 已有验证证据

开发报告记录 helper 3、evidence 5、review 10、time 17、export 4 项过滤测试通过，shell 全目标检查和 diff 检查通过；父测试另启动真实系统 tzdb 的隔离子进程，覆盖上海/洛杉矶、纽约23/25小时日、圣保罗缺失午夜和Apia缺失整日。边界fixture检查起点包含、终点排除、事件时间不改写；没有用 FixedOffset 冒充DST。复核阅读了这些断言，但未重跑命令。

本 helper 对不存在日期采用明确拒绝；不是声称能恢复被时区历史跳变删除的日历日。旧 UTC 日期helper保留供原调用者，本项所有证据日期路径已迁至新helper。未扩展第三方时区库、医学文案或任意历史规则审计。BUG-007 可完成正式验证记录后继续 BUG-008。

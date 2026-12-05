---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: CODE-REVIEW
author: 独立代码审查员
date: 2026-12-04
run_mode: manual
bug_id: BUG-017
review_result: PASSED
---

# BUG-017 修正版独立复核

**结论：PASSED。CR-017-01已关闭，新增P0/P1/P2均为0。** 首轮P1为“缺失ensure尚未登记引用，新refresh空结果没有该ID版本，迟到旧Ready响应复活已删除任务”；本报告保留回流原因并更新最终裁定。

修正版在ensure发起时登记所有请求引用并推进对应版本；后启动refresh的missingReferences会重核在途引用。完整成功且E002确认删除后才移除引用、推进版本墓碑，旧ensure响应不能再次插入。新Done/Archived结果也在成功refresh时推版本并替换旧Ready。ensure完成不再凭完成时间推进版本，故即使旧get先返回，也不能胜过后启动的刷新；刷新期间更晚请求仍用其开始版本保护合法引用。

已直接重读完整store与回流报告。原四状态200分页、毫秒UTC/ID游标、全部成功才发布、失败保留旧镜像、upsert/remove和各入口补齐仍保持；版本墓碑只在所有读取成功后提交，不把失败刷新当作删除事实。21个store/公开mock场景的新增断言覆盖上述删除、终态、两种完成顺序和刷新期间新合法引用，开发记录typecheck/lint/diff通过；本复核未重跑测试。

首轮已核查的Providers/Main/Plan入口错误处理、精准交接和mock游标契约没有被本次单store回修改变。仅覆盖本复核报告，不修改源码、状态或其他产物。本项不声称实现BUG-020全局数据generation；可正式验证后继续BUG-018。

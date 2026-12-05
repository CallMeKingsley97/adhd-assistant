# BUG-024 候选与草稿整合设计

仅 TASK-02 准备；020–023闭环后串行实施，不改源码、状态或IPC签名。依据remaining-fix-plan、016完整集合/上限报告及当前实现：后端Ready优先50窗口会漏Scheduled；selected缺长度/重复校验，客户端candidates已被忽略；apply现为全量替换。

1. **统一事实集合。** E为服务端本地今日计划全部旧项，S为请求selected，B=E∪S；A为排除E后Ready/Scheduled按(created_at DESC,id DESC)混排前7。上下文与allowed同为去重后的E原序、S补项、A；服务端context.selected用B，S覆盖可编辑旧项，锁定项取E。标题/状态/预计分钟只信DB；前端、mock同序，选中项掉出七项窗口仍保留。selected≤30且ID唯一；B≤30，否则E001，故上下文≤37、最终草稿≤30。历史旧项>30仍完整展示，禁止AI应用，不截断。

2. **校验与快照。** domain校验selected长度、重复、时长1..480，不强降既有17分钟；保留首末user/消息长度及危机/云门顺序。shell重读每个ID。新增仅Ready/Scheduled；Active/Done须属于E，只能锁定保留，桶/分钟取旧计划，不能据客户端解锁；不存在、Captured/Archived等非法状态返回E001。单次db.read内开启unchecked_transaction(Deferred)只读快照，读plan和参数化IN批量facts（id/title/est_min/status/created_at）；仅共用连接不足以保证多查询一致。两状态各取足量候选（至少7+|E|），合并排序后取7，禁止逐项taskGet/N+1。容量按请求energy重算。今日取today_local；承接021的targetDay与跨日拒收，不新增context日期。

3. **草稿合并。** 保持无remove字段；prompt升级版本，说明遗漏旧项不删除、锁定项自动保留无需输出，预算裁剪不丢ID/锁定约束。现validator继续检查allowed、重复、档位与30项；shell对通过的草稿合并E：同ID仅Ready/Scheduled可更新，Active/Done强制恢复旧桶/分钟，遗漏旧项按原序补回，新项按草稿序追加。旧17/30分钟原样保留；不要求模型回显非档位锁定分钟。合并后超30返回draft=null及draftErrorKey，保留回复。无需扩runtime契约。

4. **应用与mock。** 应用前再与当前目标日plan合并，缺引用阻断；预览、分钟合计、容量确认及提交共用合并结果，超过容量20%确认。Done分钟计入总量，与DayPlan一致；Active/Done不成为新启动项。清除旧容量确认，保留020世代/021日期保护。mock同步请求校验、集合、锁定及合并；plan_set_items派生done/doneCount并检查30项，避免假通过。

白名单：domain/plan_chat.rs、shell/routes/plan_chat.rs、intelligence/llm/{prompt,validate}.rs（validate仅必要时）、src/features/plan/{plan-view,plan-chat-panel}.tsx、src/lib/mock-transport.ts；仅必要时shell/routes/plan.rs，不改通用仓储/迁移。

验收：新Scheduled A+7旧Ready同序且A通过；候选外selected/旧项均保留；伪造ID、重复、非法状态、31项拒绝；草稿遗漏旧项不删除，锁定项改桶/分钟被恢复；合并30/31边界、Done容量及跨日拒收。用provider替身、生产处理器/mock，执行相关Rust测试/check、typecheck/定向lint；真实AI非必需。本次仅设计，未运行测试。

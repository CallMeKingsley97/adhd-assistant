---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-05
author: 知识沉淀师
date: 2026-12-05
run_mode: manual
---

# 全应用逐项修复知识沉淀

按 knowledge-distillation 的 DevFlow Override，从需求、设计、实现、独立审查与整体回归提炼以下 12 条经验；范围依据原审查的 24 项及逐项完成索引，不复述缺陷清单。整体回归实际为 599 passed、0 failed、2 图形测试 ignored，生产构建、全量 lint 与 diff 检查通过；真实 GUI、Windows 与真实服务/系统集成未运行。

来源：[需求确认](../app-wide-bug-fixes-2026-12-04/01-requirement/requirement-report.md)、[原审查报告](../app-wide-bug-review-2026-12-04/03-code/bug-review-report.md)、[最终回归](../app-wide-bug-fixes-2026-12-04/04-e2e/final-regression-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 临时密钥必须阻断持久敏感写入

### 技术决策

在 `Crypto::encrypt` 统一边界拒绝 `KeySource::Ephemeral`，使 `encrypt_str` 与仓储写入都返回 E005，避免保存成功后生成重启即失效的密文。启动降级到规则模式与允许敏感持久化应分别控制；错误中不得包含密钥或明文，历史失效密文也不能据此宣称已恢复。

依据：[BUG-001 实现](../app-wide-bug-fixes-2026-12-04/03-code/bug-001-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | UTF-8 切片与脱敏边界分别建模

### 踩坑记录

`crisis::educational_context` 的字节窗口切片前必须对齐 `char_boundary`，匹配 API 返回的合法起止索引不能保证向外扩展后的窗口仍合法。`sanitize()` 对证件形态应扫描完整 ASCII 数字串及可选 X/x、显式判断数字邻接，不能依赖 Unicode `\b`；完整原片段先加入 `redacted_fragments`，再处理手机，才能检出整段回显且不漏相邻号码。

依据：[BUG-002 复核](../app-wide-bug-fixes-2026-12-04/03-code/bug-002-review-report.md)、[BUG-005 实现](../app-wide-bug-fixes-2026-12-04/03-code/bug-005-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 单调计时与检查点绑定运行段

### 改造模式

`SessionOps` 以会话 ID、运行段 `started_at`、落盘基数和单调起点形成共享计时事实，按 SessionOps→DB 锁序提交成功后建锚，tick、暂停、证据与时间页都消费它。持久检查点用 `checkpoint_started_at` 校验段 owner，允许墙钟回拨后检查点早于段起点；迁移只追加，旧 NULL owner 保守处理，新进程冻结到可信检查点后由显式 Resume 建新锚，绝不补算离线墙钟。actor 超时不保证事务回滚，应停止后续推进并进入恢复状态，防止迟到提交与旧锚继续竞争。

依据：[BUG-013 实现与集成边界](../app-wide-bug-fixes-2026-12-04/03-code/bug-013-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 本地日由两个独立 UTC 边界定义

### 技术决策

`local_date_range_utc` 将本地开始日和结束日次日分别解析为 UTC，以 `[start,end)` 供账本、分钟统计、回顾与时间页共同查询；不能固定加 24 小时或复用起点 offset。缺失午夜应寻找当天首个有效时刻并做 UTC→Local 往返校验，整日不存在明确报错；DST 验证用隔离 TZ 子进程和真实 tzdb，FixedOffset 不足以证明 23/25 小时日正确。

依据：[BUG-007 实现与时区验证](../app-wide-bug-fixes-2026-12-04/03-code/bug-007-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 清库世代与日期 revision 覆盖异步全链路

### 改造模式

`data.store` 的 generation 与 `calendar.store` 的 revision 必须进入 store 回写、组件 key、effect 依赖和异步回调 guard，日期字符串相同的 A→B→A 也应使旧编辑层失效。旧成功、旧失败及后续 toast、授权回调、窗口交接都要拒收，`StaleDataError` 不保留旧业务载荷或 cause；删除事件先于回包时，仅删除命令豁免世代检查。Tauri invoke 无法由 AbortSignal 撤销已进入后端的写命令，前端只能作废结果，计划提交仍须携带产生操作时的 targetDay。

依据：[020/021 设计](../app-wide-bug-fixes-2026-12-04/02-design/bug-020-021-state-design.md)、[BUG-020 核心](../app-wide-bug-fixes-2026-12-04/03-code/bug-020-core-change-report.md)、[BUG-021 ABA 回修](../app-wide-bug-fixes-2026-12-04/03-code/bug-021-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 业务引用需要明确 owner 与释放路径

### 改造模式

`tasks.store` 按 plan、session、handoff owner 维护补齐引用，计划跨日只释放昨日计划独占项，保留开放任务与其他 owner 仍需要的项。释放还须使对应 `taskGet` 请求和版本失效，refresh 依据当前 owner 接收结果，否则迟到水合会重新引入已释放的历史引用。

依据：[BUG-021 引用释放](../app-wide-bug-fixes-2026-12-04/03-code/bug-021-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 设置竞争以权威重读收敛

### 改造模式

`settings.store.patch()` 记录调用前 readSequence，回包时序号未变才直接落镜像，已被事件读取或其他 patch 推进则调用 `load()` 权威重读，因为发起、实际提交与回包顺序可能不同。不能简单按发起顺序丢弃较早命令，其可能最后提交；`settingsChanged` 订阅也须独立于 dialogWindow 权限，外观可读不意味着轻量窗获得业务 IPC 或全局弹层能力。

依据：[BUG-023 实现与八种竞争组合](../app-wide-bug-fixes-2026-12-04/03-code/bug-023-change-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 候选事实与草稿合并共用完整集合

### 技术决策

以 E 表示全部旧计划、S 表示本次 selected、A 表示排除 E 后 Ready/Scheduled 统一混排的新增窗口，`plan_chat` 在显式 Deferred 只读快照内批量水合 E∪S 与 A，context 和 allowed 同源，不能让七项窗口裁掉旧项或已选项。草稿与 E 增量合并，遗漏旧项保留、Active/Done 恢复原桶与分钟，历史超过 30 项完整展示但阻断 AI 应用。预览、Done 在内的分钟总量、容量确认与提交消费同一合并结果，应用前重合并并让确认绑定当前内容和状态，避免并发计划更新绕过确认。

依据：[BUG-024 集成设计](../app-wide-bug-fixes-2026-12-04/02-design/bug-024-candidate-integration.md)、[实现](../app-wide-bug-fixes-2026-12-04/03-code/bug-024-change-report.md)、[独立复核](../app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | Safari 15 自有属性校验使用兼容调用

### 踩坑记录

构建目标含 Safari 15 时，自有错误码、桶与能量键校验使用 `Object.prototype.hasOwnProperty.call(object,key)`，避免 Safari 15.0–15.3 缺少 `Object.hasOwn` 导致运行时失败。兼容验证要在宿主与组件 VM 同时禁用该 API，并包含合法键和原型键拒绝；类型检查与生产构建不足以发现此类运行时 API 缺口。

依据：[BUG-020 兼容回流](../app-wide-bug-fixes-2026-12-04/03-code/bug-020-change-report.md)、[BUG-024 27 个兼容场景](../app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 负对照证明回归命中生产行为

### 验证经验

延迟 Promise、独立 wall/mono、事件早于回包等可控替身应直接执行生产模块或完整 handler，并对修改前源码运行同脚本，要求负对照捕获原错误。React hook 桩、SSR、返回树与公开 mock 的通过只证明对应函数及契约，须单列真实 DOM、WebView、多窗口与真实服务未运行项；整体 599 项通过不能代替这些 E2E 证据。沙箱本机 TCP 绑定失败应保留首轮记录并按权限流程原样复跑，不能通过跳过合同测试制造成功。

依据：[BUG-023 负对照](../app-wide-bug-fixes-2026-12-04/03-code/bug-023-change-report.md)、[BUG-024 验证边界](../app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md)、[最终回归](../app-wide-bug-fixes-2026-12-04/04-e2e/final-regression-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 累计工作副本保存精确增量

### 流程改进

连续逐项修复时，以本项接手时工作副本生成精确 patch，并用白名单和 `git apply --reverse --check` 核对其与当前源码一致，不能把相对 HEAD 的前项差异都计入本项。避免包级或全仓 fmt 产生无关变更；发现格式漂移时只恢复本次无关差异，保留已完成修复和用户改动。

依据：[BUG-002 无关格式差异纠正](../app-wide-bug-fixes-2026-12-04/03-code/bug-002-review-report.md)、[BUG-024 精确 patch 门禁](../app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md)。

## 2026-12-05 | app-wide-bug-fixes-2026-12-04 | 逐项索引恢复依据既有证据

### 流程改进

需求授权覆盖全部 24 项时，后续“继续”延续范围，每项仍须设计、实现、独立复核与验证闭环；共享文件的预案不能被误当作并行实施授权。`workflow-state.bug_fixes` 应在每项完成时保留真实产物路径，早期缺索引时只从已有 decisions、审查和测试报告补齐，不补造阶段时间；当前项白名单以有效集成设计为准，不能沿用通用 stage 中滞后的描述或旧 execution-plan。

依据：[需求范围](../app-wide-bug-fixes-2026-12-04/01-requirement/requirement-report.md)、[逐项预案](../app-wide-bug-fixes-2026-12-04/02-design/remaining-fix-plan.md)、[早期索引审计](../app-wide-bug-fixes-2026-12-04/workflow-state.json)、[BUG-024 白名单复核](../app-wide-bug-fixes-2026-12-04/03-code/bug-024-review-report.md)。

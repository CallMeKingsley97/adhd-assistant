---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-02-preparation
author: 架构师
role: architect
date: 2026-12-04
run_mode: manual
status: prepared
scope: BUG-005至BUG-024逐项最小修复预案
---

# 剩余缺陷逐项修复预案

本清单依据原审查总报告、frontend/domain-storage/ai-desktop 三份分流、frontend/backend 两份复核及当前源码核对。当前 BUG001–003 已完成、BUG004 仍在复核回流；本文件只为后续准备，不表示已实现或验证，不替换现有 tech-design/execution-plan，不修改 workflow-state。执行必须按 BUG 编号逐项完成设计收口、实现、独立复核、针对性验证，再进入下一项；下文文件白名单互有交集，**不得并行实施**。每项均有独立闭环，不以“后续 bug 会修”代替本项验收。

路径均相对仓库根目录；`store/`、`shell/`、`intelligence/` 分别指 `crates/adhd-store/src/`、`crates/adhd-shell/src/`、`crates/adhd-intelligence/src/`。白名单列生产改动；相关模块内嵌回归由验证角色按实际差异补充，前端沿用现有临时 Node/esbuild 与浏览器走查方式，不为此添加测试框架。Rust 执行对应模块过滤测试与受影响 crate 的 check，前端执行 `pnpm typecheck`、lint 与对应行为走查；均使用虚构隔离资料。新增迁移必须追加，禁止重写已发布的 0001。每项另有自己的 change/review/test 产物，由主线程派发时指定。

## BUG-005 · P0 · 数字边界与完整证件片段

`sanitize()` 当前先证件后手机，但证件正则依赖 Unicode `\b`。改为匹配连续 ASCII 数字/末尾 Xx 的候选，再显式检查两侧是否为数字，覆盖 15/18 位；中文和标点均允许邻接。不要用不受 regex 支持的 lookaround，也不要消费相邻分隔符导致漏掉下一个号码。整段证件先替换为 `[证件]`，完整原文加入 fragments，再处理手机号。

**白名单：**`intelligence/llm/sanitize.rs`。

**验收：**中文紧贴、首尾、15/18 位、X/x、连续多个号码、与手机相邻；更长数字串不截取伪证件，11 位手机仍走手机规则；完整片段回显被检出。运行 `cargo test -p adhd-intelligence llm::sanitize`；不调用网络、不使用真实 PII。

## BUG-006 · P1 · 完成会话同步步骤、任务、计划

在 `finish_in_tx` 同一事务内，仅 Completed 完成关联 step，按未完成步骤数决定任务 Ready/Done；无关联步骤时，Completed 明确完成任务。其他结束保持未完成步骤。保留 finished 幂等早返及错误回滚。`plans::get/list_all` 当前把 done 恒置 false，须 JOIN 权威 task.status 派生 done/done_count。route 事务返回实际任务状态，广播正确 TASK_CHANGED，并刷新引用该任务的计划，避免已挂载计划仍显示未完成。

**白名单：**`store/repo/sessions.rs`、`store/repo/plans.rs`、`shell/routes/session.rs`、`src/lib/mock-transport.ts`。

**验收：**两步任务逐步推进、末步 Done、无步骤完成、partial 不完成、重复 finish 不重复证据、事务失败整体回滚；计划读取/导出与事件均显示真实 done。运行 store 的 sessions/plans 与 shell 的 routes::session 测试。

## BUG-007 · P1 · 本地日期查询统一半开区间

把本地日历日转换为两个独立的 UTC 边界，再交 evidence 仓储查询；结束边界取下一日的本地开始，不能加固定 24 小时或固定 offset。统一 list_range/list_range_all/list_day/count_day/total_minutes 与 review 调用；compassion 当日轮换改用 today_local。复用并修正 time.rs 的午夜 helper：`earliest()` 只处理重叠，遇不存在午夜要找当天最早有效时刻或明确拒绝，不能回退 UTC 午夜。事件时间戳原样保留。

**白名单：**`store/repo/mod.rs`、`store/repo/evidence.rs`、`shell/routes/review.rs`、`shell/routes/time.rs`。

**验收：**正负时区、区间首尾、23/25 小时日、午夜跳变；列表、分钟和回顾同源。用可注入时区/边界 resolver 或隔离子进程 TZ fixture，不更改用户系统时区；不得以单一 FixedOffset 冒充 DST 验证。相关 evidence/review/time 测试通过。

## BUG-008 · P1 · 独立暂停锚

新增 `sessions.paused_at` 可空列；Pause 成功时写真实 now，Resume 清空，Extend 只改计划秒数，不能污染锚。可仅在仓储 `SessionRow` 中携带该列供时间页读取，避免扩张通用 Session IPC。时间轴 paused 终点改取 paused_at，长度仍为累计 actual_sec。旧 paused 行无法精确重建历史暂停点，采用稳定且不晚于查询 now 的保守 fallback，并注明迁移限制，不能声称恢复了丢失的分段历史。

**白名单：**`crates/adhd-store/migrations/0002_session_paused_at.sql`（新增）、`store/migrate.rs`、`store/repo/sessions.rs`、`shell/routes/time.rs`。

**验收：**运行10分→暂停→恢复5分→再暂停，终点等于第二次暂停；暂停后延长、重复查询、重启均不移动锚；旧库迁移幂等。运行 migrations、sessions、routes::time 过滤测试。

## BUG-009 · P1 · Starting 取消不入账

在 finish 写事务中重读 state，只有仍 Starting 且为停止/取消语义时走取消分支：finished、actual_sec=0、无 evidence、无 step 完成，并把任务恢复到可继续状态；有计划关联则恢复 Scheduled，否则 Ready。缓冲期已推进 Running 时仍走普通结束。不能仅靠前端倒计时判断，也不能只跳过零分钟证据而留下实际秒数。真实与 mock 均保留幂等结束；起始缓冲取消无需新增失败状态。

**白名单：**`store/repo/sessions.rs`、`shell/routes/session.rs`、`src/lib/mock-transport.ts`。

**验收：**0/1/2秒取消全部零实际、零证据，步骤未完成、任务不遗留 Active；与第三秒心跳竞争以事务状态为准，Running 停止仍有正常账本；重复取消无副作用。运行 sessions/session 测试及 mock 对照。

## BUG-010 · P1 · 启动前冻结到最近运行检查点

现有 scheduler 不持久化运行秒数，updated_at 还会被延长覆盖，不能直接据它重算。新增专门 checkpoint 秒数/时间列，心跳按小周期持久化累计值（不覆写当前段 actual_sec 造成重复累加）。bootstrap 在调度器启动前同步把上次 Running/Overtime 转 Paused，actual_sec 取最近 checkpoint，paused_at 取 checkpoint 时间；Starting 按取消处理。无检查点旧行仅信任已落盘 actual_sec，允许少计未知尾段，严禁补算离线墙钟。

**白名单：**`crates/adhd-store/migrations/0003_session_checkpoint.sql`（新增）、`store/migrate.rs`、`store/repo/sessions.rs`、`shell/scheduler.rs`、`shell/crash.rs`、`src-tauri/src/state.rs`。

**验收：**独立持久 fixture 模拟运行→保存心跳→关机数小时→重建上下文，启动前即冻结且不会 Overtime；首次显式 Resume 才累计新段；原 Paused 不变、Starting 无证据。恢复失败须阻止计时启动；不把当前并发 after_setup 当作可靠冻结屏障。

## BUG-011 · P1 · 全量导出证据

新增 export 专用 evidence::list_all，去掉日期 WHERE 与 LIMIT，保持显式列、稳定时间/id排序和当前解密策略。`export::collect` 移除近365天 range，JSON/CSV/Markdown 都消费同一全量 bundle；普通账本的范围限制保持其查询职责。导出敏感开关继续控制备注输出，不因全量化泄露被关闭的敏感字段。

**白名单：**`store/repo/evidence.rs`、`shell/routes/export.rs`。

**验收：**超过一年、当天及未来时间戳 fixture 全部按原值导出，超过200条不截断；三种格式条目数与库一致，敏感开关两态正确、空库可导出。运行 evidence 与 routes::export 测试，写入临时目录。

## BUG-012 · P1 · 真正执行45分钟通知

在调度循环维护共享的单调提醒锚，只有 notifications_enabled 与 break_reminder_enabled 同时开启才开始45分钟周期；关闭任一立即清除周期，重新开启重新起算。到阈值调用现有 Platform::notify，成功或失败均推进本轮尝试锚，避免每秒刷屏；长时间休眠恢复最多提醒一次。默认采用“应用运行且功能开启每45分钟”这一已承诺口径，不扩展未定义的日终动作或活动检测。

**白名单：**`shell/scheduler.rs`（如需共享持有提醒状态则加 `shell/app_context.rs`）。

**验收：**通知替身配合独立单调时钟，44:59无通知、45:00一次、下一周期再一次；开关、重启、跳墙钟、通知失败、跨多个周期均无突发重复。通知正文用静态本地化文案，不带任务标题。运行 scheduler 过滤测试。

## BUG-013 · P1 · 进程内用单调锚累计

为活动会话保存进程内 `{sessionId, baseActualSec, monoStartMs}`，start/resume 建锚，pause/finish 以同一 helper 冻结并在事务成功后退役锚。scheduler、routes/session、time overview 共用该计时事实；墙钟只提供审计/显示时间。运行 checkpoint 保存累计秒，不能改变 base 而又重复累加。显式区分 BUG010 的新进程恢复：单调值不可跨重启持久续算，恢复会话先 Paused，再显式 Resume 建新锚。

**白名单：**`shell/clock.rs`、`shell/app_context.rs`、`shell/scheduler.rs`、`shell/routes/session.rs`、`shell/routes/time.rs`、`shell/test_support.rs`。

**验收：**墙钟前后跳一小时而 mono仅前进60秒，倒计时/超时/暂停/证据均只多60秒；多次 pause/resume、extend、并发 tick/finish 不重复累计。fixture 的墙钟与mono必须能独立推进；读取存储时长不得偷偷恢复旧墙钟差分。

## BUG-014 · P1 · 足量且有意义的规则步骤

改写 `build_steps` 为按阶段编排的规则序列，按动词保留具体动作，并提供准备、明确可见产物、选最小部分、产生首个结果、继续处理、核对、修正、保存收尾等足量模板。L2 取4–6步、L3取8–12步，收尾必须在末尾；不能循环重复 GENERIC 或只改粒度文案。通用模板同样要适用于未命中动词的普通任务，避免无关沟通动作硬凑数量。

**白名单：**`intelligence/rules/breaker.rs`。

**验收：**有/无动词、短标题、沟通/物理任务分别验证 L1/L2/L3 下限上限、动作不重复、done_when 可观察、合法时长档位、顺序合理；规则和云失败回退均满足。运行 rules::breaker，代表性模板人工复读质量。

## BUG-015 · P1 · 捕获交接完成后复位

抽出已消费结果的统一 reset：stage=input、result=null、text/error清空、原生高度64。startNow/adjust 在主窗交接成功后执行；失败保留当前结果供重试，不能在 sessionStart 失败时丢结果。keep/dismiss/Esc 复用 reset 避免高度分支漂移；保留未提交草稿的原语义。adjust 补 busy/error处理防止连点；不在每次 focus 时粗暴清空输入。

**白名单：**`src/features/capture/capture-bar.tsx`；若需把成功回调放在隐藏前，允许 `src/lib/windows.ts`。

**验收：**真实复用 WebView 连续捕获，分别“开始做/改一下”后再次呼出都是空输入与64高度；交接失败保留结果，输入草稿隐藏再开仍保留，快捷键与主窗入口一致。

## BUG-016 · P1 · 编辑集合包含全部既有安排

候选改为“既有 plan.items 全部 + 最新可新增任务”按 ID去重；缺失旧项通过现有 taskGet 补齐，在本项内即可局部水合，不等待 BUG017。展示 active/done旧项并保留桶、分钟与顺序；selected、total、buildItems 都从同一完整编辑集合计算。补拉失败明确阻止全量替换，不能把缺失项当用户删除。只以显式取消选择移除既有项，新增候选的七项上限不应裁掉旧项。

**白名单：**`src/features/plan/plan-view.tsx`。

**验收：**旧第8项、100项镜像外旧项、Active/Done项混合，新选一项保存后既有项保持；显式取消才移除；分钟/桶不重置；补拉失败零写入。验证超容量确认与首个可执行项启动，不能自动启动已Done的保留项。

## BUG-017 · P1 · 完整业务镜像与按ID补齐

利用现有 taskList(status,cursor,limit)，按 Captured/Ready/Scheduled/Active 分别循环分页至空页，合并稳定排序、按ID去重，终态记录不挤占未完入口。当前 cursor 格式已是 `fmt_ts(createdAt)|id`，前端必须保留毫秒UTC形态，不能直接使用格式不一致的原字符串。store 加 ensureByIds，计划、当前会话和外部交接缺失引用均用 taskGet 水合，事件刷新时避免已补齐引用再次被列表覆盖。

**白名单：**`src/store/tasks.store.ts`、`src/app/providers.tsx`、`src/features/main/main-shell.tsx`、`src/features/plan/plan-view.tsx`、`src/lib/mock-transport.ts`。

**验收：**200+新终态与200+同状态任务不挤掉旧ready/captured；相同 createdAt 跨页不漏不重；旧计划/会话/交接标题和步骤完整。mock task_list 要复刻 cursor 和稳定排序，避免走查假通过。

## BUG-018 · P1 · 卡点动作原子切换当前会话

采用明确动作：“记下当前进展，开始这N分钟”。复用 session_start 增加可选 expectedActiveId，仅卡点入口提供；后端事务校验当前活动ID，结束旧段为 Switch/Partial（Starting按取消），再插入新段并设置 continue_of，关联首个未完成步骤。无活动按普通start；ID不匹配返回冲突且零写入。不能前端串联 finish→start 留半完成，也不能仅 resume 后仍承诺新的N分钟。

**白名单：**`src/features/blocker/blocker-flow.tsx`、`src/store/session.store.ts`、`src/app/providers.tsx`、`src/lib/ipc.ts`、`src/lib/mock-transport.ts`、`src-tauri/src/commands.rs`、`shell/routes/session.rs`、`store/repo/sessions.rs`。

**验收：**Running/Paused/Overtime卡点与第三轮2分钟正常切换，旧进展仅记一次、新段时长正确；双击/并发换会话/新段创建失败不丢旧会话。tick切换ID时主窗必须hydrate正确新段。更新本项IPC契约产物；本项无新增命令权限。

## BUG-019 · P1 · ETA取权威剩余秒

`formatEndTime` 改为以“取样墙钟 + remainingSec”计算预计结束，不再使用当前段 startedAt + 全部 plannedSec。store记录tick接收时刻，主窗/悬浮条恢复收到tick后用相同剩余事实；暂停时不显示固定ETA，继续后重建。跨日标志比较当前取样日与结束日。extend结果及切换会话需同步计划秒/正确ID，避免旧plannedSec反算 actualSec 产生新偏差。

**白名单：**`src/lib/time.ts`、`src/features/timer/timer-view.tsx`、`src/store/session.store.ts`、`src/app/providers.tsx`。

**验收：**10分钟会话已做4分、10:10恢复显示约10:16，主窗与悬浮条动作一致；延长5/10分、跨午夜、Overtime、暂停稳定；接收时间仅作显示，不作为持久实际秒数来源。

## BUG-020 · P1 · 清空世代与旧请求拒收

新增数据世代store；delete_all事件先递增世代并同步清空任务/会话/计划，再重载当前空库。Providers 给业务子树按世代设key，立即卸载 Ledger/DayReview/Time 等局部快照和计时器；异步副作用仍须捕获generation，返回时比较，旧Promise不得写回全局store或局部状态。Tauri invoke不能用AbortSignal真正取消，采用结果作废；支持取消的请求才主动abort，不能只触发重新加载。

**白名单：**`src/store/data.store.ts`（新增）、`src/app/providers.tsx`、`src/store/tasks.store.ts`、`src/store/session.store.ts`、`src/store/plan.store.ts`、`src/features/ledger/day-review.tsx`、`src/features/time/time-view.tsx`。

**验收：**独立设置窗清空时已挂载记录/回顾/时间页立即无旧备注；故意延迟旧请求直到清空后返回，旧内容和旧store均不得复活；新捕获仍正常。校验异步捕获、回顾、计时请求完成后的写入均受世代保护。

## BUG-021 · P1 · 显式维护本地日期

共享calendar store维护 localDateString，使用下一次本地午夜定时器并在focus/visibility恢复时重新比较日期；每次计算下一日构造本地日历日，不能固定延时24小时。日期变化立即使 plan失效、重载新日，PlanView按date校验计划并复位picked/能量/未应用草稿；store load用请求日期/序号拒收昨天的迟到结果。保存始终绑定正在编辑的目标日，提交前发现跨日则先切换。

**白名单：**`src/store/calendar.store.ts`（新增）、`src/lib/time.ts`、`src/app/providers.tsx`、`src/store/plan.store.ts`、`src/features/plan/plan-view.tsx`、`src/features/plan/plan-chat-panel.tsx`。

**验收：**23:59跨午夜、新日无plan进入能量选择，休眠多日/focus恢复、DST均读取正确日期；旧请求迟到不覆盖新日；跨日中的确认弹层/AI草稿不能落到错误目标日。

## BUG-022 · P1 · mock同步返回拆解对象

begin/regenerate直接组装并返回 `BreakdownStart {requestId, taskId, parsed, steps, mode:"rule"}`，与同步规则产物一致；异步schedule复用同一规则结果与请求ID，防止同步和事件产生不同步骤。用局部返回类型或 `satisfies BreakdownStart` 约束这两个handler，不扩大整个通用mock表的类型重构。取消登记继续阻止该ID后续chunk/done。

**白名单：**`src/lib/mock-transport.ts`。

**验收：**两命令立即返回非空可编辑步骤且面板无假错误；两次快速重新生成只接受当前ID，取消后无后续事件。Node契约断言+浏览器面板走查，明确只验证mock，不冒称桌面Rust路径已验证。

## BUG-023 · P1 · 设置同步与dialog许可分离

Providers 的 settingsChanged订阅对所有可读settings的windowKind启用；delete_all里涉及tasks/session/plan的操作仍限定fullWindow，避免capture/bar越权调用。consentRequired/crisis的弹层能力继续独立判断，不能因为要监听外观就让所有窗口弹对话框。Settings store加载可用请求序号避免较旧设置读取覆盖新设置，外观effect继续读取本窗最新快照。

**白名单：**`src/app/providers.tsx`、`src/store/settings.store.ts`。

**验收：**预先创建并隐藏capture/bar，在设置窗修改主题、字号、高对比、动效后四窗一致；清空也能同步默认外观，轻量窗无未授权任务/计划IPC、无额外同意弹层；快速连续修改最终值一致。

## BUG-024 · P1 · 统一权威候选并保留已选

后端将Ready/Scheduled各自足量查询后合并，统一按(created_at DESC,id DESC)排序再取七个，不能先Ready占满。另按ID从DB水合既有计划与客户端selected，验证存在、状态/当前计划归属、上限与重复；合法已选即使不在七个新候选中也加入完整上下文和allowed集合，标题只信DB。前端复用同一确定排序且保留BUG016的全部既有项；AI草稿应用合并保留未明确删除的旧项，防止再次全量覆盖丢安排。

**白名单：**`shell/routes/plan_chat.rs`、`crates/adhd-domain/src/plan_chat.rs`、`src/features/plan/plan-view.tsx`、`src/features/plan/plan-chat-panel.tsx`、`src/lib/mock-transport.ts`；若草稿需表达显式移除，另列schema/validator/prompt文件后再实施，不能暗中扩大接口。

**验收：**较新scheduled A+七个更旧ready，页面和服务端同序且A可通过草稿校验；候选外已选/既有项保留、伪造ID/非法状态仍拒绝、容量仍由服务器重算；无真实模型即可用provider替身验证prompt与allowed。既有Done/Active项作为锁定保留项，其桶/分钟不能被草稿重写，也不能成为新的可启动工作；selected去重且总数不超过30。

## 执行前需要收口的少量边界

- BUG008旧库没有真实暂停点，BUG010旧库没有运行心跳，历史不可精确重建；修复应保守冻结，验收必须区分新记录保证与旧记录兼容。
- BUG012“每45分钟”未承诺OS空闲检测，以上采用功能开启时的应用运行周期；无需等待45分钟或请求新产品确认才能实现已承诺提醒。
- BUG018选择了原子切段并明确按钮语义；如果实施选续用当前段，必须同时真正调整当前段剩余目标，不能仅改提示或吞E003。
- BUG024不信任客户端candidates；selected也必须DB重读。当前PlanDraft无删除字段，最小实现保留未列出的旧项；有意移除仍通过计划编辑明确取消，不在本项引入新的删除协议。
- 已查询 modern-web-guidance 的异步取消和日历日期指导；本轮只做设计，没有引入Temporal或新依赖。Tauri IPC不可取消及Safari不原生支持Temporal是选择世代拒收与现有日历工具的实际边界。

只读自检：仅新增本文件；未执行测试，未改源码、配置、依赖、既有技术方案/执行计划或workflow-state；各项验收均为后续待执行要求。

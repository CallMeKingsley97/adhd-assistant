---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: CODE-REVIEW
author: 前端代码审查员
date: 2026-12-04
run_mode: manual
---

# 前端分流审查报告

## 结论与证据边界

基线：`6e033bddd253d1d33701a6e4d2003507d6f21491`。本分流确认 10 项行为缺陷候选，均为 **P1、源码确认、未运行复现**；其中 FE-008 仅影响浏览器 mock/预览环境，其余涉及真实应用路径。此处“确认”指可达代码链闭合，不代表已通过 UI 自动化或真机重现；正式总报告仍需独立复核、去重和统一编号。代码审查结果为 FAILED（存在功能缺陷），审查工作已完成；按用户要求不返回开发修复。

已读取需求、状态、审查设计/计划及 `.codex/agents/code-reviewer.md`、global/code-review 规则、CODE-REVIEW checklist。标准流程中的“新增变更报告/API 文档/实施验收”检查不适用本次无业务改动任务。没有运行测试、构建、真实 AI、真实用户数据库或钥匙串；没有修改应用源码、配置、依赖、测试或 workflow-state。

## 缺陷索引

| 编号 | 严重度 | 影响 | 标题 |
| --- | --- | --- | --- |
| FE-001 | P1 | 真实捕获窗 | 从结果进入主窗后不复位状态，下次呼出仍是旧结果 |
| FE-002 | P1 | 计划数据 | 调整计划按前七个候选重建，未呈现的原计划条目被静默删除 |
| FE-003 | P1 | 任务入口 | 全状态最新 100 条覆盖任务镜像，旧未完/暂存任务不可达 |
| FE-004 | P1 | 卡点救援 | 在计时中打开“我卡住了”，解药的开始动作必然与活动会话冲突 |
| FE-005 | P1 | 计时展示 | 暂停恢复后预计结束时间错误，和剩余倒计时不一致 |
| FE-006 | P1 | 隐私/记录展示 | 删除全部数据后，已打开的记录/时间页面继续显示删除前内容 |
| FE-007 | P1 | 长驻应用/跨日 | 今日计划只在启动加载，跨午夜后继续把昨天计划作为今日计划 |
| FE-008 | P1 | 浏览器 mock | 拆解 mock 返回字符串，调用方按对象访问，导致错误及请求关联失效 |
| FE-009 | P1 | 多窗口外观 | 捕获窗和悬浮条被排除设置事件监听，外观设置不随修改生效 |
| FE-010 | P1 | AI 计划 | 前后端候选排序规则不同，AI 无法安排 UI 展示/选中的任务 |

## FE-001：捕获结果进入主窗后不复位，下次呼出仍显示旧结果

- **主位置**：`src/features/capture/capture-bar.tsx:157`、`:174`。
- **关联位置**：`src/lib/windows.ts:91`、`:37`；`src-tauri/src/platform.rs:53`、`:95`、`:174`；`src/capture.tsx:10`。
- **触发**：成功捕获一条事情，点击“开始做”或“改一下”进入主窗，再通过全局快捷键或主窗“记下一件事”重新打开捕获窗。
- **预期**：上一条已交接，重新出现输入框，允许记录下一条。
- **实际**：`startNow/adjust` 只调用 `moveToMain`，未将 `stage` 设回 input 或清除 result；`moveToMain` 用 `Window.hide()` 隐藏原 WebView，不卸载 React。后端 `ensure_window` 复用已存在窗口，CaptureBar 没有 show/focus/visibility 事件重置。快捷键直接 `w.show()`，所以回到旧结果；从 `window_show(capture)` 打开还会把高度设回 64，但 React 仍渲染结果卡，输入框不存在且结果按钮可能被裁。
- **影响**：连续捕获主链路中断；用户需要先 Esc 清理旧结果才能继续，不能按“新捕获”预期直接输入。
- **验证状态**：源码确认，未实测窗口。已排除 show/hide 热键和前端 provider 存在状态重置补偿的可能。
- **修复方向**：在交接完成或每次显示时协调重置捕获状态与原生高度，明确区分需要保留的草稿和已消费的结果。

## FE-002：调整计划会静默移除候选窗口外的已有条目

- **主位置**：`src/features/plan/plan-view.tsx:67`、`:80`、`:128`、`:211`。
- **关联位置**：同文件 `:195`；`crates/adhd-shell/src/routes/plan.rs:40`；`crates/adhd-store/src/repo/plans.rs:231`。
- **触发**：已有计划含任务 A；后来创建/恢复其他任务，使 A 不在 ready/scheduled 的最新七个候选中，或者 A 已处于 active/done。进入“调整安排”，保留/选择一个显示的任务并保存。
- **预期**：未主动移除的已有计划条目保留，或编辑界面展示所有既有条目供明确决策。
- **实际**：`enterPick` 把所有原计划放进 picked，但 `selected = candidates.filter(...)` 只包含前七个、且仅 ready/scheduled 的候选。`buildItems` 从 selected 构造保存列表，隐形条目直接丢失。服务端是**全量替换**，repo 先 `DELETE FROM plan_items WHERE plan_id = ?1`，再插入传入项，并非合并。
- **影响**：不在当前候选窗口或已完成/进行中的计划条目被实际删除；如果原计划没有条目留在候选中，界面显示未选且无法保存，用户也无法看见原来选了什么。
- **验证状态**：源码确认；已核实后端为 replace，无 merge/upsert 补偿。
- **修复方向**：编辑集合包含现有计划的全部条目，并使展示集合、用户删选语义和保存集合一致。按旧条目合并，或先明确完整编辑列表，再全量保存。

## FE-003：任务镜像固定读取全状态最新 100 条，历史未完成任务失去入口

- **主位置**：`src/store/tasks.store.ts:24`。
- **关联位置**：`crates/adhd-store/src/repo/tasks.rs:141`、`:146`、`:156`、`:163`；`src/features/next-step/next-step-view.tsx:34`；`src/features/plan/plan-view.tsx:67`；`src/features/main/main-shell.tsx:104`。
- **触发**：存在旧 ready/captured/scheduled 任务，之后产生至少 100 条更晚创建的任务；更晚任务即使已 done/archived 也占用查询名额。
- **预期**：未完成或暂存任务仍可找到、恢复、开始，任务主列表若分页也应有下一页入口。
- **实际**：唯一任务镜像刷新请求是 `taskList({limit:100})`，无 status、cursor。仓储只有显式 filter.status 才加状态条件，默认按所有状态的 created_at/id 倒序取 limit。前端收到结果后替换整个 tasks 数组，没有分页、搜索或按缺失 ID 补拉任务的正常入口。NextStep、Plan 和捕获交接面板都依赖这份数组。
- **影响**：旧未完成/暂存任务在 UI 中消失；已排入计划的旧任务显示“这件事”，缺失步骤；要求打开缺失任务的 breakdown 事件也只会重拉同一页，无法命中目标。数据库未删，属于可达性丢失，不能写成数据被物理删除。
- **验证状态**：源码确认，已排除后端默认过滤未完成任务及前端另有翻页路径。
- **修复方向**：按用户动作所需状态查询并支持分页，已引用任务按 ID 补齐，避免“全状态有限窗口”等同完整业务镜像。

## FE-004：计时中的卡点救援尝试启动第二个会话，必然失败

- **主位置**：`src/features/blocker/blocker-flow.tsx:96`、`:114`。
- **关联位置**：`src/features/timer/timer-view.tsx:200`；`src/features/main/main-shell.tsx` 的 `openBlocker`/BlockerFlow；`src/store/session.store.ts:50`；`crates/adhd-store/src/repo/sessions.rs:194`。
- **触发**：正在运行计时，从 TimerView 点击“我卡住了”，选择任意解药后点击“开始这 N 分钟”；第三轮的“只做 2 分钟”同样可触发。
- **预期**：卡点动作能与当前会话协调，例如调整/续用，或明确结束旧会话后开始。
- **实际**：打开卡点弹层不会暂停、结束或替换现有会话；解药主按钮无条件 `sessionStart(task.id,0,minutes)`。后端存在活动会话即返回 E003，前端仅显示错误，不提供状态衔接。
- **影响**：从计时器提供的主要卡点救援路径无法开始解药；“先休息”也只关闭弹层并提示离开十分钟，原计时仍运行（同一状态衔接问题）。
- **验证状态**：源码确认，后端单会话限制已核实；没有运行测试。
- **修复方向**：明确卡点动作对现有会话的语义，避免在一个活动会话上再调用 start；休息动作应暂停或明确说明计时仍继续。

## FE-005：暂停恢复后的预计结束时间多算已累计时长

- **主位置**：`src/features/timer/timer-view.tsx:70`。
- **关联位置**：`src/lib/time.ts:21`；`src/store/session.store.ts:79`、`:137`；`crates/adhd-store/src/repo/sessions.rs:253`、`:262`。
- **触发**：计划 10 分钟，已运行 4 分钟后暂停，在 10:10 从主窗继续。
- **预期**：剩余 6 分钟，预计 10:16 结束。
- **实际**：后端恢复时把 `started_at` 改为恢复时刻并保留累计 `actual_sec`；主窗 resume 收到该会话后，ETA 仍用 `startedAt + plannedSec`，显示 10:20。倒计时使用 plannedSec - actualSec，仍是 6 分钟，二者相互矛盾。若暂停/继续来自悬浮条，主窗仅 tick 更新 state/actualSec，startedAt 又不会同步，旧 ETA 还可能落在过去。
- **影响**：应用给用户的绝对结束时间不可信，与暂停说明“结束时间顺延”不符。
- **验证状态**：源码确认；示例为按代码推导，非实测时间记录。
- **修复方向**：按权威 remainingSec 及当前墙钟计算 ETA，或让后端提供一致的 deadline/暂停时长契约；不能把当前累计段起点加整个计划时长。

## FE-006：删除全部数据不会清空已挂载记录/时间页的本地快照

- **主位置**：`src/features/ledger/ledger-view.tsx:23`、`:29`、`:52`；`src/features/time/time-view.tsx:69`、`:109`。
- **关联位置**：`src/app/providers.tsx:164`；`src/features/settings/privacy-view.tsx:58`；`src/features/ledger/day-review.tsx:17`；`src/features/main/main-shell.tsx` 按 tab 渲染处。
- **触发**：主窗口打开记录页并加载带备注的账本，保持该页挂载；在独立设置窗口删除全部数据。无活动会话时打开时间页再删除也有同类现象。
- **预期**：清除成功后所有窗口立即清除历史内容和 AI 回顾，而不是继续展示已删除信息。
- **实际**：Providers 的 delete_all 分支仅 refresh tasks、hydrate session、load plan；LedgerView 的 events/review 和 DayReviewCard 的 utterance 属于组件本地 state，effect 只依赖 reloadKey，不监听设置删除。任务数组更新虽触发重渲染，不会重载 events，原有 note 和 review 仍显示。TimeView overview 也只依赖 preset/reloadKey；空闲→空闲 tick 不触发 reload，旧标题和统计继续留着。
- **影响**：用户已经得到“全部数据已删除”的确认，主窗口仍可见删除前的敏感备注/回顾/任务标题；本条不声称数据库删除失败或网络泄漏。
- **验证状态**：源码确认，未访问真实用户数据；隐私后端清除完整性由另一个调查流负责。
- **修复方向**：定义统一的数据世代/清除事件，清空所有组件快照并取消进行中的旧数据请求；不要只刷新全局 store。

## FE-007：跨午夜后今天计划仍是启动时加载的昨天计划

- **主位置**：`src/app/providers.tsx:90`、`:98`；`src/features/plan/plan-view.tsx:57`、`:75`。
- **关联位置**：`src/app/providers.tsx:125`；`src/store/plan.store.ts:26`；`crates/adhd-store/src/repo/plans.rs:185`。
- **触发**：应用一直运行（包括收进托盘），昨天已经有计划，跨本地午夜后重新进入计划页或恢复主窗；今天尚未创建计划。
- **预期**：重载当天计划，今天未安排时先选择能量/新建。
- **实际**：Providers 只在窗口挂载 bootstrap 调用 load(today)，无日期切换/恢复重载。planChanged 只在其他操作发出新日计划时更新，跨日自身不触发。PlanView 没检查 `plan.date === today`，所以直接显示昨天安排/能量；它的保存却用新 `today`，可能因今天没有 plan row 返回 “energy must be set before items”。
- **影响**：长驻应用在跨日后展示、操作错误日期的计划；新日设置流程被旧 plan 状态绕过。时间页/记录页保持挂载时也没有自然日刷新，但本条计数限于相同日期失效机制。
- **验证状态**：源码确认；未通过修改系统时间实测。
- **修复方向**：以本地日期为显式状态，午夜/窗口恢复时核对并刷新，读取 plan 时验证其 date 与目标日期一致。

## FE-008：浏览器 mock 的拆解返回值与已更改的契约不匹配

- **主位置**：`src/lib/mock-transport.ts:1319`、`:1330`。
- **关联位置**：`src/lib/ipc.ts` 的 BreakdownStart 和 breakdownBegin/breakdownRegenerate；`src/features/breakdown/breakdown-panel.tsx:105`、`:109`、`:148`；同文件 `draftsToSteps`。
- **触发**：通过 `pnpm dev` 浏览器模式或 preview 的主窗口场景打开拆解，或点击重新生成。
- **预期**：mock 与真实命令都同步返回 `{requestId,taskId,parsed,steps,mode}`，规则步骤立即可编辑。
- **实际**：两个 mock handler 仅 return requestId 字符串；调用方读取 start.requestId/start.steps 得到 undefined，replaceSteps→drafts.map 抛 TypeError，进入内部错误提示。后续 40/90ms 的 mock 事件可能补出步骤，但 done 没清 error，错误仍显示，请求关联也丢失；不应写成“拆解永远完全不可用”。
- **影响**：现有浏览器交互走查的拆解/重新生成稳定出现假错误，无法忠实验证真实应用的同步返回和取消关联。
- **验证状态**：源码确认，开发环境限定；本分流未执行 mock 或 UI 检查。
- **修复方向**：让 mock 返回真实 BreakdownStart，使用显式返回类型或契约断言覆盖 mock 与真实同步 payload。

## FE-009：设置变更不会同步给已经创建的捕获窗和悬浮条

- **主位置**：`src/app/providers.tsx:111`、`:157`、`:170`。
- **关联位置**：同文件 `:93`、`:191`；`src/features/settings/settings-view.tsx:242`、`:255`；`src-tauri/src/bridge.rs:16`。
- **触发**：应用启动后修改主题、字号、高对比或动效；再查看已经创建的捕获窗/悬浮条。
- **预期**：应用外观设置影响所有窗口，不需重启。
- **实际**：轻量窗口启动时会 settings.load，但 settingsChanged 订阅以 dialogWindow 为开关，仅 main/settings/preview 启用，capture/bar 根本不监听。主题等令牌从各窗口自己的 Zustand 镜像取得，hide/show 不触发 bootstrap，也没有其他刷新。桥确实向所有窗口 emit 事件，问题是前端主动屏蔽。
- **影响**：主窗/设置为新外观，浮窗停留旧主题、字号和动效配置；系统深色事件不是应用手动主题变化的补偿。
- **验证状态**：源码确认；已核实各轻量窗口 capability 具备 settings_get，不是权限阻止 reload。
- **修复方向**：将只读设置事件监听与危机/同意对话框许可区分，所有具备 settings_get 的窗口同步 settings。

## FE-010：AI 使用的候选集合和计划页展示集合不一致

- **主位置**：`src/features/plan/plan-view.tsx:67`；`crates/adhd-shell/src/routes/plan_chat.rs:164`。
- **关联位置**：`src/store/tasks.store.ts:24`；`crates/adhd-store/src/repo/tasks.rs:163`；`src/features/plan/plan-chat-panel.tsx:156`；`crates/adhd-shell/src/routes/plan_chat.rs:84`。
- **触发**：有较新的 scheduled 任务 A，另有至少七个更旧的 ready 任务；在“调整安排”的候选中选中 A 并与 AI 对话。
- **预期**：AI 能看到页面当前展示/选中任务的标题，并能够在草稿中安排它。
- **实际**：前端是所有 ready/scheduled 按全局创建时间混排后取七个，包含 A；服务端依次取 Ready→Scheduled，ready 满七个便不加入任何 scheduled。send 不采用客户端 candidates，而重新构造 server context 和 allowed IDs，selected 只保留客户端 ID。因此模型看不到 A 标题，A 也不在可引用草稿 ID 内，无法生成对应草稿。服务端注释声称两者同口径，但实现并非如此。
- **影响**：模型安排另一组任务，页面草稿标题可能只能显示“这件事”，用户的当前选中项无法被安排；只影响符合条件的集合，不能笼统说所有 AI 对话都失败。
- **验证状态**：源码确认，不依赖真实模型响应。PT-03 提供该跨层线索，本分流复核；最终只计一次。
- **修复方向**：前后端使用统一筛选/排序和候选事实源；服务端仍保留合法性校验，返回明确的候选快照供界面使用。

## 待进一步验证及排除事项（不计数）

- **超容量确认框未复位**：PlanView commitItems 没有清 pendingSave；正常 startFirst 成功会通过 onStarted 切 tab 卸载 PlanView，所以不应据此认定正常成功后弹框一直阻塞。只有保存成功但 start 失败仍留在本页时才有重复确认风险，暂列待验证。
- **同意回调被事件覆盖**：主窗既监听 consentRequired 又可能在 catch 调 openConsent(onDecided)。异步事件若更晚到达，可能覆盖 callback；缺真实事件/Promise 顺序证据，不列确认缺陷。捕获窗不监听 consentRequired，不能把它直接套用到捕获回调。
- **系统减少动效与 full**：base.css 系统 reduce media 对所有元素加 !important，tokens full 只恢复变量；可能导致“完整”不能覆盖系统 reduce。属于较小设置行为差异，本次优先链路缺陷，留作专项 UI 验证。
- **暂存列表前六条**：CapturedTaskShelf 只渲染六项且无展开，会隐藏其余项，但恢复前六项可逐次露出后续；更大规模不可达问题已收录 FE-003，不重复夸大为永久丢失。
- **完成步骤不推进**：前端没有 completedAt 或 status done 补偿；session.finish 只清本地 session，NextStep/Plan 选择首个未完成步骤。已向 PT-02 交叉确认，由领域/存储分流收录，避免重复计数。
- **输入法发送**：PlanChat 的 Enter 处理没有 `isComposing`，而 Capture 正确检查。需在目标 WebView/输入法实测合成结束事件顺序，不先作为确认 bug。
- 没有因为“缺少测试”“组件较长”“错误被 catch”“UI 风格/颜色偏好”等独立认定 bug。

## 覆盖矩阵

“逐段阅读”指已阅读模块主体及交互分支，并不代表动态运行或逐行形式证明；“核对”指特定契约/调用链或配置检查。没有把 rg 文件计数等同已审查数。

| 范围 | 检查程度与内容 | 边界 |
| --- | --- | --- |
| `src/main.tsx`、capture/bar/settings/preview 入口；5 个根 HTML | 完整读取入口与 Providers 装配 | 未启动 WebView/浏览器 |
| `src/app/` 与 5 个 store | 逐段阅读初始化、事件订阅、错误、水合、session/plan/task/settings 镜像 | 未跑竞态注入 |
| `src/lib/ipc.ts`、events、transport、windows | 完整读取主要类型与命令、事件、真实/mock 切换、窗口交接 | 没有逐项与全部 Rust 44 命令签名机械比对；Tauri 分流负责能力表 |
| `src/features/capture/`、main、next-step、timer、bar、breakdown、blocker | 逐段阅读全部主体、正常/失败动作、事件分支、组件卸载/取消 | 未做 OS 焦点和真实窗口尺寸实测 |
| `src/features/plan/` | 逐段阅读 PlanView/PlanChatPanel/EnergyPicker；计划保存、容量确认、AI草稿、消息历史 | 无真实模型请求 |
| `src/features/settings/` | 逐段阅读设置、同意、隐私删除/导出、LLM 配置表单与增删改测试入口 | 未调用实际导出、删除、快捷键或配置 API |
| `src/features/ledger/`、time | 逐段阅读 ledger/day-review、time-view/axis/mini-axis/ranking；快照、实时叠加、日期与渲染 | 未做 DST/时钟变化实测 |
| `src/components/` 与 `ui/` | 读取全部组件的主体，包括 step editor、证据/危机、dialog/button/input/segmented/switch/toast 等 | 未做屏幕阅读器和视觉像素验证 |
| domain、time、format、errors、i18n、motion、tray-copy 等前端 lib | 读取纯函数、产品文案、错误映射、日期/结束时间 | 未逐项核对所有 locale key |
| `src/lib/mock-transport.ts` | 读取状态、事件、ticker、breakdown/session/task/plan/settings/AI/privacy 主命令及接口结构；定位同步返回差异 | 约 2196 行大文件未逐行审阅全部规则模板、seed 和时间统计计算，不能声明全文件精审 |
| `src/dev/preview-page.tsx`、verify scripts、eslint | 核对预览 mount/reset、场景和验证方式；读取验证脚本入口、部分断言 | 预览场景静态数组和两个脚本非全量逐行阅读；未执行 |
| styles/base/index/workspace、tokens | base/index/workspace 主体读取，tokens 关键变量和 motion 分支核对 | tokens 非逐项色值检查；未量测对比度 |
| `package.json`、tsconfig、vite、tailwind | 读取配置、构建入口/目标与声明 scripts | pnpm-lock 仅按入口/依赖契约范围纳入，未做全依赖漏洞审计 |
| `src/locales/` | i18n 加载方式与用途核对，非所有 key 逐项核对 | en-US 预留不作为“切英文缺陷” |
| 关联 Rust | 只读核对 routes capture/task/plan/session/plan_chat、repo tasks/plans/sessions、scheduler、platform/bridge、capture capability 的相关路径 | 不代替另两个 Rust 分流覆盖 |

## 建议独立验证

后续验证角色可使用现有 typecheck/lint/build、mock verification scripts 和 Cargo 测试。优先核实 FE-008 是否已有脚本覆盖同步返回（现有脚本不渲染 React，整体通过不能排除）；FE-001、FE-006、FE-009 需要多窗口状态实测；FE-002/003/004/005/007/010 可先做源码独立复核与已有 Rust 单测覆盖分析。任何未运行的场景不得记作已复现。

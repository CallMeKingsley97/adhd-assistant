---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-05
run_mode: manual
bug_id: BUG-021
---

# BUG-021 跨日本日计划变更

已按 [020/021 状态设计](../02-design/bug-020-021-state-design.md) 实现本地日历切换、计划目标日校验和昨日计划引用释放。**TASK-03 自检通过**，交独立代码审查；本报告不代替后续审查和 TASK-04。

原来的计划页只在渲染时读取日期，午夜或休眠恢复后可能继续显示和编辑昨日内容；AI 草稿应用则临时取当天日期，可能把昨日草稿写入新日。现在日期变化会同步清空计划镜像并重建当天编辑层；每次提交及异步续接都校验产生该操作的目标日，迟到结果不会进入新日，也不会继续开始任务、打开确认层或显示旧提示。

## 变更文件与方案映射

| 文件 | 变更及设计对应 |
|---|---|
| `src/store/calendar.store.ts`（新增） | 保存本地日期和 revision；按本地下一午夜排 timer，focus/visible 恢复同步校历并重排。引用计数保证同一窗口进程只有一个 timer，最后一个 Providers 卸载时释放。 |
| `src/lib/time.ts` | 新增纯函数 `nextLocalMidnight()`，使用 `new Date(y, m, d + 1)`，自然覆盖 DST 23/25 小时日。 |
| `src/app/providers.tsx` | 启停日历时钟；当前日期与 revision 订阅触发完整窗口权威计划读取。计划事件仅重读当前日；旧请求 catch 同时核对日期、revision 和 020 世代。轻量窗无计划读取。计划水合显式标记 plan owner，会话仍使用原引用路径。 |
| `src/store/plan.store.ts` | `targetDay`、日历 revision、readSequence 与 020 世代联合校验；校历订阅同步失效镜像和读取序号。load/energy/items/replan 在调用前与 await/catch 后检查，写回必须匹配目标日。权威计划接收或失效时替换/释放 plan owner 引用。 |
| `src/store/tasks.store.ts` | 单独维护 plan owner 集合；只释放昨日计划独占引用，保留会话/交接集合与仍开放任务。释放使旧 taskGet 的请求与版本失效；refresh 按当前 owner 过滤旧引用成功结果，保留 017 ID 版本保护。 |
| `src/features/plan/plan-view.tsx` | `PlanDayView` 用日期+revision key 重建 stage、picked、能量、确认层、建议和草稿子树；各异步路径先同步校历，再核对挂载 targetRevision、targetDay 与既有 useDataGuard。保存/确认显式提交 targetDay，保存后跨日不会启动第一件或调用父回调。 |
| `src/features/plan/plan-chat-panel.tsx` | 显式接收 targetDay/targetRevision，并按相同身份 key 重建对话层；发送、状态、授权回调、草稿应用均先同步校历，再核查原日期/revision与020 guard。草稿只提交产生它的 targetDay。 |

本项以开始工作时的源码快照生成 [仅 BUG-021 增量](bug-021-source-diff.patch)，避免把工作区已存在的 001–020 修改误记为本项。只修改上述七个授权生产文件和 `03-code` 素材，未写 workflow-state、未提交、未批量格式化，未修改 API/数据库/锁文件。

## Acceptance 验证结果

验证脚本 [bug-021-validation.cjs](bug-021-validation.cjs) 在隔离 VM 直接加载生产 TS 模块，以内存 deferred transport 和虚拟墙钟控制先后顺序；组件处理器与 key/可见树通过生产 AST 和 hook 测试桩执行。脚本不使用真实 DB、AI 或系统改时。

| Acceptance 项 | 结果 | 说明 |
|---|---|---|
| 23:59→午夜同步切换，唯一 timer；休眠多日 focus/visible 校历 | PASS | 覆盖两个 owner、午夜失效、睡眠跳日、hidden→visible、重排 timer、幂等清理。 |
| 本地日历计算覆盖 DST，Safari15 兼容 | PASS | 独立 `TZ=America/New_York` 子进程实测 2026-03-08 为 23h、2026-11-01 为 25h；生产实现无 Temporal、固定 24h 或 UTC 日历字符串解析。 |
| 新日加载新计划；无计划进入能量选择 | PASS | 执行生产 Providers 日期 effect、生产 PlanDayView 返回树，确认新日 planGet 参数与无旧能量/确认层。 |
| 昨日 load/energy/items/replan 成功与失败均拒收 | PASS | 八种延迟结果返回无载荷 StaleDataError；新日镜像/error 不受影响，提交前未触发 timer 时也能同步校历并阻断旧 IPC。 |
| 旧聊天、确认层、草稿零错误日期提交或异步副作用 | PASS | 执行生产七条 handler 的迟到成功/失败，共14种；检查无旧 UI/toast/确认/启动/父回调。四种旧确认/草稿点击在 IPC 前阻断；新草稿显式提交原 targetDay。 |
| 日期 key 复位编辑层和 AI 草稿 | PASS | 生产 PlanView/PlanChatPanel 返回不同日期 key，整个编辑/对话子树重建；新日可见树确认层关闭。 |
| 昨日 plan owner 释放，不损会话/交接或017版本 | PASS | 闭合任务独占引用移除，共享会话/交接保留，开放任务保留；旧 ensure 和旧 refresh 成功结果不能恢复已释放引用；新 upsert 不被早期 ensure 覆盖。 |
| 020 清库世代与时序保护保留 | PASS | 同日清库后旧写回拒绝；同日旧组件 guard 阻断。另覆盖 readSequence 与 A→B→A 日历 revision。 |
| 事件权威重读和轻量窗口权限 | PASS | 生产 Providers 忽略昨日 planChanged、当前日事件重读；capture/bar/settings 日期 effect 均零计划请求。 |
| CR02101：A→B→A 合并提交仍重读与重建页面 | PASS | 生产 Providers 在中间B不渲染、只渲染最终A的测试桩中，按React Object.is语义比较实际 effect 依赖；revision变化触发新load，结果清除loading。PlanView/Chat最终同日期的key仍变化。 |
| CR02101：ABA后旧聊天/确认及旧回包不能复活 | PASS | 新增七条生产 handler 的ABA迟到成功/失败14种、旧确认/草稿点击4种；不依赖卸载就阻断原挂载revision。Providers旧成功/失败两种也不恢复数据/loading/toast。 |

以上保留原55个场景并新增23个，当前共 **78 个场景通过**，完整 [执行结果](bug-021-validation.log) 已落盘，供独立 validator 复用。

## CODE-REVIEW 回修：CR02101

独立审查指出：最初只有store绑定revision，Providers依赖与页面key/guard仍只绑定日期。若A→B→A发生在React一次提交前，最终日期字符串相同会让旧页面继续存活、计划加载effect不再运行；旧聊天或确认也可能重新通过日期判断。本项接受该P1并已修复。

回修统一使用 `targetDay + targetRevision` 标识编辑/对话层：Providers订阅revision并加入计划读取effect依赖；PlanView把revision传给日编辑层和Chat，以二者组合作key。两个guard都先同步校历，再比较挂载revision、日期和020代际。旧请求catch也核对revision。回修只涉及原白名单中的三个页面文件，API文档无需变更。

新增23个回归直接执行生产Providers函数、生产key/guard和各异步handler；React相关部分使用hook测试桩模拟相同依赖的Object.is比较与A→B→A只合并渲染最终A，未将其表述为真实DOM挂载测试。全部原55项继续通过。

## 自检

- `node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-021-validation.cjs`：78 场景通过，退出码 0。
- `pnpm typecheck`：通过，退出码 0。
- 上述七个授权生产文件的定向 ESLint：通过，无警告或错误。
- 七个授权生产文件的 `git diff --check`：通过。
- 新增逻辑只使用 Safari15 已支持的 Date、setTimeout、Map/Set 与 focus/visibilitychange；没有新增依赖。核对已有 modern-web-guidance 资料，遵照本任务 Safari15 策略使用本地 Date 日历构造。

## 限制与交接

真实 DOM 挂载、Safari/WebView GUI 与原生 Tauri 多窗口测试为 **not-run**；现有证据是生产模块、真实处理器和返回树上的隔离测试，不宣称真实浏览器交互测试。前端防护使旧结果和后续动作失效，不能取消已经进入后端的昨日写命令；所有已发起计划写操作始终携带原 targetDay，不会改写为新日。

没有未完成的实现或自检项。下一步由主线程派发 code-reviewer，重点检查日期写回和 plan owner 释放边界。

# BUG-020/021 状态设计

仅 TASK-02 准备；020 闭环后实施 021，不改源码或流程状态。

## 020：清空世代

`data.store` 只持有 generation/比较工具，不依赖 IPC。各窗收到 `settingsChanged(delete_all)`，同步递增世代、清理 toast/consent 回调并按世代 key 重建业务子树，卸载账本、回顾、时间快照和定时器。仅 fullWindow 执行 clearBusiness：清空任务/计划/会话、错误、loading 和请求索引后重读；保留 017 同世代按 ID 版本规则，世代切换清理引用集合。轻量窗只刷新已授权设置，不 full reload。

采用中央 `ipc.call` 捕获世代，在成功和失败回包时拒收旧结果，抛无业务载荷的 StaleDataError；**仅 `privacy_delete_all` 豁免**，其事件先于成功回包，不能误报删除失败。新请求捕获新世代照常工作。store 提交及 catch/finally 再检查世代，mutation 不得吞 stale 后返回成功。组件对吞错后继续请求、toast、同意/父回调、跨窗交接补当前世代/存活检查；卸载本身不足以阻止这些副作用。`planChanged` 触发权威重读，不直接写事件旧载荷。清空前已在服务器执行的写操作不被取消，本项只保证前端旧结果失效；不能宣称 AbortSignal 可取消 Tauri invoke。

白名单（前缀 `src/`）：新增 `store/data.store.ts`；`app/providers.tsx`；`lib/{ipc,errors,windows}.ts`；`store/{tasks,session,plan,settings,ui}.store.ts`；`features/{ledger/ledger-view,ledger/day-review,time/time-view,capture/capture-bar,breakdown/breakdown-panel,blocker/blocker-flow,next-step/next-step-view,main/main-shell,timer/timer-view,plan/plan-view,plan/plan-chat-panel,settings/consent-flow}.tsx`。扩展文件只加上述拒收/回调保护。

验收：挂载三个页面后经真实事件处理器清空；延迟旧 task/plan/session/capture/review/time 成功及失败回包，无旧备注、镜像、toast 或回调复活；删除仍成功，新捕获正常。轻量窗零越权请求；`nativeMockEvent` 同样走 Providers 事件链，不直接清 store。

## 021：本地日历

新增 calendar store 保存本地日期，Providers 启停唯一午夜 timer，focus/visibility 恢复重新比较并重排。下一日用 `new Date(y,m,d+1)`，不用固定 24h、UTC 字符串解析或 Temporal（构建目标 Safari15）。跨日立即使 plan 失效、加载新日；plan store 用目标日期、readSequence 和 020 世代拒收旧读取/写回，事件只接当前日期。

PlanView 按 date key 重建编辑层，复位 picked/能量/确认层/建议/AI 草稿；所有保存、确认、草稿应用显式绑定 targetDay，提交前同步校历，跨日先切换并停止旧提交，await 后也不得启动旧任务或回调。PlanChatPanel 接收 targetDay，旧回复不生成新日草稿。任务引用只增加 plan owner 的替换/释放，跨日释放昨日计划引用，保留会话/交接所需引用及 017 版本防护。

白名单（`src/`）：新增 `store/calendar.store.ts`；`lib/time.ts`、`app/providers.tsx`、`store/{plan,tasks}.store.ts`、`features/plan/{plan-view,plan-chat-panel}.tsx`。

验收：23:59→午夜、休眠数日、focus/visible、DST；新日无计划进入能量选择。延迟昨日 load/energy/items/chat，确认层与草稿均零错误日期写入，旧引用释放不损会话。

已实测验证基座：公开 mock 删除为 event→reply，后续 task/session 为空；生产 Providers/MainShell 处理器 6 场景、PlanView 15 场景通过；独立 TZ=America/New_York 日期构造覆盖 23/25 小时。均未调用 AI；这些仅证明测试方式可执行，020/021 尚未实现。实施后各自执行 typecheck、定向 lint、上述延迟回包和组件处理器断言，再独立复核。

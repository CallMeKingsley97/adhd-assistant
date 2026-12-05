# BUG-020 组件与窗口旧回包防护实施报告

本报告仅覆盖 BUG-020 的组件与窗口辅助层；中央 IPC、各 store、Providers 由并行 core 任务负责。未推进 BUG-021，未修改流程状态、锁或已有问题的交付材料。

## 实现

14 个指定文件接入已有 `useDataGuard()` 或窗口级 `dataGeneration()/assertDataGeneration()`，保护原挂载代际与存活状态：

- `features/ledger/{ledger-view,day-review}.tsx`、`features/time/time-view.tsx`：保留原有 alive/请求控制，进一步拒收旧证据、日回顾、关怀文字、时间快照及错误；时间页延迟重拉与 tick 处理同样校验。
- `features/capture/capture-bar.tsx`：旧提交/草稿/会话启动回包不得触发结果、同意卡、toast、跨窗交接或后续 reset；重试成功会话及 busyRef 原逻辑保留；旧 finally 不清理新代际状态。窗口辅助方法抛出的失效异常由操作处理器结束，避免继续关闭新窗口。
- `features/breakdown/breakdown-panel.tsx`：取消后的 begin/regenerate、应用回包、错误和同意回调受保护；事件写入界面前必须有权威 requestId 并完全匹配；请求回包前仅有界暂存同任务事件（或没有 taskId 的失败事件），获得 requestId 后才核对并重放。未扩展事件协议。普通卸载仍取消本代请求，清库后的旧卸载不再发取消命令。
- `features/{blocker/blocker-flow,next-step/next-step-view,timer/timer-view}.tsx`：旧启动、取回、干预与结束回包不得触发父回调、store 恢复动作、错误/toast 或 finally 清理。
- `features/plan/{plan-view,plan-chat-panel}.tsx`：读取补齐与 replan/保存/启动链逐步校验；聊天入口吞错之后也必须结束旧操作，状态刷新、回复、草稿应用与同意回调均受保护。
- `features/main/main-shell.tsx`：演示启动及跨窗拆解 handoff 的补齐失败、待办 effect 与回调检查原代际。
- `features/settings/consent-flow.tsx`：旧接受/拒绝回包不 applyConsent、不调用旧 onDecided；全局同意回调还必须对应当前 prompt。
- `features/settings/privacy-view.tsx`：旧导出路径/错误不显示；删除成功后由 Providers 的新代际重建与加载负责刷新，旧处理器不再 resetConsents/load。删除是唯一成功回包例外，只允许不含旧业务内容的静态成功 toast；旧失败不显示。
- `lib/windows.ts`：动态导入窗口 API、读取窗口/尺寸和 `windowShow` 后校验原代际，尤其 `moveToMain` 不得在清库后继续隐藏捕获窗；失效校验使用现有不携带业务载荷的 `StaleDataError`；hide/resize 保留原有 best-effort 吞错语义，失效立即结束且不会让 void 调用产生未处理拒绝。

## 验证

- `pnpm typecheck`：最终通过，exit 0。
- 指定 14 文件 `pnpm exec eslint --config src/dev/eslint.config.mjs ...`：通过，0 error / 0 warning。
- `git diff --check -- src/features src/lib/windows.ts`：通过。
- `node /tmp/bug020-guards-check.cjs`：`PASS 34 production handler delayed-result scenarios`。脚本用 TypeScript AST 提取当前源码中的实际处理器，注入延迟 Promise；开始请求后切换 guard，再分别兑现旧成功与旧失败，断言切换之后零 UI setter、toast、父回调、授权写回和窗口交接。覆盖 ledger、time、day review、capture submit/startNow、breakdown apply、blocker start、captured restore、timer finish、plan commitItems、chat open/send/apply、consent decide、privacy export；另验证新代际捕获及授权可用、删除静态成功提示例外，以及 windowShow 之后代际变化时零 hideWindow 调用。

验证未使用真实数据库、Keychain 或 AI。该处理器验证不替代 core/Providers 的完整事件链验收，也不证明已进入后端的旧命令被取消；保证范围为前端拒收旧结果与阻断后续副作用。


## 拆解事件早到回归补充

native `crates/adhd-shell/src/routes/breakdown.rs` 在 `Ok(out)` 前调用 `spawn_enhancement`，`ai_runtime.rs` 内使用 `tokio::spawn`。因此虽然注释描述规则先返回，调度本身不保证增强事件晚于前端 invoke Promise 兑现；此前对空 requestId 直接丢弃事件会漏掉本次有效 AI 结果。

本次追加仅修改 `features/breakdown/breakdown-panel.tsx`：

- pending begin/regenerate 期间，事件只暂存，不写 UI；chunk/done 必须能归属当前 task，failed 协议没有 taskId，留待回包确认 requestId。队列最多保留最近 64 条，chunk 自身为完整快照。
- 回包先设置规则结果，然后只重放 requestId 与本次返回完全相符的事件；重放仍经过代际/存活与用户编辑保护。不存在空 requestId 直接应用任意事件的路径。
- 每次 begin/regenerate/cancel 及卸载共同推进操作序号；取消、失败与卸载清空缓存。两个请求乱序返回时，旧成功与旧失败均不能更改当前请求、清理当前缓存或写 UI。
- `hideWindow/setCaptureHeight` 已保留原有 best-effort catch，失效校验抛出后直接结束，不产生未处理拒绝；本次追加未再修改这两个 helper。

新增验证 `node /tmp/bug020-breakdown-events.cjs`：`PASS 11 production BreakdownPanel early-event / operation scenarios`。脚本编译并执行真实组件，捕获实际 `useAppEvent` 回调，用假 React hook 容器与延迟 IPC 验证：chunk/done 先到而 begin 后兑现仍显示 AI；regenerate 的旧/新 requestId 混入；清库后零重放；两个 begin 成功/失败回包乱序；没有 taskId 的 failed 按 requestId 核对；异任务过滤；队列 64 条上限；用户编辑不被替换；invoke 失败及卸载清缓存。

原 `node /tmp/bug020-guards-check.cjs` 的 34 场景保持通过，合计 45 个场景。追加后 `pnpm typecheck`、该组件定向 ESLint（0 error / 0 warning）与 `git diff --check` 均通过。未触及其他源码、core、流程状态或 BUG-021。

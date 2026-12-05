# BUG-020 CORE 修改与验证

状态：CORE 实现完成；类型检查、限定文件 lint、生产 IPC/store 受控延迟回归均通过。组件回调 guard 由另一工作者负责，本报告不替代组件与原生多窗口验收。

## 修改范围

仅检查/修改以下 CORE 白名单：

- `src/store/data.store.ts`：沿用现有 generation 与 `useDataGuard(): () => boolean`，未改变 API。generation 同步递增，guard 同时检查原世代与组件存活。
- `src/lib/ipc.ts`：保留已落地的命令世代检查，旧成功、旧失败均抛出新的 `StaleDataError`；`privacy_delete_all` 单独豁免，因为清库事件先于删除回包。
- `src/lib/errors.ts`：stale 的 UI 文案为空；错误归一化不保留旧消息/detail/cause。错误码改为检查已知映射成员，避免未知 `E0xx` 产生 undefined 文案键。
- `src/store/session.store.ts`：hydrate/start/pause/resume/extend/finish 的 await 后与 catch 均检查原 generation，先拒绝旧请求再考虑 store 写入；clear 同时清空 error。保留此前启动、切换与 tick 时序的 revision/hydrateSequence/clearSequence 规则。
- `src/store/tasks.store.ts`、`plan.store.ts`、`settings.store.ts`：保留并核对已有 generation 检查与 clear 请求序号失效；任务引用、版本和请求 Map/Set 由 clear 清空。本工作者未重写上述既有逻辑。
- `src/store/ui.store.ts`：空白 toast 不显示；reset 清空 toast、同意提示（含 callback 引用）与危机状态，直接丢弃 callback，不回调旧上下文。
- `src/app/providers.tsx`：全部窗口订阅 settingsChanged。delete_all 同步 advance，重置 UI/settings，重置最新 tick 与水合序号；完整窗口再 clear tasks/session/plan。读取在新世代发起；轻量窗口只读取获授权的 settings。业务子树及弹层以 generation 为 key 重建。计划事件只触发当前日期的权威重读，不直接使用可能迟到的旧载荷。session 水合尾回调同时检查 generation 与序号。

未修改锁文件、后端、组件 guard 文件或历史修复状态。没有 UI 设计变更。

## 验证结果

1. `pnpm typecheck`：退出码 0。
2. `pnpm exec eslint --config src/dev/eslint.config.mjs src/store/data.store.ts src/lib/errors.ts src/lib/ipc.ts src/store/tasks.store.ts src/store/session.store.ts src/store/plan.store.ts src/store/settings.store.ts src/store/ui.store.ts src/app/providers.tsx`：退出码 0，无输出。
3. `/private/tmp/bug-020-core.mjs`：通过 Vite `ssrLoadModule` 直接加载生产 IPC、data、errors、tasks/session/plan/settings/ui 模块，使用 deferred transport 控制旧请求完成时刻，共 **38 个断言通过**：
   - 15 条生产 async 路径分别在清库后返回旧成功与旧失败，共 30 条断言：settings load/patch；plan load/setEnergy/setItems/replan；session hydrate/start/pause/resume/extend/finish；tasks refresh/ensureByIds；原始 capture IPC。
   - 所有旧路径均拒绝为 `StaleDataError`，不带 cause，errorMessage 为空，归一化错误不带测试旧标题；两种分支各验证 4 个 store 清库快照保持不变（2 条）。
   - UI reset 不触发旧 callback 且清空弹层（1）；空白 toast 不显示（1）；未知 E099 安全归一化（1）。
   - 使用公开 `createMockTransport()` 验证 delete_all 事件发生在命令 promise resolve 前，事件推进世代后删除命令仍成功（1）。
   - 新世代 settings/tasks/session/plan 读取为空库正常（1）；重新授予同意、捕获新任务并 refresh 可见新任务（1）。

脚本首次在沙箱内触发 Vite 内部 WebSocket `listen EPERM`；按权限流程在批准环境重跑，38 条全部通过并退出码 0，无该错误。

## 边界与剩余验收

- generation 作废的是前端旧回包、镜像和回调。已经进入真实后端的命令，前端没有能力通过重建组件或取消 await 撤回；本变更未声称取消后端操作。真实删除与并发写入的事务顺序仍由后端保证。
- 本次 CORE 自动回归执行了真实生产模块与公开 mock 事件顺序；未在此工作者中挂载 Providers 做 DOM 或原生 Tauri 多窗口操作。Providers 的全窗口订阅、同步 clear、key 重建及 capability 边界经源码核对；组件工作者和总集成验收应补齐可见 UI 路径。
- 未改变 BUG-017/018/019 的会话 revision、单调 elapsed 合并、任务分页、引用保留规则；本次 generation 校验置于原有时序规则之前。

## Modern Web Guidance

核对了 `js` 的异步协调和错误 cause 处理。当前 IPC 不提供 AbortSignal，因此沿用世代作废结果；stale 不串联旧 cause，符合指引 “DO NOT expose raw internal `cause` chains directly to untrusted client responses”。未引入新依赖或不相关 Web API。

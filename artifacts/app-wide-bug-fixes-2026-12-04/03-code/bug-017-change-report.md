---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 修复开发
date: 2026-12-04
run_mode: manual
---

# BUG-017 变更报告

## 范围与行为

仅修改本项五个白名单文件：`src/store/tasks.store.ts`、`src/app/providers.tsx`、`src/features/main/main-shell.tsx`、`src/features/plan/plan-view.tsx`、`src/lib/mock-transport.ts`。保留既有 BUG-009/016 等变更，未修改工作流状态或其他源码。

- 任务镜像按 captured/ready/scheduled/active 分别查询，每页 200 条，以空页或不足一页结束。游标使用 `new Date(createdAt).toISOString() + '|' + id`，对应 Rust 毫秒 UTC 存储格式。结果按 createdAt 降序、ID 降序去重排序，终态任务不占未完成镜像查询窗口。
- 全部分页成功后才替换镜像。任意页失败保留旧集合、记录 error 并抛错；请求序号阻止较旧刷新覆盖较新刷新，逐任务版本阻止迟到请求覆盖 upsert/删除或较新补齐结果。成功刷新也更新版本，防较早 taskGet 覆盖新快照。
- `ensureByIds` 补齐缺失引用，按 ID 的请求序号与版本检查拒收旧补齐结果，失败不发布半份引用集合。引用在后续刷新中保留；若未出现在开放任务分页内，会重新 taskGet，E002 清理已删除引用，其他错误保留旧集合并报错。`remove` 清理引用并推进版本，阻止在途补拉恢复已删除项。
- Providers 对计划与当前会话引用调用 ensure；主窗交接按明确 taskId 调用 ensure，旧任务也能打开完整标题与步骤。过期交接不打开旧任务；主窗切换 tab 时清除待交接 ID。PlanView 的 BUG-016 局部补拉接入同一 store ensure，保持原有失败禁保存语义。
- 所有事件刷新/补齐调用闭合错误处理：bootstrap 采用 Promise.allSettled，其余入口 catch 并提示，store error 保留，避免未处理 Promise rejection。
- mock task_list 复刻 status、UTC 日期窗口、createdAt/ID 双降序、游标与 200 上限。游标错误 E001 与 Rust `split_once('|')` 的非空两段验证一致，未额外添加真实契约不存在的时间格式限制。

## 实际验证

- `pnpm typecheck`、五文件定向 ESLint、`git diff --check`：通过。
- `node /private/tmp/bug017-tasks-check.cjs`：16 个场景通过。执行生产 Zustand store 与公开 mock transport 命令，覆盖四状态各 405 条、450 条更晚终态、同时间戳跨三页、毫秒游标、稳定排序去重、失败页不替换部分集合、旧刷新/旧ensure/upsert/remove竞态、已删除引用清理、补齐部分失败不发布、插入排序，以及公开 mock 创建 405 条同时间戳任务后的 cursor/date/E001/200cap。
- `node /private/tmp/bug017-entry-handlers.cjs`：6 个场景通过。执行生产 Providers/MainShell TSX 处理器与生产 Zustand store，覆盖 bootstrap 计划/会话引用、事件刷新失败处理、planChanged 引用、镜像外 taskId 交接的完整步骤、被新交接替代的旧响应与失败提示。
- BUG-016 处理器回归：15 个场景通过，已将测试 stub 对接 ensureByIds。
- BUG-009 公开 mock 回归：通过，覆盖三秒取消、任务状态恢复、幂等、tick 排序与实际墙钟。

## 边界

没有操作真实应用/数据库，没有新增依赖或框架。分页不是数据库快照事务；期间有任务状态变化时由任务事件刷新与版本保护收敛。清空数据的全局 generation 与跨日计划 generation 按原设计留给 BUG-020/021，本项只处理任务刷新与逐 ID 在途覆盖。

## Modern Web Guidance

沿用主线程已检索的 `js` 指南。实现采用现有 Promise 和 React effect 生命周期；回归脚本的外部控制门使用 `Promise.withResolvers()`（“DO use `const { promise, resolve, reject } = Promise.withResolvers()`”），生产路径未强行新增 Web API 或取消机制。

## 独立复核回流：在途首次补齐与空快照

复核发现 P1：空镜像内首次 `ensureByIds(A)` 尚未登记引用时，新刷新可能读取空集合，迟到的旧 taskGet 再把已删除 A 恢复为 Ready。

本次仅回修 `tasks.store.ts`：补齐请求发起时登记引用并推进该 ID 版本，刷新因此会重核在途引用；成功刷新核实 E002 后移除引用并推进版本，挡住旧响应。补齐发布沿用请求开始时的版本，不以完成时间抢占后启动的刷新；合法新请求和 upsert/remove 仍按其开始版本保留。删除版本只在全部读取成功后提交，避免失败刷新发布部分失效状态。

`bug017-tasks-check.cjs` 现为 21 场景通过，新增确定性覆盖：pending ensure → 空刷新核实 E002 → 旧 Ready 返回不能复活；刷新核实 Done/Archived 后旧 Ready 不能覆盖；旧 ensure 在刷新重核完成前返回仍由新终态覆盖；刷新期间新合法引用不会丢失。最窄单文件 ESLint、typecheck 与 diff 检查通过。未修改其他源文件、mock、状态或阶段产物。

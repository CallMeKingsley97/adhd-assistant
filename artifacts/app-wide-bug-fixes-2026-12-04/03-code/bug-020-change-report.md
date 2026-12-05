---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 主编排线程
date: 2026-12-05
run_mode: manual
---

# BUG-020 变更汇总

世代/IPC/store核心与组件回调防护均已完成，文件所有权互斥并已合并。详见 [核心变更](bug-020-core-change-report.md) 与 [组件防护](bug-020-guards-change-report.md)。

核心使所有旧回包成功/失败失效，删除本身豁免，清空UI和full-window业务镜像，业务子树按世代重建。组件阻止旧toast、父回调与窗口交接，native AI事件早于invoke回包时有界缓冲并按权威ID重放，避免新功能回归。

实际验证：生产模块38断言、组件延迟34场景、拆解早到事件11场景全部通过；typecheck和对应定向ESLint、git diff --check通过。只在本项白名单新增/修改前端源，PrivacyView两处必要防护已主线程授权；保留001–019修改。未改锁文件、未访问真实DB/Keychain/AI。真实DOM/多窗口未执行，本项不取消已经进入服务器的写命令。

原实现线程长时间无新产物后中断，改由两条互斥实现流完成同一bug；没有并行修改后续bug。交独立复核，不把本文件当修复通过结论。

## 兼容性复核回流

复核发现 `Object.hasOwn` 在 Safari 15.0–15.3 不可用（构建目标 safari15）；主线程已改为 `Object.prototype.hasOwnProperty.call`，保留自有错误码检查且不依赖新 API。修正后 `pnpm typecheck`、单文件 ESLint 与 diff 检查通过，交独立复核最窄兼容场景；未扩大其他业务。

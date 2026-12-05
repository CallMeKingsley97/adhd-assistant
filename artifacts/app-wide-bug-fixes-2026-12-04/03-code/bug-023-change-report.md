---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-05
run_mode: manual
---

# BUG-023 设置同步与 dialog 许可分离

本项生产改动仅在 `src/store/settings.store.ts`：修复较旧 `settings_set` 回包覆盖新事件读取的问题。`Providers` 的全窗设置订阅、业务权限与弹层权限已由 BUG-020 落地，本项直接验证并保留，没有重复修改。

## 现有能力核验

- `settingsChanged` 在 main/settings/capture/bar（以及 preview）均启用；外观 effect 读取本窗 settings，设置主题、高对比、动效令牌和 `--scale`，同时更新 MotionConfig。
- `delete_all` 在各窗同步 advance、reset UI、clear settings；tasks/session/plan 的 clear 和重载仍只在 `fullWindow` 执行。capture/bar/settings 的 Providers 没有因此获得任务或计划 IPC。
- consentRequired/crisisTriggered 的广播仅在 `dialogWindow`（main/settings/preview）启用。capture 保留既有 ConsentDialog，供 capture 自己的 E010 重试流程使用；本项没有开放轻量窗的全局弹层广播。
- `load()` 原有请求序号同时保护旧成功与旧失败；原有 dataGeneration 校验保护清库边界。

## 修复逻辑与时序

后端 `routes/settings.rs::set` 先发布设置，再广播 settingsChanged，最后才返回快照；平台异步动作与多个命令可使回包顺序不同于提交顺序。原实现每个 patch 回包都无条件推进 readSequence 并 set，因而旧回包能压过事件刚加载的新外观。

修复后 patch 在调用前记录当前 readSequence：回包时若序号未变，推进序号并落镜像，同时作废已有旧读取；若期间有事件读取或其他 patch 回包推进序号，则重新调用现有 `load()`，读取后端此刻的权威事实。这不是按 patch 发起顺序丢弃旧回包：较早发起的命令若实际最后提交，权威重读仍会保留它。所有重读继续经过原有单调读取准入与世代检查。

`patch()` 仍返回本命令原有 AppSettings 契约。全项目唯一实际调用者 `settings-view.tsx::save` 只 await 成功并返回 boolean，不消费返回快照；外观与局部热键字段均由 store 镜像驱动，不会把这个返回值重新写回 UI。重读被更新读取取代时，后者负责最终镜像。

## Acceptance 验证结果

| Acceptance 项 | 结果 | 证据 |
|---|---|---|
| 四窗主题、字号、高对比、动效同步，隐藏 capture/bar 继续接收 | PASS（生产函数受控执行） | 四个隔离 VM/store；实际 Providers bootstrap、事件回调与 appearance effect，reduce/full 两态与 MotionConfig 一致 |
| 清空同步默认外观 | PASS（生产函数受控执行） | 同步 clear 后为 null；后续权威 load 得到 auto/light、1、normal、auto/user |
| 轻量窗无未授权业务读取、无新增 consent/crisis 广播弹层 | PASS | 实际 Providers 调用记录与 capability 核对；仅主窗执行 tasks/session/plan 逻辑，capture/bar 广播 handler 未注册 |
| 快速连续修改最终一致 | PASS | 两种提交顺序 × 两种回包顺序 × 有/无事件，共 8 组合；另有十连改四窗收敛与较早发起却最后提交的用例 |
| 旧 settingsGet 成功/失败不能覆盖新 patch 或新读取 | PASS | 延迟旧成功和旧失败，镜像与 error 保持新结果 |
| 清库后旧 patch 与竞争重读不能跨世代 | PASS | 旧 patch 成功/失败不发起新世代读取；已发起的竞争重读成功/失败均抛 StaleDataError，不带旧 cause、不恢复设置 |

验证脚本直接加载生产 settings/IPC/data 模块，提取完整生产 Providers 函数运行；仅 React hooks 调度、documentElement、业务镜像依赖和传输后端使用测试替身。它没有复制设置更新逻辑。共 **28 个场景通过**。这是无真实 DOM 的函数与模块验证，未运行原生 Tauri WebView 或真实 GUI，未冒称完成可见原生四窗验收。

## 自检与证据

- `node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-023-validation.cjs`：28 场景通过，退出码 0；见 `bug-023-validation.log`。
- 相同脚本 `--baseline /private/tmp/bug-023-before/settings.store.ts`：旧生产实现按预期失败，退出码 1；提交 01 / 回包 10 / 有事件时，旧 dark/1.2 覆盖新 light/0.8。见 `bug-023-negative-control.log`。
- `pnpm typecheck`：通过，退出码 0。
- `pnpm exec eslint --config src/dev/eslint.config.mjs src/app/providers.tsx src/store/settings.store.ts`：通过，退出码 0。
- `git diff --check -- src/app/providers.tsx src/store/settings.store.ts` 与本项独立补丁 reverse-check：通过。见 `bug-023-checks.log`。
- `bug-023-source-diff.patch` 以本项接手时文件为基线，只含本次 settings store 修复；Providers 与接手时逐字节一致。没有覆盖既有 BUG-001～022 改动。

本项没有 HTTP/IPC 契约变更、依赖变更、真实 DB/AI 调用、系统时间或 GUI 设置变更，没有提交。未写 workflow-state、review 或 04-e2e；由主线程继续调度 CODE-REVIEW。角色引用的 `.codex/runtime/runtime-adapter.md` 在仓库中不存在，其余本阶段 global/developer、状态规范与默认配置已核对，未据此扩大权限。

## Modern Web Guidance

我检索了多窗异步设置读取与乱序写入主题，返回项无直接适用的并发指引，因此本项沿用既有 Promise、请求序号与世代校验，没有引入 Safari 15 不支持的新 Web API。

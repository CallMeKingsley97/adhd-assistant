---
task_id: APP-WIDE-BUG-REVIEW-2026-12-04
stage: TASK-02
author: 架构师
date: 2026-12-04
run_mode: manual
---

# 全应用只读审查执行计划

本计划是 CODE-REVIEW 调查拆分，不进入 TASK-03 实现。下列 `files_whitelist` 仅表示**审查文档写入边界**，不授权修改任何应用源码、配置、依赖或测试。所有源码均只读。三项任务无调查前置依赖，可由主线程并行派发；跨层对照可只读引用其他流代码。统一状态由主线程维护，各调查流不得并发写 `workflow-state.json`。

```yaml
task_slug: app-wide-bug-review-2026-12-04
mode: review-only
source_commit: 6e033bddd253d1d33701a6e4d2003507d6f21491
parallel_tasks:
  - id: PT-01
    title: 前端用户流程、客户端状态与多窗口订阅审查
    role: code-reviewer
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/frontend-review.md
    read_only_primary_scope:
      - src/**
      - index.html
      - capture.html
      - bar.html
      - settings.html
      - preview.html
      - package.json
      - pnpm-lock.yaml
      - tsconfig.json
      - vite.config.ts
      - tailwind.config.ts
    pseudocode: |
      1. 建立四个窗口入口、features、stores、IPC/event/transport 的文件覆盖表。
      2. 追踪捕获、拆解、下一步、计划、计时、结束/暂存、时间统计和回顾的正常用户动作。
      3. 检查异步返回、重复操作、组件卸载、错误处理、窗口隐藏/重开、订阅清理与状态刷新。
      4. 只读对照后端命令、payload、事件、capability 与测试，核实前端疑点是否真实可达。
      5. 将源码确认缺陷、待验证线索和已排除线索分别记录，并引用准确行号和关联调用位置。
      6. 只写本任务 frontend-review.md；不运行测试，不写任何源码，不修改状态文件。
    acceptance:
      - frontend-review.md 存在且非空，包含 frontmatter、模块覆盖矩阵与未检查边界。
      - 主责覆盖所有 src 路径以及列出的前端根配置；未读文件明确列出，不能声称逐行覆盖。
      - 每个确认缺陷包含位置、触发前提、预期/实际、根因、影响、验证状态及修复方向。
      - 待验证线索不混入确认缺陷计数；跨层线索标明对应文件和后续复核问题。
      - 无应用源码、配置、依赖或测试改动，无真实服务调用或用户数据访问。
  - id: PT-02
    title: 领域模型、持久化与核心业务状态机审查
    role: code-reviewer
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/domain-storage-review.md
    read_only_primary_scope:
      - crates/adhd-domain/**
      - crates/adhd-store/**
      - crates/adhd-shell/Cargo.toml
      - crates/adhd-shell/src/lib.rs
      - crates/adhd-shell/src/app_context.rs
      - crates/adhd-shell/src/clock.rs
      - crates/adhd-shell/src/crash.rs
      - crates/adhd-shell/src/events.rs
      - crates/adhd-shell/src/platform.rs
      - crates/adhd-shell/src/scheduler.rs
      - crates/adhd-shell/src/test_support.rs
      - crates/adhd-shell/src/routes/mod.rs
      - crates/adhd-shell/src/routes/capture.rs
      - crates/adhd-shell/src/routes/task.rs
      - crates/adhd-shell/src/routes/plan.rs
      - crates/adhd-shell/src/routes/session.rs
      - crates/adhd-shell/src/routes/time.rs
      - crates/adhd-shell/src/routes/blocker.rs
      - crates/adhd-shell/src/routes/review.rs
      - crates/adhd-shell/src/routes/export.rs
      - crates/adhd-shell/src/routes/settings.rs
      - crates/adhd-shell/src/routes/system.rs
    pseudocode: |
      1. 建立领域状态转换、数据库 schema/迁移、repo 与业务 routes 的主责文件清单。
      2. 沿任务/步骤/计划/会话/证据生命周期检查不变量、事务、错误分支及部分失败。
      3. 核实单会话约束、暂停/恢复/延长/结束、崩溃恢复、调度、日期时区和时间统计边界。
      4. 对照 actor 读写语义、外键/级联、缓存与密钥生命周期，以及现有单测是否已约束疑点。
      5. 对跨层事件、导出与删除、设置平台动作的线索，只读核实其他流边界并提供关联位置。
      6. 只写 domain-storage-review.md，严格区分源码确认与待验证；不运行测试，不写业务代码。
    acceptance:
      - domain-storage-review.md 存在且非空，包含 frontmatter、主责文件覆盖及遗漏说明。
      - 明确审查了状态、事务、持久化、恢复、日期/时间和部分失败；无发现也说明证据边界。
      - 候选缺陷已核查调用方、现有测试及补偿分支，不能只凭单一函数片段断言。
      - 每个确认缺陷具备稳定位置、正常触发条件、预期/实际、根因、影响和验证状态。
      - 无源码、迁移、配置、依赖或测试改动；不访问真实数据库、钥匙串或系统状态。
  - id: PT-03
    title: AI/隐私语义、IPC 权限与桌面平台集成审查
    role: code-reviewer
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/app-wide-bug-review-2026-12-04/03-code/ai-desktop-review.md
    read_only_primary_scope:
      - crates/adhd-intelligence/**
      - crates/adhd-shell/src/ai_runtime.rs
      - crates/adhd-shell/src/llm_bootstrap.rs
      - crates/adhd-shell/src/consent_gate.rs
      - crates/adhd-shell/src/routes/breakdown.rs
      - crates/adhd-shell/src/routes/plan_chat.rs
      - crates/adhd-shell/src/routes/privacy.rs
      - crates/adhd-shell/src/routes/llm.rs
      - src-tauri/**
      - Cargo.toml
      - Cargo.lock
      - rust-toolchain.toml
      - .github/workflows/release.yml
    pseudocode: |
      1. 建立 AI 规则/provider/预算/缓存/校验、shell AI/隐私、Tauri 与工程配置覆盖清单。
      2. 检查 AI 开关/同意/撤回、配置切换、取消、异步返回、响应校验和失败降级的语义闭合。
      3. 核实清除数据后运行时、会话、缓存、密钥等状态是否按声明同步；只读对照存储和前端。
      4. 核对四窗命令注册、手写契约、capabilities/permissions、事件桥、托盘、快捷键和关闭生命周期。
      5. 阅读平台条件分支、Tauri/发布配置；对依赖真实平台的结论明确标记未实测。
      6. 只写 ai-desktop-review.md，给防御性根因和修复方向，不给攻击步骤，不调用真实 AI/用户数据。
    acceptance:
      - ai-desktop-review.md 存在且非空，包含 frontmatter、模块覆盖与平台/真实服务限制。
      - 已核查 AI/隐私、Tauri/IPC/窗口、根 Rust 配置和发布配置的主责文件集合。
      - 安全与隐私发现仅包含防御性证据和修复方向，无利用工具或可滥用复现细节。
      - 每项确认缺陷有文件行号、可达调用链、触发条件、预期/实际、影响和验证状态。
      - 无源码/配置/测试改动，无真实服务、用户数据、钥匙串或系统修改。
```

## 合并复核协议

三个 PT 结束后，由主线程派发独立复核任务，输入三份报告、关键源码位置与现有测试证据。复核需重读候选调用链，不直接信任报告结论：确认实际用户路径、精确行号、关键条件、补偿分支与产品预期；同根因合并，证据不足降为待验证；不得为了数量收录推测。正式报告目标是 `03-code/bug-review-report.md`。三条调查流的原始编号只作溯源，正式编号由合并者统一分配。

不要求某个 PT 必须找出 bug。不得将源文件统计当作逐行阅读数量；各 PT 必须区分“逐段阅读”“调用链/配置核对”和“未检查”。未覆盖文件由主线程补派或在最终报告标明，不得用“全应用”标题隐去缺口。

## 独立验证协议（TASK-04）

验证发生在静态调查后，不属于上面三个并行 PT。测试角色先只读检查现有 runner、fixture、数据路径及副作用，再选择可安全执行的已有检查：前端 typecheck/lint/build，Rust workspace test/check（使用 `--locked` 防止 lockfile 更新），以及确认隔离的已有专项脚本。优先以本地现有依赖缓存运行；不得新增测试、依赖或修改脚本，不使用真实用户环境。

日志和可配置的生成产物放到本任务 `04-e2e/` 或本任务缓存目录。对于输出不可隔离、会访问真实云端/数据/钥匙串、依赖其他平台或缺少依赖的项目，标明 blocked/not-run 及原因。不得冒称静态检查为集成/E2E 通过。确需受限命令时遵从运行环境权限规则；不要以切换工具绕过审批。

报告路径：`04-e2e/review-validation-report.md`。每项记录实际命令、退出码/结果、日志位置、覆盖类型、是否支持某条 bug 以及未验证边界。验证发现新线索须回到合并者源码复核；现有整体测试通过不自动排除业务 bug。

## 计划自检

- 三项 PT 不存在前置依赖，数量为 3，低于配置上限 6，符合主线程之外最多 3 个并发 agent 的运行上限。
- 三个主责源码集合互不重叠；跨流只读引用允许且不构成报告所有权冲突。shell 文件已按 AI/隐私与非 AI 业务显式拆分。
- 三个文档写入白名单使用绝对路径，互不重叠，全部位于本次 `03-code/`；不包含任何业务源码路径或后续阶段正式产物。
- 每项过程描述不少于 5 行，均有可验证的证据与只读验收标准。
- 没有 API 新增/修改或其他实现，因此不安排 API 文档生成或代码变更任务。
- `workflow-state.json`、最终正式 bug 文档、TASK-04/05 和 workflow summary 均不由三个并行调查流写入；交由后续主线程派发对应角色维护。

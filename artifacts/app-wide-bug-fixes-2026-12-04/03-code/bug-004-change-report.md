---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
---

# BUG-004 实现报告

## 变更与方案映射

实现 TASK-02 方案 A：`AppContext` 克隆共享 `AiAuthorization` 原子 epoch；增强和规划运行时请求携带 epoch。真实 `SettingsAiFactory` 构造的 `ProviderRuntime` 注入同一共享状态。后台增强在云门附近取票据、执行前和结果返回后复核；规划对话在云门前取票据，调用和返回后复核。运行时在获得预算许可、退避之后及 provider 返回后复核授权，实际调用还经同一准入门内的逐次同步 poll 复核；失效返回 E010，后台发布规则 fallback，不发布成功结果。

云端开关 true→false、CloudLlm 撤回以及成功清空同意表会递增 epoch。清库失效放在删除事务成功之后、VACUUM 之前，使压缩失败也不能继续使用已删授权。保留 BUG-003 清 slot 行为，不调用 `rebuild_ai()`。

增强请求取得预算许可后若票据失效，调用 guard.refund，不写 UsageSink；首发前再次检查，尚未发送时失效同样退款，已发后失效只释放并发位，不退回已消耗调用。UsageSink 从许可刚获得移至真正首次 provider poll 后，在准入锁外只记一次；计划对话仍不使用捕获日配额。删除数据不再清零旧 runtime 额度，以免旧排队请求退款时造成计数下溢；重新配置会从已清空的 ai_usage 读取新额度。

## 本项变更文件

- `crates/adhd-shell/src/app_context.rs`
- `crates/adhd-shell/src/ai_runtime.rs`
- `crates/adhd-shell/src/llm_bootstrap.rs`
- `crates/adhd-shell/src/routes/breakdown.rs`
- `crates/adhd-shell/src/routes/capture.rs`
- `crates/adhd-shell/src/routes/plan_chat.rs`
- `crates/adhd-shell/src/routes/settings.rs`
- `crates/adhd-shell/src/routes/privacy.rs`

全部位于 BUG-004 execution-plan 白名单。累计差异另包含已经完成的 BUG-001 `crypto.rs` 和 BUG-002 `crisis.rs`，没有改动其他源码、配置、依赖或 Cargo.lock。HTTP/IPC 外部请求响应未改变，不生成 API 文档。

## Acceptance 验证结果

| 验收 | 结果 | 证据 |
| --- | --- | --- |
| 拆解与聊天的排队/退避请求失效后不进入 provider | PASS | 新增两类 permit 等待测试与两类 backoff 测试；provider 调用计数保持0或首次1次 |
| 真实工厂、增强与规划传递并检查共享 epoch | PASS | bootstrap注入、spawn云门前后与plan_chat云门前票据；全目标编译通过 |
| 清库、撤回同意、关闭开关使已有请求失效 | PASS | settings失效断言、privacy清库后epoch增大且重新同意不恢复runtime；完整shell测试通过 |
| 未发送退款且不写usage；已发不退款；失效结果不发布 | PASS | permit退款/UsageSink计数0，backoff后已发配额保留，held provider/runtime结果失效测试 |
| 变更仅白名单，无HTTP/IPC结构变更 | PASS | git diff --name-only只含白名单8项及已完成2项；git diff --check通过 |
| 测试使用隔离替身 | PASS | Counting/Scripted/Held provider与内存fixture，新增测试不使用真实服务、用户数据、Keychain |

## 首轮复核打回与修正

首轮 CODE-REVIEW 为 FAILED（CR-004-01 P0）：独立原子比较之后到实际首次provider poll前仍可发生撤回，UsageSink同步记录扩大了间隙。此轮在 `AiAuthorization` 加入同一准入mutex，由invalidate和 `poll_authorized` 逐次poll共用；pin provider future，持门复核epoch并实际poll，释放门再await后续唤醒。首次poll前撤回→不准入、退款、无usage；合法首次poll→标记在途，锁外record一次，后续撤回不退款但阻止旧票据继续poll/retry。

同步UsageSink不在准入锁中，避免数据库长等待锁住撤回；该顺序已获主线程确认并更新设计修正说明。新增三个回归分别验证future创建后撤回、provider后续poll被禁止、阻塞usage期间撤回仍可完成无死锁。全部替身、无真实请求。

## 实际验证

- `cargo check -p adhd-shell --all-targets --locked --offline`：通过，退出码0。
- 首轮 `cargo test -p adhd-shell ai_runtime --locked --offline`：18 passed；CR-004-01修正后重新执行：**21 passed，0 failed，167 filtered**。
- 首轮 `cargo test -p adhd-shell --locked --offline`：185 passed，0 failed；doc tests 0 failed。修正后的全crate重跑由主线程进行，本报告不据此伪造新的全量结果。
- `git diff --check`：通过。
- `cargo fmt --package adhd-shell -- --check`：发现既有及本项格式差异，未修改文件；未执行包级格式化，以免将非白名单文件的格式差异混入本次修改。此项不能报告通过。

## 边界与待独立复核

CR-004-01的检查/首次poll TOCTOU已通过同步准入门修正，并通过三条新增隔离回归。准入边界是真正第一次provider poll；同锁使完成撤回后的旧票据不能开始/继续provider poll。已合法准入的底层HTTP可能已交给运行时，无法声称追回；返回结果仍做失效复核。不新增CancellationToken或依赖，不改provider公共接口。该轮仍须独立复核确认，不因本阶段测试通过直接标记BUG-004已完成。

未运行完整workspace、前端或真实桌面E2E，未访问真实AI、用户数据和Keychain。BUG-003历史实现报告已保存为 `bug-003-change-report.md`；BUG-002历史change-report在当前产物中未发现，不根据回忆伪造补写。新报告另存为 `bug-004-change-report.md`，并同步当前阶段 `change-report.md`。

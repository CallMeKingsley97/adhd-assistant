---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-02
author: 架构师
date: 2026-12-04
run_mode: manual
---

# BUG-004 修复设计：撤回云端授权后失效排队请求

## 目标与边界

本阶段只处理 BUG-004/AI-003。用户撤回 CloudLlm 同意或关闭 `cloud_llm_enabled` 后，尚未真正发出的拆解增强和计划对话请求必须失效：不能在等待并发额度、重试退避或下一次 provider 调用时继续发送。已经发出的 HTTP 请求无法追回；若撤回发生在网络调用进行中，本修复只保证其结果不再被当作当前授权的有效结果使用，是否能中断底层 HTTP 由 provider 实现决定。

BUG-003 的 `delete_all` 清空 AI slot 时也应使已有授权代际失效；BUG-003 已完成的清槽逻辑不应被回滚。本阶段不重新设计 provider、预算算法或 UI 文案，不处理 mock-only 问题。

## 当前调用链与根因

`breakdown::begin/regenerate`、`capture::submit` 和 `plan_chat::send` 只在启动时通过同意门；`spawn_enhancement`、`ProviderRuntime::enhance` 和 `ProviderRuntime::plan_chat` 随后克隆 runtime，在 `Budget::acquire` 排队或重试 `backoff` 后直接调用 provider。`settings::set_consent(false)` 会关闭开关，设置补丁也能把开关置为 false，但当前没有共享的授权版本或取消信号来让旧任务失效。仅 `AiSlot::set(None)` 只能阻止新任务拿到 runtime，不能阻止已经持有旧 `Arc` 的任务。

## 方案比较

### 方案 A：授权代际票据 + 发送前复核（推荐）

在 `AppContext` 中增加线程安全的 `AiAuthorization`（共享 `Arc<AtomicU64>`），提供读取当前代际和递增失效代际的方法。每个新后台增强/规划请求携带创建时的 epoch；`ProviderRuntime` 持有同一个授权状态，在取得 budget permit 后、每次重试退避后、每次调用 provider 前以及调用返回后比较 epoch。失效时返回 E010，不记录新的成功结果；后台增强沿已有 fallback 事件结束，计划对话向调用方返回授权错误。

撤回 CloudLlm、关闭云开关和 BUG-003 清库都递增代际。`spawn_enhancement` 在派生任务前重新核对云门并记录 epoch，覆盖“路由门通过后立即撤回”的竞态。计划对话在云门前记录 epoch，避免在门检查期间发生撤回后拿到新 epoch 的竞态。

优点是改动集中、无需让 `AiRuntime` trait 依赖数据库或 UI，队列和重试都可复用同一检查；已发网络调用的边界清楚。缺点是不能强制取消已经进入 provider 的 HTTP future，必须由调用返回后的 epoch 检查丢弃结果。

### 方案 B：CancellationToken 取消队列和重试

每个授权代际创建 `CancellationToken`，撤回时取消 token；预算等待、退避和 provider future 使用 `select!`。它能更快结束等待和可取消的 provider，但会把 Tokio cancellation 类型传入 `AiRuntime`、provider 和测试替身，增加生命周期、drop 和错误映射复杂度；不可取消的 HTTP 请求仍需结果代际检查。

### 方案 C：只清空 AI slot

撤回或删除时调用 `set_ai(None)`/`rebuild_ai()`。这只影响之后通过 `ctx.ai_now()` 获取 runtime 的任务，不能影响已克隆旧 runtime 的队列与重试，请求仍可能发送，不能修复本 bug。

取舍：采用方案 A；若未来 provider 支持统一取消，可在不改变 epoch 契约的前提下追加 token。

## 详细设计

### 1. AppContext 授权状态

新增轻量 `AiAuthorization`（或等价私有包装）并由 `AppContext::new` 初始化；`AppContext` 克隆共享同一原子值。提供：

- `current_epoch() -> u64`：创建请求时读取。
- `invalidate_ai_requests() -> u64`：撤回/关闭/清库时 `fetch_add(1, AcqRel)`。
- `is_current(epoch) -> bool`：发送前后比较。

`ProviderRuntime` 通过构造器注入该共享状态；旧测试的 `ProviderRuntime::new(provider)` 可使用一个始终有效的默认状态，真实 `SettingsAiFactory::build_enhance_runtime` 必须注入 `ctx` 的状态。这样 `AiRuntime` trait 不需要访问数据库或设置缓存。

### 2. 请求票据与增强路径

为 `EnhanceRequest` 和 `PlanChatRunRequest` 增加 `authorization_epoch` 字段。`spawn_enhancement` 在确认 `enhancement_allowed` 后读取 epoch，并把票据带入后台任务；任务在 runtime 调用前再次检查，失效时不启动 provider。`ProviderRuntime::enhance` 在以下位置检查：取得 budget permit 后、每次 retry/backoff 后、`provider.complete` 前和返回后。失效返回 E010，归还未发送请求的预算/并发守卫，不写 UsageSink，不发布成功 chunk/done。

### 3. 规划对话路径

`plan_chat::send` 在云端门检查前读取 epoch；构造 `PlanChatRunRequest` 时携带该 epoch。`ProviderRuntime::plan_chat` 在取得 chat permit、每次重试退避后、`complete_chat` 前和返回后复核。撤回后等待中的对话返回 E010；已经发出的结果在返回后被丢弃。现有候选、脱敏、校验和轮次写入逻辑不变。

### 4. 触发失效

- `routes::settings::set_consent` 在 CloudLlm 从 granted 变为 false 时调用 `ctx.invalidate_ai_requests()`；关闭 `cloud_llm_enabled` 的设置补丁也在成功落库后递增。避免重复递增可由调用方只在实际从 true→false 时触发。
- `routes::privacy::delete_all` 在 BUG-003 已有的 `ctx.set_ai(None)` 附近调用失效方法；清库成功后新任务和旧任务都不能继续使用已撤回授权。
- 单项 LLM 配置切换/删除不是本 bug 的授权撤回，但若重建 runtime 时采用新 provider，可在后续设计中复用代际；本阶段不改变其现有行为。

### 5. 错误与事件

使用现有 `ErrorCode::E010`/`error.consent_required` 语义，不新增 API 或 IPC。后台增强将 E010 作为失败回退事件；计划对话保留 E010 返回，前端按现有 consent 流程处理。不得记录 prompt、Key 或用户文本。预算 guard 在未发送即失效时必须释放并退回已预占额度；已发送后返回结果被丢弃但不回退已经消耗的调用额度。

## 测试设计

- 使用进程内 Fake/Recording provider，不调用网络；在测试中让第一个请求占用 permit，第二个请求排队，调用 `invalidate_ai_requests()` 后断言第二个请求没有进入 provider。
- 让第一次 provider 调用返回可重试错误，在退避期间失效 epoch，断言重试次数不增加。
- 对 `plan_chat` 使用 chat budget 的同样队列/重试场景。
- 验证撤回设置和 `delete_all` 都会递增 epoch；已发送调用返回后不发布成功结果。
- 保留既有 AI budget、同意门、隐私清库和 provider 合同测试；所有测试使用 fake runtime、内存 DB 和固定输入。

## 验收标准

1. CloudLlm 撤回或 `cloud_llm_enabled=false` 后，排队请求、退避中的重试和下一次 provider 调用均被阻止。
2. 拆解增强与计划对话都在 permit 后、重试后、发送前复核同一授权 epoch。
3. 已发请求不声称可追回；返回后的失效结果不会发布或写入计划轮次。
4. BUG-003 清库同时使旧请求失效；旧 `Arc` 不再能通过 ProviderRuntime 的发送检查。
5. 预算在“未发送即失效”时正确释放；已发送调用不虚假退回用量。
6. 现有规则模式、AI 同意门、预算、脱敏和 provider 测试保持通过；不新增 HTTP API/IPC 契约。
7. 只修改本阶段白名单文件，不访问真实服务、用户数据、Keychain 或系统设置。


## CODE-REVIEW CR-004-01 修正（2026-12-04）

首轮原子 epoch 比较不能把授权检查和真正首次轮询 provider 合成同步准入。按独立复核打回，本轮在 `AiAuthorization` 新增克隆共享的短 `Mutex<()>`；`invalidate()` 使用同一门递增代际。`poll_authorized` 用 `pin!` / `poll_fn` 包装 provider future，每次同步 poll 都在同一锁内检查票据并实际调用 provider 的 poll；锁在一次同步 poll 返回后释放，不跨 `.await`。future 仅被创建、尚未第一次 poll 时不算准入。

用量顺序修正：首次 provider poll 在锁内完成后才标为已准入调用，随后锁外记录 UsageSink 一次。同步数据库记录不得持准入锁，防止数据库等待阻塞撤回或形成锁顺序问题。首次 poll 前失效的增强请求退回预占额度且不写 usage；已合法首 poll 的调用视为在途，撤回后不退款，但不再允许旧代际后续 poll/重试且拒收返回结果。此修正替代原“先写 UsageSink 再发送”的时序。

新增确定性隔离回归：future 已创建后完成撤回→首次 poll 被阻止且0次provider/usage；provider首次Pending后撤回→后续poll计数不增加；合法first poll后阻塞UsageSink→另一线程撤回能完成，锁不跨同步数据库等待，之后旧provider不能继续poll并保留一次合法用量。全部使用虚构内容和替身，无真实网络/数据库/凭据。

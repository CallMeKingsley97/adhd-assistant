---
task_id: TASK-ADHD-USER-LLM-20261130
stage: TASK-05
author: 知识沉淀师
date: 2026-12-01
run_mode: auto
---

# 知识沉淀：user-llm-planning（用户自带 LLM 接入今日计划）

> 来源：TASK-01~TASK-04 + 三轮 CODE-REVIEW（P0 1 / P1 7 全部闭合）。
> 本文件按任务追加；同一结论再次出现时合并到既有章节，不新建。

---

## 2026-12-01 | user-llm-planning | base_url 白名单不能前缀匹配，三层必须共用同一判定

### 技术方案决策 / 代码踩坑

- 判定函数是 `adhd_domain::llm::base_url_is_allowed`：先按 `scheme://authority` 切分，**authority 含 `@` 一律拒绝**（userinfo 只能用于伪装），`https` 放行任意 host，`http` 仅当 host **严格等于** `127.0.0.1` / `::1` / `localhost`（IPv6 支持 `[::1]:port`，host 统一小写比较）。
- 错误写法 `base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost")` 会让 `http://127.0.0.1.evil.com`、`http://localhost.evil.com`、`http://localhost@evil.com` 全部通过，把 `Authorization` / `x-api-key` 明文发给攻击者域名（CR-001，P0）。
- 同一规则必须三处同源：`LlmProfile::validate`（domain）、`ProviderConfig::validate`（intelligence，直接调用前者）、`mock-transport.ts::isAllowedBaseUrl`（用 `new URL()` 拆 `protocol` / `username` / `password` / `hostname` 做语义一致判断）。三处分头实现必然漂移，改一处必须同步另两处并共享恶意样例清单。

## 2026-12-01 | user-llm-planning | 手写 URL 解析与 reqwest 解析要按 fail-closed 对齐

### 代码踩坑

- 手写 authority 拆分无法识别非法端口段：`http://127.0.0.1:80.evil.com/v1` 会被判为 host `127.0.0.1` 而放行，但 reqwest 解析报 `invalid port number`，请求根本发不出去，Key 不会外发，属 fail-closed。
- 若要保持严格一致，应在端口段校验「`:` 之后必须全为数字」；否则至少在函数注释与 api-docs 写明这是防御性偏差，避免后续维护者误以为校验漏洞。

## 2026-12-01 | user-llm-planning | 同一 E010 覆盖两种原因时，前端必须靠 messageKey 区分

### 代码踩坑 / 可复用模式

- `consent_gate::gate_cloud_llm_on_db` 的 E010 有两种来源：**未同意/版本过期**（`messageKey = "consent.cloud_llm"`，广播 `consent://required`）与 **已同意但 `cloudLlmEnabled=false`**（`messageKey = "consent.cloud_llm_disabled"`，**不广播**）。
- 前端若把两者合并处理（`if (!consentGranted || !cloudLlmEnabled) openConsent(...)`）会陷入死循环：同意操作不会把开关置 true，同意后发送仍 E010，再弹同意层，永远无法自愈（R2-001，P1）。
- 正确分支：未同意 → 弹同意卡；已同意但开关关闭 → toast 提示 + 打开设置窗；E010 错误分支先判 `messageKey === "consent.cloud_llm_disabled"` 再走设置引导。mock 必须复刻「开关关闭专属 E010 且不 emit `consent://required`」。

## 2026-12-01 | user-llm-planning | 「配置了但不可用」与「未配置」必须用两个布尔量表达

### 技术方案决策 / 代码踩坑

- `PlanChatStatus` 同时下发 `available`（当前是否有可用运行时，含环境变量兜底）与 `configured`（是否存在有效启用配置或运行时）。前端**以 `available` 为放行事实源**，`configured` 只决定提示措辞（「去添加」vs「配置暂不可用，去检查」）。
- 反例：前端用 `llmActiveId !== null || profiles.some(active)` 判「已配置」，会把仅 `ADHD_LLM_*` 部署（配置列表为空、运行时可用）硬拦截在入口，且悬空 active 又会被误判为已配置（R2-002，P1）。
- `runtime_configured = 有效启用项（id 必须存在于列表） || ai_now().is_some()`；`runtime_available = ai_now().is_some_and(available)`。前者用于文案，后者用于放行，职责不可混。

## 2026-12-01 | user-llm-planning | 加密 KV 解密失败降级后，active_id 悬空必须双侧自愈

### 代码踩坑 / 可复用模式

- 场景：`llm.profiles` 密文不可解密（Keychain 临时密钥/数据损坏）→ `load_profiles` 按设计降级为空列表，但 `llm.active_id` 行仍在。若 `save_in_tx` 强制「active 必须引用现有配置」，用户重新添加模型恒返回 E001，且列表为空时没有「停用」入口，只能删库恢复（R2-003，P1）。
- 修复分三层：**写入侧** `save_in_tx` 用 `active_id.filter(|id| profiles.iter().any(|p| p.id == *id))` 把悬空引用归一化为未启用并删行、不报错；**读取侧** `routes/llm.rs::normalize_active` 与 `routes/settings.rs` 快照同时归一化（下发 `null`）；**UI 侧** 列表为空/悬空时提供 `llm_profile_activate(null)` 显式停用入口。
- 通用结论：任何「存在性引用 + 可降级读取」的组合，读取侧降级后必须在写入侧与读取侧同时收敛悬空引用，否则会形成永久性写入死锁。

## 2026-12-01 | user-llm-planning | 额度与计数链路统一本地自然日，UTC 只留给审计时间戳

### 代码踩坑

- `AppContext::today()` 是 UTC，`today_local()` 才是配额语义。轮次计数、`ai_usage` 种子查询、`Budget::with_day` 若用 `today()`，UTC+8 用户在本地 00:00–08:00 重启会读回旧日额度，capture 的 40 次/日可被反复刷新（CR-003，P1）。
- 收口做法：所有配额/计数路径统一 `ctx.today_local()`（`routes/plan_chat.rs` 的 `status`/`send`、`llm_bootstrap` 的 usage 种子），与调度器 `clock.today_local()`、`DbUsageSink` 写入的 `budget.day_key()` 同源；`review.rs` / `blocker.rs` 等非配额路径保留 UTC 语义。
- 前端与服务端同日历口径：mock 的 `plan_chat_status` 也必须按本地日归一，否则跨日未发送时展示旧轮数。

## 2026-12-01 | user-llm-planning | unmetered 预算与日额度隔离，且 refund 只适用于配额路径

### 技术方案决策

- `Budget::unmetered()`（`quota = u32::MAX`、并发 1、队列 4）+ `acquire_unmetered()` 让规划对话不设应用级上限，且**不调用 `UsageSink`、不写 `ai_usage`**，避免挤占 capture 的 40 次/日额度（D3）。
- 陷阱：`BudgetGuard::refund()` 无条件 `fetch_sub(1)`，对 `acquire_unmetered()` 的守卫调用会下溢成 `u32::MAX`。当前 `plan_chat` 成功/失败都走 drop，无调用点；后续若新增 refund 调用点，必须按 `plan` 分支处理或加文档约束。
- 超时语义注意：`BudgetPolicy::for_plan_chat()` 的 20s 是**每次尝试**超时，重试 1 次最坏约 40s+退避；对外文档若写「20s 总超时」会造成口径偏差，应改总预算或修正文案。

## 2026-12-01 | user-llm-planning | 多套模型配置复用 settings KV 整体加密，避免迁移

### 技术方案决策

- 存储形态：`llm.profiles`（`LlmProfile[]` 整体 JSON → `value_enc`）+ `llm.active_id`（`value_plain`，停用删行）+ `plan_chat.day` / `plan_chat.rounds`（明文计数）。零迁移，`migrate` 14 表断言、`privacy::TABLES` 13 表断言、导出/删除逻辑全部不动。
- 取舍边界：配置数量 ≤8、总是整体读写、无复杂查询，整体重写成本可忽略；AAD 绑定 `(settings, value_enc, llm.profiles)`，密文不能与其他 KV 互换。若未来需要行级索引或配置量级上升，再考虑建表方案。
- 快照契约用**加性字段** `llmProfiles` / `llmActiveId` 暴露，绝不把配置塞进 `AppSettings`，`settings_set` 无法写 Key；摘要只给 `hasApiKey` 布尔。

## 2026-12-01 | user-llm-planning | 服务端不得信任客户端提交的历史条数与候选集

### 代码踩坑 / 可复用模式

- 前端虽已截断到 12 条，但服务端 `plan_chat_send` 仍必须调用 `PlanChatRequest::trimmed_history()` 自己截断并保证首条为 user（CR-002，P1）；否则改造过的 webview 或新调用方可提交无上界历史，token 成本失控且「首条 assistant 丢弃」兜底缺失。
- 候选集同理：服务端用 `candidate_tasks()` 重算（最近 50 条 `ready|scheduled` 取前 7），客户端提交的 `candidates` 只用于 UI 对齐，不参与放行；草稿 taskId 只在该集合内放行。

## 2026-12-01 | user-llm-planning | 前端重试按钮必须保留最后一次请求文本

### 代码踩坑

- `send()` 在发请求前 `setInput("")`，失败后重试按钮 `onClick={() => void send()}` 会命中首行 `if (!text) return`，E006/E007/E014/E008 的重试入口全部为空操作（CR-004，P1）。
- 修复范式：拆出 `submit(text, appendUser)`，用 `lastSent` ref 记录最后文本；`retry()` 以 `appendUser=false` 重提，末条已是同一句时复用消息列表，不重复追加 user 气泡。

## 2026-12-01 | user-llm-planning | 保存入参的 Debug 同样是 Key 泄露面

### 代码踩坑

- `LlmProfile` 手写 `Debug` 打码了 `api_key`，但保存入参 `LlmProfileInput` 仍 `#[derive(Debug)]`，`{:?}` 会打印 Key 原文；Tauri command 层、测试断言、panic 信息、未来 tracing 都可能触发（CR-005，P1）。
- 结论：凡含密钥的结构体（实体 + 输入 DTO + 配置 + 请求信封）一律手写 `Debug`，并用 `format!("{:?}", x)` 断言不含 Key 子串作为常驻回归；`sk-` 字面量只允许出现在测试断言中。

## 2026-12-01 | user-llm-planning | mock 门控保真度决定走查能否暴露真实缺陷

### E2E 经验 / 可复用模式

- mock 必须复刻后端的**全部**判定条件：`consentGranted` 同时校验 `granted && version === MOCK_CONSENT_VERSION`（否则旧版本同意在 mock 放行、真机 E010）；开关关闭返回专属 `messageKey` 且不广播 `consent://required`；悬空 active 在保存时自动清理、快照归一化为 `null`。
- 已知 mock 与后端仍存在的基线差异：默认 `cloudLlmEnabled=false`（后端 `true`）、`plan_chat_status` 未按日归一、未复刻历史 12 条截断。走查脚本应显式覆盖这些差异点，否则命令级断言会给出虚假安全感。

## 2026-12-01 | user-llm-planning | 无本地 mock 服务时用 std::net::TcpListener 测 HTTP 合同

### E2E 经验

- 项目无既有本地 mock HTTP 服务：用 `std::net::TcpListener` + 线程起一次性本机服务，零新依赖即可验证 Anthropic 请求头 `x-api-key` / `anthropic-version: 2023-06-01`、`system` 顶层、`messages` 无 system 角色、`content` 取首个 text 块、非 2xx 不读响应体。
- 本机常设 `HTTP(S)_PROXY`，测试内需用 `Once` 设置 `NO_PROXY=127.0.0.1,localhost,::1`；CI 若以 `--test-threads=1` 覆盖该变量需复核相关用例。
- 前端无测试框架时，沿用「esbuild 打包 `mock-transport.ts` → Node 断言」的走查方式，脚本只放 `/tmp` 不入库。

## 2026-12-01 | user-llm-planning | 契约文档里的行为承诺要进 acceptance

### 流程改进

- api-docs 写明的「服务端只取最后 12 条历史」「`roundsToday` 按本地自然日」在 PT acceptance 中没有对应验证项，导致两处实现与文档不符（CR-002 / CR-003）直到代码审查才被发现。
- 改进：涉及契约文档的 PT，acceptance 应显式增加「文档中的每条行为描述均有对应代码/测试」，或在文档条目旁标注测试名，使文档与实现同源可验证。

## 2026-12-01 | user-llm-planning | prompt 超预算补回逻辑只应在截断分支执行

### 代码踩坑

- `prompt::plan_chat_prompt` 的 `else if !candidates_block.is_empty() && !user.contains("候选任务（必须从这里选）")` 在非超预算路径也成立（head 用的是「候选任务：」而非精确字样），导致模型收到两份候选，浪费上下文并可能诱导重复输出（CR-P2-2 / T-01）。
- 结论：补回块（保留被截断的关键信息）必须与截断分支强绑定；prompt 单测应断言候选 taskId 在 user 中只出现一次。

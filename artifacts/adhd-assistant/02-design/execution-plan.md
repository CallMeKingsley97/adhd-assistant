---
task_id: TASK-ADHD-ASSISTANT-20261128
stage: TASK-02
author: 架构师
date: 2026-11-28
run_mode: auto
---

# 执行计划：ADHD 卡点救援桌面应用（未来实施拆解）

> 说明：本轮只交付方案文档，**不进入 TASK-03**。本文件按 `architect.md` Step 5 的 `parallel_tasks` 格式产出，用于未来立项后的并行实施拆解、估算与人员分工。切分依据是 crate/module 边界，不是时间顺序。
>
> 并行前提：**契约先行**。所有 PT 以 `tech-design.md` §3.3（模块职责）、§3.4（DDL）、附录 A（命令契约原则）中冻结的类型与接口为准；各 PT 不读取彼此源码，只依赖已冻结的契约。跨 PT 一致性由集成验收（`cargo check --workspace` + 前端 `tsc`）在合并后统一校验。

```yaml
task_slug: adhd-assistant
parallel_tasks:
  - id: PT-01
    title: 冻结领域契约层与 Rust workspace 骨架（类型、状态机、错误码、JSON Schema）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/Cargo.toml
      - /Users/kingsley/Documents/code/rust/adhd-assistant/rust-toolchain.toml
      - /Users/kingsley/Documents/code/rust/adhd-assistant/.gitignore
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-domain
    pseudocode: |
      1. 根 Cargo.toml 声明 workspace members = ["crates/adhd-domain", "crates/adhd-store", "crates/adhd-intelligence", "crates/adhd-shell", "src-tauri"]，统一 edition/rust-version，禁止成员各自声明依赖版本。
      2. 在 crates/adhd-domain/src 建立 lib.rs 与 ids.rs：TaskId/SessionId/PlanId 使用 UUIDv7 newtype，serde 透明序列化，实现 Display 与 FromStr。
      3. task.rs / session.rs 定义 TaskStatus 六态与 SessionState 五态，仅在此处实现 can_transition_to / apply(event)，非法迁移返回 AppError::E003。
      4. breakdown.rs / blocker.rs / plan.rs / evidence.rs 定义 Step、ParsedTask、Intervention、EnergyLevel、DayPlan、EvidenceEvent，字段与 tech-design 2.x 契约逐字段对齐，不新增未定义字段。
      5. error.rs 定义 ErrorCode E001..E015 与 AppError{code,message_key,retryable,detail?}，message_key 用 i18n 键名，不写中文文案。
      6. schema/ 下放 breakdown_v1.json、compassion_v1.json、intervention_v1.json（内容取自 tech-design 2.2 与 4.5），用 include_str! 暴露为常量。
      7. settings.rs 定义 AppSettings 全字段与默认值（通知关、遥测关、语气温和、本地转写），并为每个字段提供 serde default。
      8. 编写 domain 层单元测试占位（属性测试非法迁移与序列化往返），确保 cargo check -p adhd-domain 通过；不写业务 IO 依赖。
    acceptance:
      - "cargo check -p adhd-domain 通过，且该 crate 的 Cargo.toml 不含 tauri / rusqlite / reqwest / tokio 依赖"
      - "TaskStatus 与 SessionState 的非法迁移全部返回 E003，且有对应单测"
      - "E001..E015 错误码与 tech-design 3.3.1 表格一一对应，无遗漏无新增"
      - "breakdown_v1.json 可被 jsonschema Draft 2020-12 解析，且与 2.2 字段一致"
      - "AppSettings 默认值满足：通知关闭、遥测关闭、语音本地、语气温和"

  - id: PT-02
    title: 实现存储层 adhd-store（SQLite 迁移、单写 actor、字段级加密、仓储与导出删除）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-store
    pseudocode: |
      1. 建 DbClient：内部持有单写线程（std mpsc 接收 WriteCmd），暴露 async 方法；初始化 PRAGMA journal_mode=WAL、synchronous=NORMAL、foreign_keys=ON、busy_timeout=5000、secure_delete=ON。
      2. migrations/0001_init.sql 按 tech-design 3.4 DDL 逐表建表：tasks/steps/sessions/blocker_events/evidence/day_plans/plan_items/consents/settings/ai_cache/ai_usage/crisis_events/telemetry_queue，索引与 CHECK 约束原样落地。
      3. migrate.rs 以 schema_migrations 表记录版本，启动时顺序执行未应用迁移，重复执行幂等；迁移失败整体回滚并返回 E004。
      4. crypto.rs 用 AES-256-GCM 实现 encrypt_field/decrypt_field：主密钥首次生成后写入 OS Keychain（keyring crate），密钥丢失时提供「丢弃敏感字段重建」恢复函数，不阻塞应用启动。
      5. repo/tasks.rs 等仓储：全部使用 params![] 参数化，查询显式列出字段（禁 SELECT *），列表统一 LIMIT <=200 并支持 occurred_at/id 游标分页。
      6. repo/sessions.rs 的 finish 在单事务内写 sessions + evidence + tasks.updated_at，事务内禁止任何网络或 AI 调用，超时 5s。
      7. ai.rs 提供 cache get/put（key=sha256 归一化，TTL 7 天，LRU 淘汰上限 2000 条）与 ai_usage 按日累加；值一律加密存储。
      8. export.rs 生成 JSON 与 Markdown（默认脱敏：note/raw 不导出，除非显式 include_sensitive）；purge.rs 实现 delete_all：DROP→重建 schema→VACUUM。
      9. 以内存 SQLite（:memory: 或 tempfile）编写仓储与迁移单测，覆盖加密往返、并发写无 BUSY、事务失败回滚。
    acceptance:
      - "cargo test -p adhd-store 通过，迁移在空库与已有库上均可重复执行且幂等"
      - "全库 grep 不到拼接式 SQL：所有查询均使用 params!/named_params，且无 SELECT *"
      - "raw_input_enc、note_enc、ai_cache.response_enc 落盘为密文，读取往返正确；主密钥不出现在任何文件或日志"
      - "sessions.finish 单事务：注入中途失败时 sessions/evidence/tasks 均无部分写入"
      - "delete_all 后新库无任何业务行，且文件体积经 VACUUM 显著下降"
      - "export 默认输出不含 note 与 raw_input 明文，include_sensitive=true 时需调用方显式传参"

  - id: PT-03
    title: 实现智能层 adhd-intelligence（规则引擎 + LLM 编排 + 校验重试 + 缓存预算 + 危机预检）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-intelligence
    pseudocode: |
      1. rules/breaker.rs 建立动词库（>=100 词条）与模板表：输入标题→识别动词与宾语→输出 L1/L2/L3 结构化步骤，每步带 est_min（限定 1/2/5/10/15/25/45/60）与 done_when。
      2. rules/blocker.rs 实现四类卡点判定信号（时长阈值/虚词词表/高风险动作词表/能量与连续提前结束）与解药模板，每类 3 套语气文案；解药 100% 由规则生成。
      3. rules/capacity.rs 按能量 1..5 映射容量 45/90/150/210/270 分钟与重点任务上限 1..5；rules/compassion.rs 以 4 结构 × 3 句 × 3 语气生成自我关怀话术。
      4. llm/provider.rs 定义 trait LlmProvider（stream + non-stream，统一返回 token 用量），providers/openai_compat.rs 以 base_url/model/key 配置化实现，支持 response_format=json_object。
      5. llm/prompt.rs 版本化组装 system/context/user（context 仅含时间、能量、近 5 条证据标题与时长），sanitize.rs 发送前遮蔽 URL/邮箱/手机号/证件号。
      6. llm/validate.rs 固定顺序：解析 JSON→Schema 校验（Draft 2020-12）→语义校验（步骤具体性/步数/时长）→安全后置过滤（医疗用药句式替换为规则版本）→PII 回显检查；失败重试 1 次（temperature 降 0.2），二次失败回退规则并标 inference=rule。
      7. llm/budget.rs 实现日配额（Free 40 / Pro 400）、全局并发 <=2、指数退避 <=2 次、超时（连接 1.5s / 首 token 3s / 总 8s），超时立即返回规则结果并异步等待 AI 增强。
      8. safety.rs + rules/crisis.rs 实现三层危机判定：本地关键词/正则同步 <5ms 且支持否定语境降级，语义层仅在关键词未命中且含强情绪信号时调用，命中一律 return E011 且不发网络请求。
      9. 单测覆盖：规则拆解快照、四类卡点映射、能量容量表、Schema 非法输出、危机正负例各 100 条、重试与回退路径；Provider 用本地 mock server 测流式与超时。
    acceptance:
      - "cargo test -p adhd-intelligence 通过，规则拆解在无网络时 100% 返回非空步骤（p95 <80ms）"
      - "对非法/缺字段/超长 AI 输出，validate 均拒绝并最终回退 inference=rule，无 panic"
      - "危机词表 200 条用例：正例全部返回 E011 且不发起任何 HTTP 请求；否定语境（如「我不会自杀」）不误转介"
      - "预算与并发：超配额返回 E009，第 3 个并发请求排队而非并行；超时后规则结果先返回"
      - "话术校验器拒绝含「棒/厉害/加油/一定/必须/你应该」的输出，并回退规则模板"

  - id: PT-04
    title: 实现应用层 adhd-shell 与 Tauri 装配（窗口、热键、托盘、命令层、平台差异、调度）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/crates/adhd-shell
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src-tauri
    pseudocode: |
      1. src-tauri 建 Cargo 成员与 tauri.conf.json：注册 main/capture/bar/settings 四窗口（settings 单例、按需打开），capture 560x64 透明无边框、bar 320x44，初始 hidden 且 skipTaskbar。
      2. AppContext 装配 db(DbClient)、settings(Arc<RwLock>)、ai(AiRuntime)、hub(WindowHub)、clock；lib.rs 启动顺序为托盘→main→bar(+300ms)→capture(+600ms)→热键注册。
      3. commands/ 按 10 命名空间实现 36 条命令，全部 async，入口统一先 consent_gate→crisis 预检→参数校验，再落库与广播；返回 Result<T, AppError>。
      4. capture_submit 固定顺序：先 INSERT tasks(status=captured) 落库→本地规则结果（<=50ms）立即返回→spawn AI 增强并通过 breakdown://chunk|done|failed 事件回填，用户已编辑则不覆盖。
      5. session 命令实现幂等与墙钟校正：start 若已有 active 返回 E003 并附二选一；tick 由 scheduler 1Hz 派发 session://tick；finish 写 ended_reason 且不产生 Failed 语义。
      6. platform/macos.rs 与 platform/windows.rs 实现 trait Platform：NSPanel nonactivating + level=statusBar + fullScreenAuxiliary（macOS）；WS_EX_NOACTIVATE|TOOLWINDOW + TOPMOST + 全屏独占检测（Windows）；热键/托盘/通知/自启/空闲统一封装。
      7. windows/bar_win.rs 订阅 Session 状态映射 BarState，实现吸附、多屏几何持久化、全屏自动隐藏与退出恢复；main 关闭=隐藏到托盘，single-instance 插件唤起已有实例。
      8. 崩溃与恢复：panic hook 包裹命令入口写 crashlog；启动读取 draft.json 与 sessions.started_at 恢复未完成会话；webview crash 事件只重建对应窗口。
      9. 用 tauri-specta 导出 TypeScript 命令类型；在无前端产物时以 mock dist 跑 cargo check，确保双平台 feature 编译通过。
    acceptance:
      - "cargo check -p adhd-shell 与 cargo check -p adhd-ai-assistant(tauri 包) 通过（macOS 与 Windows 目标均可编译）"
      - "36 条命令全部注册且与 tech-design 3.3.4 表一致，无多余命令；所有命令返回 Result<T, AppError>"
      - "capture_submit 在 AI 完全不可用时仍返回可用结果，且捕获窗不进入错误态"
      - "会话已有 active 时再 start 返回 E003；finish 后 evidence 与 task.updated_at 同事务写入"
      - "capture/bar 窗口在任何情况下不抢占前台焦点；全屏应用下默认隐藏并可自动恢复"
      - "tauri-specta 生成的 TS 类型文件可被 tsc 解析，命令名与参数无缺漏"

  - id: PT-05
    title: 实现前端四窗口与九大功能界面（React 19 + TS + 多入口，含设计系统与无障碍基线）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/package.json
      - /Users/kingsley/Documents/code/rust/adhd-assistant/pnpm-lock.yaml
      - /Users/kingsley/Documents/code/rust/adhd-assistant/vite.config.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/tsconfig.json
      - /Users/kingsley/Documents/code/rust/adhd-assistant/tailwind.config.ts
      - /Users/kingsley/Documents/code/rust/adhd-assistant/main.html
      - /Users/kingsley/Documents/code/rust/adhd-assistant/capture.html
      - /Users/kingsley/Documents/code/rust/adhd-assistant/bar.html
      - /Users/kingsley/Documents/code/rust/adhd-assistant/settings.html
      - /Users/kingsley/Documents/code/rust/adhd-assistant/src
    pseudocode: |
      1. 配置 Vite 多入口（main/capture/bar/settings 四个 html），capture 入口只允许引入 lib/ipc、lib/time 与 CaptureBar，打包 gzip <=120KB。
      2. lib/ipc.ts 由 tauri-specta 生成物包装为类型安全调用；lib/events.ts 统一订阅 bar://state、session://tick、breakdown://*，组件不直接使用 invoke。
      3. 实现 features/capture/CaptureBar：单输入框自动聚焦、Enter 提交、Esc 保草稿、结果三按钮（开始/拆细/先放着）支持键盘 1/2/3。
      4. 实现 features/next-step 与 features/timer：单任务大卡 + 开始按钮；Starting 3 秒可取消；TimerView 用 SVG 收缩环 1Hz + 绝对结束时间 + 超时三选一；不使用红色告警。
      5. 实现 features/blocker/BlockerFlow：2×2 四按钮（无第五选项）、300ms 内出解药卡、主按钮「按这个开始」、最多 3 轮后转休息路径。
      6. 实现 features/ledger：最近 7 天证据时间流、日终三行卡、「说点有用的」按 4 结构渲染并强制显示 AI 标识；永不渲染完成率、streak 或未完成计数。
      7. 实现 features/plan：能量 5 选 1 → 候选勾选（只露 5-7 条）→ 容量预算提示（超 20% 仅提示不阻断）→ 开始第一件；支持中途能量再评与 replan 建议。
      8. 实现 features/settings 与 ConsentFlow/PrivacyView：语气、提醒（默认关）、热键、语音、AI 开关、遥测 opt-in、导出、删除全部、免责声明常驻；同意卡片拒绝按钮与同意按钮同等视觉权重。
      9. components 建 ui 基础件、ai-badge、crisis-card、privacy-notice、ring-timer；styles/tokens.css 支持减少动效/高对比/色弱/字号 0.9-1.3x；所有图标按钮带 aria-label，状态变化用 aria-live=polite。
      10. 在无 Rust 后端的 mock 模式下跑 tsc --noEmit 与 eslint；用 mock IPC 做组件交互自测（捕获→开始→卡点→结束→账本）。
    acceptance:
      - "tsc --noEmit 与 eslint 通过；四个入口均可独立构建，capture 产物 gzip <=120KB"
      - "所有业务数据读写均经 lib/ipc，grep 不到组件层直接 invoke 或 localStorage 业务数据"
      - "UI 中无 streak/积分/完成率/未完成计数/红色失败提示；超时态为灰蓝「+」样式"
      - "AI 生成文本旁 100% 出现 AiBadge，规则模式出现「简化模式」标识，且标记不可关闭"
      - "同意弹层中拒绝与同意同等权重；拒绝云 AI 后界面进入简化模式且不出现付费诱导"
      - "键盘可达：Tab/Enter 完成主流程，捕获窗输入框自动聚焦，aria-label 覆盖全部图标按钮"

  - id: PT-06
    title: 生成 Tauri command 契约文档（本地 IPC 接口文档 api-docs.md）
    files_whitelist:
      - /Users/kingsley/Documents/code/rust/adhd-assistant/artifacts/adhd-assistant/03-code/api-docs.md
    pseudocode: |
      1. 读取 tech-design 3.3.1（错误码 E001..E015）、3.3.4（36 条命令表）、3.2（事件总线）与 2.x 契约结构，作为文档唯一事实来源。
      2. 按 10 个命名空间分组，为每条命令写出：命令名、调用窗口（main/capture/bar/settings 的 capability 范围）、请求字段（类型/必填/约束/枚举）、响应结构、幂等语义、涉及表。
      3. 写出通用约定章节：统一 Result<T, AppError>、message_key 本地化规则、UUIDv7 标识、时间格式 RFC3339、分页上限 200、错误码全表。
      4. 为 11 类事件（bar://state、session://tick、breakdown://chunk|done|failed、task://changed、plan://changed、consent://required、crisis://triggered、settings://changed、app://update-available）写明载荷结构与广播对象。
      5. 为关键链路补请求/响应示例：capture_submit（规则先返回 + AI 增强事件）、session_start（E003 冲突）、breakdown 非法输出回退、crisis_check 命中 E011、privacy_delete_all 二次确认。
      6. 枚举值全列（TaskStatus、SessionState、EndReason、BlockerType、EnergyLevel、Granularity、InferenceMode、ErrorCode），禁止「等其他值」式表述。
      7. 覆盖全部错误路径：每条命令列出可能返回的 E 码，并与 3.3.1 表逐项核对，不得出现文档中不存在于实现的码。
      8. 标注契约与前端类型的同步方式（tauri-specta 生成 src/lib/ipc.ts），并在文首声明变更必须同步更新本文件。
    acceptance:
      - "api-docs.md 存在且非空，含通用约定、命令清单、事件清单、错误码全表、示例五部分"
      - "文档命令数量为 36 且命名空间与 tech-design 3.3.4 完全一致，无缺漏无新增"
      - "每条命令均列出请求字段、响应结构、可能错误码与调用窗口，字段类型与 2.x / 3.3 契约一致"
      - "错误响应覆盖代码中所有 error return 路径，E001..E015 全部出现且语义与 3.3.1 一致"
      - "全部枚举值逐项列出，无「其他」「等」占位表述"
```

## 自检结果（architect.md Step 5.3）

| 检查项 | 结果 | 说明 |
|--------|------|------|
| Step A：files_whitelist 全局互斥 | PASS | 6 个 PT 的路径集合两两无交集：PT-01 仅根三文件 + `crates/adhd-domain`；PT-02 `crates/adhd-store`；PT-03 `crates/adhd-intelligence`；PT-04 `crates/adhd-shell` + `src-tauri`；PT-05 前端根配置与 `src`；PT-06 仅 `03-code/api-docs.md` |
| Step B：PT 数量 ≤ 6 | PASS | 共 6 个（`max_parallel_sub_developers = 6`） |
| Step C：pseudocode ≥ 5 行 | PASS | 8 / 9 / 9 / 9 / 10 / 8 行 |
| Step D：含接口契约文档 PT | PASS | 设计含 36 条 Tauri command 与 11 类事件（本地 IPC），PT-06 acceptance 含「api-docs.md 存在且非空」 |
| Step E：未指向 04-e2e / 05-knowledge | PASS | 唯一 artifact 路径为 `03-code/api-docs.md` |

**补充约束核对**

- 未包含测试文件：所有 acceptance 中的验证手段（单测、mock server、tsc、grep）由 TASK-04 test-engineer 按项目测试体系补充实现，PT 白名单不含测试目录。
- 无 PT 间声明依赖：执行依赖仅来自 `tech-design.md` 已冻结的契约（类型签名、DDL、命令表），不读取彼此源码。
- 路径全部为绝对路径，且位于 `workspace_root` 内。
- PT-04 的 `src-tauri` 与 PT-05 的 `src` 通过 Vite 构建产物目录解耦；`tauri.conf.json` 只声明 `frontendDist`，不写入前端文件。

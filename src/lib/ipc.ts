/**
 * IPC 契约的 TypeScript 镜像（44 条命令，12 个命名空间）。
 *
 * 唯一事实来源：artifacts/adhd-assistant/02-design/tech-design.md §3.3.4 与
 * crates/adhd-domain 的 serde 形态（字段 camelCase、枚举 snake_case）。
 *
 * PT-04 通过 tauri-specta 产出的 `src/lib/ipc.ts` 可直接替换本文件；
 * 替换前请保持以下导出形状不变：
 *   - 类型名与字段名
 *   - `ipc` 对象的方法名（camelCase）与参数顺序
 *   - `invoke` 的 wire 命令名（snake_case）与参数键（camelCase）
 */
import { getTransport } from "./transport";
import { assertDataGeneration } from "./errors";
import { dataGeneration } from "../store/data.store";

export type TaskId = string;
export type SessionId = string;
export type PlanId = string;
export type StepId = string;
export type EvidenceId = string;
export type BlockerEventId = string;

export type IsoTimestamp = string;
export type DateString = string;

export type ErrorCode =
  | "E001"
  | "E002"
  | "E003"
  | "E004"
  | "E005"
  | "E006"
  | "E007"
  | "E008"
  | "E009"
  | "E010"
  | "E011"
  | "E012"
  | "E013"
  | "E014"
  | "E015";

export interface AppErrorShape {
  code: ErrorCode;
  messageKey: string;
  retryable: boolean;
  detail?: string | null;
  /**
   * 契约补充（已在 03-code/frontend-needs.md 记录）：E010 需要直接带回
   * consentId（可选再带 version），避免前端从 detail 文本里猜。旧后端只在
   * detail 中含 id 时前端仍可降级解析。
   */
  consentId?: ConsentId | null;
  version?: string | null;
}

export type TaskStatus = "captured" | "ready" | "scheduled" | "active" | "done" | "archived";
export type Granularity = "L1" | "L2" | "L3";
export type InferenceMode = "ai" | "rule" | "cached";
export type CaptureSource = "hotkey" | "voice" | "manual" | "import";
export type StepKind = "physical" | "think" | "communicate" | "switch";

export interface Step {
  id: StepId;
  taskId: TaskId;
  seq: number;
  action: string;
  doneWhen?: string | null;
  estMin: number;
  kind: StepKind;
  hint?: string | null;
  completedAt?: IsoTimestamp | null;
}

export interface Task {
  id: TaskId;
  title: string;
  status: TaskStatus;
  source: CaptureSource;
  locale: string;
  granularity?: Granularity | null;
  estMin?: number | null;
  inference?: InferenceMode | null;
  createdAt: IsoTimestamp;
  updatedAt: IsoTimestamp;
  archivedAt?: IsoTimestamp | null;
  /**
   * 契约补充（已在 03-code/frontend-needs.md 记录）：task_get / task_list 附带步骤，
   * 否则重启后无法恢复“下一步”。缺失时界面退化为仅显示标题。
   */
  steps?: Step[];
}

export interface TaskFilter {
  status?: TaskStatus | null;
  date?: DateString | null;
  limit?: number | null;
  cursor?: string | null;
}

export interface TaskPatch {
  title?: string | null;
  estMin?: number | null;
  status?: TaskStatus | null;
}

export interface CaptureRequest {
  text: string;
  source: CaptureSource;
  locale: string;
}

export interface DraftStep {
  action: string;
  estMin: number;
  doneWhen: string;
  kind?: StepKind | null;
  hint?: string | null;
}

export interface Clarify {
  question: string;
  options: [string, string];
}

export interface ParsedTask {
  taskId: TaskId;
  title: string;
  nextStep: DraftStep;
  granularity: Granularity;
  confidence: number;
  warnings: string[];
  clarify?: Clarify | null;
  inference: InferenceMode;
}

export interface PartialParsedTask {
  taskId: TaskId;
  title: string;
  nextStep?: DraftStep | null;
  stepsSoFar: DraftStep[];
}

export interface BreakdownChunkPayload {
  requestId: string;
  partial: PartialParsedTask;
}

export interface BreakdownDonePayload {
  requestId: string;
  /** 后端事件同时带上任务与模式；`parsed` 仅在 AI 增强完成时出现。 */
  taskId?: TaskId;
  parsed?: ParsedTask;
  /**
   * 校验后的**全量步骤**。
   *
   * 缺了它，AI 生成的 4–12 步会在事件边界丢失，前端最后只剩 `parsed.nextStep`
   * 一步——「增强」反而让结果更少。
   */
  steps?: DraftStep[];
  mode?: InferenceMode;
  inference?: InferenceMode;
}

/**
 * `breakdown_begin` / `breakdown_regenerate` 的返回：请求 ID + **规则结果**。
 * 规则步骤随返回值同步到达（<50ms），AI 增强随后通过 `breakdown://*` 事件补上。
 */
export interface BreakdownStart {
  requestId: string;
  taskId: TaskId;
  parsed: ParsedTask;
  steps: DraftStep[];
  mode: InferenceMode;
}

export interface BreakdownFailedPayload {
  requestId: string;
  code: ErrorCode;
  fallback: boolean;
}

export interface CaptureResult {
  taskId: TaskId;
  parsed: ParsedTask;
  mode: InferenceMode;
  latencyMs: number;
}

export interface Draft {
  text: string;
  updatedAt: IsoTimestamp;
}

export type SessionState = "starting" | "running" | "paused" | "overtime" | "finished";
export type EndReason = "completed" | "user_stop" | "switch" | "time_up";

export interface Session {
  id: SessionId;
  taskId: TaskId;
  stepId?: StepId | null;
  plannedSec: number;
  startedAt: IsoTimestamp;
  endedAt?: IsoTimestamp | null;
  actualSec: number;
  state: SessionState;
  endedReason?: EndReason | null;
  continueOf?: SessionId | null;
  createdAt: IsoTimestamp;
  updatedAt: IsoTimestamp;
}

export interface SessionTick {
  /**
   * 是否有进行中会话。
   *
   * 后端所有 `session://tick` 都带这个字段；无会话时其余字段给 0 而不是省略，
   * 但**不要**据此推测状态——`hasSession === false` 就当作「没有会话」处理。
   */
  hasSession?: boolean;
  /** 会话 id；无会话时缺省。悬浮条靠它调用 session_* 命令。 */
  sessionId?: SessionId | null;
  /** 当前段权威计划秒与单调累计秒；兼容旧后端时可缺省。 */
  plannedSec?: number;
  actualSec?: number;
  remainingSec: number;
  overtimeSec: number;
  state: SessionState;
}

export interface FinishOutcome {
  kind: "completed" | "partial" | "stopped_here";
  note?: string | null;
}

export type BlockerType = "too_big" | "too_vague" | "too_afraid" | "no_energy";
export type DetectSource = "user_selected" | "rule_inferred";

export interface BlockerOption {
  blocker: BlockerType;
  label: string;
  hint: string;
  suggested: number;
}

export interface InterventionAlt {
  action: string;
  estMin: number;
}

export interface Intervention {
  blocker: BlockerType;
  action: string;
  rationale: string;
  estMin: number;
  sessionTemplate?: number | null;
  alternatives: InterventionAlt[];
  inference: InferenceMode;
}

export type EnergyLevel = "e1" | "e2" | "e3" | "e4" | "e5";
export type Bucket = "must" | "want" | "tiny";

export interface PlanItem {
  taskId: TaskId;
  bucket: Bucket;
  plannedMin: number;
  movedFrom?: DateString | null;
  done: boolean;
}

export interface PlanItemInput {
  taskId: TaskId;
  bucket: Bucket;
  plannedMin: number;
}

export interface DayPlan {
  id: PlanId;
  date: DateString;
  energy: EnergyLevel;
  capacityMin: number;
  items: PlanItem[];
  doneCount: number;
  createdAt: IsoTimestamp;
  updatedAt: IsoTimestamp;
}

export interface PlanSuggestion {
  date: DateString;
  energy: EnergyLevel;
  capacityMin: number;
  totalMin: number;
  overCapacity: boolean;
  suggestions: string[];
  deferTaskId?: TaskId | null;
}

export type EvidenceKind =
  | "session_completed"
  | "partial_progress"
  | "stopped_here"
  | "captured_thought"
  | "self_care_action";

export interface EvidenceEvent {
  id: EvidenceId;
  kind: EvidenceKind;
  taskId?: TaskId | null;
  minutes?: number | null;
  note?: string | null;
  at: IsoTimestamp;
}

export interface DateRange {
  from: DateString;
  to: DateString;
}

export interface DayReview {
  date: DateString;
  evidence: EvidenceEvent[];
  kindCount: number;
  smallest?: EvidenceEvent | null;
  promptNext?: string | null;
  totalMinutes: number;
  lowEnergy: boolean;
}

// ── 时间页（技术方案 §3.3.1）─────────────────────────────────────────────

export interface TimeSession {
  id: SessionId;
  taskId: TaskId;
  taskTitle: string;
  plannedSec: number;
  startedAt: IsoTimestamp;
  endedAt?: IsoTimestamp | null;
  actualSec: number;
  state: SessionState;
  displayStartAt: IsoTimestamp;
  displayEndAt: IsoTimestamp;
  clippedStart: boolean;
}

export interface TimeDay {
  date: DateString;
  totalActualSec: number;
  sessions: TimeSession[];
}

export interface TimeTaskTotal {
  taskId: TaskId;
  taskTitle: string;
  actualSec: number;
  sessionCount: number;
}

export interface TimeOverview {
  range: DateRange;
  days: TimeDay[];
  totalActualSec: number;
  taskTotals: TimeTaskTotal[];
  activeSessionId?: SessionId | null;
}

export type CompassionTag =
  | "fact"
  | "common_humanity"
  | "not_worse"
  | "optional_next_step"
  | "third_person";

export interface CompassionCtx {
  evidence?: EvidenceEvent | null;
  taskTitle?: string | null;
  tone: ToneStyle;
}

export interface CompassionUtterance {
  structureTags: CompassionTag[];
  text: string;
  mode: InferenceMode;
}

export type ToneStyle = "gentle" | "neutral" | "direct";
export type AsrMode = "local" | "cloud";
export type MotionPreference = "auto" | "reduce" | "full";
export type ThemeMode = "auto" | "light" | "dark";
export type AgeGate = "unknown" | "adult" | "blocked_minor";
export type CloseBehavior = "ask" | "minimize_to_tray" | "quit";
/** 关闭确认框回传的动作：类型层面排除 `ask`。 */
export type CloseAction = "minimize_to_tray" | "quit";

export interface AppSettings {
  tone: ToneStyle;
  notificationsEnabled: boolean;
  dayCloseTime: string;
  breakReminderEnabled: boolean;
  hotkeyCapture: string;
  hotkeyBarToggle: string;
  asrMode: AsrMode;
  cloudLlmEnabled: boolean;
  telemetryEnabled: boolean;
  reduceMotion: MotionPreference;
  highContrast: boolean;
  colorVisionFriendly: boolean;
  fontScale: number;
  theme: ThemeMode;
  barVisible: boolean;
  hideBarOnFullscreen: boolean;
  closeBehavior: CloseBehavior;
  ageGate: AgeGate;
  locale: string;
}

export type SettingsPatch = Partial<
  Pick<
    AppSettings,
    | "tone"
    | "notificationsEnabled"
    | "dayCloseTime"
    | "breakReminderEnabled"
    | "hotkeyCapture"
    | "hotkeyBarToggle"
    | "asrMode"
    | "cloudLlmEnabled"
    | "telemetryEnabled"
    | "reduceMotion"
    | "highContrast"
    | "colorVisionFriendly"
    | "fontScale"
    | "theme"
    | "barVisible"
    | "hideBarOnFullscreen"
    | "closeBehavior"
  >
>;

export type ConsentId = "sensitive_health" | "cloud_llm" | "cloud_asr" | "telemetry";

export interface ConsentState {
  consentId: ConsentId;
  version: string;
  granted: boolean;
  grantedAt?: IsoTimestamp | null;
}

// ── 模型连接与规划对话（技术方案 §3.3）─────────────────────────────────────

export type LlmProtocol = "openai_compat" | "anthropic_messages";

/** 设置页列表使用的配置摘要：**只有 hasApiKey，永远没有 Key 本身**。 */
export interface LlmProfileSummary {
  id: string;
  name: string;
  protocol: LlmProtocol;
  /** 必须包含 API 前缀（如 `https://api.openai.com/v1`）。 */
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  active: boolean;
}

/**
 * 保存配置的输入。
 *
 * - `id = null/undefined` 表示新建；
 * - `apiKey = null/undefined` 表示更新时保留旧 Key（新建时必须给出）。
 */
export interface LlmProfileInput {
  id?: string | null;
  name: string;
  protocol: LlmProtocol;
  baseUrl: string;
  model: string;
  apiKey?: string | null;
}

export interface LlmTestResult {
  ok: boolean;
  latencyMs: number;
  model: string;
  protocol: LlmProtocol;
}

export type ChatRole = "user" | "assistant";

export interface ChatTurn {
  role: ChatRole;
  text: string;
}

export interface PlanChatCandidate {
  taskId: TaskId;
  title: string;
  estMin?: number | null;
}

/**
 * 今日上下文。`capacityMin` 会由服务端按 `energy` 重算并忽略客户端值，
 * 前端填写只是为了本地展示一致。
 */
export interface PlanChatContext {
  energy: EnergyLevel;
  capacityMin: number;
  candidates: PlanChatCandidate[];
  selected: PlanItemInput[];
}

/** 前端持有全量会话；首条与末条必须是 `user`。 */
export interface PlanChatRequest {
  messages: ChatTurn[];
  context: PlanChatContext;
}

export interface PlanDraft {
  items: PlanItemInput[];
  note?: string | null;
}

export interface PlanChatReply {
  reply: string;
  draft?: PlanDraft | null;
  /** 草稿被拒时的 i18n key（`error.plan_draft_invalid`）；回复仍然有效。 */
  draftErrorKey?: string | null;
  roundsToday: number;
}

export interface PlanChatStatus {
  roundsToday: number;
  day: DateString;
  /** 当前后端是否有可用的聊天运行时（配置、启用项或环境变量兜底）。 */
  available: boolean;
  /**
   * 是否有用户显式启用（或环境变量兜底）的模型来源。
   *
   * 与 `available` 的区别：启用项构建失败时 `configured = true && available = false`；
   * 仅环境变量部署时两者都为 `true`（快照 `llmActiveId` 为空也不代表未配置）。
   */
  configured: boolean;
}

/**
 * 契约补充（已在 03-code/frontend-needs.md 记录）：`settings_get` 除设置本身外
 * 还应带回授权状态；否则重启后隐私页无法显示“已同意/未同意”，会重复询问。
 * 旧后端只返回 AppSettings 时前端保持空授权表，功能可降级。
 */
export interface SettingsSnapshot extends AppSettings {
  consents?: Partial<Record<ConsentId, ConsentState>>;
  /**
   * 当前同意文案版本，由后端下发。
   *
   * **必须**用它去调 `consent_set`，不要在前端再写一份常量——两边各写一份
   * 迟早漂移，而 `consent_set` 会校验版本，漂移的后果是同意永远存不进去、
   * 捕获主链路被 E010 永久卡死。
   */
  consentVersion?: string;
  /**
   * `privacy_delete_all` 要求的二次确认令牌，由后端下发。
   *
   * 和 `consentVersion` 同理：前端自己写一份，只要两边不一致，「删除全部数据」
   * 这个隐私承诺的唯一入口就会永远失败（曾经就是前端 `"DELETE-ALL"` vs
   * 后端 `"DELETE-ALL-DATA"`）。界面上「请输入 XXX」必须显示这个值。
   */
  deleteConfirmToken?: string;
  /** 模型配置摘要（无配置时为空数组；**永不包含 apiKey**）。 */
  llmProfiles?: LlmProfileSummary[];
  /** 当前启用的配置 id；停用时为 `null`。 */
  llmActiveId?: string | null;
}

/**
 * 危机判定结果（本地同步，永不联网）。
 *
 * 与后端 `routes::system::CrisisCheckResult` 一一对应（见 03-code/api-docs.md §10.1）。
 * 只区分「要不要给转介卡」，不暴露内部三档置信度——对外给一个模糊的
 * 「关注」档只会让用户猜「我算不算严重」，那是不负责任的。
 */
export interface CrisisCheckResult {
  verdict: "none" | "refer";
  /** 命中层级，便于排查与调参 */
  layer: "keyword" | "semantic" | "none";
  /** 命中时的转介文案；未命中不出现该字段 */
  referral?: string;
}

export interface ExportPath {
  format: "json" | "markdown";
  dest?: string | null;
}

export interface ExportResult {
  path: string;
  bytes: number;
  includesSensitive: boolean;
}

export interface DeleteConfirm {
  token: string;
  scope: "all";
}

export type WindowLabel = "main" | "capture" | "bar" | "settings";

/**
 * `window_show` 的可选交接载荷。
 *
 * 捕获窗点「改一下」时必须告诉主窗**拆解哪一条任务**；`window_show` 本身
 * 只在窗口之间切换，带不了参数，所以交接作为参数一起发过去，由后端
 * 广播 `breakdown://requested`。
 */
export type WindowHandoff = { kind: "breakdown"; taskId: TaskId };

/** `breakdown://requested` 的载荷。 */
export interface BreakdownRequestedPayload {
  taskId: TaskId;
}

export type Scalar = string | number | boolean;

export type TelemetryEventName =
  | "capture_submitted"
  | "session_finished"
  | "blocker_selected"
  | "ai_fallback"
  | "consent_shown"
  | "consent_decided"
  | "plan_confirmed"
  | "compassion_requested";

export type BarMode = "hidden" | "idle" | "running" | "paused" | "overtime" | "capture_hint";

export interface BarState {
  mode: BarMode;
  title?: string | null;
  remainingSec?: number | null;
  overtimeSec?: number | null;
  idleCount: number;
  /**
   * 契约补充（已在 03-code/frontend-needs.md 记录）：悬浮条只能调用
   * session_pause/resume/extend/finish，若没有活跃会话 id 就得额外调用
   * session_active（不在 bar capability 内）。由 bar://state 直接带回该 id。
   */
  sessionId?: SessionId | null;
}

export interface TaskChangedPayload {
  taskId: TaskId;
  /**
   * 变化后的状态；`"deleted"` 表示任务已被物理删除。
   *
   * `TaskStatus` 六态描述的是**存在的**任务；删除后任务已不存在，硬塞一个
   * `archived` 会让消费方以为还能查到它。所以这里显式扩一个删除态，
   * 消费方只需 refresh（当前唯一消费方式），不依赖具体值。
   */
  status: TaskStatus | "deleted";
}

export interface ConsentRequiredPayload {
  consentId: ConsentId;
  version: string;
  /** 后端实际会带；当前触发时机下恒为 false。消费方不要依赖它推断状态。 */
  granted?: boolean;
}

export interface CrisisTriggeredPayload {
  route: "referral";
}

export interface SettingsChangedPayload {
  keys: string[];
  /**
   * 变更原因。目前只有 `"delete_all"`：全库清空后任务、计划、会话都失效，
   * 消费方据此做整块刷新，而不是只重载设置。
   */
  reason?: "delete_all";
}

export interface UpdateAvailablePayload {
  version: string;
}

/** 44 条 wire 命令名（与 §3.3.9 表逐项一致）。 */
export const IPC_COMMAND_NAMES = [
  "capture_submit",
  "capture_draft_get",
  "capture_draft_save",
  "task_list",
  "task_get",
  "task_update",
  "task_archive",
  "task_delete",
  "breakdown_begin",
  "breakdown_regenerate",
  "breakdown_apply",
  "breakdown_cancel",
  "session_start",
  "session_pause",
  "session_resume",
  "session_finish",
  "session_extend",
  "session_active",
  "blocker_options",
  "blocker_apply",
  "plan_get",
  "plan_set_energy",
  "plan_set_items",
  "plan_replan",
  "evidence_list",
  "review_day",
  "compassion_get",
  "time_overview",
  "settings_get",
  "settings_set",
  "consent_set",
  "llm_profile_save",
  "llm_profile_delete",
  "llm_profile_activate",
  "llm_test_connection",
  "plan_chat_status",
  "plan_chat_send",
  "privacy_export",
  "privacy_delete_all",
  "crisis_check",
  "bar_toggle",
  "window_show",
  "window_close_action",
  "telemetry_event",
] as const;

export type IpcCommandName = (typeof IPC_COMMAND_NAMES)[number];

async function call<T>(command: IpcCommandName, args?: Record<string, unknown>): Promise<T> {
  const generation = dataGeneration();
  // 清库事件先于删除命令回包；该命令本身必须仍能报告删除成功。
  if (command === "privacy_delete_all") return getTransport().invoke<T>(command, args);
  try {
    const result = await getTransport().invoke<T>(command, args);
    assertDataGeneration(generation);
    return result;
  } catch (caught) {
    assertDataGeneration(generation);
    throw caught;
  }
}

export const ipc = {
  // capture.*
  captureSubmit: (req: CaptureRequest) => call<CaptureResult>("capture_submit", { req }),
  captureDraftGet: () => call<Draft | null>("capture_draft_get"),
  captureDraftSave: (draft: Draft) => call<void>("capture_draft_save", { draft }),

  // task.*
  taskList: (filter: TaskFilter = {}) => call<Task[]>("task_list", { filter }),
  taskGet: (id: TaskId) => call<Task>("task_get", { id }),
  taskUpdate: (id: TaskId, patch: TaskPatch) => call<Task>("task_update", { id, patch }),
  taskArchive: (id: TaskId) => call<void>("task_archive", { id }),
  taskDelete: (id: TaskId) => call<void>("task_delete", { id }),

  // breakdown.*
  breakdownBegin: (taskId: TaskId, granularity: Granularity, opts: { allowCloud: boolean }) =>
    call<BreakdownStart>("breakdown_begin", { taskId, granularity, opts }),
  breakdownRegenerate: (taskId: TaskId, hint?: string) =>
    call<BreakdownStart>("breakdown_regenerate", { taskId, hint: hint ?? null }),
  breakdownApply: (taskId: TaskId, steps: Step[]) =>
    call<Task>("breakdown_apply", { taskId, steps }),
  breakdownCancel: (requestId: string) => call<void>("breakdown_cancel", { requestId }),

  // session.*
  sessionStart: (taskId: TaskId, stepIndex: number, plannedMin: number, expectedActiveId?: SessionId | null) =>
    call<Session>("session_start", { taskId, stepIndex, plannedMin, expectedActiveId }),
  sessionPause: (id: SessionId) => call<Session>("session_pause", { id }),
  sessionResume: (id: SessionId) => call<Session>("session_resume", { id }),
  sessionFinish: (id: SessionId, outcome: FinishOutcome) =>
    call<Session>("session_finish", { id, outcome }),
  sessionExtend: (id: SessionId, addMin: 5 | 10) =>
    call<Session>("session_extend", { id, addMin }),
  sessionActive: () => call<Session | null>("session_active"),

  // blocker.*
  blockerOptions: (taskId: TaskId) => call<BlockerOption[]>("blocker_options", { taskId }),
  blockerApply: (taskId: TaskId, blocker: BlockerType, choice?: string) =>
    call<Intervention>("blocker_apply", { taskId, blocker, choice: choice ?? null }),

  // plan.*
  planGet: (date: DateString) => call<DayPlan | null>("plan_get", { date }),
  planSetEnergy: (date: DateString, level: EnergyLevel) =>
    call<DayPlan>("plan_set_energy", { date, level }),
  planSetItems: (date: DateString, items: PlanItemInput[]) =>
    call<DayPlan>("plan_set_items", { date, items }),
  planReplan: (date: DateString, newEnergy: EnergyLevel) =>
    call<PlanSuggestion>("plan_replan", { date, newEnergy }),

  // review.*
  evidenceList: (range: DateRange) => call<EvidenceEvent[]>("evidence_list", { range }),
  reviewDay: (date: DateString) => call<DayReview>("review_day", { date }),
  compassionGet: (ctx: CompassionCtx) => call<CompassionUtterance>("compassion_get", { ctx }),

  // time.*
  timeOverview: (range: DateRange) => call<TimeOverview>("time_overview", { range }),

  // settings.*
  settingsGet: () => call<SettingsSnapshot>("settings_get"),
  settingsSet: (patch: SettingsPatch) => call<AppSettings>("settings_set", { patch }),
  consentSet: (consentId: ConsentId, version: string, granted: boolean) =>
    call<ConsentState>("consent_set", { consentId, version, granted }),

  // llm.*（设置窗）
  llmProfileSave: (input: LlmProfileInput) =>
    call<LlmProfileSummary>("llm_profile_save", { input }),
  llmProfileDelete: (id: string) => call<void>("llm_profile_delete", { id }),
  llmProfileActivate: (id: string | null) =>
    call<void>("llm_profile_activate", { id }),
  llmTestConnection: (id: string) => call<LlmTestResult>("llm_test_connection", { id }),

  // plan chat.*（主窗）
  planChatStatus: () => call<PlanChatStatus>("plan_chat_status"),
  planChatSend: (req: PlanChatRequest) => call<PlanChatReply>("plan_chat_send", { req }),

  // privacy.*
  privacyExport: (dest: ExportPath, includeSensitive: boolean) =>
    call<ExportResult>("privacy_export", { dest, includeSensitive }),
  privacyDeleteAll: (confirm: DeleteConfirm) => call<void>("privacy_delete_all", { confirm }),

  // system.*
  crisisCheck: (text: string) => call<CrisisCheckResult>("crisis_check", { text }),
  barToggle: (visible: boolean) => call<boolean>("bar_toggle", { visible }),
  windowShow: (label: WindowLabel, handoff?: WindowHandoff | null) =>
    call<void>("window_show", { label, handoff: handoff ?? null }),
  windowCloseAction: (action: CloseAction, remember: boolean) =>
    call<void>("window_close_action", { action, remember }),
  telemetryEvent: (name: TelemetryEventName, props: Record<string, Scalar>) =>
    call<void>("telemetry_event", { name, props }),
} as const;

export type Ipc = typeof ipc;

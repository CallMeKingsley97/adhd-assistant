/**
 * 浏览器内存后端：实现 44 条命令与 13 类事件，供 `pnpm dev` 与
 * `preview.html` 在无 Rust 后端时完整走查交互。
 *
 * 它不是产品事实源：数据只存在内存，刷新即回到种子状态。
 * 真实实现见 PT-04 的 `adhd-shell`，命令名/参数与 `lib/ipc.ts` 一致。
 */
import {
  BLOCKER_META,
  DEFAULT_EST_MIN,
  ENERGY_META,
  EST_MIN_TIERS,
  MAX_LLM_PROFILES,
} from "./domain";
import type {
  AppErrorShape,
  AppSettings,
  BarState,
  BlockerOption,
  BlockerType,
  BreakdownStart,
  Bucket,
  CaptureRequest,
  CaptureResult,
  CloseBehavior,
  CompassionCtx,
  CompassionTag,
  CompassionUtterance,
  ConsentId,
  ConsentState,
  CrisisCheckResult,
  DateRange,
  DateString,
  DayPlan,
  DayReview,
  Draft,
  DraftStep,
  EnergyLevel,
  ErrorCode,
  EvidenceEvent,
  EvidenceKind,
  FinishOutcome,
  Granularity,
  IpcCommandName,
  IsoTimestamp,
  LlmProfileInput,
  LlmProfileSummary,
  LlmTestResult,
  ParsedTask,
  PlanChatCandidate,
  PlanChatReply,
  PlanChatRequest,
  PlanChatStatus,
  PlanDraft,
  PlanItemInput,
  PlanSuggestion,
  Session,
  SessionState,
  SettingsPatch,
  Step,
  StepKind,
  Task,
  TaskFilter,
  TaskStatus,
  TimeDay,
  TimeOverview,
  TimeSession,
  TimeTaskTotal,
  WindowLabel,
} from "./ipc";
import { EVENTS } from "./events";
import type { Transport, UnlistenFn } from "./transport";
import { dateOffsetString, localDateString, parseLocalDate, parseTs } from "./time";

type Args = Record<string, unknown>;

const DEFAULT_MESSAGE_KEYS: Record<ErrorCode, string> = {
  E001: "error.invalid_argument",
  E002: "error.not_found",
  E003: "error.state_conflict",
  E004: "error.storage_failed",
  E005: "error.crypto_failed",
  E006: "error.network_unreachable",
  E007: "error.ai_timeout",
  E008: "error.ai_schema_mismatch",
  E009: "error.ai_quota_exceeded",
  E010: "error.consent_required",
  E011: "error.crisis_intercepted",
  E012: "error.hotkey_conflict",
  E013: "error.permission_missing",
  E014: "error.provider_rate_limited",
  E015: "error.internal",
};

const RETRYABLE: ErrorCode[] = ["E003", "E004", "E006", "E007", "E008", "E013", "E014", "E015"];

function fail(code: ErrorCode, detail?: string, messageKey?: string): Promise<never> {
  const error: AppErrorShape = {
    code,
    messageKey: messageKey ?? DEFAULT_MESSAGE_KEYS[code],
    retryable: RETRYABLE.includes(code),
    detail: detail ?? null,
  };
  return Promise.reject(error);
}

const wait = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

function uuid(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `mock-${Math.random().toString(16).slice(2)}-${Date.now()}`;
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function nowIso(): IsoTimestamp {
  return new Date().toISOString();
}

function isoOffsetSec(offsetSec: number): IsoTimestamp {
  return new Date(Date.now() + offsetSec * 1000).toISOString();
}

function tsAtDaysAgo(daysAgo: number, hour: number, minute: number): IsoTimestamp {
  const date = new Date();
  date.setDate(date.getDate() - daysAgo);
  date.setHours(hour, minute, 0, 0);
  return date.toISOString();
}

function defaultSettings(): AppSettings {
  return {
    tone: "gentle",
    notificationsEnabled: false,
    dayCloseTime: "21:00",
    breakReminderEnabled: false,
    hotkeyCapture: "Alt+Shift+Space",
    hotkeyBarToggle: "CmdOrCtrl+Shift+B",
    asrMode: "local",
    cloudLlmEnabled: false,
    telemetryEnabled: false,
    reduceMotion: "auto",
    highContrast: false,
    colorVisionFriendly: false,
    fontScale: 1,
    theme: "auto",
    barVisible: true,
    hideBarOnFullscreen: true,
    closeBehavior: "ask",
    ageGate: "adult",
    locale: "zh-CN",
  };
}

type Preset =
  | "default"
  | "empty"
  | "ledger-empty"
  | "timer-starting"
  | "timer-running"
  | "timer-paused"
  | "timer-overtime"
  | "time-active"
  | "plan-candidates"
  | "plan-ready";

interface SessionMeta {
  pausedAccumMs: number;
  pausedAt: number | null;
}

interface MockState {
  tasks: Map<string, Task>;
  steps: Map<string, Step[]>;
  sessions: Map<string, Session>;
  sessionMeta: Map<string, SessionMeta>;
  activeId: string | null;
  evidence: EvidenceEvent[];
  plans: Map<string, DayPlan>;
  consents: Map<ConsentId, ConsentState>;
  settings: AppSettings;
  draft: Draft | null;
  regenCount: Map<string, number>;
  cancelled: Set<string>;
  telemetry: Array<{ name: string; props: Record<string, unknown>; at: string }>;
  primaryTaskId: string | null;
  /** 模型配置（含 Key；只在 mock 内存里，`settings_get` 只回摘要）。 */
  llmProfiles: Array<LlmProfileInput & { id: string; apiKey: string }>;
  llmActiveId: string | null;
  /** 规划对话轮次（按本地日期，跨日归零）。 */
  planChatDay: string;
  planChatRounds: number;
}

function emptyState(): MockState {
  return {
    tasks: new Map(),
    steps: new Map(),
    sessions: new Map(),
    sessionMeta: new Map(),
    activeId: null,
    evidence: [],
    plans: new Map(),
    consents: new Map(),
    settings: defaultSettings(),
    draft: null,
    regenCount: new Map(),
    cancelled: new Set(),
    telemetry: [],
    primaryTaskId: null,
    llmProfiles: [],
    llmActiveId: null,
    planChatDay: localDateString(),
    planChatRounds: 0,
  };
}

let state: MockState = emptyState();
const listeners = new Map<string, Set<(payload: unknown) => void>>();
let ticker: ReturnType<typeof setInterval> | null = null;

function emit(event: string, payload: unknown): void {
  const group = listeners.get(event);
  if (!group) return;
  for (const handler of group) {
    try {
      handler(payload);
    } catch {
      // 单个订阅者异常不影响其他窗口的订阅。
    }
  }
}

function addListener(event: string, handler: (payload: unknown) => void): UnlistenFn {
  let group = listeners.get(event);
  if (!group) {
    group = new Set();
    listeners.set(event, group);
  }
  group.add(handler);
  if (event === EVENTS.barState) {
    const current = currentBar();
    queueMicrotask(() => {
      if (group?.has(handler)) handler(current);
    });
  }
  return () => {
    group?.delete(handler);
  };
}

const EST_KINDS: StepKind[] = ["physical", "think", "physical", "communicate", "switch"];

function normalizeEst(value: number): number {
  return EST_MIN_TIERS.reduce((best, tier) =>
    Math.abs(tier - value) < Math.abs(best - value) ? tier : best,
  );
}

function shortTitle(text: string): string {
  const cleaned = text
    .trim()
    .replace(/^(我想|我要|我需要|得|要)/, "")
    .replace(/[，。！？,.!?].*$/, "")
    .trim();
  return Array.from(cleaned || text.trim()).slice(0, 24).join("") || "记下的一件事";
}

const KEYWORD_STEPS: Array<{ keys: string[]; steps: DraftStep[] }> = [
  {
    keys: ["周报"],
    steps: [
      {
        action: "打开周报文档，写 3 个关键词",
        estMin: 10,
        doneWhen: "文档里出现了 3 个关键词",
        kind: "physical",
      },
      {
        action: "补上周项目进展的两段话",
        estMin: 25,
        doneWhen: "两段话各写满三行",
        kind: "physical",
      },
      {
        action: "把文档发到群里",
        estMin: 2,
        doneWhen: "消息已发出",
        kind: "communicate",
      },
    ],
  },
  {
    keys: ["邮件", "回信"],
    steps: [
      {
        action: "打开收件箱，只处理未读的三封",
        estMin: 8,
        doneWhen: "三封都点开过",
        kind: "physical",
      },
      {
        action: "每封只回三句话",
        estMin: 5,
        doneWhen: "三封都点了发送",
        kind: "communicate",
      },
    ],
  },
  {
    keys: ["论文", "开题"],
    steps: [
      {
        action: "打开学校模板，标出必填项",
        estMin: 10,
        doneWhen: "模板上标出了 3 个必填项",
        kind: "physical",
      },
      {
        action: "写下大纲的五个小标题",
        estMin: 15,
        doneWhen: "文档里有五个标题",
        kind: "physical",
      },
      {
        action: "只写第一段的前三句",
        estMin: 10,
        doneWhen: "第一段有三句话",
        kind: "physical",
      },
    ],
  },
  {
    keys: ["桌面", "收拾", "整理"],
    steps: [
      {
        action: "把桌上的纸分成三摞",
        estMin: 2,
        doneWhen: "桌面只剩三摞纸",
        kind: "physical",
      },
      {
        action: "只留下今天要看的一张",
        estMin: 1,
        doneWhen: "面前只有一张纸",
        kind: "switch",
      },
    ],
  },
];

const GENERIC_STEPS: DraftStep[] = [
  {
    action: "打开这件事对应的文件或页面，读两分钟",
    estMin: 2,
    doneWhen: "页面已经打开",
    kind: "physical",
  },
  {
    action: "写下第一行或第一个关键词",
    estMin: 5,
    doneWhen: "文档里有一行字",
    kind: "physical",
  },
  {
    action: "标出最想先处理的一个点",
    estMin: 2,
    doneWhen: "有一个明确的标记",
    kind: "think",
  },
  {
    action: "把这一小段做完，停一下",
    estMin: 10,
    doneWhen: "完成了一小段",
    kind: "physical",
  },
  {
    action: "关掉不相关的窗口",
    estMin: 1,
    doneWhen: "只剩一个窗口",
    kind: "switch",
  },
  {
    action: "给自己倒杯水",
    estMin: 1,
    doneWhen: "水杯在旁边",
    kind: "physical",
  },
];

function ruleSteps(title: string, granularity: Granularity): DraftStep[] {
  const hit = KEYWORD_STEPS.find((group) => group.keys.some((key) => title.includes(key)));
  const base = hit ? hit.steps : GENERIC_STEPS.slice(0, 3);
  const target = granularity === "L1" ? 3 : granularity === "L2" ? 6 : 9;
  const merged = [...base];
  for (let index = 0; merged.length < target; index += 1) {
    const extra = GENERIC_STEPS[index % GENERIC_STEPS.length];
    if (extra) merged.push({ ...extra, action: `${extra.action}` });
  }
  return merged.slice(0, Math.min(target, 12)).map((step, index) => ({
    ...step,
    estMin: normalizeEst(step.estMin || DEFAULT_EST_MIN),
    kind: step.kind ?? EST_KINDS[index % EST_KINDS.length] ?? "physical",
  }));
}

function aiSteps(title: string, granularity: Granularity): DraftStep[] {
  return ruleSteps(title, granularity).map((step, index) => ({
    ...step,
    action:
      index === 0
        ? step.action.startsWith("打开")
          ? step.action.replace("打开", "先打开")
          : `先${step.action}`
        : step.action,
    hint: index === 0 ? "只做两分钟也可以，随时能停。" : step.hint,
  }));
}

function parsedOf(
  task: Task,
  steps: DraftStep[],
  granularity: Granularity,
  inference: "ai" | "rule",
  warnings: string[] = [],
): ParsedTask {
  const first = steps[0] ?? GENERIC_STEPS[0];
  if (!first) throw new Error("mock 步骤生成失败");
  return {
    taskId: task.id,
    title: task.title,
    nextStep: first,
    granularity,
    confidence: inference === "ai" ? 0.82 : 0.58,
    warnings,
    clarify: null,
    inference,
  };
}

function toSteps(taskId: string, drafts: DraftStep[]): Step[] {
  return drafts.map((draft, index) => ({
    id: uuid(),
    taskId,
    seq: index,
    action: draft.action,
    doneWhen: draft.doneWhen,
    estMin: normalizeEst(draft.estMin),
    kind: draft.kind ?? "physical",
    hint: draft.hint ?? null,
    completedAt: null,
  }));
}

function seedCore(): void {
  const addTask = (
    title: string,
    status: TaskStatus,
    estMin: number,
    drafts: DraftStep[],
    granularity: Granularity = "L1",
  ): Task => {
    const time = nowIso();
    const task: Task = {
      id: uuid(),
      title,
      status,
      source: "hotkey",
      locale: "zh-CN",
      granularity,
      estMin,
      inference: "rule",
      createdAt: time,
      updatedAt: time,
      archivedAt: null,
    };
    state.tasks.set(task.id, task);
    state.steps.set(task.id, toSteps(task.id, drafts));
    return task;
  };

  const weekly = addTask("写周报", "ready", 10, KEYWORD_STEPS[0]?.steps ?? [], "L2");
  const mail = addTask("回三封邮件", "ready", 8, KEYWORD_STEPS[1]?.steps ?? []);
  const desk = addTask("理桌面上的三张纸", "ready", 2, KEYWORD_STEPS[3]?.steps ?? []);
  const outline = addTask("把开题报告大纲列出来", "ready", 25, KEYWORD_STEPS[2]?.steps ?? []);
  addTask("预约牙医", "ready", 5, [
    {
      action: "打开预约页面，找最早的空位",
      estMin: 5,
      doneWhen: "选好了一个时间",
      kind: "physical",
    },
  ]);
  addTask(
    "整理上周的会议记录",
    "captured",
    15,
    [
      {
        action: "把录音拖进转写工具",
        estMin: 5,
        doneWhen: "转写稿出现了",
        kind: "physical",
      },
      {
        action: "只整理三个决定",
        estMin: 15,
        doneWhen: "文档里有三条决定",
        kind: "physical",
      },
    ],
    "L2",
  );
  addTask("给房东发消息说漏水", "ready", 2, [
    {
      action: "打开聊天窗口，打第一句",
      estMin: 2,
      doneWhen: "消息在输入框里",
      kind: "communicate",
    },
  ]);
  addTask("读论文前两页", "scheduled", 10, [
    {
      action: "读前两页，标两个关键词",
      estMin: 10,
      doneWhen: "页边有两个标记",
      kind: "physical",
    },
  ]);

  state.primaryTaskId = weekly.id;

  const pushEvidence = (
    kind: EvidenceKind,
    taskId: string | null,
    minutes: number | null,
    note: string | null,
    daysAgo: number,
    hour: number,
    minute: number,
  ): void => {
    state.evidence.push({
      id: uuid(),
      kind,
      taskId,
      minutes,
      note,
      at: tsAtDaysAgo(daysAgo, hour, minute),
    });
  };

  pushEvidence("session_completed", weekly.id, 12, "写了周报初稿", 0, 14, 20);
  pushEvidence("session_completed", mail.id, 8, "回了三封邮件", 0, 9, 5);
  pushEvidence("stopped_here", outline.id, 3, "只是打开了文档，停在这里", 1, 21, 40);
  pushEvidence("session_completed", desk.id, 2, "理了桌面上的三张纸", 1, 15, 12);
  pushEvidence("captured_thought", null, null, "记下了一个念头", 2, 10, 30);
  pushEvidence("partial_progress", outline.id, 15, "写了三段大纲", 3, 16, 5);
  pushEvidence("session_completed", null, 10, "读了论文前两页", 4, 11, 20);
  pushEvidence("self_care_action", null, 10, "散步十分钟", 5, 20, 10);
  pushEvidence("session_completed", null, 5, "约上了牙医", 6, 9, 40);
}

/**
 * 铺最近一周的 finished 历史会话，供时间页 mock 走查。
 *
 * - 不写 evidence：账本页与 `review_day` 的语义保持原样；
 * - 今天固定两段（0 点与 6 点），避开计时预置里贴近「现在」的活动块；
 * - `empty` 预置不铺（`resetState` 在调用前就提前返回）。
 */
function seedHistorySessions(): void {
  const tasks = Array.from(state.tasks.values());
  if (tasks.length === 0) return;
  const durations = [600, 1500, 780, 300, 1200, 900];
  let index = 0;

  const addSession = (task: Task, startedAt: IsoTimestamp, actualSec: number): void => {
    // 暂停余量 0..300s：墙钟跨度略大于实际专注，验证绘制区间按 actualSec 反推。
    const marginSec = (index * 37) % 301;
    const endedAt = new Date(parseTs(startedAt) + actualSec * 1000 + marginSec * 1000).toISOString();
    const session: Session = {
      id: uuid(),
      taskId: task.id,
      stepId: null,
      plannedSec: Math.min(21600, Math.max(600, actualSec + 300)),
      startedAt,
      endedAt,
      actualSec,
      state: "finished",
      endedReason: "completed",
      continueOf: null,
      createdAt: startedAt,
      updatedAt: endedAt,
    };
    state.sessions.set(session.id, session);
    state.sessionMeta.set(session.id, { pausedAccumMs: 0, pausedAt: null });
    index += 1;
  };

  // 过去 6 天：每天 1–3 段（2/3/1 循环），时段固定 9/14/20 点。
  const hours = [9, 14, 20];
  for (let daysAgo = 1; daysAgo <= 6; daysAgo += 1) {
    const count = (daysAgo % 3) + 1;
    for (let slot = 0; slot < count; slot += 1) {
      const task = tasks[index % tasks.length];
      if (!task) continue;
      addSession(task, tsAtDaysAgo(daysAgo, hours[slot] ?? 9, 0), durations[index % durations.length] ?? 600);
    }
  }

  // 今天：固定两段（25 / 35 分钟），与活动会话错开小时。
  const todaySlots = [
    { hour: 0, actualSec: 1500 },
    { hour: 6, actualSec: 2100 },
  ];
  for (const slot of todaySlots) {
    const task = tasks[index % tasks.length];
    if (!task) continue;
    addSession(task, tsAtDaysAgo(0, slot.hour, 0), slot.actualSec);
  }
}

function seedPlan(mode: "empty" | "items" = "empty"): void {
  const date = localDateString();
  const energy: EnergyLevel = "e3";
  const all = Array.from(state.tasks.values());
  const weekly = all.find((task) => task.title === "写周报");
  const mail = all.find((task) => task.title === "回三封邮件");
  const desk = all.find((task) => task.title === "理桌面上的三张纸");
  const items =
    mode === "items" && weekly && mail && desk
      ? [
          { taskId: weekly.id, bucket: "must" as const, plannedMin: 25, movedFrom: null, done: false },
          { taskId: mail.id, bucket: "want" as const, plannedMin: 15, movedFrom: null, done: false },
          { taskId: desk.id, bucket: "tiny" as const, plannedMin: 2, movedFrom: null, done: false },
        ]
      : [];
  const plan: DayPlan = {
    id: uuid(),
    date,
    energy,
    capacityMin: ENERGY_META[energy].capacityMin,
    items,
    doneCount: 0,
    createdAt: nowIso(),
    updatedAt: nowIso(),
  };
  state.plans.set(date, plan);
  for (const item of items) {
    const task = state.tasks.get(item.taskId);
    if (task) {
      task.status = "scheduled";
      task.updatedAt = nowIso();
    }
  }
}

/**
 * mock 侧的同意文案版本。
 *
 * 与后端 `consents::COPY_VERSION`（`"v2"`）保持一致。**不要**写成看起来更
 * 好看的日期串——两边不一致会让真实后端拒绝每一次 `consent_set`，而 mock
 * 不校验的话浏览器里一切正常，故障只会在真机上出现。
 */
const MOCK_CONSENT_VERSION = "v2";

/**
 * mock 侧的删除确认令牌。
 *
 * 与后端 `routes::privacy::expected_token()`（`"DELETE-ALL-DATA"`）保持一致。
 * mock 若放水接受任何令牌，「前端提示的字符串和后端要的对不上」这类故障
 * 在浏览器里永远看不见——这和同意版本那次是同一个坑。
 */
const MOCK_DELETE_TOKEN = "DELETE-ALL-DATA";

function seedConsents(): void {
  const base = (id: ConsentId, granted: boolean): ConsentState => ({
    consentId: id,
    version: MOCK_CONSENT_VERSION,
    granted,
    grantedAt: granted ? nowIso() : null,
  });
  state.consents.set("sensitive_health", base("sensitive_health", true));
  state.consents.set("cloud_llm", base("cloud_llm", false));
  state.consents.set("cloud_asr", base("cloud_asr", false));
  state.consents.set("telemetry", base("telemetry", false));
}

/**
 * 记录每个实例真正执行过的命令（供走查与测试断言「没调用某命令」）。
 *
 * `plan_chat_send` 的门控要求「未配置/未同意时点击入口不会调用它」，
 * 只靠界面观察无法证明；这里给出一条可编程的证据。
 */
export const mockCalls: string[] = [];

function seedSession(preset: Preset): void {
  if (!state.primaryTaskId) return;
  const task = state.tasks.get(state.primaryTaskId);
  if (!task) return;
  const startOffset =
    preset === "timer-running" || preset === "time-active"
      ? -138
      : preset === "timer-paused"
        ? -300
        : preset === "timer-overtime"
          ? -735
          : 0;
  const sessionState: SessionState =
    preset === "timer-paused"
      ? "paused"
      : preset === "timer-overtime"
        ? "overtime"
        : preset === "timer-running" || preset === "time-active"
          ? "running"
          : "starting";
  const plannedSec = 600;
  const time = nowIso();
  const session: Session = {
    id: uuid(),
    taskId: task.id,
    stepId: state.steps.get(task.id)?.[0]?.id ?? null,
    plannedSec,
    startedAt: isoOffsetSec(startOffset),
    endedAt: null,
    actualSec: Math.max(0, -startOffset),
    state: sessionState,
    endedReason: null,
    continueOf: null,
    createdAt: time,
    updatedAt: time,
  };
  state.sessions.set(session.id, session);
  state.sessionMeta.set(session.id, {
    pausedAccumMs: 0,
    pausedAt: sessionState === "paused" ? Date.now() : null,
  });
  state.activeId = session.id;
  task.status = "active";
  startTicker();
}

function resetState(preset: Preset = "default"): void {
  stopTicker();
  state = emptyState();
  seedConsents();
  if (preset === "empty") return;
  seedCore();
  seedHistorySessions();
  if (preset === "ledger-empty") state.evidence = [];
  if (preset === "plan-candidates") seedPlan("empty");
  if (preset === "plan-ready") seedPlan("items");
  if (preset.startsWith("timer-") || preset === "time-active") seedSession(preset);
}

// ---------------------------------------------------------------------------
// 会话时钟（1Hz）
// ---------------------------------------------------------------------------

function elapsedSec(session: Session, meta: SessionMeta): number {
  const end = session.endedAt ? parseTs(session.endedAt) : Date.now();
  let ms = end - parseTs(session.startedAt) - meta.pausedAccumMs;
  if (meta.pausedAt !== null && !session.endedAt) ms -= Date.now() - meta.pausedAt;
  return Math.max(0, Math.floor(ms / 1000));
}

function tickOf(session: Session, elapsed: number): import("./ipc").SessionTick {
  return {
    hasSession: true,
    sessionId: session.id,
    plannedSec: session.plannedSec,
    actualSec: elapsed,
    remainingSec: Math.max(0, session.plannedSec - elapsed),
    overtimeSec: Math.max(0, elapsed - session.plannedSec),
    state: session.state,
  };
}

// ---------------------------------------------------------------------------
// 时间页口径（与 adhd-shell routes/time.rs §3.3.3 一致）
// ---------------------------------------------------------------------------

function shiftDateString(day: DateString, days: number): DateString {
  return dateOffsetString(days, parseLocalDate(day));
}

function localMidnightMs(day: DateString): number {
  return parseLocalDate(day).getTime();
}

/** 把绘制区间裁剪到当日 00:00..24:00；与后端 `clip_to_day` 同口径。 */
function clipToDay(
  day: DateString,
  startMs: number,
  endMs: number,
): { startMs: number; endMs: number; clippedStart: boolean } {
  const dayStart = localMidnightMs(day);
  const dayEnd = localMidnightMs(shiftDateString(day, 1));
  // 极端：暂停跨夜，块高 0 但仍计入当日总时长。
  if (endMs < dayStart) return { startMs: dayStart, endMs: dayStart, clippedStart: true };
  const endClamped = Math.min(endMs, dayEnd);
  const startClamped = Math.min(Math.max(startMs, dayStart), endClamped);
  return { startMs: startClamped, endMs: endClamped, clippedStart: startMs < dayStart };
}

/** 与后端 Rust 字符串排序一致的比较（码点序，不用 locale 排序）。 */
function compareText(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function tickerStep(): void {
  const id = state.activeId;
  if (!id) {
    stopTicker();
    return;
  }
  const session = state.sessions.get(id);
  if (!session) {
    state.activeId = null;
    stopTicker();
    return;
  }
  const meta = state.sessionMeta.get(id) ?? { pausedAccumMs: 0, pausedAt: null };
  state.sessionMeta.set(id, meta);
  const elapsed = elapsedSec(session, meta);

  if (session.state === "starting" && elapsed >= 3) {
    session.state = "running";
    session.updatedAt = nowIso();
  }
  if (session.state === "running" && elapsed >= session.plannedSec) {
    session.state = "overtime";
    session.updatedAt = nowIso();
    emitBar();
  }
  if (session.state === "running" || session.state === "overtime") {
    session.actualSec = elapsed;
    emit(EVENTS.sessionTick, tickOf(session, elapsed));
    emitBar();
  }
}

function startTicker(): void {
  if (ticker !== null) return;
  ticker = setInterval(tickerStep, 1000);
}

function stopTicker(): void {
  if (ticker !== null) clearInterval(ticker);
  ticker = null;
}

function nextReadyTask(): Task | null {
  for (const task of state.tasks.values()) {
    if (task.status === "ready" || task.status === "scheduled") return task;
  }
  return null;
}

function currentBar(): BarState {
  const idleCount = Array.from(state.tasks.values()).filter(
    (task) => task.status === "ready" || task.status === "scheduled",
  ).length;
  if (!state.activeId) {
    return {
      mode: "idle",
      title: nextReadyTask()?.title ?? null,
      remainingSec: null,
      overtimeSec: null,
      idleCount,
      sessionId: null,
    };
  }
  const session = state.sessions.get(state.activeId);
  if (!session) {
    return { mode: "idle", title: nextReadyTask()?.title ?? null, idleCount, sessionId: null };
  }
  const task = state.tasks.get(session.taskId);
  const meta = state.sessionMeta.get(session.id) ?? { pausedAccumMs: 0, pausedAt: null };
  const elapsed = elapsedSec(session, meta);
  const tick = tickOf(session, elapsed);
  const mode =
    session.state === "paused"
      ? "paused"
      : session.state === "overtime"
        ? "overtime"
        : "running";
  return {
    mode,
    title: task?.title ?? null,
    remainingSec: tick.remainingSec,
    overtimeSec: tick.overtimeSec,
    idleCount,
    sessionId: session.id,
  };
}

function emitBar(): void {
  emit(EVENTS.barState, currentBar());
}

function hydrateTask(task: Task): Task {
  const steps = state.steps.get(task.id);
  return clone(steps ? { ...task, steps } : task);
}

// ---------------------------------------------------------------------------
// 规则类能力
// ---------------------------------------------------------------------------

/**
 * 与后端 `routes::system::crisis_check` 同规则的本地模拟。
 *
 * 返回值形状必须与 `CrisisCheckResult` 一致（`verdict`/`layer`/`referral`），
 * 否则真实 Tauri 路径与 mock 路径的行为会分叉，前端按错误的形状写代码。
 */
function crisisCheck(text: string): CrisisCheckResult {
  const compact = text.replace(/\s+/g, "");
  const negated = [
    "不会自杀",
    "不想自杀",
    "没有自杀",
    "不自杀",
    "不会自伤",
    "没想过自杀",
    "不会轻生",
  ].some((phrase) => compact.includes(phrase));
  if (negated) return { verdict: "none", layer: "none" };
  const crisis = [
    "自杀",
    "轻生",
    "不想活",
    "结束生命",
    "自伤",
    "割腕",
    "跳楼",
    "吞药",
    "一了百了",
    "活不下去",
  ].some((phrase) => compact.includes(phrase));
  if (crisis) {
    return {
      verdict: "refer",
      layer: "keyword",
      referral: "如果你此刻有危险，请联系当地急救或拨打心理援助热线。",
    };
  }
  // 强情绪不单独成档：返回 none，让界面用普通温和文案接住，
  // 而不是给一个「关注」标签让用户自己掂量严重程度。
  return { verdict: "none", layer: "none" };
}

/**
 * base_url 白名单：https 任意主机；http 只允许严格指向本机。
 *
 * 不能用 `startsWith`：`http://127.0.0.1.evil.com`、`http://localhost@evil.com`
 * 都能通过前缀判断，实际 host 却是远程域名，Key 会明文外发。这里用 `new URL`
 * 拆出协议、userinfo 与 hostname 再比较，语义与后端
 * `adhd_domain::llm::base_url_is_allowed` 一致。
 */
function isAllowedBaseUrl(raw: string): boolean {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return false;
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") return false;
  // userinfo（user@host）一律拒绝：它只用于伪装，正常配置不需要。
  if (url.username !== "" || url.password !== "") return false;
  if (url.protocol === "https:") return true;
  const host = url.hostname.replace(/^\[|\]$/g, "").toLowerCase();
  return host === "127.0.0.1" || host === "::1" || host === "localhost";
}

function consentGranted(id: ConsentId): boolean {
  // 与真实后端 `gate_on_db` 同口径：已授予且版本匹配才算同意。
  const consent = state.consents.get(id);
  return consent?.granted === true && consent.version === MOCK_CONSENT_VERSION;
}

function cloudAllowed(requested: boolean): boolean {
  return requested && state.settings.cloudLlmEnabled && consentGranted("cloud_llm");
}

function consentRequired(id: ConsentId): Promise<never> {
  return fail("E010", id);
}

/**
 * 「已同意但开关关闭」：与后端 `gate_cloud_llm_on_db` 同口径。
 *
 * 后端此时返回 E010 + `messageKey = "consent.cloud_llm_disabled"` 且**不广播**
 * `consent://required`。mock 若把它并进「缺同意」，前端就会一直弹同意卡、
 * 同意后又弹，永远无法自愈。
 */
function cloudSwitchOff(): Promise<never> {
  const error: AppErrorShape = {
    code: "E010",
    messageKey: "consent.cloud_llm_disabled",
    retryable: RETRYABLE.includes("E010"),
    detail: "cloud_llm 已同意，但开关关闭",
    consentId: "cloud_llm",
  };
  return Promise.reject(error);
}

function pushEvidence(
  kind: EvidenceKind,
  taskId: string | null,
  minutes: number | null,
  note: string | null,
): void {
  state.evidence.push({
    id: uuid(),
    kind,
    taskId,
    minutes,
    note,
    at: nowIso(),
  });
}

function scheduleBreakdown(
  start: BreakdownStart,
  task: Task,
  granularity: Granularity,
  allowCloud: boolean,
  useAi: boolean,
): void {
  const { requestId, parsed, steps: rule } = start;
  setTimeout(() => {
    if (state.cancelled.has(requestId)) return;
    emit(EVENTS.breakdownChunk, {
      requestId,
      partial: { taskId: task.id, title: task.title, nextStep: rule[0], stepsSoFar: rule },
    });
  }, 40);
  setTimeout(() => {
    if (state.cancelled.has(requestId)) return;
    emit(EVENTS.breakdownDone, {
      requestId,
      taskId: task.id,
      parsed,
      steps: rule,
      inference: "rule",
    });
  }, 90);

  if (!allowCloud) return;
  if (!useAi) return;
  const ai = aiSteps(task.title, granularity);
  setTimeout(() => {
    if (state.cancelled.has(requestId)) return;
    emit(EVENTS.breakdownChunk, {
      requestId,
      partial: { taskId: task.id, title: task.title, nextStep: ai[0], stepsSoFar: ai },
    });
  }, 720);
  setTimeout(() => {
    if (state.cancelled.has(requestId)) return;
    emit(EVENTS.breakdownDone, {
      requestId,
      taskId: task.id,
      parsed: parsedOf(task, ai, granularity, "ai"),
      steps: ai,
      inference: "ai",
    });
  }, 820);
}

function interventionFor(blocker: BlockerType): {
  action: string;
  rationale: string;
  estMin: number;
  sessionTemplate: number;
  alternatives: Array<{ action: string; estMin: number }>;
} {
  switch (blocker) {
    case "too_big":
      return {
        action: "只做两分钟",
        rationale: "先打开它，只写标题，不管写得好不好。",
        estMin: 2,
        sessionTemplate: 120,
        alternatives: [
          { action: "只写开头三句", estMin: 5 },
          { action: "再把这一步拆小一半", estMin: 2 },
        ],
      };
    case "too_vague":
      return {
        action: "定一个完成的样子",
        rationale: "先写下做完时能看到什么，再动手。",
        estMin: 1,
        sessionTemplate: 60,
        alternatives: [
          { action: "写下三个关键词", estMin: 2 },
          { action: "只选一个最小的动作", estMin: 1 },
        ],
      };
    case "too_afraid":
      return {
        action: "先写糟糕版本",
        rationale: "这一版不用给任何人看。",
        estMin: 5,
        sessionTemplate: 300,
        alternatives: [
          { action: "只写开头三句", estMin: 5 },
          { action: "先发给一个信任的人看", estMin: 5 },
        ],
      };
    case "no_energy":
      return {
        action: "现在就做这一小步",
        rationale: "今天只做这一件也可以。",
        estMin: 2,
        sessionTemplate: 120,
        alternatives: [
          { action: "先恢复十分钟", estMin: 10 },
          { action: "只整理桌面的一角", estMin: 2 },
        ],
      };
    default:
      return {
        action: "只做两分钟",
        rationale: "先碰一下这件事，停在哪里都可以。",
        estMin: 2,
        sessionTemplate: 120,
        alternatives: [],
      };
  }
}

function planCapacity(level: EnergyLevel): number {
  return ENERGY_META[level].capacityMin;
}

function ensurePlan(date: DateString): DayPlan {
  const existing = state.plans.get(date);
  if (existing) return existing;
  const level: EnergyLevel = "e3";
  const plan: DayPlan = {
    id: uuid(),
    date,
    energy: level,
    capacityMin: planCapacity(level),
    items: [],
    doneCount: 0,
    createdAt: nowIso(),
    updatedAt: nowIso(),
  };
  state.plans.set(date, plan);
  return plan;
}

function planTotal(plan: DayPlan): number {
  return plan.items.reduce((sum, item) => sum + item.plannedMin, 0);
}

const MAX_PLAN_ITEMS = 30;
const compareRecentTasks = (a: Task, b: Task): number =>
  parseTs(b.createdAt) - parseTs(a.createdAt) || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0);

function validPlanItem(item: PlanItemInput): boolean {
  return typeof item?.taskId === "string" && ["must", "want", "tiny"].includes(item.bucket) &&
    Number.isInteger(item.plannedMin) && item.plannedMin >= 1 && item.plannedMin <= 480;
}

function refreshPlanDone(plan: DayPlan): DayPlan {
  for (const item of plan.items) item.done = state.tasks.get(item.taskId)?.status === "done";
  plan.doneCount = plan.items.filter((item) => item.done).length;
  return plan;
}

/** 单次同步读取形成内存快照；客户端标题、状态和 candidates 不参与事实判断。 */
function planChatSnapshot(selected: PlanItemInput[], today: string, energy: EnergyLevel) {
  const existing = clone(state.plans.get(today)?.items ?? []);
  const facts = new Map(Array.from(state.tasks.values(), (task) => [task.id, clone(task)]));
  const old = new Map(existing.map((item) => [item.taskId, item]));
  const chosen = new Map(selected.map((item) => [item.taskId, item]));
  const base = existing.map((item) => {
    const task = facts.get(item.taskId);
    return task?.status === "ready" || task?.status === "scheduled" ? chosen.get(item.taskId) ?? item : item;
  });
  base.push(...selected.filter((item) => !old.has(item.taskId)));
  if (base.length > MAX_PLAN_ITEMS) return null;
  for (const item of base) {
    const status = facts.get(item.taskId)?.status;
    if (status !== "ready" && status !== "scheduled" && !(old.has(item.taskId) && (status === "active" || status === "done"))) return null;
  }
  const additions = Array.from(facts.values())
    .filter((task) => !old.has(task.id) && (task.status === "ready" || task.status === "scheduled"))
    .sort(compareRecentTasks).slice(0, 7);
  const ids = Array.from(new Set([...base.map((item) => item.taskId), ...additions.map((task) => task.id)]));
  const candidates: PlanChatCandidate[] = ids.map((id) => {
    const task = facts.get(id)!;
    return { taskId: id, title: task.title, estMin: task.estMin ?? null };
  });
  return { existing, facts, candidates, selected: base, capacityMin: planCapacity(energy), energy };
}

function mergeMockPlanDraft(items: PlanItemInput[], snapshot: NonNullable<ReturnType<typeof planChatSnapshot>>): PlanItemInput[] | null {
  const allowed = new Set(snapshot.candidates.map((item) => item.taskId));
  const changes = new Map(items.map((item) => [item.taskId, item]));
  if (items.length > MAX_PLAN_ITEMS || changes.size !== items.length || items.some((item) => !validPlanItem(item) || !allowed.has(item.taskId))) return null;
  const oldIds = new Set(snapshot.existing.map((item) => item.taskId));
  const merged = snapshot.existing.map((item) => {
    const status = snapshot.facts.get(item.taskId)!.status;
    const next = status === "ready" || status === "scheduled" ? changes.get(item.taskId) ?? item : item;
    return { taskId: next.taskId, bucket: next.bucket, plannedMin: next.plannedMin };
  });
  merged.push(...items.filter((item) => !oldIds.has(item.taskId)));
  return merged.length <= MAX_PLAN_ITEMS ? merged : null;
}

// ---------------------------------------------------------------------------
// 命令实现
// ---------------------------------------------------------------------------

const handlers: Record<IpcCommandName, (args: Args) => Promise<unknown>> = {
  async capture_submit(raw) {
    const req = raw.req as CaptureRequest;
    const text = typeof req?.text === "string" ? req.text.trim() : "";
    if (text.length < 2) return fail("E001", "内容太短");
    if (text.length > 500) return fail("E001", "内容过长");

    const verdict = crisisCheck(text);
    if (verdict.verdict === "refer") {
      emit(EVENTS.crisisTriggered, { route: "referral" });
      return fail("E011", "referral");
    }
    if (!consentGranted("sensitive_health")) return consentRequired("sensitive_health");

    const title = shortTitle(text);
    const granularity: Granularity = "L1";
    const drafts = ruleSteps(title, granularity);
    const time = nowIso();
    const task: Task = {
      id: uuid(),
      title,
      status: "captured",
      source: req.source ?? "hotkey",
      locale: req.locale ?? "zh-CN",
      granularity,
      estMin: drafts[0]?.estMin ?? DEFAULT_EST_MIN,
      inference: "rule",
      createdAt: time,
      updatedAt: time,
      archivedAt: null,
    };
    state.tasks.set(task.id, task);
    state.steps.set(task.id, toSteps(task.id, drafts));
    emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });

    const parsed = parsedOf(task, drafts, granularity, "rule");
    const result: CaptureResult = {
      taskId: task.id,
      parsed,
      mode: "rule",
      latencyMs: 18,
    };

    if (cloudAllowed(true)) {
      const requestId = `capture-${task.id}`;
      const ai = aiSteps(title, granularity);
      setTimeout(() => {
        if (!state.tasks.has(task.id)) return;
        emit(EVENTS.breakdownChunk, {
          requestId,
          partial: { taskId: task.id, title, nextStep: ai[0], stepsSoFar: ai },
        });
      }, 640);
      setTimeout(() => {
        if (!state.tasks.has(task.id)) return;
        emit(EVENTS.breakdownDone, {
          requestId,
          taskId: task.id,
          parsed: parsedOf(task, ai, granularity, "ai"),
          steps: ai,
          inference: "ai",
        });
      }, 760);
    }

    await wait(20);
    return result;
  },

  async capture_draft_get() {
    return state.draft ? clone(state.draft) : null;
  },

  async capture_draft_save(raw) {
    const draft = raw.draft as Draft;
    state.draft = { text: String(draft?.text ?? ""), updatedAt: nowIso() };
    return null;
  },

  async task_list(raw) {
    const filter = (raw.filter ?? {}) as TaskFilter;
    let tasks = Array.from(state.tasks.values());
    if (filter.status) tasks = tasks.filter((task) => task.status === filter.status);
    if (filter.date) tasks = tasks.filter((task) => new Date(task.createdAt).toISOString().slice(0, 10) === filter.date);
    if (filter.cursor !== null && filter.cursor !== undefined) {
      const split = filter.cursor.indexOf("|");
      if (split <= 0 || split === filter.cursor.length - 1) return fail("E001", "cursor must be `{timestamp}|{id}`");
      const at = filter.cursor.slice(0, split);
      const id = filter.cursor.slice(split + 1);
      tasks = tasks.filter((task) => {
        const createdAt = new Date(task.createdAt).toISOString();
        return createdAt < at || (createdAt === at && task.id < id);
      });
    }
    tasks.sort(compareRecentTasks);
    const limit = Math.min(Math.max(filter.limit ?? 50, 1), 200);
    return tasks.slice(0, limit).map(hydrateTask);
  },

  async task_get(raw) {
    const task = state.tasks.get(String(raw.id));
    if (!task) return fail("E002", "task");
    return hydrateTask(task);
  },

  async task_update(raw) {
    const task = state.tasks.get(String(raw.id));
    if (!task) return fail("E002", "task");
    const patch = (raw.patch ?? {}) as {
      title?: string;
      estMin?: number;
      status?: TaskStatus;
    };
    if (patch.status && patch.status !== task.status) {
      const allowed: Record<TaskStatus, TaskStatus[]> = {
        captured: ["ready", "archived"],
        ready: ["scheduled", "active", "archived", "done"],
        scheduled: ["ready", "active", "archived"],
        active: ["ready", "done", "archived"],
        done: ["ready", "archived"],
        archived: ["ready"],
      };
      if (!allowed[task.status].includes(patch.status)) {
        return fail("E003", `${task.status} 不能到 ${patch.status}`);
      }
      task.status = patch.status;
    }
    if (typeof patch.title === "string" && patch.title.trim()) task.title = patch.title.trim();
    if (typeof patch.estMin === "number") task.estMin = normalizeEst(patch.estMin);
    task.updatedAt = nowIso();
    emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });
    return hydrateTask(task);
  },

  async task_archive(raw) {
    const task = state.tasks.get(String(raw.id));
    if (!task) return fail("E002", "task");
    task.status = "archived";
    task.archivedAt = nowIso();
    task.updatedAt = nowIso();
    emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });
    return null;
  },

  async task_delete(raw) {
    const id = String(raw.id);
    if (!state.tasks.has(id)) return fail("E002", "task");
    state.tasks.delete(id);
    state.steps.delete(id);
    return null;
  },

  async breakdown_begin(raw): Promise<BreakdownStart> {
    const task = state.tasks.get(String(raw.taskId));
    if (!task) return fail("E002", "task");
    const granularity = (raw.granularity ?? "L1") as Granularity;
    const opts = (raw.opts ?? { allowCloud: false }) as { allowCloud?: boolean };
    const allowCloud = Boolean(opts.allowCloud);
    if (allowCloud && !consentGranted("cloud_llm")) return consentRequired("cloud_llm");
    if (crisisCheck(task.title).verdict === "refer") {
      emit(EVENTS.crisisTriggered, { route: "referral" });
      return fail("E011", "referral");
    }
    const requestId = `req-${uuid()}`;
    const steps = ruleSteps(task.title, granularity);
    const start: BreakdownStart = {
      requestId,
      taskId: task.id,
      parsed: parsedOf(task, steps, granularity, "rule"),
      steps,
      mode: "rule",
    };
    scheduleBreakdown(start, task, granularity, allowCloud, allowCloud);
    return start;
  },

  async breakdown_regenerate(raw): Promise<BreakdownStart> {
    const task = state.tasks.get(String(raw.taskId));
    if (!task) return fail("E002", "task");
    const count = (state.regenCount.get(task.id) ?? 0) + 1;
    state.regenCount.set(task.id, count);
    const requestId = `regen-${uuid()}`;
    const useAi = count <= 3 && consentGranted("cloud_llm") && state.settings.cloudLlmEnabled;
    const granularity = task.granularity ?? "L1";
    const steps = ruleSteps(task.title, granularity);
    const start: BreakdownStart = {
      requestId,
      taskId: task.id,
      parsed: parsedOf(task, steps, granularity, "rule"),
      steps,
      mode: "rule",
    };
    scheduleBreakdown(start, task, granularity, useAi, useAi);
    return start;
  },

  async breakdown_apply(raw) {
    const task = state.tasks.get(String(raw.taskId));
    if (!task) return fail("E002", "task");
    const incoming = (raw.steps ?? []) as Step[];
    if (incoming.length === 0) return fail("E001", "步骤不能为空");
    const steps: Step[] = incoming.map((step, index) => ({
      id: step.id && step.id.length > 0 ? step.id : uuid(),
      taskId: task.id,
      seq: index,
      action: step.action,
      doneWhen: step.doneWhen ?? null,
      estMin: normalizeEst(step.estMin),
      kind: step.kind ?? "physical",
      hint: step.hint ?? null,
      completedAt: step.completedAt ?? null,
    }));
    state.steps.set(task.id, steps);
    task.status = task.status === "active" ? "active" : "ready";
    task.estMin = Math.min(
      480,
      steps.reduce((sum, step) => sum + step.estMin, 0),
    );
    task.updatedAt = nowIso();
    emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });
    return hydrateTask(task);
  },

  async breakdown_cancel(raw) {
    state.cancelled.add(String(raw.requestId));
    return null;
  },

  async session_start(raw) {
    const task = state.tasks.get(String(raw.taskId));
    if (!task) return fail("E002", "task");
    const expected = raw.expectedActiveId == null ? null : String(raw.expectedActiveId);
    if (expected ? expected !== state.activeId : Boolean(state.activeId)) {
      return fail("E003", "当前会话已改变，请刷新后重试");
    }
    if (task.status === "done" || task.status === "archived") return fail("E003", "任务已完成或归档");
    const requestedMin = Number(raw.plannedMin);
    const stepIndex = Number(raw.stepIndex ?? 0);
    if (!Number.isInteger(requestedMin) || requestedMin <= 0 || requestedMin > 65535 ||
      !Number.isInteger(stepIndex) || stepIndex < 0 || stepIndex > 65535) return fail("E001", "会话参数无效");
    const plannedMin = Math.min(requestedMin, 360);
    const old = expected ? state.sessions.get(expected) : null;
    if (expected && (!old || old.state === "finished")) return fail("E003", "当前会话已改变");
    const steps = state.steps.get(task.id) ?? [];
    const time = nowIso();
    const session: Session = {
      id: uuid(),
      taskId: task.id,
      stepId: (expected ? [...steps].sort((a, b) => a.seq - b.seq).find((step) => !step.completedAt) : steps[stepIndex])?.id ?? null,
      plannedSec: plannedMin * 60,
      startedAt: time,
      endedAt: null,
      actualSec: 0,
      state: "starting",
      endedReason: null,
      continueOf: expected,
      createdAt: time,
      updatedAt: time,
    };
    // 先完成验证、ID 分配和副本准备，之后同步提交；失败不能留下已结束的旧段。
    const oldNext = old ? { ...old, state: "finished" as const, endedReason: "switch" as const,
      endedAt: time, updatedAt: time,
      actualSec: old.state === "starting" ? 0 : elapsedSec(old, state.sessionMeta.get(old.id) ?? { pausedAccumMs: 0, pausedAt: null }),
    } : null;
    const evidence: EvidenceEvent | null = oldNext && old?.state !== "starting" ? {
      id: uuid(), kind: "partial_progress", taskId: oldNext.taskId,
      minutes: Math.min(1440, Math.floor(oldNext.actualSec / 60)), note: null, at: time,
    } : null;
    const changedTasks = new Map<string, Task>();
    if (oldNext) {
      const oldTask = state.tasks.get(oldNext.taskId);
      if (!oldTask) return fail("E002", "old task");
      const nextTask = { ...oldTask };
      if (old?.state !== "starting" || !["done", "archived"].includes(oldTask.status)) {
        nextTask.status = old?.state === "starting" && [...state.plans.values()].some((plan) =>
          plan.items.some((item) => item.taskId === oldTask.id)) ? "scheduled" : "ready";
        nextTask.updatedAt = time;
      }
      changedTasks.set(nextTask.id, nextTask);
    }
    changedTasks.set(task.id, { ...task, status: "active", updatedAt: time });
    const plans = [...state.plans.values()].filter((plan) => plan.items.some((item) => changedTasks.has(item.taskId))).map((plan) => {
      const items = plan.items.map((item) => ({ ...item, done: (changedTasks.get(item.taskId) ?? state.tasks.get(item.taskId))?.status === "done" }));
      return { ...plan, items, doneCount: items.filter((item) => item.done).length };
    });
    if (oldNext) state.sessions.set(oldNext.id, oldNext);
    if (evidence) state.evidence.push(evidence);
    for (const changed of changedTasks.values()) state.tasks.set(changed.id, changed);
    for (const plan of plans) state.plans.set(plan.date, plan);
    state.sessions.set(session.id, session);
    state.sessionMeta.set(session.id, { pausedAccumMs: 0, pausedAt: null });
    state.activeId = session.id;
    startTicker();
    for (const changed of changedTasks.values()) emit(EVENTS.taskChanged, { taskId: changed.id, status: changed.status });
    for (const plan of plans) emit(EVENTS.planChanged, clone(plan));
    emit(EVENTS.sessionTick, tickOf(session, 0));
    emitBar();
    return clone(session);
  },

  async session_pause(raw) {
    const session = state.sessions.get(String(raw.id));
    if (!session) return fail("E002", "session");
    if (session.state !== "running" && session.state !== "overtime") {
      return fail("E003", session.state);
    }
    const meta = state.sessionMeta.get(session.id) ?? { pausedAccumMs: 0, pausedAt: null };
    if (meta.pausedAt === null) meta.pausedAt = Date.now();
    state.sessionMeta.set(session.id, meta);
    session.state = "paused";
    session.updatedAt = nowIso();
    const elapsed = elapsedSec(session, meta);
    session.actualSec = elapsed;
    emit(EVENTS.sessionTick, tickOf(session, elapsed));
    emitBar();
    return clone(session);
  },

  async session_resume(raw) {
    const session = state.sessions.get(String(raw.id));
    if (!session) return fail("E002", "session");
    if (session.state !== "paused") return fail("E003", session.state);
    const meta = state.sessionMeta.get(session.id) ?? { pausedAccumMs: 0, pausedAt: null };
    if (meta.pausedAt !== null) {
      meta.pausedAccumMs += Date.now() - meta.pausedAt;
      meta.pausedAt = null;
    }
    state.sessionMeta.set(session.id, meta);
    session.state = "running";
    session.updatedAt = nowIso();
    emitBar();
    return clone(session);
  },

  async session_finish(raw) {
    const session = state.sessions.get(String(raw.id));
    if (!session) return fail("E002", "session");
    if (session.state === "finished") {
      const active = state.activeId ? state.sessions.get(state.activeId) : null;
      if (active) emit(EVENTS.sessionTick, tickOf(active, elapsedSec(active, state.sessionMeta.get(active.id) ?? { pausedAccumMs: 0, pausedAt: null })));
      else emit(EVENTS.sessionTick, { hasSession: false, remainingSec: 0, overtimeSec: 0, plannedSec: 0, actualSec: 0 });
      emitBar();
      return clone(session);
    }
    const outcome = (raw.outcome ?? { kind: "stopped_here" }) as FinishOutcome;
    const meta = state.sessionMeta.get(session.id) ?? { pausedAccumMs: 0, pausedAt: null };
    const wasStarting = session.state === "starting";
    const cancelledStarting = wasStarting && outcome.kind !== "completed";
    const elapsed = elapsedSec(session, meta);
    session.actualSec = cancelledStarting ? 0 : elapsed;
    session.state = "finished";
    session.endedAt = nowIso();
    session.updatedAt = session.endedAt;
    session.endedReason =
      outcome.kind === "completed" ? "completed" : outcome.kind === "partial" ? "user_stop" : "user_stop";
    state.activeId = null;
    stopTicker();

    const task = state.tasks.get(session.taskId);
    if (task) {
      if (cancelledStarting) {
        if (task.status !== "done" && task.status !== "archived") {
          const scheduled = [...state.plans.values()].some((plan) =>
            plan.items.some((item) => item.taskId === task.id),
          );
          task.status = scheduled ? "scheduled" : "ready";
        }
      } else if (outcome.kind === "completed") {
        if (session.stepId) {
          const steps = state.steps.get(task.id) ?? [];
          const step = steps.find((candidate) => candidate.id === session.stepId);
          if (step) step.completedAt ??= session.endedAt;
          task.status = steps.every((candidate) => candidate.completedAt) ? "done" : "ready";
        } else {
          task.status = "done";
        }
      } else {
        task.status = "ready";
      }
      if (!cancelledStarting || (task.status !== "done" && task.status !== "archived")) {
        task.updatedAt = session.endedAt;
      }
      emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });
      for (const plan of state.plans.values()) {
        if (!plan.items.some((item) => item.taskId === task.id)) continue;
        for (const item of plan.items) {
          item.done = state.tasks.get(item.taskId)?.status === "done";
        }
        plan.doneCount = plan.items.filter((item) => item.done).length;
        emit(EVENTS.planChanged, clone(plan));
      }
    }

    if (!cancelledStarting) {
      const kind: EvidenceKind =
        outcome.kind === "completed"
          ? "session_completed"
          : outcome.kind === "partial"
            ? "partial_progress"
            : "stopped_here";
      pushEvidence(
        kind,
        session.taskId,
        Math.min(1440, Math.floor(session.actualSec / 60)),
        outcome.note ?? null,
      );
    }

    // 与真实后端一致：会话结束后补发一条 hasSession=false 心跳。
    // 时间页靠「上一条 true → 这一条 false」判定会话结束并重拉总览；
    // 少了它，mock 走查里结束会话后时间页停在旧数据上。
    emit(EVENTS.sessionTick, {
      hasSession: false,
      sessionId: null,
      remainingSec: 0,
      overtimeSec: 0,
      plannedSec: 0,
      actualSec: 0,
      state: "finished",
    });
    emitBar();
    return clone(session);
  },

  async session_extend(raw) {
    const session = state.sessions.get(String(raw.id));
    if (!session) return fail("E002", "session");
    if (session.state === "finished") return fail("E003", "session already finished");
    const addMin = Number(raw.addMin);
    if (addMin !== 5 && addMin !== 10) return fail("E001", "extend must be 5 or 10 minutes");
    session.plannedSec = Math.min(21600, session.plannedSec + addMin * 60);
    if (session.state === "starting") session.state = "running";
    session.updatedAt = nowIso();
    const meta = state.sessionMeta.get(session.id) ?? { pausedAccumMs: 0, pausedAt: null };
    state.sessionMeta.set(session.id, meta);
    emit(EVENTS.sessionTick, tickOf(session, elapsedSec(session, meta)));
    emitBar();
    return clone(session);
  },

  async session_active() {
    if (!state.activeId) return null;
    const session = state.sessions.get(state.activeId);
    return session ? clone(session) : null;
  },

  async blocker_options(raw) {
    const task = state.tasks.get(String(raw.taskId));
    if (!task) return fail("E002", "task");
    const plan = state.plans.get(localDateString());
    const lowEnergy = plan ? plan.energy === "e1" || plan.energy === "e2" : false;
    const big = (task.estMin ?? 0) > 25;
    const vague = /(整理|准备|研究|搞定|处理)/.test(task.title);
    const afraid = /(提交|发送|汇报|面试|交稿|发消息|联系)/.test(task.title);
    const options: BlockerOption[] = (["too_big", "too_vague", "too_afraid", "no_energy"] as BlockerType[]).map(
      (blocker) => ({
        blocker,
        label: BLOCKER_META[blocker].label,
        hint: BLOCKER_META[blocker].hint,
        suggested:
          blocker === "too_big"
            ? big
              ? 0.82
              : 0.2
            : blocker === "too_vague"
              ? vague
                ? 0.74
                : 0.18
              : blocker === "too_afraid"
                ? afraid
                  ? 0.68
                  : 0.15
                : lowEnergy
                  ? 0.8
                  : 0.22,
      }),
    );
    return options;
  },

  async blocker_apply(raw) {
    const task = state.tasks.get(String(raw.taskId));
    if (!task) return fail("E002", "task");
    if (task.status === "done") return fail("E003", "这件已经完成了");
    const blocker = (raw.blocker ?? "too_big") as BlockerType;
    const copy = interventionFor(blocker);
    return {
      blocker,
      action: copy.action,
      rationale: copy.rationale,
      estMin: copy.estMin,
      sessionTemplate: copy.sessionTemplate,
      alternatives: copy.alternatives,
      inference: "rule" as const,
    };
  },

  async plan_get(raw) {
    const date = String(raw.date ?? localDateString());
    const plan = state.plans.get(date);
    return plan ? clone(refreshPlanDone(plan)) : null;
  },

  async plan_set_energy(raw) {
    const date = String(raw.date ?? localDateString());
    const level = (raw.level ?? "e3") as EnergyLevel;
    const plan = ensurePlan(date);
    plan.energy = level;
    plan.capacityMin = planCapacity(level);
    plan.updatedAt = nowIso();
    emit(EVENTS.planChanged, clone(plan));
    return clone(plan);
  },

  async plan_set_items(raw) {
    const date = String(raw.date ?? localDateString());
    const plan = state.plans.get(date);
    const items = (raw.items ?? []) as PlanItemInput[];
    if (!plan || !Array.isArray(items) || items.length > MAX_PLAN_ITEMS || new Set(items.map((item) => item?.taskId)).size !== items.length ||
      items.some((item) => !validPlanItem(item) || !state.tasks.has(item.taskId))) return fail("E001", "计划条目无效或超过 30 件");
    const kept = new Set(items.map((item) => item.taskId));
    for (const item of plan.items) {
      const task = state.tasks.get(item.taskId);
      if (!kept.has(item.taskId) && task?.status === "scheduled") {
        task.status = "ready";
        task.updatedAt = nowIso();
        emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });
      }
    }
    plan.items = items.map((item) => ({
      taskId: item.taskId,
      bucket: item.bucket as Bucket,
      plannedMin: item.plannedMin,
      movedFrom: null,
      done: state.tasks.get(item.taskId)?.status === "done",
    }));
    refreshPlanDone(plan);
    plan.updatedAt = nowIso();
    for (const item of plan.items) {
      const task = state.tasks.get(item.taskId);
      if (task && task.status === "ready") {
        task.status = "scheduled";
        task.updatedAt = plan.updatedAt;
        emit(EVENTS.taskChanged, { taskId: task.id, status: task.status });
      }
    }
    emit(EVENTS.planChanged, clone(plan));
    return clone(plan);
  },

  async plan_replan(raw) {
    const date = String(raw.date ?? localDateString());
    const level = (raw.newEnergy ?? "e3") as EnergyLevel;
    const plan = state.plans.get(date);
    const total = plan ? planTotal(plan) : 0;
    const capacity = planCapacity(level);
    const open = plan?.items.filter((item) => !item.done) ?? [];
    const longest = [...open].sort((a, b) => b.plannedMin - a.plannedMin)[0];
    const suggestion: PlanSuggestion = {
      date,
      energy: level,
      capacityMin: capacity,
      totalMin: total,
      overCapacity: total > capacity * 1.2,
      suggestions:
        total > capacity * 1.2
          ? ["把最长的一件留到明天", "只保留必须的那一件"]
          : ["容量够用，按现在的顺序开始"],
      deferTaskId: total > capacity * 1.2 ? (longest?.taskId ?? null) : null,
    };
    return suggestion;
  },

  async evidence_list(raw) {
    const range = (raw.range ?? {}) as DateRange;
    return state.evidence
      .filter((event) => {
        const day = localDateString(new Date(event.at));
        return (!range.from || day >= range.from) && (!range.to || day <= range.to);
      })
      .sort((a, b) => parseTs(b.at) - parseTs(a.at))
      .slice(0, 200)
      .map(clone);
  },

  async review_day(raw) {
    const date = String(raw.date ?? localDateString());
    const events = state.evidence
      .filter((event) => localDateString(new Date(event.at)) === date)
      .sort((a, b) => parseTs(b.at) - parseTs(a.at));
    const withMinutes = events.filter((event) => typeof event.minutes === "number" && event.minutes > 0);
    const smallest = [...withMinutes].sort((a, b) => (a.minutes ?? 0) - (b.minutes ?? 0))[0] ?? null;
    const plan = state.plans.get(date);
    return {
      date,
      evidence: events.map(clone),
      kindCount: events.length,
      smallest: smallest ? clone(smallest) : null,
      promptNext: null,
      totalMinutes: withMinutes.reduce((sum, event) => sum + (event.minutes ?? 0), 0),
      lowEnergy: plan ? plan.energy === "e1" || plan.energy === "e2" : false,
    } satisfies DayReview;
  },

  async compassion_get(raw) {
    const ctx = (raw.ctx ?? { tone: "gentle" }) as CompassionCtx;
    const title = ctx.taskTitle ?? "这件事";
    const withTitle = ctx.evidence?.note ? `「${ctx.evidence.note}」` : `「${title}」`;
    const variants: Record<string, string[]> = {
      gentle: [
        `你今天在${withTitle}上花了力气，哪怕只有几分钟。很多人对这种任务都会这样。这已经比昨天多做了一点。要不要只做两分钟？`,
        `你今天打开了${withTitle}，停在这里也算数。很多人都会在开始前卡住。要不要先写下第一行？`,
      ],
      neutral: [
        `你今天碰了${withTitle}。很多人对这种事都会这样。可以先做两分钟看看。`,
        `${withTitle}今天动了一点。这比昨天多做了一点。要不要只留一个最小动作？`,
      ],
      direct: [
        `${withTitle}已经动了一点。很多人都会在这里停住。下一步只做两分钟。`,
        `你今天写下了${withTitle}。先停在这里也可以。明天只留一个动作。`,
      ],
    };
    const pool = variants[ctx.tone] ?? variants.gentle ?? [];
    const text = pool[Math.floor(Math.random() * pool.length)] ?? pool[0] ?? "";
    const tags: CompassionTag[] = ["fact", "common_humanity", "not_worse", "optional_next_step"];
    const utterance: CompassionUtterance = {
      structureTags: tags,
      text,
      mode: state.settings.cloudLlmEnabled && consentGranted("cloud_llm") ? "ai" : "rule",
    };
    return utterance;
  },

  async time_overview(raw) {
    const range = (raw.range ?? {}) as DateRange;
    const from = String(range.from ?? "");
    const to = String(range.to ?? "");
    const datePattern = /^\d{4}-\d{2}-\d{2}$/;
    if (!datePattern.test(from) || !datePattern.test(to)) return fail("E001", "range 参数无效");
    if (from > to) return fail("E001", "range.from 不能晚于 range.to");
    // 与后端 validate_range 同口径：本地日历日跨度，最多 366 天。
    const spanDays = Math.round(
      (parseLocalDate(to).getTime() - parseLocalDate(from).getTime()) / 86_400_000,
    );
    if (spanDays > 366) return fail("E001", "时间范围不能超过一年");

    const today = localDateString();
    const daySessions = new Map<DateString, TimeSession[]>();
    const taskTotals = new Map<string, TimeTaskTotal>();

    for (const session of state.sessions.values()) {
      // 后端 `list_for_time` 是 JOIN tasks：任务已删除的会话不会返回。
      const task = state.tasks.get(session.taskId);
      if (!task) continue;

      let day: DateString;
      let live: number;
      let endMs: number;
      if (session.state === "finished") {
        if (!session.endedAt) continue; // 防御：finished 必有 ended_at
        if (session.actualSec === 0) continue; // starting 缓冲内结束：无专注
        endMs = parseTs(session.endedAt);
        live = session.actualSec;
        // 跨零点会话整体归属结束日（与 evidence.occurred_at 同口径）。
        day = localDateString(new Date(endMs));
      } else {
        const meta = state.sessionMeta.get(session.id) ?? { pausedAccumMs: 0, pausedAt: null };
        live = elapsedSec(session, meta);
        // 暂停时块冻结在 startedAt + live，不随时间漂移。
        endMs = session.state === "paused" ? parseTs(session.startedAt) + live * 1000 : Date.now();
        day = today;
      }
      if (day < from || day > to) continue;

      const startMs = endMs - live * 1000;
      const clipped = clipToDay(day, startMs, endMs);
      const entry: TimeSession = {
        id: session.id,
        taskId: session.taskId,
        taskTitle: task.title, // 任务「当前」标题（改名后历史会话显示新名）
        plannedSec: session.plannedSec,
        startedAt: session.startedAt,
        ...(session.endedAt ? { endedAt: session.endedAt } : {}),
        actualSec: live,
        state: session.state,
        displayStartAt: new Date(clipped.startMs).toISOString(),
        displayEndAt: new Date(clipped.endMs).toISOString(),
        clippedStart: clipped.clippedStart,
      };
      const list = daySessions.get(day);
      if (list) list.push(entry);
      else daySessions.set(day, [entry]);

      const total = taskTotals.get(session.taskId);
      if (total) {
        total.actualSec += live;
        total.sessionCount += 1;
      } else {
        taskTotals.set(session.taskId, {
          taskId: session.taskId,
          taskTitle: task.title,
          actualSec: live,
          sessionCount: 1,
        });
      }
    }

    // days 从 range.to 倒序生成到 range.from（含空日），sessions 按 (displayStartAt, id) 升序。
    const days: TimeDay[] = [];
    let totalActualSec = 0;
    for (let offset = 0; offset <= spanDays; offset += 1) {
      const cursor = shiftDateString(to, -offset);
      const sessions = (daySessions.get(cursor) ?? []).sort(
        (a, b) => parseTs(a.displayStartAt) - parseTs(b.displayStartAt) || compareText(a.id, b.id),
      );
      const dayTotal = sessions.reduce((sum, item) => sum + item.actualSec, 0);
      days.push({ date: cursor, totalActualSec: dayTotal, sessions });
      totalActualSec += dayTotal;
    }

    const sortedTotals = Array.from(taskTotals.values()).sort(
      (a, b) =>
        b.actualSec - a.actualSec ||
        compareText(a.taskTitle, b.taskTitle) ||
        compareText(a.taskId, b.taskId),
    );

    // 进行中会话且今天落在 range 内才给 activeSessionId（后端同口径）。
    const activeSessionId =
      state.activeId && today >= from && today <= to ? state.activeId : null;

    return {
      range: { from, to },
      days,
      totalActualSec,
      taskTotals: sortedTotals,
      activeSessionId,
    } satisfies TimeOverview;
  },

  async settings_get() {
    // 与后端 `routes::settings::get` 同口径：悬空 active_id 对外归一化为 null，
    // 但不在这里物理清理（真实后端也只在保存时删除该行）。
    const activeId = state.llmProfiles.some((profile) => profile.id === state.llmActiveId)
      ? state.llmActiveId
      : null;
    return clone({
      ...state.settings,
      consents: Object.fromEntries(state.consents) as Partial<Record<ConsentId, ConsentState>>,
      // 真实后端也会下发这一项；缺了它，前端拿不到版本就不会发 `consent_set`。
      consentVersion: MOCK_CONSENT_VERSION,
      deleteConfirmToken: MOCK_DELETE_TOKEN,
      // 摘要：**只有 hasApiKey，没有 apiKey**。mock 若把 Key 回显进快照，
      // 前端就可能不小心把它渲染出来，真实后端却根本不会给。
      llmProfiles: state.llmProfiles.map((profile) => ({
        id: profile.id,
        name: profile.name,
        protocol: profile.protocol,
        baseUrl: profile.baseUrl,
        model: profile.model,
        hasApiKey: profile.apiKey.length > 0,
        active: activeId === profile.id,
      })) satisfies LlmProfileSummary[],
      llmActiveId: activeId,
    });
  },

  async settings_set(raw) {
    const patch = (raw.patch ?? {}) as SettingsPatch;
    if (typeof patch.fontScale === "number" && (patch.fontScale < 0.9 || patch.fontScale > 1.3)) {
      return fail("E001", "字号缩放需在 0.9–1.3");
    }
    if (typeof patch.dayCloseTime === "string" && !/^([01]\d|2[0-3]):[0-5]\d$/.test(patch.dayCloseTime)) {
      return fail("E001", "日终时间需为 HH:MM");
    }
    if (
      patch.closeBehavior !== undefined &&
      patch.closeBehavior !== "ask" &&
      patch.closeBehavior !== "minimize_to_tray" &&
      patch.closeBehavior !== "quit"
    ) {
      return fail("E001", "closeBehavior 取值无效");
    }
    state.settings = { ...state.settings, ...patch };
    emit(EVENTS.settingsChanged, { keys: Object.keys(patch) });
    emitBar();
    return clone(state.settings);
  },

  async consent_set(raw) {
    const consentId = raw.consentId as ConsentId;
    const version = String(raw.version ?? MOCK_CONSENT_VERSION);
    // 与真实后端同样校验版本：mock 一味放行会把「版本漂移」这类故障藏起来，
    // 等到真机上才发现同意根本存不进去。
    if (version !== MOCK_CONSENT_VERSION) return fail("E001", "consent version mismatch");
    const granted = Boolean(raw.granted);
    const existing = state.consents.get(consentId);
    const next: ConsentState = {
      consentId,
      version,
      granted,
      grantedAt: granted ? nowIso() : (existing?.grantedAt ?? null),
    };
    state.consents.set(consentId, next);
    if (consentId === "telemetry") state.settings.telemetryEnabled = granted;
    // 与真实后端一致：同意状态是设置快照的一部分，授予/撤回都要让各窗口重载，
    // 否则主窗仍按旧状态计算 allowCloud，AI 永远不生效。
    emit(EVENTS.settingsChanged, { keys: ["consents"] });
    return clone(next);
  },

  async llm_profile_save(raw) {
    const input = (raw.input ?? {}) as LlmProfileInput;
    const name = String(input.name ?? "").trim();
    const baseUrl = String(input.baseUrl ?? "").trim().replace(/\/+$/, "");
    const model = String(input.model ?? "").trim();
    if (!name || Array.from(name).length > 40) return fail("E001", "名称需为 1–40 字");
    if (!model || Array.from(model).length > 80) return fail("E001", "模型名需为 1–80 字");
    if (!baseUrl || Array.from(baseUrl).length > 200) return fail("E001", "地址需为 1–200 字");
    // 与后端一致：远程明文 http 必须拒绝，否则 Key 会裸奔在网络上。
    if (!isAllowedBaseUrl(baseUrl)) {
      return fail("E001", "地址必须是 https，或指向本机 http");
    }

    const existing = input.id
      ? state.llmProfiles.find((profile) => profile.id === input.id)
      : undefined;
    if (input.id && !existing) return fail("E002", "配置不存在");
    if (!existing && state.llmProfiles.length >= MAX_LLM_PROFILES) {
      return fail("E001", `最多保存 ${MAX_LLM_PROFILES} 套配置`);
    }
    const apiKey = input.apiKey?.trim()
      ? input.apiKey.trim()
      : (existing?.apiKey ?? "");
    if (!apiKey) return fail("E001", "新建配置必须提供 API Key");

    const saved: LlmProfileInput & { id: string; apiKey: string } = {
      id: existing?.id ?? uuid(),
      name,
      protocol: input.protocol ?? "openai_compat",
      baseUrl,
      model,
      apiKey,
    };
    if (existing) {
      Object.assign(existing, saved);
    } else {
      state.llmProfiles.push(saved);
    }
    // R2-003：悬空 active_id（配置列表已为空/不含该 id）保存时自动清空，
    // 与后端 `save_in_tx` 同口径 —— 否则用户重新添加后仍显示「使用中」的幽灵项。
    if (
      state.llmActiveId !== null &&
      !state.llmProfiles.some((profile) => profile.id === state.llmActiveId)
    ) {
      state.llmActiveId = null;
    }
    emit(EVENTS.settingsChanged, { keys: ["llmProfiles", "llmActiveId"] });
    return {
      id: saved.id,
      name: saved.name,
      protocol: saved.protocol,
      baseUrl: saved.baseUrl,
      model: saved.model,
      hasApiKey: true,
      active: state.llmActiveId === saved.id,
    } satisfies LlmProfileSummary;
  },

  async llm_profile_delete(raw) {
    const id = String(raw.id ?? "");
    const before = state.llmProfiles.length;
    state.llmProfiles = state.llmProfiles.filter((profile) => profile.id !== id);
    if (state.llmProfiles.length === before) return fail("E002", "配置不存在");
    if (state.llmActiveId === id) state.llmActiveId = null;
    emit(EVENTS.settingsChanged, { keys: ["llmProfiles", "llmActiveId"] });
    return null;
  },

  async llm_profile_activate(raw) {
    const id = raw.id === null || raw.id === undefined ? null : String(raw.id);
    if (id !== null && !state.llmProfiles.some((profile) => profile.id === id)) {
      return fail("E002", "配置不存在");
    }
    state.llmActiveId = id;
    emit(EVENTS.settingsChanged, { keys: ["llmProfiles", "llmActiveId"] });
    return null;
  },

  async llm_test_connection(raw) {
    const profile = state.llmProfiles.find((candidate) => candidate.id === String(raw.id ?? ""));
    if (!profile) return fail("E002", "配置不存在");
    await wait(220);
    // 联调约定：地址里带 invalid 的配置模拟配置错误，便于走查失败分支。
    if (profile.baseUrl.includes("invalid")) {
      return fail("E001", "HTTP 401", "error.llm_config_invalid");
    }
    return {
      ok: true,
      latencyMs: 218,
      model: profile.model,
      protocol: profile.protocol,
    } satisfies LlmTestResult;
  },

  async plan_chat_status() {
    // 与后端同口径：`available` 以「有没有可用的运行时」为准。mock 没有环境变量
    // 兜底，有启用项即视为可用；悬空启用项（指向不存在的配置）视为未启用，
    // 否则会复刻出「显示使用中但实际不可用」的坏状态。
    const activeProfile = state.llmProfiles.find(
      (profile) => profile.id === state.llmActiveId,
    );
    return {
      roundsToday: state.planChatRounds,
      day: localDateString(),
      available: activeProfile !== undefined,
      configured: activeProfile !== undefined,
    } satisfies PlanChatStatus;
  },

  async plan_chat_send(raw) {
    const req = (raw.req ?? {}) as PlanChatRequest;
    const messages = req.messages ?? [];
    const latest = messages[messages.length - 1];
    const selected = req.context?.selected ?? [];
    if (!Array.isArray(messages) || !latest || messages[0]?.role !== "user" || latest.role !== "user" ||
      messages.some((message) => !["user", "assistant"].includes(message.role) || typeof message.text !== "string" || !message.text.trim() || Array.from(message.text.trim()).length > 1000) ||
      !Array.isArray(selected) || selected.length > MAX_PLAN_ITEMS || new Set(selected.map((item) => item?.taskId)).size !== selected.length ||
      selected.some((item) => !validPlanItem(item)) || !req.context || !Object.prototype.hasOwnProperty.call(ENERGY_META, req.context.energy)) {
      return fail("E001", "消息或已选计划条目无效");
    }
    // 顺序与后端一致：危机预检先于同意门。
    if (crisisCheck(latest.text).verdict === "refer") {
      emit(EVENTS.crisisTriggered, { route: "referral" });
      return fail("E011", "referral");
    }
    if (!consentGranted("cloud_llm")) {
      return consentRequired("cloud_llm");
    }
    // 与后端一致：同意已授予、开关关闭 → 专属 key，且不广播 consent://required。
    if (!state.settings.cloudLlmEnabled) {
      return cloudSwitchOff();
    }
    if (!state.llmProfiles.some((profile) => profile.id === state.llmActiveId)) {
      return fail("E001", "no profile", "error.llm_not_configured");
    }

    const targetDay = localDateString();
    const snapshot = planChatSnapshot(selected, targetDay, req.context.energy);
    if (!snapshot) return fail("E001", "既有或已选任务不存在、状态非法，或合并超过 30 件");
    const candidates = snapshot.candidates;

    await wait(420);

    // 跨日归零后 +1
    const today = localDateString();
    if (today !== targetDay) return fail("E001", "计划日期已改变，请重新发送");
    if (state.planChatDay !== today) {
      state.planChatDay = today;
      state.planChatRounds = 0;
    }
    state.planChatRounds += 1;

    // 草稿只在前两个候选存在时给出；引用了候选外 taskId 的草稿走
    // draftErrorKey 分支，用于走查「提示但保留回复」。
    const asksDraft = /(安排|排一下|调整|怎么排)/.test(latest.text);
    const invalidDraft = /(坏草稿|invalid)/.test(latest.text);
    let draft: PlanDraft | null = null;
    let draftErrorKey: string | null = null;
    if (asksDraft || invalidDraft) {
      if (invalidDraft) {
        draftErrorKey = "error.plan_draft_invalid";
      } else if (candidates.length > 0) {
        const items = mergeMockPlanDraft(candidates.slice(0, 2).map((candidate, index) => ({
            taskId: candidate.taskId,
            bucket: index === 0 ? ("must" as Bucket) : ("want" as Bucket),
            plannedMin: index === 0 ? 25 : 15,
          })), snapshot);
        if (items) draft = {
          items,
          note: "先从最要紧的一件开始，其余留到有余力时。",
        };
        else draftErrorKey = "error.plan_draft_invalid";
      }
    }

    const reply: PlanChatReply = {
      reply: draft
        ? "今天可以先把最要紧的一件放前面，做二十五分钟就够。很多人也会在开始时卡住。要不要先按这个安排试试？"
        : "你问的这件事，很多人也会在开始前停一下。可以先挑一件只做五分钟。",
      draft,
      draftErrorKey,
      roundsToday: state.planChatRounds,
    };
    // 绝不改 state.plans：草稿应用只能经 plan_set_items。
    return reply;
  },

  async privacy_export(raw) {
    const dest = (raw.dest ?? { format: "json" }) as { format?: "json" | "markdown" };
    const includeSensitive = Boolean(raw.includeSensitive);
    const format = dest.format === "markdown" ? "markdown" : "json";
    return {
      path: `~/Downloads/adhd-export-${localDateString()}.${format === "markdown" ? "md" : "json"}`,
      bytes: 24_576,
      includesSensitive: includeSensitive,
    };
  },

  async privacy_delete_all(raw) {
    const confirm = (raw.confirm ?? {}) as { token?: string; scope?: string };
    if (confirm.token !== MOCK_DELETE_TOKEN || confirm.scope !== "all") {
      return fail("E001", "二次确认不完整");
    }
    resetState("empty");
    // 与真实后端一致：带上 reason，让各窗口知道任务/计划都失效了。
    emit(EVENTS.settingsChanged, { keys: ["*"], reason: "delete_all" });
    emitBar();
    return null;
  },

  async crisis_check(raw) {
    const result = crisisCheck(String(raw.text ?? ""));
    if (result.verdict === "refer") emit(EVENTS.crisisTriggered, { route: "referral" });
    return result;
  },

  async bar_toggle(raw) {
    const visible = Boolean(raw.visible);
    state.settings.barVisible = visible;
    emit(EVENTS.settingsChanged, { keys: ["barVisible"] });
    emitBar();
    return visible;
  },

  async window_show(raw) {
    const label = raw.label as WindowLabel;
    if (typeof console !== "undefined") {
      console.debug(`[mock] window_show(${label})`);
    }
    // 与真实后端一致：带 handoff 就广播拆解请求，让主窗知道要拆哪一条。
    const handoff = raw.handoff as { kind?: string; taskId?: string } | null | undefined;
    if (handoff?.kind === "breakdown" && handoff.taskId) {
      emit(EVENTS.breakdownRequested, { taskId: handoff.taskId });
    }
    return null;
  },

  async window_close_action(raw) {
    const action = raw.action as CloseBehavior | undefined;
    if (action !== "minimize_to_tray" && action !== "quit") {
      return fail("E001", "action 取值无效");
    }
    const remember = Boolean(raw.remember);
    if (remember) {
      state.settings.closeBehavior = action;
      // 沿用 mock 现有 camelCase keys 约定（如 barVisible）；真实后端广播的是
      // store key `close_behavior`，消费方目前只读 reason，不读 keys。
      emit(EVENTS.settingsChanged, { keys: ["closeBehavior"] });
    }
    if (typeof console !== "undefined") {
      console.debug(`[mock] window_close_action(${action}, remember=${remember})`);
    }
    // mock 不真正隐藏/退出：浏览器里关闭窗口会中断走查。
    return null;
  },

  async telemetry_event(raw) {
    if (!state.settings.telemetryEnabled) return null;
    state.telemetry.push({
      name: String(raw.name ?? ""),
      props: (raw.props ?? {}) as Record<string, unknown>,
      at: nowIso(),
    });
    return null;
  },
};

function commandDelay(command: IpcCommandName): number {
  if (command === "crisis_check") return 4;
  if (command === "capture_submit") return 18;
  return 24;
}

export function createMockTransport(): Transport {
  resetState("default");
  return {
    async invoke<T>(command: string, args: Args = {}): Promise<T> {
      const handler = handlers[command as IpcCommandName];
      if (!handler) return fail("E001", `未知命令 ${command}`);
      mockCalls.push(command);
      await wait(commandDelay(command as IpcCommandName));
      const result = await handler(args);
      return result as T;
    },
    async listen<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
      return addListener(event, handler as (payload: unknown) => void);
    },
  };
}

/** 仅预览页使用：切换种子场景（会话计时、空数据、已有计划等）。 */
export function mockPreset(preset: Preset): void {
  resetState(preset);
}

/** 清空调用记录（走查门控用例时先清零）。 */
export function mockResetCalls(): void {
  mockCalls.length = 0;
}

/** 仅走查辅助：当前已保存的配置数（不暴露 Key）。 */
export function mockProfileCount(): number {
  return state.llmProfiles.length;
}

/** 仅走查辅助：今日对话轮数。 */
export function mockRoundsToday(): number {
  return state.planChatDay === localDateString() ? state.planChatRounds : 0;
}

/**
 * 仅走查辅助：构造「密文不可读但 active_id 悬空」的坏状态（R2-003）。
 *
 * 真实场景是 Keychain 临时不可用 / 密文损坏：配置列表读取降级为空，
 * `llm.active_id` 行保留。把它注入 mock 后，可验证「重新添加模型」能成功，
 * 且 `plan_chat_status` 不再把悬空 id 当成可用。
 */
export function mockCorruptProfilesKeepDanglingActive(activeId: string): void {
  state.llmProfiles = [];
  state.llmActiveId = activeId;
}

/** 仅走查辅助：当前快照里的启用项 id（验证悬空清理）。 */
export function mockActiveId(): string | null {
  return state.llmActiveId;
}

export type MockPresetName = Preset;

/** 供预览页读取当前任务，构造场景时的辅助。 */
export function mockPrimaryTaskId(): string | null {
  return state.primaryTaskId;
}

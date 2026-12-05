/** 运行：node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-021-validation.cjs
 * 隔离 VM 加载生产 TS；只使用内存传输和虚拟墙钟，不修改系统时间或访问真实 DB/AI。
 */
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const { createRequire } = require("node:module");
const { execFileSync } = require("node:child_process");
const root = path.resolve(__dirname, "../../..");
const repoRequire = createRequire(path.join(root, "package.json"));
const ts = repoRequire("typescript");
let checks = 0;
function check(label, test) { test(); checks++; console.log(`PASS ${label}`); }
function deferred() {
  let resolve, reject;
  const promise = new Promise((a, b) => { resolve = a; reject = b; });
  return { promise, resolve, reject };
}
const drain = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
let wallClock = new Date(2026, 11, 4, 23, 59).getTime();
class ClockDate extends Date {
  constructor(...args) { super(...(args.length ? args : [wallClock])); }
  static now() { return wallClock; }
}
const timers = new Map(), windowListeners = new Map(), documentListeners = new Map();
let timerId = 0;
const fakeDocument = {
  visibilityState: "visible",
  addEventListener: (name, fn) => documentListeners.set(name, fn),
  removeEventListener: (name) => documentListeners.delete(name),
};
const context = vm.createContext({
  console, Date: ClockDate, Promise, Map, Set, Array, Error,
  window: {
    addEventListener: (name, fn) => windowListeners.set(name, fn),
    removeEventListener: (name) => windowListeners.delete(name),
  },
  document: fakeDocument,
  setTimeout: (fn, delay) => { timers.set(++timerId, { fn, delay }); return timerId; },
  clearTimeout: (id) => timers.delete(id),
});
const cache = new Map();
function load(file) {
  file = path.resolve(file);
  if (file.endsWith(".json")) return JSON.parse(fs.readFileSync(file, "utf8"));
  if (cache.has(file)) return cache.get(file).exports;
  const mod = { exports: {} }; cache.set(file, mod);
  const compiled = ts.transpileModule(fs.readFileSync(file, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
    fileName: file,
  }).outputText;
  const localRequire = (specifier) => {
    if (!specifier.startsWith(".")) return repoRequire(specifier);
    const target = path.resolve(path.dirname(file), specifier);
    return load([target, `${target}.ts`, `${target}.tsx`].find((p) => fs.existsSync(p)));
  };
  vm.runInContext(`(function(require,module,exports){${compiled}\n})`, context, { filename: file })(localRequire, mod, mod.exports);
  return mod.exports;
}
const source = (file) => fs.readFileSync(path.join(root, "src", file), "utf8");
function astFunction(file, name, env) {
  const sf = ts.createSourceFile(file, source(file), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let found;
  function visit(n) { if (ts.isFunctionDeclaration(n) && n.name?.text === name) found ??= n; ts.forEachChild(n, visit); }
  visit(sf); assert.ok(found, name);
  const compiled = ts.transpileModule(`(${found.getText(sf).replace(/^export /, "")})`, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React },
  }).outputText;
  return vm.runInNewContext(compiled, { React: repoRequire("react"), ...env });
}
function actualGuard(file, targetDay, isDataCurrent, targetRevision = calendar.getState().revision) {
  const sf = ts.createSourceFile(file, source(file), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let expression;
  function visit(n) {
    if (ts.isVariableDeclaration(n) && n.name.getText(sf) === "isCurrent") expression = n.initializer.arguments[0].getText(sf);
    ts.forEachChild(n, visit);
  }
  visit(sf); assert.ok(expression);
  return vm.runInNewContext(`(${expression})`, { isDataCurrent, syncCalendarDay, targetDay, targetRevision, useCalendarStore: calendar });
}
const { nextLocalMidnight, localDateString } = load(path.join(root, "src/lib/time.ts"));
if (process.argv.includes("--dst")) {
  for (const [month, day, hours] of [[2, 8, 23], [10, 1, 25]]) {
    const from = new Date(2026, month, day);
    const next = nextLocalMidnight(from);
    assert.equal((next.getTime() - from.getTime()) / 3600000, hours);
    assert.equal(next.getHours(), 0);
    assert.equal(next.getDate(), day + 1);
  }
  console.log("PASS DST 23/25-hour local-midnight construction");
  process.exit(0);
}
const { useCalendarStore: calendar, syncCalendarDay, startCalendarClock } = load(path.join(root, "src/store/calendar.store.ts"));
const { useDataStore: data } = load(path.join(root, "src/store/data.store.ts"));
const { usePlanStore: plans } = load(path.join(root, "src/store/plan.store.ts"));
const { useTasksStore: tasks } = load(path.join(root, "src/store/tasks.store.ts"));
const { setTransport } = load(path.join(root, "src/lib/transport.ts"));
const { StaleDataError } = load(path.join(root, "src/lib/errors.ts"));
const dayA = "2026-12-04", dayB = "2026-12-05";
const task = (id, status = "done", title = id) => ({ id, status, title, createdAt: "2026-12-01T00:00:00Z" });
const fixture = (date, ids = []) => ({ date, energy: "e3", capacityMin: 90, items: ids.map((taskId) => ({ taskId, bucket: "must", plannedMin: 10 })) });
function moveTo(day, hour = 0, minute = 0) { wallClock = new Date(2026, 11, day, hour, minute).getTime(); }
function reset(day = 4) {
  moveTo(day, 23, 59); syncCalendarDay();
  tasks.getState().clear(); plans.getState().clear();
}
function controlledTransport() {
  const requests = [];
  setTransport({ invoke(command, args) {
    const gate = deferred(); requests.push({ command, args, ...gate }); return gate.promise;
  }, async listen() { return () => {}; } });
  return requests;
}
async function storeScenarios() {
  const releaseA = startCalendarClock(), releaseB = startCalendarClock();
  check("Providers clock has one timer for two owners", () => {
    assert.equal(timers.size, 1); assert.equal([...timers.values()][0].delay, 60000);
    assert.equal(windowListeners.size, 1); assert.equal(documentListeners.size, 1);
  });
  plans.getState().setPlan(fixture(dayA));
  moveTo(5); [...timers.values()][0].fn();
  check("23:59→midnight invalidates yesterday and schedules next local midnight", () => {
    assert.equal(calendar.getState().today, dayB); assert.equal(plans.getState().targetDay, dayB);
    assert.equal(plans.getState().plan, null); assert.equal(plans.getState().loading, true);
    assert.equal(timers.size, 1); assert.equal([...timers.values()][0].delay, 86400000);
  });
  moveTo(8, 12); windowListeners.get("focus")();
  check("focus after several days asleep compares actual local day and re-arms timer", () => {
    assert.equal(calendar.getState().today, "2026-12-08"); assert.equal(timers.size, 1);
    assert.equal([...timers.values()][0].delay, 43200000);
  });
  moveTo(9, 10); fakeDocument.visibilityState = "hidden"; documentListeners.get("visibilitychange")();
  check("hidden event does not perform unnecessary refresh", () => assert.equal(calendar.getState().today, "2026-12-08"));
  fakeDocument.visibilityState = "visible"; documentListeners.get("visibilitychange")();
  check("visible restoration compares date and replaces timer", () => {
    assert.equal(calendar.getState().today, "2026-12-09"); assert.equal(timers.size, 1);
    assert.equal([...timers.values()][0].delay, 50400000);
  });
  releaseA(); check("one owner cleanup preserves shared clock", () => assert.equal(timers.size, 1));
  releaseB(); releaseB(); check("last owner cleanup removes timer/listeners idempotently", () => {
    assert.equal(timers.size, 0); assert.equal(windowListeners.size, 0); assert.equal(documentListeners.size, 0);
  });
  const dst = execFileSync(process.execPath, [__filename, "--dst"], { env: { ...process.env, TZ: "America/New_York" }, encoding: "utf8" });
  check("independent New York process covers DST 23/25 hours", () => assert.match(dst, /PASS DST/));
  for (const failure of [false, true]) {
    for (const [name, invoke] of [
      ["load", () => plans.getState().load(dayA)],
      ["energy", () => plans.getState().setEnergy(dayA, "e2")],
      ["items", () => plans.getState().setItems(dayA, [])],
      ["replan", () => plans.getState().replan(dayA, "e2")],
    ]) {
      reset(); const requests = controlledTransport(); const result = invoke().then(() => null, (e) => e);
      moveTo(5); syncCalendarDay(); plans.getState().setPlan(fixture(dayB));
      if (failure) requests[0].reject(new Error("YESTERDAY_PRIVATE")); else requests[0].resolve(fixture(dayA));
      const error = await result;
      check(`${name} delayed yesterday ${failure ? "failure" : "success"} rejects without stale mirror`, () => {
        assert.ok(error instanceof StaleDataError); assert.equal(error.cause, undefined);
        assert.equal(plans.getState().plan.date, dayB); assert.equal(plans.getState().error, null);
      });
    }
  }
  reset(); const requests = controlledTransport();
  const oldRead = plans.getState().load(dayA), newRead = plans.getState().load(dayA);
  requests[1].resolve(fixture(dayA, ["newer"])); await newRead;
  requests[0].resolve(fixture(dayA, ["older"])); await oldRead;
  check("same-day readSequence preserves newer authoritative load", () => assert.equal(plans.getState().plan.items[0].taskId, "newer"));
  reset(); const genRequests = controlledTransport();
  const oldWrite = plans.getState().setItems(dayA, []).then(() => null, (e) => e);
  data.getState().advance(); tasks.getState().clear(); plans.getState().clear();
  genRequests[0].resolve(fixture(dayA)); const genError = await oldWrite;
  check("020 same-day generation guard still rejects old writes", () => {
    assert.ok(genError instanceof StaleDataError); assert.equal(plans.getState().plan, null);
  });
  reset(); const cycleRequests = controlledTransport();
  const cycle = plans.getState().setEnergy(dayA, "e2").then(() => null, (e) => e);
  moveTo(5); syncCalendarDay(); moveTo(4); syncCalendarDay();
  cycleRequests[0].resolve(fixture(dayA)); const cycleError = await cycle;
  check("calendar revision rejects a reply after A→B→A wall-clock change", () => assert.ok(cycleError instanceof StaleDataError));
  reset(); const lateWrites = controlledTransport(); moveTo(5);
  const rejected = await plans.getState().setItems(dayA, []).then(() => null, (e) => e);
  check("submit synchronously discovers midnight before any IPC", () => {
    assert.ok(rejected instanceof StaleDataError); assert.equal(lateWrites.length, 0); assert.equal(plans.getState().targetDay, dayB);
  });
}
async function referenceScenarios() {
  reset(); controlledTransport();
  plans.getState().setPlan(fixture(dayA, ["yesterday", "session", "handoff", "open"]));
  for (const id of ["yesterday", "session", "handoff"]) tasks.getState().upsert(task(id));
  tasks.getState().upsert(task("open", "ready"));
  await tasks.getState().ensureByIds(["session", "handoff"]);
  moveTo(5); syncCalendarDay();
  check("release yesterday plan owner keeps session/handoff refs and open tasks", () => {
    assert.deepEqual(tasks.getState().tasks.map((t) => t.id).sort(), ["handoff", "open", "session"]);
  });
  reset(); plans.getState().setPlan(fixture(dayA, ["old-missing"])); const late = controlledTransport();
  const ensure = tasks.getState().ensureByIds(["old-missing"], "plan");
  moveTo(5); syncCalendarDay(); late[0].resolve(task("old-missing")); await ensure;
  check("released plan taskGet cannot restore yesterday closed task", () => assert.equal(tasks.getState().tasks.length, 0));
  const prior = late.length; await tasks.getState().ensureByIds(["old-missing"], "plan");
  check("old plan hydration cannot re-register a released owner", () => assert.equal(late.length, prior));
  reset(); plans.getState().setPlan(fixture(dayA, ["old-refresh"])); const refreshRequests = controlledTransport();
  const refresh = tasks.getState().refresh(); for (let i = 0; i < 4; i++) refreshRequests[i].resolve([]);
  await drain(); assert.equal(refreshRequests.length, 5);
  moveTo(5); syncCalendarDay(); refreshRequests[4].resolve(task("old-refresh")); await refresh;
  check("refresh missing-reference reply cannot restore a released plan owner", () => assert.equal(tasks.getState().tasks.length, 0));
  reset(); const versions = controlledTransport();
  const oldEnsure = tasks.getState().ensureByIds(["versioned"]);
  tasks.getState().upsert(task("versioned", "done", "new content"));
  versions[0].resolve(task("versioned", "done", "old content")); await oldEnsure;
  check("017 per-ID version keeps newer upsert over late ensure", () => assert.equal(tasks.getState().tasks[0].title, "new content"));
}
const viewFile = "features/plan/plan-view.tsx", chatFile = "features/plan/plan-chat-panel.tsx";
// BUG-024 将应用入口改为读取组件草稿并权威合并；继续使用实际合并/确认函数。
function chatApplyEnvironment(id, setItems) {
  const domain = load(path.join(root, "src/lib/domain.ts"));
  return {
    draft: { items: [{ taskId: id, bucket: "want", plannedMin: 10 }] },
    sending: false, applyInFlight: { current: false }, override: null,
    currentCapacity: 90, CAPACITY_CONFIRM_RATIO: 1.2,
    usePlanStore: { getState: () => ({ plan: null, setItems }) },
    useTasksStore: { getState: () => ({ tasks: [task(id, "ready")] }) },
    mergeDraftWithPlan: astFunction(chatFile, "mergeDraftWithPlan", { MAX_PLAN_ITEMS: 30, BUCKET_META: domain.BUCKET_META }),
    confirmationKey: astFunction(chatFile, "confirmationKey", { currentCapacity: 90 }),
  };
}
async function handlerScenarios() {
  const cases = [
    [viewFile, "commitEnergy", ["e2"], (g, hit) => ({ plan: fixture(dayA, ["first"]), replan: () => g.promise, setEnergy: hit("writeEnergy") })],
    [viewFile, "confirmEnergy", [], (g) => ({ pendingEnergy: "e2", setEnergy: () => g.promise })],
    [viewFile, "commitItems", [[{ taskId: "first", plannedMin: 10 }]], (g, hit) => ({ setItems: () => g.promise, startFirst: hit("start"), tasksById: new Map([["first", task("first", "ready")]]), plan: null })],
    [viewFile, "startFirst", ["first", 10], (g, hit) => ({ tasksById: new Map([["first", task("first", "ready")]]), startSession: () => g.promise, onStarted: hit("parent") })],
    [chatFile, "submit", ["yesterday message", true], (g) => ({ ipc: { planChatSend: () => g.promise }, sending: false, energy: "e3", messages: [], lastSent: { current: null }, contextOf: () => ({}), MAX_CHAT_MESSAGES: 12, MAX_MESSAGE_CHARS: 1000 })],
    [chatFile, "openPanel", [], (g) => ({ ipc: { planChatStatus: () => g.promise }, checking: false, consentGranted: false })],
    [chatFile, "applyDraft", [], (g) => chatApplyEnvironment("draft", () => g.promise)],
  ];
  for (const aba of [false, true]) for (const failure of [false, true]) for (const [file, name, args, overrides] of cases) {
    reset(); const gate = deferred(), effects = [];
    const hit = (name) => (...values) => effects.push([name, ...values]);
    const env = { targetDay: dayA, isCurrent: actualGuard(file, dayA, () => true),
      busy: false, incompletePlan: false, incompleteSelection: false, applyInFlight: { current: false }, errorMessage: () => "old error",
      ...Object.fromEntries(["Busy", "Error", "Stage", "PendingSave", "Picked", "PendingEnergy", "Suggestion", "Messages", "Input", "Sending", "Draft", "DraftErrorKey", "RoundsToday", "Open", "Checking", "Override", "Applying"].map((name) => [`set${name}`, hit(name)])),
      useUiStore: { getState: () => ({ showToast: hit("toast"), openConsent: hit("consent"), openCrisis: hit("crisis") }) },
      showToast: hit("toast"), ...overrides(gate, hit),
    };
    const action = astFunction(file, name, env)(...args); await drain(); effects.length = 0;
    moveTo(5); // 不触发 timer/focus，必须由实际 guard 在 await 后同步发现跨日。
    if (aba) { syncCalendarDay(); moveTo(4, 23, 59); syncCalendarDay(); }
    if (failure) gate.reject(new Error("OLD_PRIVATE")); else gate.resolve({ overCapacity: true, reply: "old reply", draft: { items: [] }, roundsToday: 9 });
    await action;
    check(`${aba ? "batched A→B→A " : ""}${name} delayed ${failure ? "failure" : "success"} has no old UI/toast/confirmation/start callback`, () => {
      assert.equal(effects.length, 0); assert.equal(calendar.getState().today, aba ? dayA : dayB);
    });
  }
  for (const aba of [false, true]) for (const [file, name, args, extras] of [
    [viewFile, "confirmEnergy", [], { pendingEnergy: "e2" }],
    [viewFile, "commitItems", [[{ taskId: "old", plannedMin: 200 }]], {}],
    [viewFile, "saveAndStart", [], {}],
    [chatFile, "applyDraft", [[{ taskId: "old-draft", plannedMin: 200 }]], {}],
  ]) {
    reset(); const isCurrent = actualGuard(file, dayA, () => true);
    moveTo(5); if (aba) { syncCalendarDay(); moveTo(4, 23, 59); syncCalendarDay(); }
    const effects = [], hit = (...args) => effects.push(args);
    const action = astFunction(file, name, { targetDay: dayA, isCurrent,
      pendingEnergy: "e2", setEnergy: hit, setItems: hit, usePlanStore: { getState: () => ({ setItems: hit }) }, ...extras,
    });
    await action(...args);
    check(`${aba ? "batched A→B→A " : ""}old ${name} confirmation/draft is blocked before submit`, () => assert.equal(effects.length, 0));
  }
  reset(); const generationGuard = actualGuard(viewFile, dayA, () => false);
  check("020 component generation guard is preserved on the same day", () => assert.equal(generationGuard(), false));
  const runtime = repoRequire("react/jsx-runtime");
  const wrapper = astFunction(viewFile, "PlanView", { useCalendarStore: (select) => select(calendar.getState()), PlanDayView: "PlanDayView", jsx_runtime_1: runtime });
  const a = wrapper({}); moveTo(5); syncCalendarDay(); const b = wrapper({});
  check("PlanView date key rebuilds picked/energy/confirmation/draft editing subtree", () => {
    assert.equal(a.key, `${dayA}:${a.props.targetRevision}`); assert.equal(b.key, `${dayB}:${b.props.targetRevision}`); assert.equal(b.props.targetDay, dayB);
  });
  const chatWrapper = astFunction(chatFile, "PlanChatPanel", { PlanDayChatPanel: "PlanDayChatPanel", jsx_runtime_1: runtime });
  check("PlanChatPanel own date key resets messages/draft/over-capacity confirmation", () => {
    assert.equal(chatWrapper({ targetDay: dayA, targetRevision: 1 }).key, `${dayA}:1`); assert.equal(chatWrapper({ targetDay: dayB, targetRevision: 2 }).key, `${dayB}:2`);
  });
  moveTo(4, 23, 59); syncCalendarDay(); const afterAba = wrapper({});
  check("batched A→B→A PlanView and Chat keys change even when final date is identical", () => {
    assert.equal(a.props.targetDay, afterAba.props.targetDay); assert.notEqual(a.key, afterAba.key);
    assert.notEqual(chatWrapper(a.props).key, chatWrapper(afterAba.props).key);
  });
  reset(); const writes = [], setItems = (...args) => { writes.push(args); return Promise.resolve(fixture(dayA)); };
  const apply = astFunction(chatFile, "applyDraft", { targetDay: dayA, isCurrent: actualGuard(chatFile, dayA, () => true),
    ...chatApplyEnvironment("fresh-draft", setItems), setApplying: () => {}, setDraft: () => {}, setOverride: () => {}, setOpen: () => {}, showToast: () => {}, setError: () => {},
  });
  await apply();
  check("fresh AI draft explicitly saves to its originating target day", () => assert.equal(writes[0][0], dayA));
}
async function providersScenarios() {
  reset(); const requests = controlledTransport();
  const hook = (store) => Object.assign((select) => select(store.getState()), { getState: () => store.getState() });
  const events = {}, effects = [], effectDependencies = [], toasts = [];
  const { EVENTS } = load(path.join(root, "src/lib/events.ts"));
  const env = {
    useDataStore: hook(data), useCalendarStore: hook(calendar), usePlanStore: hook(plans), useTasksStore: hook(tasks),
    useSessionStore: Object.assign((select) => select({ session: null }), { getState: () => ({ session: null, hydrate: async () => {} }) }),
    useSettingsStore: Object.assign((select) => select({ settings: null }), { getState: () => ({ load: async () => {} }) }),
    useUiStore: { getState: () => ({ showToast: (message) => toasts.push(message) }) },
    useSystemDark: () => false, useState: () => [true, () => {}], useRef: () => ({ current: null }),
    useEffect: (fn, deps) => { effects.push(fn); effectDependencies.push(deps); }, useAppEvent: (name, fn, enabled = true) => { if (enabled) events[name] = fn; },
    syncCalendarDay, startCalendarClock, dataGeneration: () => data.getState().generation,
    isCurrentGeneration: (value) => value === data.getState().generation, errorMessage: () => "",
    EVENTS, MotionConfig: "MotionConfig", Fragment: "Fragment", ErrorBoundary: "ErrorBoundary",
    CrisisDialog: "CrisisDialog", ConsentDialog: "ConsentDialog", CloseConfirmDialog: "CloseConfirmDialog", ToastViewport: "ToastViewport",
  };
  const render = astFunction("app/providers.tsx", "Providers", env);
  render({ children: null, windowKind: "main" });
  effects[2](); requests[0].resolve(null); await drain();
  check("Providers initial date load uses current local day", () => {
    assert.equal(requests[0].args.date, dayA); assert.equal(plans.getState().loading, false);
  });
  moveTo(5); syncCalendarDay(); effects.length = 0; render({ children: null, windowKind: "main" });
  effects[2](); requests[1].resolve(null); await drain();
  check("Providers subscribed day effect loads the new day after midnight", () => {
    assert.equal(requests[1].args.date, dayB); assert.equal(plans.getState().plan, null); assert.equal(plans.getState().loading, false);
  });
  const previous = requests.length; events[EVENTS.planChanged](fixture(dayA));
  check("Providers ignores late yesterday plan event", () => assert.equal(requests.length, previous));
  events[EVENTS.planChanged](fixture(dayB)); requests.at(-1).resolve(null); await drain();
  check("Providers current-day plan event performs authoritative reload", () => assert.equal(requests.at(-1).args.date, dayB));
  for (const kind of ["capture", "bar", "settings"]) {
    effects.length = 0; render({ children: null, windowKind: kind });
    const count = requests.length; effects[2]();
    check(`Providers ${kind} clock update makes zero unauthorized plan requests`, () => assert.equal(requests.length, count));
  }
  const domain = load(path.join(root, "src/lib/domain.ts"));
  const dayView = astFunction(viewFile, "PlanDayView", {
    useDataGuard: () => () => true, useCallback: (fn) => fn, syncCalendarDay, useCalendarStore: hook(calendar),
    usePlanStore: hook(plans), useTasksStore: hook(tasks), useSessionStore: (select) => select({ start: () => {} }),
    useSettingsStore: (select) => select({ settings: null }), useState: (value) => [value, () => {}], useEffect: () => {}, useMemo: (fn) => fn(),
    ...domain, Card: "Card", CalendarDays: "CalendarDays", EnergyPicker: "EnergyPicker", Button: "Button", Dialog: "Dialog", DialogContent: "DialogContent",
  });
  const tree = dayView({ targetDay: dayB, targetRevision: calendar.getState().revision });
  check("new day without plan shows energy picker with no previous selection or confirmations", () => {
    const cards = tree.props.children;
    assert.match(JSON.stringify(cards[0]), /今天有多少力气/);
    assert.equal(cards[1], null); assert.equal(cards[2], null);
    assert.equal(cards[3].props.open, false); assert.equal(cards[4].props.open, false);
  });
  // 只在 A 初始与 A 最终渲染，中间 B 不提交；按 React useEffect 的 Object.is 语义比较生产依赖。
  reset(); effects.length = 0; effectDependencies.length = 0; render({ children: null, windowKind: "main" });
  effects[2](); requests.at(-1).resolve(fixture(dayA)); await drain();
  const committedDependencies = effectDependencies[2];
  const beforeAba = requests.length;
  moveTo(5); syncCalendarDay(); moveTo(4, 23, 59); syncCalendarDay();
  effects.length = 0; effectDependencies.length = 0; render({ children: null, windowKind: "main" });
  const changed = effectDependencies[2].some((value, index) => !Object.is(value, committedDependencies[index]));
  check("batched A→B→A changes production Providers load effect dependencies", () => {
    assert.equal(effectDependencies[2][2], committedDependencies[2]); assert.equal(changed, true);
    assert.equal(plans.getState().loading, true);
  });
  if (changed) effects[2](); requests.at(-1).resolve(null); await drain();
  check("batched A→B→A Providers reload completes instead of leaving permanent loading", () => {
    assert.equal(requests.length, beforeAba + 1); assert.equal(requests.at(-1).args.date, dayA);
    assert.equal(plans.getState().loading, false); assert.equal(plans.getState().plan, null);
  });
  for (const failure of [false, true]) {
    reset(); effects.length = 0; effectDependencies.length = 0; toasts.length = 0;
    render({ children: null, windowKind: "main" }); effects[2](); const oldRequest = requests.at(-1);
    moveTo(5); syncCalendarDay(); moveTo(4, 23, 59); syncCalendarDay();
    effects.length = 0; effectDependencies.length = 0; render({ children: null, windowKind: "main" });
    effects[2](); requests.at(-1).resolve(null); await drain();
    if (failure) oldRequest.reject(new Error("OLD_A_PRIVATE")); else oldRequest.resolve(fixture(dayA, ["old"]));
    await drain();
    check(`batched A→B→A Providers old ${failure ? "failure" : "success"} cannot restore loading/data/toast`, () => {
      assert.equal(toasts.length, 0); assert.equal(plans.getState().plan, null); assert.equal(plans.getState().loading, false);
    });
  }
}
(async () => {
  await storeScenarios(); await referenceScenarios(); await handlerScenarios(); await providersScenarios();
  console.log(`TOTAL ${checks} production module/handler scenarios passed; no real DB/AI/system-clock changes`);
})().catch((error) => { console.error(error); process.exitCode = 1; });

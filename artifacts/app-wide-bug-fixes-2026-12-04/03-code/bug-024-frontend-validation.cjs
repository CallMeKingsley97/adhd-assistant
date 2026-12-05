/* 真实 TSX handlers + 公开内存 transport；仅替换 React hooks、墙钟和等待，无真实 AI/DB。 */
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const root = path.resolve(__dirname, "../../..");
const ts = require(path.join(root, "node_modules/typescript"));
const noHasOwn = process.env.BUG024_NO_HAS_OWN === "1" || process.argv.includes("--compat-only");
if (noHasOwn) Object.hasOwn = undefined;
let checks = 0;
function check(label, fn) { fn(); console.log(`PASS ${++checks} ${label}`); }
const plain = (value) => JSON.parse(JSON.stringify(value));
const baseline = process.env.BUG024_BASELINE;
function source(file) {
  const override = baseline && ["plan-view.tsx", "plan-chat-panel.tsx", "mock-transport.ts"].includes(path.basename(file));
  return fs.readFileSync(override ? path.join(baseline, path.basename(file)) : file, "utf8");
}
require.extensions[".ts"] = (mod, file) => {
  let code = ts.transpileModule(source(file), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  if (file.endsWith("/mock-transport.ts")) code += "\nexports.__state=()=>state; exports.__snapshot=typeof planChatSnapshot==='function'?planChatSnapshot:null; exports.__merge=typeof mergeMockPlanDraft==='function'?mergeMockPlanDraft:null;";
  mod._compile(code, file);
};
const RealDate = Date;
let wallClock = new RealDate(2026, 11, 5, 10).getTime();
class ClockDate extends RealDate {
  constructor(...args) { super(...(args.length ? args : [wallClock])); }
  static now() { return wallClock; }
}
global.Date = ClockDate;
let crossOnDraft = false;
global.setTimeout = (callback, ms) => {
  queueMicrotask(() => { if (ms === 420 && crossOnDraft) wallClock += 24 * 3600000; callback(); });
  return 1;
};
global.clearTimeout = () => {};
global.setInterval = () => 1;
global.clearInterval = () => {};
global.fetch = () => { throw new Error("验证禁止联网"); };
const mock = require(path.join(root, "src/lib/mock-transport.ts"));
const { localDateString } = require(path.join(root, "src/lib/time.ts"));
const transport = mock.createMockTransport();
const invoke = (name, args = {}) => transport.invoke(name, args);
const item = (taskId, plannedMin = 10, bucket = "want") => ({ taskId, plannedMin, bucket });
const task = (id, status = "ready", createdAt = "2026-12-01T00:00:00Z") => ({ id, status, title: `DB-${id}`, createdAt, updatedAt: createdAt, estMin: 17, steps: [] });
function resetMock(tasks = []) {
  const state = mock.__state();
  state.tasks = new Map(tasks.map((t) => [t.id, t])); state.plans.clear();
  state.consents.set("cloud_llm", { granted: true, version: "v2" }); state.settings.cloudLlmEnabled = true;
  state.llmProfiles = [{ id: "model" }]; state.llmActiveId = "model";
  state.planChatDay = localDateString(); state.planChatRounds = 0;
  return state;
}
const request = (selected = [], text = "安排今天", extra = {}) => ({ req: { messages: [{ role: "user", text }], context: { energy: "e1", capacityMin: 999, candidates: [{ taskId: "forged", title: "伪造标题" }], selected, ...extra } } });
async function reject(label, args) {
  await assert.rejects(invoke("plan_chat_send", args), (error) => error.code === "E001");
  check(label, () => {});
}
async function mockCases() {
  let state = resetMock([task("active", "active"), task("done", "done")]);
  await invoke("plan_set_energy", { date: localDateString(), level: "e1" });
  const plan = await invoke("plan_set_items", { date: localDateString(), items: [item("active", 17, "must"), item("done", 30, "tiny")] });
  check("公开 plan_set_items 原样保留17/30分钟并派生done", () => {
    assert.deepEqual(plan.items.map((i) => i.plannedMin), [17, 30]); assert.equal(plan.doneCount, 1); assert.equal(plan.items[1].done, true);
  });
  state.tasks.get("done").status = "ready";
  check("plan_get 从权威状态重算doneCount", () => {});
  assert.equal((await invoke("plan_get", { date: localDateString() })).doneCount, 0);
  state.tasks.get("done").status = "done";
  const reply = await invoke("plan_chat_send", request([item("active", 25, "tiny"), item("done", 15, "must")]));
  check("真实mock handler恢复锁定桶/分钟且不写计划", () => {
    assert.deepEqual(reply.draft.items, [item("active", 17, "must"), item("done", 30, "tiny")]);
    assert.deepEqual(state.plans.get(localDateString()).items.map((i) => i.plannedMin), [17, 30]);
  });
  const snapshot = mock.__snapshot([item("active", 25, "tiny")], localDateString(), "e1");
  check("快照标题/预计时间来自DB，容量来自energy", () => {
    assert.equal(snapshot.candidates[0].title, "DB-active"); assert.equal(snapshot.candidates[0].estMin, 17); assert.equal(snapshot.capacityMin, 45);
    assert.equal(snapshot.selected[0].plannedMin, 17);
  });
  const candidates = [task("scheduled-new", "scheduled", "2026-12-05T00:00:00Z"), ...Array.from({ length: 7 }, (_, i) => task(`ready-${i}`, "ready", "2026-12-04T00:00:00Z")), task("selected-old", "ready", "2020-01-01T00:00:00Z")];
  state = resetMock(candidates);
  const ordered = await invoke("task_list", { filter: { limit: 20 } });
  const orderedSnapshot = mock.__snapshot([], localDateString(), "e3");
  check("新增Scheduled与Ready按createdAt DESC/id DESC统一前7", () => {
    assert.deepEqual(orderedSnapshot.candidates.map((i) => i.taskId), ordered.slice(0, 7).map((t) => t.id));
    assert.equal(orderedSnapshot.candidates[0].taskId, "scheduled-new"); assert.equal(orderedSnapshot.candidates[1].taskId, "ready-6");
  });
  check("候选外selected补入完整集合", () => {
    const s = mock.__snapshot([item("selected-old", 17)], localDateString(), "e3");
    assert.equal(s.candidates.length, 8); assert.equal(s.candidates[0].taskId, "selected-old"); assert.equal(s.selected[0].plannedMin, 17);
  });
  await invoke("plan_set_energy", { date: localDateString(), level: "e3" });
  await invoke("plan_set_items", { date: localDateString(), items: [item("selected-old", 17, "must")] });
  check("E排除后仍有完整七个新增候选", () => {
    const s = mock.__snapshot([], localDateString(), "e3"); assert.equal(s.candidates.length, 8); assert.equal(s.candidates[0].taskId, "selected-old");
  });
  const omittedReply = await invoke("plan_chat_send", request());
  check("草稿遗漏旧项不删除", () => assert.ok(omittedReply.draft.items.some((i) => i.taskId === "selected-old")));
  await reject("伪造ID拒绝", request([item("missing")]));
  await reject("重复selected拒绝", request([item("ready-0"), item("ready-0")]));
  for (const min of [0, 481, 1.5]) await reject(`selected非法分钟 ${min}`, request([item("ready-0", min)]));
  for (const status of ["captured", "archived", "active", "done"]) {
    state.tasks.set(`bad-${status}`, task(`bad-${status}`, status));
    await reject(`非既有 ${status} 拒绝`, request([item(`bad-${status}`)]));
  }
  await reject("非法bucket拒绝", request([item("ready-0", 10, "bogus")]));
  await reject("首条assistant拒绝", { req: { ...request().req, messages: [{ role: "assistant", text: "hello" }, { role: "user", text: "安排" }] } });
  await reject("超过1000字符拒绝", request([], "字".repeat(1001)));
  const many = Array.from({ length: 31 }, (_, i) => task(`many-${i}`));
  state = resetMock(many);
  await reject("31个selected拒绝", request(many.map((t) => item(t.id))));
  await invoke("plan_set_energy", { date: localDateString(), level: "e3" });
  await invoke("plan_set_items", { date: localDateString(), items: many.slice(0, 30).map((t) => item(t.id)) });
  const boundary = mock.__snapshot([], localDateString(), "e3");
  check("合并30通过/31拒绝且完整旧项保留", () => {
    assert.equal(mock.__merge([item("many-0", 25)], boundary).length, 30); assert.equal(mock.__merge([item("many-30", 25)], boundary), null);
  });
  await reject("E∪S超过30拒绝", request([item("many-30")]));
  const before = plain(state.plans.get(localDateString()));
  await assert.rejects(invoke("plan_set_items", { date: localDateString(), items: many.map((t) => item(t.id)) }), (e) => e.code === "E001");
  check("31项保存拒绝且原计划不变", () => assert.deepEqual(plain(state.plans.get(localDateString())), before));
  resetMock([task("one")]); crossOnDraft = true;
  await reject("在途跨日拒绝旧草稿", request()); crossOnDraft = false;
  check("跨日失败不计轮次", () => assert.equal(mock.__state().planChatRounds, 0));
}
function nodes(node) {
  if (!node || typeof node !== "object") return [];
  if (Array.isArray(node)) return node.flatMap(nodes);
  return [node, ...nodes(node.props?.children)];
}
function text(node) {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node !== "object") return String(node);
  return Array.isArray(node) ? node.map(text).join("") : text(node.props?.children);
}
function harness(kind, initial) {
  const cells = [], effects = [], calls = [], writes = [];
  let cursor = 0, day = "2026-12-05", revision = 1, current = true;
  const model = { ...initial };
  const jsx = (type, props) => ({ type, props: props ?? {} });
  const guard = () => current;
  const react = {
    useCallback: (fn) => fn, useMemo: (fn) => fn(),
    useRef(value) { const i = cursor++; return cells[i] ??= { current: value }; },
    useState(value) { const i = cursor++; if (!(i in cells)) cells[i] = typeof value === "function" ? value() : value; return [cells[i], (next) => { cells[i] = typeof next === "function" ? next(cells[i]) : next; writes.push(i); }]; },
    useEffect(fn, deps) { const i = cursor++; if (!cells[i] || deps.some((d, n) => d !== cells[i][n])) { cells[i] = deps; effects.push(fn); } },
  };
  const store = (get) => Object.assign((selector) => selector(get()), { getState: get });
  const planStore = store(() => ({ plan: model.plan, loading: false, setItems: async (date, items) => { calls.push(["setItems", date, plain(items)]); }, setEnergy: async () => {}, replan: async () => {} }));
  const tasksStore = store(() => ({ tasks: model.tasks, ensureByIds: async (ids) => model.tasks.filter((t) => ids.includes(t.id)) }));
  const calendar = store(() => ({ today: day, revision }));
  const settings = store(() => ({ settings: { cloudLlmEnabled: true, ageGate: "adult" }, consents: { cloud_llm: { granted: true } } }));
  const ui = store(() => ({ showToast: (s) => calls.push(["toast", s]), openConsent() {}, openCrisis() {} }));
  const mocks = {
    react, "react/jsx-runtime": { jsx, jsxs: jsx },
    "../../store/data.store": { useDataGuard: () => guard },
    "../../store/calendar.store": { useCalendarStore: calendar, syncCalendarDay: () => day },
    "../../store/plan.store": { usePlanStore: planStore }, "../../store/tasks.store": { useTasksStore: tasksStore },
    "../../store/settings.store": { useSettingsStore: settings }, "../../store/ui.store": { useUiStore: ui },
    "../../store/session.store": { useSessionStore: store(() => ({ start: (...args) => calls.push(["start", ...args]) })) },
    "../../lib/domain": require(path.join(root, "src/lib/domain.ts")),
    "../../lib/errors": { errorMessage: (e) => e.message ?? "ERROR", toAppError: () => ({ code: "E001" }), isConsentRequired: () => false, isCrisisIntercepted: () => false },
    "../../lib/ipc": { ipc: { planChatStatus: async () => ({ available: true, configured: true, roundsToday: 0 }), planChatSend: async (req) => { calls.push(["send", plain(req)]); return { reply: "整理好了", draft: model.replyDraft, roundsToday: 1 }; } } },
    "../../lib/i18n": { t: (s) => s }, "../../lib/windows": { openWindow() {} }, "../../components/ui/cn": { cn: (...args) => args.filter(Boolean).join(" ") },
  };
  const file = path.join(root, `src/features/plan/${kind}.tsx`);
  const code = ts.transpileModule(source(file), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX } }).outputText;
  const mod = { exports: {} };
  vm.runInNewContext(`${noHasOwn ? "Object.hasOwn = undefined;" : ""}(function(require,module,exports){${code}\n})`, { console, Date, Map, Set, Error })(
    (name) => mocks[name] ?? new Proxy({}, { get: (_, key) => String(key) }), mod, mod.exports,
  );
  const h = {
    calls, writes, model,
    render() {
      cursor = 0;
      let tree = kind === "plan-view" ? mod.exports.PlanView({}) : mod.exports.PlanChatPanel({ targetDay: "2026-12-05", targetRevision: 1, candidates: model.candidates ?? model.tasks, picked: model.picked ?? {}, energy: model.energy ?? "e1", capacity: 999 });
      if (typeof tree.type === "function") tree = tree.type(tree.props);
      while (effects.length) effects.shift()();
      return tree;
    },
    button(label) { const n = nodes(h.render()).find((n) => n.type === "Button" && text(n).trim() === label); assert.ok(n, label); return n; },
    async click(label) { await h.button(label).props.onClick(); await drain(); },
    async open() { await h.click("和 AI 聊聊"); },
    async send(message = "安排") { const input = nodes(h.render()).find((n) => n.type === "Textarea"); input.props.onChange({ target: { value: message } }); await h.click("发送"); },
    setDay(value) { day = value; }, setRevision(value) { revision = value; }, invalidate() { current = false; },
  };
  return h;
}
const drain = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
const fixture = (items) => ({ date: "2026-12-05", energy: "e1", capacityMin: 45, updatedAt: "v1", items: items.map((i) => ({ ...i, done: false })) });
async function frontendCases() {
  const locked = [task("active", "active"), task("done", "done"), task("new")];
  const initial = { tasks: locked, plan: fixture([item("active", 17, "must"), item("done", 30, "tiny")]), replyDraft: { items: [item("new", 25, "must"), item("active", 10, "tiny")] } };
  let h = harness("plan-chat-panel", initial); await h.open(); await h.send();
  check("真实TSX预览合并旧项/DB标题/Done分钟统一72", () => {
    const tree = h.render(); assert.match(text(tree), /共 72 分钟/); assert.match(text(tree), /DB-active/); assert.match(text(tree), /今天容量约 45 分钟/);
  });
  await h.click("整体应用");
  check("72分钟超容量先确认且不提交", () => assert.equal(h.calls.filter((c) => c[0] === "setItems").length, 0));
  await h.click("仍然应用");
  check("真实apply handler提交同一合并结果且不启动Active/Done", () => {
    const saved = h.calls.find((c) => c[0] === "setItems"); assert.equal(saved[1], "2026-12-05");
    assert.deepEqual(saved[2], [item("active", 17, "must"), item("done", 30, "tiny"), item("new", 25, "must")]); assert.ok(!h.calls.some((c) => c[0] === "start"));
  });
  h = harness("plan-chat-panel", { ...initial, picked: { new: { bucket: "want", plannedMin: 17 } }, candidates: locked.slice(0, 2) }); await h.open(); await h.send();
  check("真实contextOf携带候选外selected/原17分钟", () => assert.deepEqual(h.calls.find((c) => c[0] === "send")[1].context.selected, [item("new", 17)]));
  await h.click("整体应用"); await h.send("再安排");
  check("新草稿清除旧容量确认", () => assert.ok(h.button("整体应用")));
  await h.click("整体应用");
  const staleConfirm = h.button("仍然应用").props.onClick;
  h.model.tasks = [...locked, task("concurrent")]; h.model.plan = fixture([...initial.plan.items, item("concurrent", 10)]); h.model.plan.updatedAt = "v2";
  await staleConfirm(); await drain();
  check("确认前plan改变会重合并并再次要求确认", () => assert.equal(h.calls.filter((c) => c[0] === "setItems").length, 0));
  await h.click("仍然应用");
  check("再次确认保留并发新增的旧项", () => assert.ok(h.calls.find((c) => c[0] === "setItems")[2].some((i) => i.taskId === "concurrent")));
  for (const [label, draft, tasks] of [
    ["缺引用", [item("missing")], locked], ["重复ID", [item("new"), item("new")], locked],
    ["新增Active", [item("other")], [...locked, task("other", "active")]], ["Archived", [item("new")], locked.map((t) => t.id === "new" ? { ...t, status: "archived" } : t)],
  ]) {
    h = harness("plan-chat-panel", { ...initial, tasks, replyDraft: { items: draft } }); await h.open(); await h.send(); await h.click("整体应用");
    check(`真实apply ${label}明确阻断`, () => { assert.ok(nodes(h.render()).some((n) => n.props.role === "alert")); assert.ok(!h.calls.some((c) => c[0] === "setItems")); });
  }
  const many = Array.from({ length: 31 }, (_, i) => task(`p-${i}`));
  h = harness("plan-chat-panel", { tasks: many, plan: fixture(many.slice(0, 30).map((t) => item(t.id, 1))), replyDraft: { items: [item("p-30")] }, energy: "e5" }); await h.open(); await h.send(); await h.click("整体应用");
  check("真实apply合并31阻断", () => assert.ok(!h.calls.some((c) => c[0] === "setItems")));
  h = harness("plan-chat-panel", { tasks: many, plan: null, picked: Object.fromEntries(many.map((t) => [t.id, { bucket: "want", plannedMin: 10 }])) }); await h.open(); await h.send();
  check("真实submit selected31在IPC前阻断", () => assert.ok(!h.calls.some((c) => c[0] === "send")));
  for (const mode of ["day", "revision", "generation"]) {
    h = harness("plan-chat-panel", initial); await h.open(); await h.send();
    const apply = h.button("整体应用").props.onClick; const sendButton = h.button("发送").props.onClick;
    if (mode === "day") h.setDay("2026-12-06"); if (mode === "revision") h.setRevision(3); if (mode === "generation") h.invalidate();
    const before = h.calls.length; await apply(); await sendButton(); await drain();
    check(`020/021 ${mode}拒绝陈旧apply/send回调`, () => assert.equal(h.calls.length, before));
  }
  const windowTasks = [task("outside", "ready", "2000-01-01T00:00:00Z"), ...Array.from({ length: 7 }, (_, i) => task(`window-${i}`, "ready", "1999-01-01T00:00:00Z"))];
  h = harness("plan-view", { tasks: windowTasks, plan: fixture([]) }); await drain(); h.render(); await drain();
  let tree = h.render(); const choose = nodes(tree).find((n) => n.type === "button" && n.props["aria-label"]?.includes("DB-outside")); choose.props.onClick();
  h.model.tasks = [...windowTasks, ...Array.from({ length: 7 }, (_, i) => task(`recent-${i}`, "scheduled", "2026-12-05T00:00:00Z"))];
  tree = h.render();
  check("真实PlanView刷新后保留掉出七项窗口的picked", () => {
    const panel = nodes(tree).find((n) => n.type === "PlanChatPanel");
    assert.ok(panel.props.candidates.some((t) => t.id === "outside")); assert.equal(panel.props.candidates[1].id, "recent-6"); assert.match(text(tree), /已选 1 件/);
  });
}
async function compatibilityCases() {
  assert.equal(Object.hasOwn, undefined, "兼容测试必须禁用Object.hasOwn");
  resetMock([task("compat")]);
  for (const energy of ["e1", "e2", "e3", "e4", "e5"]) {
    for (const bucket of ["must", "want", "tiny"]) {
      const reply = await invoke("plan_chat_send", request([item("compat", 17, bucket)], "安排", { energy }));
      check(`无Object.hasOwn公开mock合法 ${energy}/${bucket}`, () => assert.ok(reply.draft));
    }
  }
  for (const key of ["toString", "constructor", "__proto__"]) {
    await reject(`无Object.hasOwn公开mock拒绝原型energy ${key}`, request([], "安排", { energy: key }));
    await reject(`无Object.hasOwn公开mock拒绝原型bucket ${key}`, request([item("compat", 17, key)]));
  }
  for (const bucket of ["must", "want", "tiny"]) {
    const h = harness("plan-chat-panel", { tasks: [task("compat")], plan: null, picked: { compat: { bucket, plannedMin: 17 } }, replyDraft: { items: [item("compat", 17, bucket)] } });
    await h.open(); await h.send(); await h.click("整体应用");
    check(`无Object.hasOwn整组件合法bucket ${bucket}`, () => assert.deepEqual(h.calls.find((c) => c[0] === "setItems")[2], [item("compat", 17, bucket)]));
  }
  for (const bucket of ["toString", "constructor", "__proto__"]) {
    const h = harness("plan-chat-panel", { tasks: [task("compat")], plan: null, replyDraft: { items: [item("compat", 17, bucket)] } });
    await h.open(); await h.send(); await h.click("整体应用");
    check(`无Object.hasOwn整组件拒绝原型bucket ${bucket}`, () => {
      assert.ok(!h.calls.some((c) => c[0] === "setItems")); assert.match(text(h.render()), /分组或预留时间无效/);
    });
  }
}
(async () => {
  if (process.argv.includes("--compat-only")) await compatibilityCases();
  else { if (!process.argv.includes("--frontend-only")) await mockCases(); await frontendCases(); }
  console.log(`PASS ${checks} BUG-024 frontend/mock checks`);
})().catch((error) => { console.error(error); process.exitCode = 1; });

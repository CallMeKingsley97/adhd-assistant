// 公开内存 transport + 真实 TSX handlers；只替换时间推进和 React hooks，无真实 AI/DB。
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const root = path.resolve(__dirname, "../../..");
const ts = require(path.join(root, "node_modules/typescript"));
require.extensions[".ts"] = (mod, filename) => {
  const source = process.env.BUG022_BASELINE && filename.endsWith("/mock-transport.ts")
    ? fs.readFileSync(process.env.BUG022_BASELINE, "utf8") : fs.readFileSync(filename, "utf8");
  mod._compile(ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText, filename);
};
let clock = 0, nextTimer = 0;
const timers = new Map();
global.setTimeout = (callback, delay) => {
  const id = ++nextTimer;
  timers.set(id, { at: clock + delay, callback });
  return id;
};
global.clearTimeout = (id) => timers.delete(id);
global.setInterval = () => ++nextTimer;
global.clearInterval = () => {};
global.fetch = () => { throw new Error("验证禁止联网"); };
const drain = async () => { for (let i = 0; i < 30; i += 1) await Promise.resolve(); };
async function advance(ms) {
  const target = clock + ms;
  await drain();
  while (true) {
    const next = [...timers].filter(([, t]) => t.at <= target).sort((a, b) => a[1].at - b[1].at)[0];
    if (!next) break;
    clock = next[1].at;
    timers.delete(next[0]);
    next[1].callback();
    await drain();
  }
  clock = target;
  await drain();
}
const { createMockTransport, mockPrimaryTaskId } = require(path.join(root, "src/lib/mock-transport.ts"));
const { setTransport } = require(path.join(root, "src/lib/transport.ts"));
const { ipc } = require(path.join(root, "src/lib/ipc.ts"));
const { EVENTS } = require(path.join(root, "src/lib/events.ts"));
const transport = createMockTransport();
setTransport(transport);
const invoke = (command, args) => transport.invoke(command, args);
async function command(name, args) {
  const promise = invoke(name, args);
  // 先挂 rejection handler，避免未知任务用例产生未处理拒绝。
  promise.catch(() => {});
  await advance(name === "capture_submit" ? 18 : 24);
  return promise;
}
const events = [];
const eventSnapshot = () => events.map((entry) => ({ ...entry, payload: JSON.parse(JSON.stringify(entry.payload)) }));
function checkStart(start, taskId) {
  assert.equal(typeof start, "object", "命令必须返回 BreakdownStart 对象");
  assert.deepEqual(Object.keys(start).sort(), ["mode", "parsed", "requestId", "steps", "taskId"]);
  assert.equal(start.taskId, taskId);
  assert.equal(start.mode, "rule");
  assert.ok(start.requestId);
  assert.ok(start.steps.length > 0);
  for (const step of start.steps) {
    assert.ok(step.action && step.doneWhen);
    assert.ok(step.estMin > 0);
  }
  assert.equal(start.parsed.taskId, taskId);
  assert.strictEqual(start.parsed.nextStep, start.steps[0]);
  assert.equal(start.parsed.inference, "rule");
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
function panelHarness(task) {
  const cells = [], effects = [], handlers = {}, cleanups = [], writes = [];
  let cursor = 0;
  const jsx = (type, props) => ({ type, props: props ?? {} });
  const react = {
    useRef(initial) { const i = cursor++; return cells[i] ??= { current: initial }; },
    useState(initial) {
      const i = cursor++;
      if (!(i in cells)) cells[i] = typeof initial === "function" ? initial() : initial;
      return [cells[i], (value) => { cells[i] = typeof value === "function" ? value(cells[i]) : value; writes.push(i); }];
    },
    useEffect(fn) { const i = cursor++; if (!(i in cells)) { cells[i] = true; effects.push(fn); } },
  };
  const mocks = {
    react, "react/jsx-runtime": { jsx, jsxs: jsx },
    "../../store/data.store": { useDataGuard: () => () => true, dataGeneration: () => 0, isCurrentGeneration: () => true },
    "../../lib/ipc": { ipc },
    "../../lib/events": { EVENTS, useAppEvent: (event, fn) => { handlers[event] = fn; } },
    "../../lib/errors": { errorMessage: () => "MOCK_ERROR", isConsentRequired: () => false },
    "../../store/settings.store": { useSettingsStore: { getState: () => ({ settings: { cloudLlmEnabled: false }, consents: {} }) } },
    "../../store/ui.store": { useUiStore: { getState: () => ({ showToast() {}, openConsent() {} }) } },
  };
  const filename = path.join(root, "src/features/breakdown/breakdown-panel.tsx");
  const js = ts.transpileModule(fs.readFileSync(filename, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  const mod = { exports: {} };
  vm.runInNewContext(`(function(require,module,exports){${js}})`, { Date })(
    (name) => mocks[name] ?? new Proxy({}, { get: (_, key) => String(key) }), mod, mod.exports,
  );
  const h = {
    writes,
    render() { cursor = 0; return mod.exports.BreakdownPanel({ task, onClose() {}, onApplied() {}, embedded: true }); },
    list() { return nodes(h.render()).find((n) => n.type === "StepList"); },
    currentId() { return cells[8].current; },
    clickRegen() {
      const button = nodes(h.render()).find((n) => n.type === "Button" && text(n).trim() === "重新生成");
      assert.equal(button.props.disabled, false);
      button.props.onClick();
    },
    emit(event, payload) { handlers[event](payload); },
    async mount() {
      h.render();
      for (const event of [EVENTS.breakdownChunk, EVENTS.breakdownDone])
        cleanups.push(await transport.listen(event, (payload) => handlers[event](payload)));
      for (const effect of effects) cleanups.push(effect());
      await drain();
    },
    unmount() { for (const cleanup of cleanups) cleanup?.(); },
  };
  return h;
}
(async () => {
  let count = 0;
  for (const event of [EVENTS.breakdownChunk, EVENTS.breakdownDone])
    await transport.listen(event, (payload) => events.push({ event, payload, at: clock }));
  const taskId = mockPrimaryTaskId();
  for (const name of ["breakdown_begin", "breakdown_regenerate"]) {
    events.length = 0;
    const promise = invoke(name, { taskId, granularity: "L3", opts: { allowCloud: false } });
    let settled = false;
    promise.then(() => { settled = true; });
    await advance(23); assert.equal(settled, false);
    await advance(1);
    const start = await promise;
    checkStart(start, taskId);
    assert.equal(events.length, 0, "规则事件前已有可编辑步骤");
    const deliveredAt = clock;
    await advance(39); assert.equal(events.length, 0);
    await advance(1);
    assert.equal(events[0].event, EVENTS.breakdownChunk);
    assert.equal(events[0].at, deliveredAt + 40);
    assert.strictEqual(events[0].payload.partial.stepsSoFar, start.steps);
    assert.strictEqual(events[0].payload.partial.nextStep, start.parsed.nextStep);
    await advance(49); assert.equal(events.length, 1);
    await advance(1);
    assert.equal(events[1].at, deliveredAt + 90);
    assert.equal(events[1].event, EVENTS.breakdownDone);
    assert.equal(events[1].payload.requestId, start.requestId);
    assert.strictEqual(events[1].payload.steps, start.steps);
    assert.strictEqual(events[1].payload.parsed, start.parsed);
    await advance(800); assert.equal(events.length, 2, "未授权云端无模拟 AI 事件");
    count += 1;
  }
  // 开启的是纯内存 AI 模拟；立即 cancel 应同时阻止规则与 AI 的后续事件。
  await command("consent_set", { consentId: "cloud_llm", granted: true });
  await command("settings_set", { patch: { cloudLlmEnabled: true } });
  for (const cancelAfterChunk of [false, true]) {
    events.length = 0;
    const start = await command("breakdown_begin", { taskId, granularity: "L2", opts: { allowCloud: true } });
    checkStart(start, taskId);
    if (cancelAfterChunk) await advance(40);
    await command("breakdown_cancel", { requestId: start.requestId });
    const snapshot = eventSnapshot();
    await advance(900);
    assert.deepEqual(eventSnapshot(), snapshot, "cancel 完成后无后续 chunk/done");
    assert.equal(events.length, cancelAfterChunk ? 1 : 0);
    count += 1;
  }
  events.length = 0;
  const aiStart = await command("breakdown_begin", { taskId, granularity: "L2", opts: { allowCloud: true } });
  await advance(820);
  assert.deepEqual(events.map((e) => e.at - (clock - 820)), [40, 90, 720, 820]);
  assert.ok(events.every((e) => e.payload.requestId === aiStart.requestId));
  assert.equal(events[3].payload.inference, "ai");
  count += 1;
  for (const name of ["breakdown_begin", "breakdown_regenerate"]) {
    events.length = 0;
    await assert.rejects(command(name, { taskId: "missing", opts: { allowCloud: false } }), (error) => error.code === "E002");
    await advance(900);
    assert.equal(events.length, 0);
    count += 1;
  }
  await command("settings_set", { patch: { cloudLlmEnabled: false } });
  const task = await command("task_get", { id: taskId });
  const panel = panelHarness(task);
  await panel.mount();
  await advance(24);
  assert.ok(panel.list().props.steps.length > 0);
  assert.equal(panel.list().props.disabled, false);
  assert.equal(nodes(panel.render()).some((node) => node.props.role === "alert"), false);
  count += 1;
  panel.clickRegen(); await drain(); await advance(48);
  const first = panel.currentId();
  panel.clickRegen(); await drain(); await advance(48);
  const current = panel.currentId();
  assert.notEqual(current, first);
  panel.writes.length = 0;
  panel.emit(EVENTS.breakdownDone, { requestId: first, taskId, inference: "ai", steps: [{ action: "STALE", estMin: 2, doneWhen: "x" }] });
  assert.equal(panel.writes.length, 0, "过期 ID 不触发面板状态写入");
  await advance(90);
  assert.equal(panel.currentId(), current);
  assert.equal(nodes(panel.render()).some((node) => node.props.role === "alert"), false);
  count += 1;
  const edited = panel.list().props.steps.map((step, index) => ({ ...step, action: index ? step.action : "手动编辑" }));
  panel.list().props.onChange(edited);
  panel.emit(EVENTS.breakdownDone, { requestId: current, taskId, inference: "ai", steps: [{ action: "OVERWRITE", estMin: 2, doneWhen: "x" }] });
  assert.equal(panel.list().props.steps[0].action, "手动编辑");
  panel.unmount();
  await advance(24);
  count += 1;
  console.log(`PASS ${count} mock contract/event/panel handler scenarios; shared rule objects, 24/40/90ms, AI simulation, cancellation, unknown task, regenerate ID and edit guards`);
})().catch((error) => { console.error(error); process.exitCode = 1; });

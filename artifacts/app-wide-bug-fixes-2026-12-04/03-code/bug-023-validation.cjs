/** node artifacts/app-wide-bug-fixes-2026-12-04/03-code/bug-023-validation.cjs
 * 生产 Providers 函数与 settings/IPC/data 模块；隔离 VM、内存后端、受控回包。
 * 没有真实 DOM、GUI、DB 或 AI。--baseline <settings.store.ts> 可作负对照。
 */
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const { createRequire } = require("node:module");
const root = path.resolve(__dirname, "../../..");
const repoRequire = createRequire(path.join(root, "package.json"));
const ts = repoRequire("typescript");
const React = repoRequire("react");
const baseline = process.argv.includes("--baseline") ? process.argv[process.argv.indexOf("--baseline") + 1] : null;
let checks = 0;
function check(label, test) { test(); checks++; console.log(`PASS ${label}`); }
function gate() {
  let resolve, reject;
  const promise = new Promise((a, b) => { resolve = a; reject = b; });
  return { promise, resolve, reject };
}
async function drain() { for (let i = 0; i < 40; i++) await Promise.resolve(); }
const copy = (value) => JSON.parse(JSON.stringify(value));
const defaults = () => ({ theme: "auto", fontScale: 1, highContrast: false, colorVisionFriendly: false, reduceMotion: "auto" });
const snapshot = (settings) => ({ ...copy(settings), consents: {}, consentVersion: "fixture-v1", deleteConfirmToken: "fixture-delete", llmProfiles: [], llmActiveId: null });
class Backend {
  constructor() { this.current = defaults(); this.windows = []; this.writes = []; this.reads = []; this.manualReads = false; this.events = true; }
  invoke(command, args, kind) {
    assert.ok(command === "settings_get" || command === "settings_set", `${kind}: unexpected IPC ${command}`);
    if (command === "settings_set") {
      const request = { ...gate(), patch: copy(args.patch) }; this.writes.push(request); return request.promise;
    }
    const request = { ...gate(), value: snapshot(this.current), kind }; this.reads.push(request);
    if (!this.manualReads) request.resolve(request.value);
    return request.promise;
  }
  emit(payload) { for (const h of this.windows) h.events["settings://changed"]?.(payload); }
  commit(request) {
    this.current = { ...this.current, ...request.patch }; request.value = copy(this.current);
    if (this.events) this.emit({ keys: Object.keys(request.patch) });
  }
  reply(request) { request.resolve(request.value); }
}
const providerFile = path.join(root, "src/app/providers.tsx");
const providerSource = ts.createSourceFile(providerFile, fs.readFileSync(providerFile, "utf8"), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
let providerNode;
ts.forEachChild(providerSource, (node) => { if (ts.isFunctionDeclaration(node) && node.name?.text === "Providers") providerNode = node; });
assert.ok(providerNode);
const providerCode = ts.transpileModule(`(${providerNode.getText(providerSource).replace(/^export /, "")})`, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React },
}).outputText;
function harness(backend = new Backend(), kind = "settings", mount = true) {
  const cache = new Map(), rootElement = { dataset: {}, style: { values: {}, setProperty(key, value) { this.values[key] = value; } } };
  const doc = { documentElement: rootElement, visibilityState: ["capture", "bar"].includes(kind) ? "hidden" : "visible" };
  const context = vm.createContext({ console, Promise, Date, Map, Set, Error, document: doc });
  function load(file) {
    file = path.resolve(file);
    if (file.endsWith(".json")) return JSON.parse(fs.readFileSync(file, "utf8"));
    if (cache.has(file)) return cache.get(file).exports;
    const mod = { exports: {} }; cache.set(file, mod);
    const sourceFile = baseline && file.endsWith("/store/settings.store.ts") ? baseline : file;
    const compiled = ts.transpileModule(fs.readFileSync(sourceFile, "utf8"), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX }, fileName: file,
    }).outputText;
    function localRequire(specifier) {
      if (!specifier.startsWith(".")) return repoRequire(specifier);
      const target = path.resolve(path.dirname(file), specifier);
      return load([target, `${target}.ts`, `${target}.tsx`].find((p) => fs.existsSync(p)));
    }
    vm.runInContext(`(function(require,module,exports){${compiled}\n})`, context, { filename: file })(localRequire, mod, mod.exports);
    return mod.exports;
  }
  const { useSettingsStore: store } = load(path.join(root, "src/store/settings.store.ts"));
  const { useDataStore: data, dataGeneration, isCurrentGeneration } = load(path.join(root, "src/store/data.store.ts"));
  const { StaleDataError } = load(path.join(root, "src/lib/errors.ts"));
  const { setTransport, ensureTransport } = load(path.join(root, "src/lib/transport.ts"));
  const { EVENTS } = load(path.join(root, "src/lib/events.ts"));
  setTransport({ invoke: (command, args) => backend.invoke(command, args, kind), listen: async () => () => {} });
  const events = {}, calls = [], dependencies = [], refs = [], scheduled = [];
  let ready = false, effectIndex = 0, refIndex = 0;
  const hit = (name, value) => { calls.push(name); return value; };
  const taskState = { refresh: async () => hit("tasks.refresh"), clear: () => hit("tasks.clear"), ensureByIds: async () => hit("tasks.ensureByIds") };
  const sessionState = { session: null, hydrate: async () => hit("session.hydrate"), clear: () => hit("session.clear") };
  const planState = { plan: null, load: async () => hit("plan.load"), clear: () => hit("plan.clear") };
  const uiState = { showToast: () => hit("toast"), reset: () => hit("ui.reset"), openConsent: () => hit("consent"), openCrisis: () => hit("crisis") };
  const hook = (state) => Object.assign((select) => select(typeof state === "function" ? state() : state), { getState: () => typeof state === "function" ? state() : state });
  const env = { React, document: doc, useDataStore: hook(data.getState), useSettingsStore: hook(store.getState),
    useCalendarStore: hook({ today: "2026-12-05", revision: 0 }), usePlanStore: hook(planState), useTasksStore: hook(taskState),
    useSessionStore: hook(sessionState), useUiStore: hook(uiState), dataGeneration, isCurrentGeneration,
    ensureTransport, syncCalendarDay: () => "2026-12-05", startCalendarClock: () => () => {}, errorMessage: () => "fixture-error",
    useSystemDark: () => false, useState: () => [ready, (value) => { ready = value; }],
    useRef: (initial) => { const index = refIndex++; return refs[index] ??= { current: initial }; },
    useEffect: (fn, deps) => {
      const index = effectIndex++, old = dependencies[index];
      if (!old || deps.some((value, i) => !Object.is(value, old[i]))) scheduled.push(fn);
      dependencies[index] = deps;
    },
    useAppEvent: (name, fn, enabled = true) => { if (enabled) events[name] = fn; else delete events[name]; },
    EVENTS, MotionConfig: "MotionConfig", Fragment: "Fragment", ErrorBoundary: "ErrorBoundary", CrisisDialog: "CrisisDialog",
    ConsentDialog: "ConsentDialog", CloseConfirmDialog: "CloseConfirmDialog", ToastViewport: "ToastViewport",
  };
  const renderProviders = vm.runInNewContext(providerCode, env);
  const h = { store, data, StaleDataError, events, calls, doc, kind, backend, tree: null,
    render() {
      effectIndex = 0; refIndex = 0;
      this.tree = renderProviders({ children: null, windowKind: kind });
      for (const effect of scheduled.splice(0)) effect();
      return this.tree;
    },
  };
  backend.windows.push(h); if (mount) h.render(); return h;
}
async function mounted(backend, kind) { const h = harness(backend, kind); await drain(); h.render(); await drain(); return h; }
const appearance = (h) => ({ theme: h.doc.documentElement.dataset.theme, contrast: h.doc.documentElement.dataset.contrast,
  motion: h.doc.documentElement.dataset.motion, scale: h.doc.documentElement.style.values["--scale"], reducedMotion: h.tree.props.reducedMotion });
async function windows() {
  const backend = new Backend();
  const windows = [];
  for (const kind of ["main", "settings", "capture", "bar"]) windows.push(await mounted(backend, kind));
  check("four isolated window stores bootstrap with settings and lightweight windows avoid business hydration", () => {
    for (const h of windows) {
      assert.ok(h.events["settings://changed"]); assert.equal(h.store.getState().settings.theme, "auto");
      if (h.kind !== "main") assert.deepEqual(h.calls, []);
    }
    assert.ok(windows[0].calls.includes("tasks.refresh")); assert.ok(windows[0].calls.includes("plan.load"));
    assert.notEqual(windows[2].store, windows[3].store); assert.equal(windows[2].doc.visibilityState, "hidden");
  });
  const settingsWindow = windows[1];
  for (const patch of [
    { theme: "dark", fontScale: 1.25, highContrast: true, reduceMotion: "reduce" },
    { theme: "light", fontScale: 0.9, highContrast: false, reduceMotion: "full" },
  ]) {
    const pending = settingsWindow.store.getState().patch(patch); const request = backend.writes.at(-1);
    backend.commit(request); await drain();
    for (const h of windows) h.render();
    check(`event before write reply synchronizes all four appearance effects (${patch.reduceMotion}) including hidden windows`, () => {
      const expected = { theme: patch.theme, contrast: patch.highContrast ? "high" : "normal", motion: patch.reduceMotion,
        scale: String(patch.fontScale), reducedMotion: patch.reduceMotion === "reduce" ? "always" : "never" };
      for (const h of windows) assert.deepEqual(appearance(h), expected);
    });
    backend.reply(request); await pending;
  }
  for (const h of windows) {
    const before = h.calls.length;
    h.events["consent://required"]?.({ consentId: "cloud_llm" }); h.events["crisis://triggered"]?.({});
    check(`${h.kind} consent/crisis broadcasts obey dialog permission independent of appearance`, () => {
      assert.deepEqual(h.calls.slice(before), ["main", "settings"].includes(h.kind) ? ["consent", "crisis"] : []);
    });
  }
  for (const h of windows) h.calls.length = 0;
  backend.current = defaults(); backend.emit({ reason: "delete_all", keys: ["*"] });
  check("delete event synchronously clears each settings mirror before reload", () => {
    for (const h of windows) { assert.equal(h.store.getState().settings, null); assert.equal(h.data.getState().generation, 1); }
  });
  await drain(); for (const h of windows) h.render();
  check("delete defaults reach all four appearance effects and only main clears/reloads business stores", () => {
    for (const h of windows) {
      assert.deepEqual(appearance(h), { theme: "light", contrast: "normal", motion: "auto", scale: "1", reducedMotion: "user" });
      if (h.kind !== "main") assert.deepEqual(h.calls, ["ui.reset"]);
    }
    for (const name of ["tasks.clear", "session.clear", "plan.clear", "tasks.refresh", "session.hydrate", "plan.load"]) assert.ok(windows[0].calls.includes(name));
  });
  check("lightweight capabilities authorize settings reads while omitting task list and plan reads", () => {
    for (const kind of ["capture", "bar", "settings"]) {
      const permissions = JSON.parse(fs.readFileSync(path.join(root, `src-tauri/capabilities/${kind}.json`), "utf8")).permissions;
      assert.ok(permissions.includes("allow-settings-get"));
      assert.equal(permissions.includes("allow-task-list"), false); assert.equal(permissions.includes("allow-plan-get"), false);
    }
  });
}
async function ordering() {
  for (const events of [true, false]) for (const commits of [[0, 1], [1, 0]]) for (const replies of [[0, 1], [1, 0]]) {
    const backend = new Backend(); backend.events = events;
    const h = await mounted(backend, "settings");
    const pending = [h.store.getState().patch({ theme: "dark", fontScale: 1.2 }), h.store.getState().patch({ theme: "light", fontScale: 0.8 })];
    const requests = [...backend.writes];
    for (const i of commits) { backend.commit(requests[i]); await drain(); }
    for (const i of replies) { backend.reply(requests[i]); await drain(); }
    await Promise.all(pending);
    check(`patch final state follows backend commits ${commits.join("")} replies ${replies.join("")} events=${events}`, () => {
      assert.deepEqual(copy(h.store.getState().settings), backend.current);
    });
  }
  // Latest issue order differs from backend final order; a sequence-only discard would lose this fact.
  const backend = new Backend(); backend.events = false; const h = await mounted(backend, "settings");
  const a = h.store.getState().patch({ theme: "dark" }), b = h.store.getState().patch({ theme: "light" });
  backend.commit(backend.writes[1]); backend.reply(backend.writes[1]); await b;
  backend.commit(backend.writes[0]); backend.reply(backend.writes[0]); await a;
  check("older-issued patch can commit last and authoritative reload retains that backend fact", () => assert.equal(h.store.getState().settings.theme, "dark"));
  const burstBackend = new Backend();
  const burstWindows = [];
  for (const kind of ["main", "settings", "capture", "bar"]) burstWindows.push(await mounted(burstBackend, kind));
  const burst = Array.from({ length: 10 }, (_, i) => burstWindows[1].store.getState().patch({
    theme: i % 2 ? "light" : "dark", fontScale: 0.8 + i / 20, highContrast: i % 2 === 0, reduceMotion: i % 2 ? "full" : "reduce",
  }));
  for (const i of [8, 0, 7, 2, 6, 1, 9, 5, 3, 4]) { burstBackend.commit(burstBackend.writes[i]); await drain(); }
  for (const i of [4, 3, 5, 9, 1, 6, 2, 7, 0, 8]) { burstBackend.reply(burstBackend.writes[i]); await drain(); }
  await Promise.all(burst);
  for (const window of burstWindows) window.render();
  check("ten rapid changes converge across all four windows despite differing commit and reply order", () => {
    for (const window of burstWindows) {
      assert.deepEqual(copy(window.store.getState().settings), burstBackend.current);
      assert.deepEqual(appearance(window), appearance(burstWindows[1]));
    }
  });
}
async function staleReads() {
  for (const failure of [false, true]) {
    const backend = new Backend(); backend.events = false; const h = await mounted(backend, "settings");
    backend.manualReads = true;
    const old = h.store.getState().load(), request = backend.reads.at(-1);
    const patch = h.store.getState().patch({ theme: "dark", fontScale: 1.1 });
    backend.commit(backend.writes[0]); backend.reply(backend.writes[0]); await patch;
    if (failure) request.reject(new Error("old-read-error")); else request.resolve(request.value);
    await old;
    check(`old settingsGet ${failure ? "failure" : "success"} cannot override accepted patch or its error state`, () => {
      assert.equal(h.store.getState().settings.theme, "dark"); assert.equal(h.store.getState().error, null);
    });
  }
  for (const failure of [false, true]) {
    const backend = new Backend(), h = await mounted(backend, "settings"); backend.manualReads = true;
    const old = h.store.getState().load(), oldRequest = backend.reads.at(-1);
    backend.current.theme = "dark";
    const fresh = h.store.getState().load(), freshRequest = backend.reads.at(-1);
    freshRequest.resolve(freshRequest.value); await fresh;
    if (failure) oldRequest.reject(new Error("old-read-error")); else oldRequest.resolve(oldRequest.value);
    await old;
    check(`older settingsGet ${failure ? "failure" : "success"} cannot overwrite newer read`, () => {
      assert.equal(h.store.getState().settings.theme, "dark"); assert.equal(h.store.getState().error, null);
    });
  }
  for (const failure of [false, true]) {
    const backend = new Backend(), h = await mounted(backend, "settings"); backend.manualReads = true;
    const pending = h.store.getState().patch({ theme: "dark" }).then(() => null, (error) => error);
    backend.commit(backend.writes[0]); // starts event load before patch response
    const eventRead = backend.reads.at(-1);
    backend.reply(backend.writes[0]); await drain(); const reconciliation = backend.reads.at(-1);
    assert.notEqual(reconciliation, eventRead);
    h.data.getState().advance(); h.store.getState().clear();
    for (const request of [eventRead, reconciliation]) {
      if (failure) request.reject(new Error("pre-delete-private")); else request.resolve(request.value);
    }
    const error = await pending; await drain();
    check(`competing patch revalidation ${failure ? "failure" : "success"} cannot cross clear generation`, () => {
      assert.ok(error instanceof h.StaleDataError); assert.equal(h.store.getState().settings, null); assert.equal(h.store.getState().error, null);
      assert.equal(error.cause, undefined);
    });
  }
  for (const failure of [false, true]) {
    const backend = new Backend(); backend.events = false; const h = await mounted(backend, "settings");
    const pending = h.store.getState().patch({ theme: "dark" }).then(() => null, (error) => error);
    const readsBeforeDelete = backend.reads.length; h.data.getState().advance(); h.store.getState().clear();
    if (failure) backend.writes[0].reject(new Error("old-write-private"));
    else { backend.commit(backend.writes[0]); backend.reply(backend.writes[0]); }
    const error = await pending;
    check(`pre-delete patch ${failure ? "failure" : "success"} rejects before launching a new-generation reload`, () => {
      assert.ok(error instanceof h.StaleDataError); assert.equal(h.store.getState().settings, null); assert.equal(backend.reads.length, readsBeforeDelete);
    });
  }
}
(async () => {
  await windows(); await ordering(); await staleReads();
  console.log(`TOTAL ${checks} production Providers/store scenarios passed; isolated memory transport, no real DOM/GUI/DB/AI`);
})().catch((error) => { console.error(error); process.exitCode = 1; });

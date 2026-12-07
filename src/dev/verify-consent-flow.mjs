/**
 * 同意流程三处缺陷的回归验证脚本。
 *
 * 背景（用户报告）：
 * 1. macOS 同意卡显示「版本 —」，点同意只会提示「设置还没加载完」；
 * 2. Windows 首次安装进入同意界面后，一直提示同一句话；
 * 3. macOS 同意完成后，那条「需要你的同意」不消失。
 *
 * 根因：
 * - Tauri 在 `setup()` 之前按 `tauri.conf.json` 创建窗口，首启时建库与
 *   Keychain 初始化较慢，页面先发起 `settings_get` 命中「state not managed」；
 *   `settings.load()` 失败后不重试 → `consentVersion` 永久为空。
 * - 捕获窗（560×64、透明置顶）也挂载了全屏 `ConsentDialog`，
 *   `fixed inset-0` 以细条为视口，弹层被裁得只剩标题，无法关闭。
 *
 * 本脚本不渲染 React、不启动 Tauri，只验证这三条不变量在代码里成立。
 * 用法：`node src/dev/verify-consent-flow.mjs`
 */
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { createServer } from "vite";

const failures = [];
let checks = 0;

function check(name, condition, detail = "") {
  checks += 1;
  if (!condition) {
    failures.push(`${name}${detail ? ` — ${detail}` : ""}`);
    console.error(`FAIL ${name}${detail ? ` — ${detail}` : ""}`);
  } else {
    console.log(`ok   ${name}`);
  }
}

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const read = (relative) => readFile(path.join(root, relative), "utf8");

const server = await createServer({
  server: { middlewareMode: true },
  appType: "custom",
  logLevel: "error",
});

// store 的失败重试只在浏览器环境排定时器（SSR/构建脚本里不留下悬挂的 timer）。
// 这里模拟浏览器环境，测到的才是用户在应用里真正走的那条路径。
globalThis.window = globalThis;

try {
  // ── 0. 真实模块：失败后必须能自愈 ─────────────────────────────────
  const transportMod = await server.ssrLoadModule("/src/lib/transport.ts");
  const ipcMod = await server.ssrLoadModule("/src/lib/ipc.ts");
  const storeMod = await server.ssrLoadModule("/src/store/settings.store.ts");
  const mockMod = await server.ssrLoadModule("/src/lib/mock-transport.ts");

  // 第一次调用失败（模拟 setup 尚未 manage 状态），第二次正常。
  // 这正是首启竞态的形态：失败是瞬时的，不重试就永远拿不到 consentVersion。
  let invokes = 0;
  const real = mockMod.createMockTransport();
  transportMod.setTransport({
    invoke: async (command, args) => {
      if (command === "settings_get") {
        invokes += 1;
        if (invokes === 1) {
          throw Object.assign(new Error("state not managed"), { code: "E015" });
        }
      }
      return real.invoke(command, args);
    },
    listen: (event, handler) => real.listen(event, handler),
  });

  check("ipc 已绑定到测试传输", typeof ipcMod.ipc.settingsGet === "function");

  const store = storeMod.useSettingsStore;
  const waitFor = async (predicate, timeoutMs = 4000) => {
    const started = Date.now();
    while (Date.now() - started < timeoutMs) {
      if (predicate()) return true;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }
    return predicate();
  };

  await store.getState().load();
  check("首次 settings_get 失败后不抛错", true, "");
  check(
    "失败后 consentVersion 暂时为空（缺陷现场）",
    store.getState().consentVersion === null,
    String(store.getState().consentVersion),
  );
  const healed = await waitFor(() => store.getState().consentVersion !== null);
  check("失败后自动重试并补上 consentVersion（修复点）", healed, "重试未发生");
  check(
    "重试后读取次数 > 1",
    invokes > 1,
    `实际 ${invokes}`,
  );
  check(
    "补上的版本与 mock 下发一致",
    store.getState().consentVersion === "v2",
    String(store.getState().consentVersion),
  );

  // 成功路径不应再触发重试：清空计数后连续两次读取仍只有两次调用。
  const stableCalls = invokes;
  await store.getState().load();
  await new Promise((resolve) => setTimeout(resolve, 900));
  check(
    "读取成功后不再继续重试",
    invokes === stableCalls + 1,
    `期望 ${stableCalls + 1}，实际 ${invokes}`,
  );

  // ── 1. 同意卡：版本未就绪时不能停在死路 ───────────────────────────
  const consentFlow = await read("src/features/settings/consent-flow.tsx");
  check(
    "同意卡在版本缺失时主动补读设置",
    /if \(!consentVersion\)[\s\S]{0,400}useSettingsStore\.getState\(\)\.load\(\)/.test(consentFlow),
  );
  check(
    "补读后可再次点击（busy 会被复位）",
    /finally \{\s*if \(isCurrent\(\)\) setBusy\(false\);\s*\}/.test(consentFlow),
  );

  // ── 2. 捕获窗不再挂全屏同意弹层 ──────────────────────────────────
  const providers = await read("src/app/providers.tsx");
  check(
    "捕获窗与悬浮条不渲染 ConsentDialog",
    /windowKind !== "capture" && windowKind !== "bar" \? <ConsentDialog \/>/.test(providers),
  );
  check(
    "捕获窗不订阅 consent://required（订阅了也无处渲染）",
    /const dialogWindow =\s*windowKind === "main"/.test(providers),
  );
  check(
    "其它窗口的同意弹层会随 settings://changed 自动关闭",
    /latest\?\.granted !== true[\s\S]{0,200}closeConsent/.test(providers),
  );

  const captureBar = await read("src/features/capture/capture-bar.tsx");
  check(
    "捕获窗用窗内联同意卡，而非全局弹层",
    /<ConsentFlow[\s\S]{0,240}onDecided=\{onConsentDecided\}/.test(captureBar),
  );
  check(
    "捕获窗不再调用 openConsent（那是给全屏弹层用的）",
    !captureBar.includes("openConsent("),
  );
  check(
    "同意卡展开时窗口会加高",
    captureBar.includes("CAPTURE_HEIGHT.consent"),
  );

  const windows = await read("src/lib/windows.ts");
  check("捕获窗新增 consent 高度常量", /consent: \d+/.test(windows));

  // ── 3. 窗口在应用状态就绪后才创建 ────────────────────────────────
  const conf = JSON.parse(await read("src-tauri/tauri.conf.json"));
  const configured = conf.app.windows;
  check("tauri.conf.json 声明了 4 个窗口", configured.length === 4, String(configured.length));
  check(
    "所有窗口都设为 create: false（交给 setup 统一创建）",
    configured.every((win) => win.create === false),
    configured.map((win) => `${win.label}:${win.create}`).join(","),
  );

  const libRs = await read("src-tauri/src/lib.rs");
  const manageAt = libRs.indexOf("app.manage(state)");
  const createAt = libRs.indexOf("create_configured_windows(");
  check("setup 中先 manage 状态", manageAt > 0);
  check("setup 中后创建窗口", createAt > manageAt, `manage=${manageAt} create=${createAt}`);
  check(
    "建窗失败且主窗缺失时中断启动（避免无界面的空进程）",
    /get_webview_window\("main"\)\.is_none\(\)[\s\S]{0,200}return Err/.test(libRs),
  );
} finally {
  await server.close();
}

if (failures.length > 0) {
  console.error(`\n${failures.length} 项失败：`);
  for (const failure of failures) console.error(` - ${failure}`);
  process.exit(1);
}

console.log(`\n${checks}/${checks} checks passed`);

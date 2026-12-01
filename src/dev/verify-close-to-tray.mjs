/**
 * 关闭到托盘 / 菜单栏的 mock、文案与命令契约脚本化验证（TASK-04）。
 *
 * 项目没有前端测试框架，本脚本沿用 `verify-mock-time.mjs` 的方式：用 Vite SSR
 * 直接加载真实的 `src/lib/*.ts`（与 `pnpm dev:mock` 同一份模块），逐条断言。
 *
 * 覆盖：
 * - `platformFromUserAgent` 的 macOS / Windows / 兜底判定；
 * - `TRAY_COPY` 三平台文案与 tech-design §7.1/§7.2 逐字一致；
 * - mock `settings_get` 默认 ask、`settings_set` 三值往返与非法值 E001；
 * - mock `window_close_action` 的 remember 行为与 `settings://changed` 广播；
 * - 命令表在 `commands.rs` / `ipc.ts` / `build.rs` / `handlers!` 四方一致；
 * - capabilities 包含新命令的 ACL 权限。
 *
 * 它不是 E2E：不渲染 React、不启动 Tauri，不验证真实托盘/菜单栏与 Dock 行为。
 *
 * 用法：`node src/dev/verify-close-to-tray.mjs`
 * 退出码 0 = 全部通过；1 = 有断言失败（逐条打印）。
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

function eq(name, actual, expected) {
  check(name, Object.is(actual, expected), `期望 ${expected}，实际 ${actual}`);
}

function deepEq(name, actual, expected) {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  check(name, a === e, `期望 ${e}，实际 ${a}`);
}

/** 从源码中截取一个字符串数组字面量（含起止定位标记）。 */
function extractStringArray(source, marker, openToken, closeToken) {
  const markerAt = source.indexOf(marker);
  if (markerAt < 0) throw new Error(`源码缺少标记：${marker}`);
  const openAt = source.indexOf(openToken, markerAt);
  if (openAt < 0) throw new Error(`标记 ${marker} 后缺少 ${openToken}`);
  const closeAt = source.indexOf(closeToken, openAt);
  if (closeAt < 0) throw new Error(`标记 ${marker} 后缺少 ${closeToken}`);
  return [...source.slice(openAt, closeAt).matchAll(/"([^"]+)"/g)].map((match) => match[1]);
}

const sorted = (items) => [...items].sort();

const server = await createServer({
  server: { middlewareMode: true },
  appType: "custom",
  logLevel: "error",
});

try {
  const { TRAY_COPY, platformFromUserAgent } = await server.ssrLoadModule("/src/lib/tray-copy.ts");
  const { EVENTS } = await server.ssrLoadModule("/src/lib/events.ts");
  const ipcModule = await server.ssrLoadModule("/src/lib/ipc.ts");
  const transportModule = await server.ssrLoadModule("/src/lib/transport.ts");
  const { createMockTransport } = await server.ssrLoadModule("/src/lib/mock-transport.ts");

  const expectError = async (name, promise, code) => {
    try {
      await promise;
      check(name, false, `应当抛出 ${code}，实际成功返回`);
    } catch (error) {
      check(name, error && error.code === code, `期望 ${code}，实际 ${error?.code}`);
    }
  };

  // ── 1. 平台判定 ─────────────────────────────────────────────────────
  const MAC_UA =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
  const WINDOWS_UA =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
  const LINUX_UA =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

  eq("UA 含 Macintosh → macos", platformFromUserAgent(MAC_UA), "macos");
  eq(
    "UA 只含 Mac OS X → macos",
    platformFromUserAgent("Mozilla/5.0 (Mac OS X 10_15_7)"),
    "macos",
  );
  eq("UA 含 Windows → windows", platformFromUserAgent(WINDOWS_UA), "windows");
  eq("UA 含 Linux → other", platformFromUserAgent(LINUX_UA), "other");
  eq("空 UA → other", platformFromUserAgent(""), "other");

  // ── 2. 三平台文案与 tech-design §7.1/§7.2 逐字一致 ─────────────────
  const EXPECTED_COPY = {
    macos: {
      location: "菜单栏（屏幕顶部右侧）",
      minimizeOption: "收进菜单栏",
      minimizeAction: "收进菜单栏",
      settingsDescription: "收进菜单栏后，可在屏幕顶部右侧找到图标并重新打开。",
      dialogDescription:
        "选择「收进菜单栏」后，可在屏幕顶部右侧找到图标并重新打开；选择「退出程序」会结束本次使用。",
    },
    windows: {
      location: "系统托盘（任务栏右下角）",
      minimizeOption: "收进托盘",
      minimizeAction: "收进系统托盘",
      settingsDescription: "收进系统托盘后，可在任务栏右下角找到图标并重新打开。",
      dialogDescription:
        "选择「收进系统托盘」后，可在任务栏右下角找到图标并重新打开；选择「退出程序」会结束本次使用。",
    },
    other: {
      location: "系统托盘",
      minimizeOption: "收进托盘",
      minimizeAction: "收进托盘",
      settingsDescription: "收进托盘后，可在系统托盘区域找到图标并重新打开。",
      dialogDescription:
        "选择「收进托盘」后，可在系统托盘区域找到图标并重新打开；选择「退出程序」会结束本次使用。",
    },
  };
  const COPY_FIELDS = [
    "location",
    "minimizeOption",
    "minimizeAction",
    "settingsDescription",
    "dialogDescription",
  ];

  deepEq("TRAY_COPY 覆盖三个平台", sorted(Object.keys(TRAY_COPY)), ["macos", "other", "windows"]);
  for (const platform of ["macos", "windows", "other"]) {
    for (const field of COPY_FIELDS) {
      eq(
        `${platform}.${field} 与设计文案逐字一致`,
        TRAY_COPY[platform]?.[field],
        EXPECTED_COPY[platform][field],
      );
    }
  }
  check(
    "TRAY_COPY 每个平台字段集合固定",
    Object.values(TRAY_COPY).every(
      (copy) => sorted(Object.keys(copy)).join() === sorted(COPY_FIELDS).join(),
    ),
  );

  // ── 3. 事件名契约 ───────────────────────────────────────────────────
  eq("EVENTS.closeRequested = window://close-requested", EVENTS.closeRequested, "window://close-requested");
  eq("EVENTS.settingsChanged = settings://changed", EVENTS.settingsChanged, "settings://changed");

  // ── 4. mock 设置默认值与三值往返 ────────────────────────────────────
  const transport = createMockTransport();
  const settingsGet = () => transport.invoke("settings_get");

  const defaults = await settingsGet();
  eq("mock settings_get 默认 closeBehavior = ask", defaults.closeBehavior, "ask");

  for (const value of ["ask", "minimize_to_tray", "quit"]) {
    const next = await transport.invoke("settings_set", { patch: { closeBehavior: value } });
    eq(`mock settings_set 接受 ${value} 并回显`, next.closeBehavior, value);
    eq(
      `mock settings_set 持久化 ${value}`,
      (await settingsGet()).closeBehavior,
      value,
    );
  }
  await expectError(
    "mock settings_set 拒绝非法 closeBehavior（E001）",
    transport.invoke("settings_set", { patch: { closeBehavior: "bogus" } }),
    "E001",
  );
  eq(
    "非法 settings_set 不改变已存设置",
    (await settingsGet()).closeBehavior,
    "quit",
  );

  // ── 5. window_close_action 的 remember 与广播 ───────────────────────
  // 新建 transport 会重置 mock state，从默认 ask 开始。
  const closeTransport = createMockTransport();
  const changes = [];
  const unlisten = await closeTransport.listen(EVENTS.settingsChanged, (payload) =>
    changes.push(payload),
  );

  const before = await closeTransport.invoke("settings_get");
  eq("window_close_action 前默认 ask", before.closeBehavior, "ask");

  const notRemembered = await closeTransport.invoke("window_close_action", {
    action: "quit",
    remember: false,
  });
  eq("window_close_action 返回 null", notRemembered, null);
  eq(
    "remember=false 不修改设置",
    (await closeTransport.invoke("settings_get")).closeBehavior,
    "ask",
  );
  eq("remember=false 不广播 settings://changed", changes.length, 0);

  await closeTransport.invoke("window_close_action", {
    action: "minimize_to_tray",
    remember: true,
  });
  eq(
    "remember=true 写入 closeBehavior",
    (await closeTransport.invoke("settings_get")).closeBehavior,
    "minimize_to_tray",
  );
  eq("remember=true 广播一次 settings://changed", changes.length, 1);
  deepEq("广播 keys 为 closeBehavior（mock camelCase 约定）", changes[0]?.keys, [
    "closeBehavior",
  ]);
  unlisten();

  await expectError(
    "window_close_action 拒绝 ask（类型层面排除）",
    closeTransport.invoke("window_close_action", { action: "ask", remember: true }),
    "E001",
  );

  // ── 6. ipc.ts 命令数与 wire 参数 ────────────────────────────────────
  eq("IPC_COMMAND_NAMES 共 44 条", ipcModule.IPC_COMMAND_NAMES.length, 44);
  check(
    "IPC_COMMAND_NAMES 含 window_close_action",
    ipcModule.IPC_COMMAND_NAMES.includes("window_close_action"),
  );

  const wireCalls = [];
  transportModule.setTransport({
    invoke: async (command, args) => {
      wireCalls.push({ command, args });
      return null;
    },
    listen: async () => () => {},
  });
  await ipcModule.ipc.windowCloseAction("quit", true);
  deepEq("ipc.windowCloseAction wire 参数为 { action, remember }", wireCalls[0], {
    command: "window_close_action",
    args: { action: "quit", remember: true },
  });

  // ── 7. 命令表四方一致 + ACL ─────────────────────────────────────────
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
  const [commandsRs, buildRs, ipcTs, libRs, capabilities] = await Promise.all([
    readFile(path.join(root, "src-tauri/src/commands.rs"), "utf8"),
    readFile(path.join(root, "src-tauri/build.rs"), "utf8"),
    readFile(path.join(root, "src/lib/ipc.ts"), "utf8"),
    readFile(path.join(root, "src-tauri/src/lib.rs"), "utf8"),
    readFile(path.join(root, "src-tauri/capabilities/main.json"), "utf8"),
  ]);

  const backend = extractStringArray(commandsRs, "pub const COMMAND_NAMES", "= [", "];");
  const frontend = extractStringArray(ipcTs, "export const IPC_COMMAND_NAMES", "= [", "] as const");
  const manifest = extractStringArray(buildRs, "const APP_COMMANDS", "= &[", "];");

  const handlerStart = libRs.indexOf("tauri::generate_handler![");
  if (handlerStart < 0) throw new Error("lib.rs 缺少 generate_handler!");
  const handlerEnd = libRs.indexOf("]", handlerStart);
  const registered = [...libRs.slice(handlerStart, handlerEnd).matchAll(/commands::([a-z_]+)/g)].map(
    (match) => match[1],
  );

  eq("commands.rs COMMAND_NAMES 44 条", backend.length, 44);
  eq("ipc.ts IPC_COMMAND_NAMES 44 条", frontend.length, 44);
  eq("build.rs APP_COMMANDS 44 条", manifest.length, 44);
  eq("lib.rs handlers! 注册 44 条", registered.length, 44);

  check("commands.rs 含 window_close_action", backend.includes("window_close_action"));
  check("ipc.ts 含 window_close_action", frontend.includes("window_close_action"));
  check("build.rs 含 window_close_action", manifest.includes("window_close_action"));
  check("handlers! 含 window_close_action", registered.includes("window_close_action"));

  deepEq("commands.rs 与 ipc.ts 命令集合一致", sorted(frontend), sorted(backend));
  deepEq("build.rs 与 commands.rs 命令集合一致", sorted(manifest), sorted(backend));
  deepEq("handlers! 与 commands.rs 命令集合一致", sorted(registered), sorted(backend));

  check(
    "capabilities/main.json 含 allow-window-close-action",
    capabilities.includes('"allow-window-close-action"'),
  );
} finally {
  await server.close();
}

console.log(`\n${checks - failures.length}/${checks} checks passed`);
if (failures.length > 0) {
  console.error(`\n${failures.length} failure(s):`);
  for (const failure of failures) console.error(` - ${failure}`);
  process.exitCode = 1;
}

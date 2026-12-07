/**
 * MONO PULSE 重构专项回归验证脚本。
 *
 * 沿用 verify-mock-time.mjs / verify-close-to-tray.mjs 的 Vite SSR 模块加载方式：
 * 1. 验证 sensory.ts 信号色解析、默认值、无 AudioContext/window 环境安全降级；
 * 2. 验证 ui.store.ts 庆典弹层状态机（open/close/clear/reset 生命周期）；
 * 3. 验证 celebration-overlay.tsx 三档结果到庆典模式的精确映射；
 * 4. 验证 tokens.css 严格单色预设、无障碍覆写完整且无旧版梅紫/米色硬编码残留；
 * 5. 验证 settings-view.tsx 集成单一信号色与音效开关，且保留全部既有设置项。
 *
 * 用法：node src/dev/verify-mono-pulse.mjs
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

const server = await createServer({
  server: { middlewareMode: true },
  appType: "custom",
  logLevel: "error",
});

try {
  const sensory = await server.ssrLoadModule("/src/lib/sensory.ts");
  const uiStoreMod = await server.ssrLoadModule("/src/store/ui.store.ts");
  const celebMod = await server.ssrLoadModule("/src/components/celebration-overlay.tsx");

  // ── 1. 感官模块与单色预设 ─────────────────────────────────────────
  eq("默认信号色解析回退为 vermilion", sensory.parseAccentPreset(null), "vermilion");
  eq("非法信号色解析回退为 vermilion", sensory.parseAccentPreset("rainbow"), "vermilion");
  eq("合法信号色 chrome", sensory.parseAccentPreset("chrome"), "chrome");
  eq("合法信号色 sage", sensory.parseAccentPreset("sage"), "sage");
  eq("ACCENT_ORDER 包含恰好 3 套单色预设", sensory.ACCENT_ORDER.length, 3);

  const prefs = sensory.readSensoryPrefs();
  eq("SSR 环境默认 accent = vermilion", prefs.accent, "vermilion");
  eq("SSR 环境默认 soundEnabled = true", prefs.soundEnabled, true);

  let audioSafe = true;
  try {
    sensory.playTactileClick();
    sensory.playIgniteTone();
    sensory.playCelebrationChord("breakthrough");
    sensory.playCelebrationChord("momentum");
    sensory.playCelebrationChord("sanctuary");
    sensory.startAmbientSound("brown");
    sensory.startAmbientSound("pulse");
    sensory.stopAmbientSound();
  } catch {
    audioSafe = false;
  }
  check("无 AudioContext 环境调用全部音频接口不抛错", audioSafe);

  // ── 2. 庆典模式映射 ───────────────────────────────────────────────
  eq("completed → breakthrough", celebMod.celebrationModeOf("completed"), "breakthrough");
  eq("partial → momentum", celebMod.celebrationModeOf("partial"), "momentum");
  eq("stopped_here → sanctuary", celebMod.celebrationModeOf("stopped_here"), "sanctuary");

  // ── 3. UI Store 庆典状态机 ────────────────────────────────────────
  const store = uiStoreMod.useUiStore;
  store.getState().reset();
  eq("初始 celebration 为 null", store.getState().celebration, null);

  store.getState().openCelebration({
    kind: "completed",
    taskTitle: "写周报",
    stepAction: "写 3 个关键词",
    minutes: 5,
    note: "很顺",
  });
  const first = store.getState().celebration;
  check("openCelebration 写入 payload", first !== null && first.taskTitle === "写周报");
  eq("首次 celebration id = 1", first?.id, 1);

  store.getState().openCelebration({
    kind: "partial",
    taskTitle: "重构模块",
    minutes: 3,
  });
  eq("二次 celebration id 单调递增为 2", store.getState().celebration?.id, 2);

  store.getState().closeCelebration();
  eq("closeCelebration 清空状态", store.getState().celebration, null);

  store.getState().openCelebration({
    kind: "stopped_here",
    taskTitle: "休息一下",
    minutes: 2,
  });
  store.getState().reset();
  eq("reset（清库边界）同步清空 celebration", store.getState().celebration, null);

  // ── 4. 设计令牌与设置页静态不变量 ────────────────────────────────
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
  const [tokensCss, settingsTsx, mainShellTsx, timerViewTsx] = await Promise.all([
    readFile(path.join(root, "src/styles/tokens.css"), "utf8"),
    readFile(path.join(root, "src/features/settings/settings-view.tsx"), "utf8"),
    readFile(path.join(root, "src/features/main/main-shell.tsx"), "utf8"),
    readFile(path.join(root, "src/features/timer/timer-view.tsx"), "utf8"),
  ]);

  check("tokens.css 定义暗色曜石黑", tokensCss.includes('[data-theme="dark"]'));
  check("tokens.css 定义纯银黑白预设", tokensCss.includes('[data-accent="chrome"]'));
  check("tokens.css 定义冷松单色预设", tokensCss.includes('[data-accent="sage"]'));
  check("tokens.css 保留高对比模式", tokensCss.includes('[data-contrast="high"]'));
  check("tokens.css 保留色弱友好模式", tokensCss.includes('[data-cvd="true"]'));
  check("tokens.css 保留减少动效模式", tokensCss.includes('[data-motion="reduce"]'));
  check("tokens.css 无旧版梅紫/米色残留", !/#7d423b|#f7f4ef|#312432|#261a2a/i.test(tokensCss));

  check("设置页包含单一信号色选择器", settingsTsx.includes("单一信号色"));
  check("设置页包含音效开关与试听", settingsTsx.includes("试听庆典和弦"));
  check("设置页保留隐私与数据分区", settingsTsx.includes("隐私与数据"));
  check("主壳挂载顶层 CelebrationOverlay", mainShellTsx.includes("<CelebrationOverlay"));
  check("主壳采用底部空间坞导航", mainShellTsx.includes("spatial-dock"));
  check(
    "TimerView 结束会话后按数据世代而非组件存活触发庆典（避免卸载竞态）",
    timerViewTsx.includes("isCurrentGeneration(generation)") &&
      timerViewTsx.includes("openCelebration("),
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

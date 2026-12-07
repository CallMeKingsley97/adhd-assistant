/**
 * MONO PULSE 感官引擎与跨窗视觉偏好（零外部资源依赖）：
 * - 单一信号色（vermilion / chrome / sage）与音效开关存在 localStorage，
 *   经 storage 事件在 main / bar / capture / settings 四窗间即时同步，
 *   不侵入后端 SQLite / IPC 契约。
 * - 纯 Web Audio API 合成机械点击、启动升调、三档庆典晶振和弦与专注声景（布朗噪音 / 40Hz 柔波），
 *   在无音频上下文或静音/降级环境下安全静默。
 */
import { useEffect, useState } from "react";

export type AccentPreset = "vermilion" | "chrome" | "sage";
export type CelebrationMode = "breakthrough" | "momentum" | "sanctuary";
export type AmbientSoundscape = "off" | "brown" | "pulse";

export interface AccentMeta {
  id: AccentPreset;
  label: string;
  hint: string;
  swatchDark: string;
  swatchLight: string;
}

export const ACCENT_ORDER: AccentPreset[] = ["vermilion", "chrome", "sage"];

export const ACCENT_META: Record<AccentPreset, AccentMeta> = {
  vermilion: {
    id: "vermilion",
    label: "炽橙信号",
    hint: "工业仪表经典橙，高辨识度",
    swatchDark: "#ff5500",
    swatchLight: "#ea4c00",
  },
  chrome: {
    id: "chrome",
    label: "纯银黑白",
    hint: "极致无彩色，仅靠黑白与金属高光",
    swatchDark: "#f4f4f5",
    swatchLight: "#18181b",
  },
  sage: {
    id: "sage",
    label: "冷松单色",
    hint: "冷静低刺激的单色信号",
    swatchDark: "#10b981",
    swatchLight: "#059669",
  },
};

const STORAGE_ACCENT = "mono_pulse.accent";
const STORAGE_SOUND = "mono_pulse.sound_enabled";
const SENSORY_EVENT = "mono-pulse-sensory-changed";

export interface SensoryPrefs {
  accent: AccentPreset;
  soundEnabled: boolean;
}

function safeStorageGet(key: string): string | null {
  try {
    if (typeof window === "undefined" || !window.localStorage) return null;
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeStorageSet(key: string, value: string): void {
  try {
    if (typeof window === "undefined" || !window.localStorage) return;
    window.localStorage.setItem(key, value);
  } catch {
    // 隐私模式或受限环境写入失败时静默忽略，不阻塞交互。
  }
}

export function parseAccentPreset(raw: string | null | undefined): AccentPreset {
  if (raw === "chrome" || raw === "sage" || raw === "vermilion") return raw;
  return "vermilion";
}

export function readSensoryPrefs(): SensoryPrefs {
  const accent = parseAccentPreset(safeStorageGet(STORAGE_ACCENT));
  const rawSound = safeStorageGet(STORAGE_SOUND);
  const soundEnabled = rawSound === null ? true : rawSound !== "false";
  return { accent, soundEnabled };
}

function notifyLocalListeners(): void {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(SENSORY_EVENT));
  }
}

export function setAccentPreset(accent: AccentPreset): void {
  safeStorageSet(STORAGE_ACCENT, accent);
  if (typeof document !== "undefined") {
    document.documentElement.dataset.accent = accent;
  }
  notifyLocalListeners();
}

export function setSoundEnabled(enabled: boolean): void {
  safeStorageSet(STORAGE_SOUND, enabled ? "true" : "false");
  if (!enabled) stopAmbientSound();
  notifyLocalListeners();
}

export function useSensoryPrefs(): {
  accent: AccentPreset;
  soundEnabled: boolean;
  setAccent: (next: AccentPreset) => void;
  setSound: (next: boolean) => void;
} {
  const [prefs, setPrefs] = useState<SensoryPrefs>(() => readSensoryPrefs());

  useEffect(() => {
    function sync(): void {
      setPrefs(readSensoryPrefs());
    }
    window.addEventListener(SENSORY_EVENT, sync);
    window.addEventListener("storage", sync);
    return () => {
      window.removeEventListener(SENSORY_EVENT, sync);
      window.removeEventListener("storage", sync);
    };
  }, []);

  return {
    accent: prefs.accent,
    soundEnabled: prefs.soundEnabled,
    setAccent: setAccentPreset,
    setSound: setSoundEnabled,
  };
}

/** 当前是否处于减少动效态（同时尊重应用内显式开关与系统偏好）。 */
export function isReducedMotionActive(): boolean {
  if (typeof document === "undefined" || typeof window === "undefined") return false;
  const mode = document.documentElement.dataset.motion;
  if (mode === "reduce") return true;
  if (mode === "full") return false;
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}

/** 读取当前生效的单一信号色计算值（供 Canvas 粒子与星图使用）。 */
export function resolveSignalHex(): string {
  if (typeof document !== "undefined" && typeof window !== "undefined") {
    const computed = window.getComputedStyle(document.documentElement).getPropertyValue("--action").trim();
    if (computed) return computed;
  }
  return "#ff5500";
}

// ============================================================
// 纯 Web Audio API 合成器（零外部音频文件）
// ============================================================

let sharedAudioCtx: AudioContext | null = null;
let activeAmbientStop: (() => void) | null = null;

function ensureAudioContext(): AudioContext | null {
  if (!readSensoryPrefs().soundEnabled) return null;
  if (typeof window === "undefined") return null;
  try {
    const AudioCtor =
      window.AudioContext ??
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtor) return null;
    if (!sharedAudioCtx) {
      sharedAudioCtx = new AudioCtor();
    }
    if (sharedAudioCtx.state === "suspended") {
      void sharedAudioCtx.resume().catch(() => undefined);
    }
    return sharedAudioCtx;
  } catch {
    return null;
  }
}

/** 极短促的机械按键轻响。 */
export function playTactileClick(freq = 520): void {
  const ctx = ensureAudioContext();
  if (!ctx) return;
  try {
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sine";
    osc.frequency.setValueAtTime(freq, now);
    osc.frequency.exponentialRampToValueAtTime(freq * 1.18, now + 0.04);
    gain.gain.setValueAtTime(0.032, now);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.048);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.055);
  } catch {
    // 忽略被浏览器自动播放策略拦截的异常
  }
}

/** 点火进入专注力场的三音阶升调。 */
export function playIgniteTone(): void {
  const ctx = ensureAudioContext();
  if (!ctx) return;
  try {
    const now = ctx.currentTime;
    const notes = [329.63, 440, 587.33];
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const t = now + idx * 0.045;
      osc.type = "triangle";
      osc.frequency.setValueAtTime(freq, t);
      gain.gain.setValueAtTime(0.0001, t);
      gain.gain.exponentialRampToValueAtTime(0.055, t + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.32);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.35);
    });
  } catch {
    // 静默降级
  }
}

/** 三档正向完成结果对应的合成和弦。 */
export function playCelebrationChord(mode: CelebrationMode): void {
  const ctx = ensureAudioContext();
  if (!ctx) return;
  try {
    const now = ctx.currentTime;
    const presets: Record<
      CelebrationMode,
      { notes: number[]; type: OscillatorType; gap: number; dur: number; peak: number }
    > = {
      breakthrough: {
        notes: [523.25, 659.25, 783.99, 1046.5, 1318.51],
        type: "triangle",
        gap: 0.05,
        dur: 0.68,
        peak: 0.068,
      },
      momentum: {
        notes: [440, 587.33, 880],
        type: "sine",
        gap: 0.06,
        dur: 0.56,
        peak: 0.058,
      },
      sanctuary: {
        notes: [329.63, 392, 493.88, 659.25],
        type: "sine",
        gap: 0.095,
        dur: 0.88,
        peak: 0.048,
      },
    };
    const preset = presets[mode];
    preset.notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const startAt = now + idx * preset.gap;
      osc.type = preset.type;
      osc.frequency.setValueAtTime(freq, startAt);
      gain.gain.setValueAtTime(0.0001, startAt);
      gain.gain.exponentialRampToValueAtTime(preset.peak, startAt + 0.022);
      gain.gain.exponentialRampToValueAtTime(0.0001, startAt + preset.dur);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(startAt);
      osc.stop(startAt + preset.dur + 0.05);
    });
  } catch {
    // 静默降级
  }
}

export function stopAmbientSound(): void {
  if (activeAmbientStop) {
    try {
      activeAmbientStop();
    } catch {
      // 忽略已停止的音频节点
    }
    activeAmbientStop = null;
  }
}

/** 专注环境声景：布朗噪音（屏蔽环境杂念）或柔和低频脉冲。 */
export function startAmbientSound(mode: AmbientSoundscape): void {
  stopAmbientSound();
  if (mode === "off") return;
  const ctx = ensureAudioContext();
  if (!ctx) return;

  try {
    if (mode === "brown") {
      const bufferSize = ctx.sampleRate * 2;
      const buffer = ctx.createBuffer(1, bufferSize, ctx.sampleRate);
      const output = buffer.getChannelData(0);
      let lastOut = 0;
      for (let i = 0; i < bufferSize; i += 1) {
        const white = Math.random() * 2 - 1;
        output[i] = (lastOut + 0.02 * white) / 1.02;
        lastOut = output[i] ?? 0;
        output[i] = (output[i] ?? 0) * 1.85;
      }
      const source = ctx.createBufferSource();
      source.buffer = buffer;
      source.loop = true;
      const gain = ctx.createGain();
      gain.gain.value = 0.045;
      source.connect(gain);
      gain.connect(ctx.destination);
      source.start();
      activeAmbientStop = () => {
        source.stop();
        source.disconnect();
        gain.disconnect();
      };
      return;
    }

    // 柔和低频节律波
    const carrier = ctx.createOscillator();
    const lfo = ctx.createOscillator();
    const lfoGain = ctx.createGain();
    const masterGain = ctx.createGain();
    carrier.type = "sine";
    carrier.frequency.value = 174;
    lfo.type = "sine";
    lfo.frequency.value = 4;
    lfoGain.gain.value = 0.012;
    masterGain.gain.value = 0.026;
    lfo.connect(lfoGain);
    lfoGain.connect(masterGain.gain);
    carrier.connect(masterGain);
    masterGain.connect(ctx.destination);
    carrier.start();
    lfo.start();
    activeAmbientStop = () => {
      carrier.stop();
      lfo.stop();
      carrier.disconnect();
      lfo.disconnect();
      masterGain.disconnect();
    };
  } catch {
    activeAmbientStop = null;
  }
}

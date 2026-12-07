import { AnimatePresence, motion } from "motion/react";
import { RotateCw, Sparkles, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import type { FinishOutcome, ToneStyle } from "../lib/ipc";
import { SPRING_BOUNCY } from "../lib/motion";
import {
  isReducedMotionActive,
  playCelebrationChord,
  playTactileClick,
  resolveSignalHex,
  type CelebrationMode,
} from "../lib/sensory";
import { useSettingsStore } from "../store/settings.store";
import { useUiStore, type CelebrationPayload } from "../store/ui.store";
import { Button } from "./ui/button";
import { cn } from "./ui/cn";

interface SparkParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  len: number;
  color: string;
  alpha: number;
  decay: number;
  mode: CelebrationMode;
}

export function celebrationModeOf(kind: FinishOutcome["kind"]): CelebrationMode {
  if (kind === "completed") return "breakthrough";
  if (kind === "partial") return "momentum";
  return "sanctuary";
}

interface CopyItem {
  headline: string;
  sub: string;
}

const COPY_POOL: Record<CelebrationMode, Record<ToneStyle, CopyItem[]>> = {
  breakthrough: {
    gentle: [
      {
        headline: "你正面击穿了启动墙。",
        sub: "最消耗能量的「开始阻力」已经被你跨过去了。不需要向任何人证明，这一步就是赢了。",
      },
      {
        headline: "多巴胺已到账。",
        sub: "大脑刚刚拿到一条真实证据：哪怕起初觉得难，你依然稳稳地把它拿下了。",
      },
    ],
    neutral: [
      {
        headline: "这一步已经稳稳拿下。",
        sub: "从念头落到完成的闭环已经走通，这条真实记录已存入你的行动星图。",
      },
      {
        headline: "破壁完成，推进有效。",
        sub: "阻力最大的阶段已经结束，可以自然决定休息或继续下一小步。",
      },
    ],
    direct: [
      {
        headline: "干得漂亮，直接拿下。",
        sub: "你刚才把最难的惯性踩碎了。这一段专注含金量很高，记进战绩。",
      },
      {
        headline: "击穿卡点，节奏在线。",
        sub: "不是靠意志力硬撑，而是靠行动赢下来的。给自己点个赞。",
      },
    ],
  },
  momentum: {
    gentle: [
      {
        headline: "从 0 到 0.1，齿轮已经咬合。",
        sub: "没做完完全没关系——你撬动了最重的那块静止惯性，真实推进的每一毫米都算数。",
      },
      {
        headline: "破冰完成，已经往前走了。",
        sub: "下一次再回来时，你面对的不再是空白页，而是自己亲手开好的头。",
      },
    ],
    neutral: [
      {
        headline: "已推进一段真实进展。",
        sub: "任务状态保持可继续，刚才花掉的时间与进展都已如实刻录。",
      },
    ],
    direct: [
      {
        headline: "开局已破冰，算你推进。",
        sub: "0 到 0.1 比 0.1 到 1 难得多。这波不亏，随时能接着打。",
      },
    ],
  },
  sanctuary: {
    gentle: [
      {
        headline: "知道何时停下，是极高的清醒。",
        sub: "这不是放弃，而是在替未来的自己守住电量。现在放心松开肩膀，去喝口水。",
      },
      {
        headline: "今天到这里，已经足够好了。",
        sub: "刚才那段尝试已经完整刻录，接下来允许自己真正休息一下。",
      },
    ],
    neutral: [
      {
        headline: "已在此处稳妥停靠。",
        sub: "本次投入已记录，不需要解释原因。恢复后再决定是否继续。",
      },
    ],
    direct: [
      {
        headline: "及时刹车，保住电量。",
        sub: "硬撑只会透支后半程。现在停下是聪明选择，记录已留存。",
      },
    ],
  },
};

const STAMPS: Record<CelebrationMode, string[]> = {
  breakthrough: ["爽到了", "其实没那么难", "状态在线", "干得漂亮"],
  momentum: ["破冰成功", "往前推了一点", "给自己点赞"],
  sanctuary: ["松了口气", "去喝口水", "照顾自己"],
};

const MODE_BADGE: Record<CelebrationMode, string> = {
  breakthrough: "● BREAKTHROUGH · 破壁印记已铸造",
  momentum: "◐ MOMENTUM · 推进微光已刻录",
  sanctuary: "○ SANCTUARY · 蓄能停靠已保存",
};

function Emblem({ mode }: { mode: CelebrationMode }) {
  if (mode === "breakthrough") {
    return (
      <svg viewBox="0 0 84 84" className="h-20 w-20" aria-hidden>
        <circle cx="42" cy="42" r="37" fill="var(--spotlight-deep)" stroke="var(--spotlight-line)" strokeWidth="1" />
        <circle
          cx="42"
          cy="42"
          r="30"
          fill="none"
          stroke="var(--action)"
          strokeWidth="1.25"
          strokeDasharray="3 4"
        />
        <polygon
          points="42,14 62,42 42,70 22,42"
          fill="var(--spotlight)"
          stroke="var(--action)"
          strokeWidth="1.8"
        />
        <polygon points="42,14 62,42 42,42" fill="var(--action)" fillOpacity="0.28" />
        <circle cx="42" cy="42" r="4" fill="var(--spotlight-ink)" />
      </svg>
    );
  }
  if (mode === "momentum") {
    return (
      <svg viewBox="0 0 84 84" className="h-20 w-20" aria-hidden>
        <circle cx="42" cy="42" r="36" fill="var(--spotlight-deep)" stroke="var(--spotlight-line)" strokeWidth="1" />
        <path
          d="M 42 15 A 27 27 0 1 1 15 42"
          fill="none"
          stroke="var(--spotlight-ink)"
          strokeWidth="2"
          strokeLinecap="round"
        />
        <circle cx="42" cy="15" r="3.5" fill="var(--action)" />
        <circle cx="42" cy="42" r="6" fill="none" stroke="var(--spotlight-muted)" strokeWidth="1.4" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 84 84" className="h-20 w-20" aria-hidden>
      <circle cx="42" cy="42" r="36" fill="var(--spotlight-deep)" stroke="var(--spotlight-line)" strokeWidth="1" />
      <circle cx="42" cy="42" r="22" fill="none" stroke="var(--spotlight-line)" strokeWidth="1.1" />
      <circle
        cx="42"
        cy="42"
        r="10"
        fill="var(--spotlight)"
        stroke="var(--spotlight-ink)"
        strokeOpacity="0.7"
        strokeWidth="1.2"
      />
    </svg>
  );
}

export interface CelebrationOverlayProps {
  /** 预览页用：传入静态载荷直接嵌入展示。 */
  preview?: CelebrationPayload | null;
  embedded?: boolean;
  onOpenLedger?: () => void;
}

/**
 * 破壁庆典引擎：严格单色光针/微光物理 + 合成和弦 + 几何印记 + 深度共情文案。
 * 挂载在主壳层而非 TimerView 内部，确保会话结束后仍能完整呈现。
 */
export function CelebrationOverlay({
  preview = null,
  embedded = false,
  onOpenLedger,
}: CelebrationOverlayProps) {
  const storePayload = useUiStore((state) => state.celebration);
  const closeStore = useUiStore((state) => state.closeCelebration);
  const tone = useSettingsStore((state) => state.settings?.tone ?? "gentle");
  const payload = preview ?? storePayload;

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const particlesRef = useRef<SparkParticle[]>([]);
  const [selectedStamp, setSelectedStamp] = useState<string | null>(null);
  const [replayCount, setReplayCount] = useState(0);

  const mode: CelebrationMode = payload ? celebrationModeOf(payload.kind) : "breakthrough";

  const emitSparks = useCallback(
    (targetMode: CelebrationMode, playAudio: boolean): void => {
      if (playAudio) playCelebrationChord(targetMode);
      if (isReducedMotionActive()) return;
      const canvas = canvasRef.current;
      if (!canvas) return;
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;

      const cx = rect.width / 2;
      const cy = rect.height / 2 - 72;
      const sig = resolveSignalHex();
      const colors =
        targetMode === "breakthrough"
          ? [sig, "#fafafa", "#e4e4e7"]
          : targetMode === "momentum"
            ? ["#fafafa", "#d4d4d8", "#a1a1aa"]
            : ["#e4e4e7", "#a1a1aa"];
      const count = targetMode === "breakthrough" ? 90 : targetMode === "momentum" ? 54 : 30;

      for (let i = 0; i < count; i += 1) {
        const angle = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.28;
        const speed =
          targetMode === "sanctuary"
            ? 1.4 + Math.random() * 2.6
            : targetMode === "momentum"
              ? 3.2 + Math.random() * 5.8
              : 4.5 + Math.random() * 8.8;
        particlesRef.current.push({
          x: cx,
          y: cy,
          vx: Math.cos(angle) * speed,
          vy: Math.sin(angle) * speed - (targetMode === "sanctuary" ? 0.5 : 1.2),
          len: targetMode === "breakthrough" ? 8 + Math.random() * 16 : 3.5 + Math.random() * 5,
          color: colors[i % colors.length] ?? "#fafafa",
          alpha: 1,
          decay: targetMode === "sanctuary" ? 0.009 : 0.012 + Math.random() * 0.009,
          mode: targetMode,
        });
      }
    },
    [],
  );

  // 触发初始光束与合成和弦
  useEffect(() => {
    if (!payload) return;
    setSelectedStamp(null);
    const frame = window.requestAnimationFrame(() => {
      emitSparks(celebrationModeOf(payload.kind), !preview);
    });
    return () => window.cancelAnimationFrame(frame);
  }, [payload, preview, emitSparks]);

  // 粒子渲染循环（减少动效或关闭时自动停转）
  useEffect(() => {
    if (!payload || isReducedMotionActive()) return undefined;
    const canvas = canvasRef.current;
    if (!canvas) return undefined;
    const ctx = canvas.getContext("2d");
    if (!ctx) return undefined;

    function syncSize(): void {
      const node = canvasRef.current;
      if (!node || !ctx) return;
      const rect = node.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      node.width = Math.max(1, Math.floor(rect.width * dpr));
      node.height = Math.max(1, Math.floor(rect.height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    syncSize();
    window.addEventListener("resize", syncSize);

    let rafId = 0;
    function tick(): void {
      const node = canvasRef.current;
      if (!node || !ctx) return;
      const rect = node.getBoundingClientRect();
      ctx.clearRect(0, 0, rect.width, rect.height);

      const list = particlesRef.current;
      for (let i = list.length - 1; i >= 0; i -= 1) {
        const s = list[i];
        if (!s) continue;
        s.x += s.vx;
        s.y += s.vy;
        s.vx *= 0.968;
        s.vy = s.vy * 0.968 + (s.mode === "sanctuary" ? -0.008 : 0.048);
        s.alpha -= s.decay;
        if (s.alpha <= 0) {
          list.splice(i, 1);
          continue;
        }
        ctx.save();
        ctx.globalAlpha = Math.max(0, s.alpha);
        if (s.mode === "breakthrough") {
          const ang = Math.atan2(s.vy, s.vx);
          ctx.strokeStyle = s.color;
          ctx.shadowColor = s.color;
          ctx.shadowBlur = 10;
          ctx.lineWidth = 2.1;
          ctx.lineCap = "round";
          ctx.beginPath();
          ctx.moveTo(s.x, s.y);
          ctx.lineTo(s.x - Math.cos(ang) * s.len, s.y - Math.sin(ang) * s.len);
          ctx.stroke();
        } else {
          ctx.fillStyle = s.color;
          ctx.shadowColor = s.color;
          ctx.shadowBlur = 8;
          ctx.beginPath();
          ctx.arc(s.x, s.y, s.len * 0.42, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      }
      rafId = window.requestAnimationFrame(tick);
    }

    rafId = window.requestAnimationFrame(tick);
    return () => {
      window.removeEventListener("resize", syncSize);
      window.cancelAnimationFrame(rafId);
      particlesRef.current = [];
    };
  }, [payload, replayCount]);

  // Esc 快捷键关闭
  useEffect(() => {
    if (!payload || embedded) return undefined;
    function onKeyDown(event: KeyboardEvent): void {
      if (event.key === "Escape") {
        event.preventDefault();
        closeStore();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [payload, embedded, closeStore]);

  if (!payload) return null;

  const pool = COPY_POOL[mode][tone] ?? COPY_POOL[mode].gentle;
  const copy = pool[payload.id % pool.length] ?? pool[0]!;
  const stamps = STAMPS[mode];

  function handleReplay(): void {
    setReplayCount((c) => c + 1);
    emitSparks(mode, true);
  }

  function handleClose(): void {
    playTactileClick(600);
    if (!preview) closeStore();
  }

  function handleGoLedger(): void {
    playTactileClick(740);
    if (!preview) closeStore();
    onOpenLedger?.();
  }

  const card = (
    <motion.div
      key={payload.id}
      initial={{ opacity: 0, scale: 0.94, y: 12 }}
      animate={{ opacity: 1, scale: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.96, y: 6 }}
      transition={SPRING_BOUNCY}
      role="dialog"
      aria-modal={!embedded}
      aria-label={copy.headline}
      className="spotlight spotlight-orbit relative z-10 w-full max-w-[29rem] items-center gap-4 text-center"
    >
      {!embedded ? (
        <button
          type="button"
          onClick={handleClose}
          aria-label="关闭庆典卡片"
          className="pressable absolute right-4 top-4 grid size-8 place-items-center rounded-full border border-white/15 bg-white/5 text-spotlight-muted hover:border-white/35 hover:text-spotlight-ink"
        >
          <X size={15} aria-hidden />
        </button>
      ) : null}

      <div className="relative flex items-center justify-center pt-1">
        <span
          key={`r1-${payload.id}-${replayCount}`}
          aria-hidden
          className={cn(
            "mono-radar-ring pointer-events-none absolute h-20 w-20 rounded-full border",
            mode === "breakthrough" ? "border-[var(--action)]/80" : "border-white/40",
          )}
        />
        <span
          key={`r2-${payload.id}-${replayCount}`}
          aria-hidden
          className={cn(
            "mono-radar-ring-delay pointer-events-none absolute h-20 w-20 rounded-full border opacity-0",
            mode === "breakthrough" ? "border-white/45" : "border-white/25",
          )}
        />
        <Emblem mode={mode} />
      </div>

      <span
        className={cn(
          "inline-flex items-center gap-1.5 rounded-pill border px-3 py-1 font-mono text-[11px] font-semibold tracking-wider",
          mode === "breakthrough"
            ? "border-[var(--action)]/50 bg-[var(--action-soft)] text-[var(--spotlight-accent)]"
            : "border-white/20 bg-white/6 text-spotlight-ink",
        )}
      >
        {MODE_BADGE[mode]}
      </span>

      <div className="space-y-2">
        <h2 className="text-[1.45rem] font-bold tracking-tight text-spotlight-ink">{copy.headline}</h2>
        <p className="t-caption mx-auto max-w-sm text-spotlight-muted">{copy.sub}</p>
      </div>

      <div className="w-full rounded-control border border-white/12 bg-black/30 px-4 py-3 text-left">
        <div className="flex items-center justify-between gap-2 font-mono text-[11px] text-spotlight-muted">
          <span className="truncate">PROOF · {payload.taskTitle}</span>
          <span className="num shrink-0 text-spotlight-ink">{Math.max(1, payload.minutes)} MIN</span>
        </div>
        {payload.stepAction ? (
          <p className="t-micro mt-1 truncate text-spotlight-muted">{payload.stepAction}</p>
        ) : null}
        {payload.note ? (
          <p className="t-caption mt-1.5 border-t border-white/10 pt-1.5 text-spotlight-ink">
            「{payload.note}」
          </p>
        ) : null}
      </div>

      <div className="w-full space-y-1.5">
        <p className="t-micro text-spotlight-muted">给此刻盖一个感受印章</p>
        <div className="flex flex-wrap justify-center gap-1.5">
          {stamps.map((stamp) => {
            const active = selectedStamp === stamp;
            return (
              <button
                key={stamp}
                type="button"
                aria-pressed={active}
                onClick={() => {
                  setSelectedStamp(stamp);
                  emitSparks(mode, true);
                }}
                className={cn(
                  "pressable rounded-pill border px-3 py-1 text-xs transition-colors",
                  active
                    ? "border-[var(--action)] bg-[var(--action-soft)] font-semibold text-spotlight-ink"
                    : "border-white/15 bg-white/5 text-spotlight-muted hover:border-white/35 hover:text-spotlight-ink",
                )}
              >
                {stamp}
              </button>
            );
          })}
        </div>
      </div>

      <div className="flex w-full items-center gap-2 pt-1">
        <Button
          variant="ghost"
          size="sm"
          onClick={handleReplay}
          className="h-11 border border-white/15 bg-white/5 px-3.5 text-spotlight-ink hover:bg-white/12 hover:text-spotlight-ink"
        >
          <RotateCw size={14} aria-hidden />
          再放光束
        </Button>
        {onOpenLedger ? (
          <Button variant="spotlight" className="h-11 flex-1" onClick={handleGoLedger}>
            <Sparkles size={15} aria-hidden />
            查看行动星图
          </Button>
        ) : (
          <Button variant="spotlight" className="h-11 flex-1" onClick={handleClose}>
            继续下一步
          </Button>
        )}
      </div>
    </motion.div>
  );

  if (embedded) {
    return (
      <div className="relative flex min-h-[28rem] items-center justify-center overflow-hidden rounded-card bg-[#070709] p-6">
        {card}
        <canvas ref={canvasRef} className="pointer-events-none absolute inset-0 z-20 h-full w-full" aria-hidden />
      </div>
    );
  }

  return (
    <AnimatePresence>
      <div className="fixed inset-0 z-[35] flex items-center justify-center bg-[#060608]/85 p-4 backdrop-blur-xl">
        {card}
        <canvas ref={canvasRef} className="pointer-events-none absolute inset-0 z-20 h-full w-full" aria-hidden />
      </div>
    </AnimatePresence>
  );
}

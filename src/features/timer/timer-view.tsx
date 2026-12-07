import { dataGeneration, isCurrentGeneration, useDataGuard } from "../../store/data.store";
import { CircleHelp, Pause, Play, Volume2, VolumeX } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";

import { RingTimer } from "../../components/ring-timer";
import { Button } from "../../components/ui/button";
import { cn } from "../../components/ui/cn";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { Textarea } from "../../components/ui/input";
import { FINISH_OPTIONS, LOW_ENERGY_ENOUGH_COPY } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { FinishOutcome, Task } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
import {
  isReducedMotionActive,
  playTactileClick,
  resolveSignalHex,
  startAmbientSound,
  stopAmbientSound,
  type AmbientSoundscape,
} from "../../lib/sensory";
import { formatEndTime, formatOvertime, formatRemaining } from "../../lib/time";
import { useSessionStore } from "../../store/session.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";

export interface TimerViewProps {
  onOpenBlocker: (task: Task) => void;
}

const SOUNDSCAPES: Array<{ id: AmbientSoundscape; label: string }> = [
  { id: "off", label: "静音" },
  { id: "brown", label: "布朗噪音" },
  { id: "pulse", label: "40Hz 柔波" },
];

/**
 * 心流反应堆计时器：精密表盘 + 单色轨道粒子 + 内置专注声景 + 三档正向完成触发器。
 * 无催促文案、无红色失败态；提交完成后触发破壁庆典引擎。
 */
export function TimerView({ onOpenBlocker }: TimerViewProps) {
  const isCurrent = useDataGuard();
  const session = useSessionStore((state) => state.session);
  const tick = useSessionStore((state) => state.tick);
  const tickReceivedAt = useSessionStore((state) => state.tickReceivedAt);
  const pause = useSessionStore((state) => state.pause);
  const resume = useSessionStore((state) => state.resume);
  const extend = useSessionStore((state) => state.extend);
  const finish = useSessionStore((state) => state.finish);
  const tasks = useTasksStore((state) => state.tasks);
  const [finishOpen, setFinishOpen] = useState(false);
  const [finishKind, setFinishKind] = useState<FinishOutcome["kind"] | null>(null);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [soundscape, setSoundscape] = useState<AmbientSoundscape>("off");
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const currentTick = tick && (!tick.sessionId || tick.sessionId === session?.id) ? tick : null;
  const state = currentTick?.state ?? session?.state ?? "starting";
  const remaining =
    currentTick?.remainingSec ?? Math.max(0, (session?.plannedSec ?? 0) - (session?.actualSec ?? 0));
  const overtime = currentTick?.overtimeSec ?? 0;
  const elapsed = Math.max(
    0,
    session?.actualSec ?? 0,
    (session?.plannedSec ?? 0) - remaining + overtime,
  );
  const countdown = Math.max(0, 3 - elapsed);
  const task = session ? tasks.find((item) => item.id === session.taskId) ?? null : null;
  const step = session?.stepId
    ? task?.steps?.find((candidate) => candidate.id === session.stepId) ?? null
    : null;

  const announcement = useMemo(() => {
    if (state === "starting") return "";
    if (state === "overtime") return `已超时 ${Math.max(1, Math.floor(overtime / 60))} 分钟`;
    if (state === "paused") return `已暂停，还剩 ${Math.max(1, Math.ceil(remaining / 60))} 分钟`;
    return `还剩 ${Math.max(1, Math.ceil(remaining / 60))} 分钟`;
  }, [state, remaining, overtime]);

  // 卸载或暂停时自动收起合成环境音，防止泄漏
  useEffect(() => {
    if (state === "paused") {
      stopAmbientSound();
    } else if (soundscape !== "off" && (state === "running" || state === "overtime")) {
      startAmbientSound(soundscape);
    }
    return () => {
      stopAmbientSound();
    };
  }, [soundscape, state]);

  // 底层克制单色轨道粒子（减少动效自动静默）
  useEffect(() => {
    if (isReducedMotionActive()) return undefined;
    const canvas = canvasRef.current;
    if (!canvas) return undefined;
    const ctx = canvas.getContext("2d");
    if (!ctx) return undefined;

    const dots = Array.from({ length: 20 }, (_, i) => ({
      angle: (Math.PI * 2 * i) / 20,
      radius: 126 + (i % 4) * 14,
      speed: (0.0014 + (i % 3) * 0.0008) * (i % 2 === 0 ? 1 : -1),
      size: i % 5 === 0 ? 2 : 1.25,
      accent: i % 5 === 0,
    }));

    function resize(): void {
      const node = canvasRef.current;
      if (!node || !ctx) return;
      const rect = node.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      node.width = Math.max(1, Math.floor(rect.width * dpr));
      node.height = Math.max(1, Math.floor(rect.height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    resize();
    window.addEventListener("resize", resize);
    let raf = 0;

    function draw(): void {
      const node = canvasRef.current;
      if (!node || !ctx) return;
      const rect = node.getBoundingClientRect();
      ctx.clearRect(0, 0, rect.width, rect.height);
      const cx = rect.width / 2;
      const cy = rect.height / 2 - 18;
      const isDark = document.documentElement.dataset.theme === "dark";
      const baseInk = isDark ? "#e4e4e7" : "#27272a";
      const sig = resolveSignalHex();
      const speedFactor = state === "running" ? 1 : 0.2;

      for (const dot of dots) {
        dot.angle += dot.speed * speedFactor;
        ctx.beginPath();
        ctx.arc(
          cx + Math.cos(dot.angle) * dot.radius,
          cy + Math.sin(dot.angle) * (dot.radius * 0.88),
          dot.size,
          0,
          Math.PI * 2,
        );
        ctx.fillStyle = dot.accent ? sig : baseInk;
        ctx.globalAlpha = dot.accent ? 0.55 : 0.18;
        ctx.fill();
      }
      ctx.globalAlpha = 1;
      raf = window.requestAnimationFrame(draw);
    }

    raf = window.requestAnimationFrame(draw);
    return () => {
      window.removeEventListener("resize", resize);
      window.cancelAnimationFrame(raf);
    };
  }, [state]);

  if (!session) return null;

  const end = tickReceivedAt === null ? null : formatEndTime(tickReceivedAt, remaining);
  const isOvertime = state === "overtime";
  const display = isOvertime ? formatOvertime(overtime) : formatRemaining(remaining);

  async function run(action: () => Promise<void>): Promise<void> {
    if (!isCurrent() || busy) return;
    setBusy(true);
    setActionError(null);
    try {
      await action();
    } catch (caught) {
      if (!isCurrent()) return;
      setActionError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  function openFinishWith(kind: FinishOutcome["kind"] | null): void {
    playTactileClick(kind === "completed" ? 680 : 520);
    setFinishKind(kind);
    setNote("");
    setFinishOpen(true);
  }

  async function confirmFinish(): Promise<void> {
    if (!isCurrent() || !finishKind) return;
    const generation = dataGeneration();
    setBusy(true);
    stopAmbientSound();
    const chosenKind = finishKind;
    const trimmedNote = note.trim() || null;
    const spentMin = Math.max(1, Math.round(elapsed / 60) || Math.round((session?.plannedSec ?? 60) / 60));
    const snapshotTitle = task?.title ?? "这一小步";
    const snapshotStep = step?.action ?? null;
    try {
      await finish({ kind: chosenKind, note: trimmedNote });
      // finish 会把 session 置空，MainShell 会同步卸载 TimerView；
      // 这里只能校验数据世代（防清库串代），不能用 isCurrent()（组件存活校验），
      // 否则卸载后会提前 return，导致顶层庆典永远不被唤起。
      if (!isCurrentGeneration(generation)) return;
      if (isCurrent()) setFinishOpen(false);
      useUiStore.getState().openCelebration({
        kind: chosenKind,
        taskTitle: snapshotTitle,
        stepAction: snapshotStep,
        minutes: spentMin,
        note: trimmedNote,
      });
    } catch (caught) {
      if (!isCurrentGeneration(generation)) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  return (
    <section className="session-stage mx-auto flex w-full max-w-[44rem] flex-1 flex-col items-center justify-center gap-5">
      <canvas ref={canvasRef} className="pointer-events-none absolute inset-0 h-full w-full" aria-hidden />

      <div className="relative z-10 text-center">
        <p className="eyebrow inline-flex items-center gap-2 text-action">
          <span
            className={cn(
              "h-1.5 w-1.5 rounded-full",
              state === "running"
                ? "animate-pulse bg-action"
                : isOvertime
                  ? "bg-overtime"
                  : "bg-ink-3",
            )}
            aria-hidden
          />
          FOCUS FIELD · {state === "paused" ? "PAUSED" : isOvertime ? "OVERTIME" : "ACTIVE"}
        </p>
        <h2 className="t-h1 mt-2 text-ink">{task?.title ?? "这一小步"}</h2>
        {step ? <p className="t-caption mt-1 text-ink-2">{step.action}</p> : null}
      </div>

      {/* 精密表盘 */}
      <div className="relative z-10 rounded-full border border-line bg-canvas/70 p-2.5 shadow-[inset_0_2px_8px_rgba(0,0,0,0.12)]">
        <div className="relative">
          <RingTimer
            remainingSec={isOvertime ? 0 : remaining}
            plannedSec={session.plannedSec}
            state={state}
            size={240}
            strokeWidth={7}
          />
          <div className="absolute inset-0 flex flex-col items-center justify-center">
            {state === "starting" ? (
              <>
                <span className="t-timer text-ink">{Math.max(1, countdown)}</span>
                <span className="t-caption mt-1 font-mono text-ink-2">READY</span>
              </>
            ) : (
              <>
                <span
                  className={cn("t-timer", isOvertime ? "text-overtime" : "text-ink")}
                  aria-hidden
                >
                  {display}
                </span>
                <span className="mt-2 inline-flex items-center gap-1.5 rounded-pill border border-line bg-surface/90 px-2.5 py-0.5 font-mono text-[11px] text-ink-2">
                  {state === "paused" ? "已暂停" : isOvertime ? "已超时" : "专注中"}
                </span>
              </>
            )}
          </div>
        </div>
      </div>

      {/* 预计结束时间 / 状态提示 */}
      <div className="relative z-10 min-h-7 text-center">
        {state === "starting" ? (
          <p className="t-caption text-ink-3">3 秒内可以取消，不会记录。</p>
        ) : state === "paused" ? (
          <p className="t-caption text-ink-3">已暂停，结束时间会顺延。</p>
        ) : isOvertime ? (
          <p className="t-caption text-overtime">时间到了，停下来也可以。</p>
        ) : end ? (
          <p className="num inline-flex items-center gap-1.5 rounded-pill border border-line bg-canvas/70 px-3 py-1 font-mono text-[12px] text-ink-2">
            预计 {end.time} 结束{end.crossesDay ? "（次日）" : ""}
          </p>
        ) : null}
      </div>

      {/* 内置极简声景切换（纯 Web Audio 合成） */}
      {state !== "starting" ? (
        <div
          role="group"
          aria-label="专注环境声景"
          className="relative z-10 inline-flex items-center gap-1 rounded-pill border border-line bg-canvas/80 p-1"
        >
          <span className="pl-2 pr-1 text-ink-3" aria-hidden>
            {soundscape === "off" ? <VolumeX size={13} /> : <Volume2 size={13} className="text-action" />}
          </span>
          {SOUNDSCAPES.map((item) => {
            const active = soundscape === item.id;
            return (
              <button
                key={item.id}
                type="button"
                aria-pressed={active}
                onClick={() => {
                  playTactileClick(560);
                  setSoundscape(item.id);
                }}
                className={cn(
                  "pressable rounded-pill px-2.5 py-1 font-mono text-[11px] transition-colors",
                  active
                    ? "bg-surface font-semibold text-ink shadow-sm"
                    : "text-ink-2 hover:text-ink",
                )}
              >
                {item.label}
              </button>
            );
          })}
        </div>
      ) : null}

      <p aria-live="polite" className="sr-only">
        {announcement}
      </p>

      {/* 交互控制区：直接给出三档正向结束入口 */}
      <div className="relative z-10 w-full max-w-[34rem]">
        <AnimatePresence mode="wait" initial={false}>
          {state === "starting" ? (
            <motion.div
              key="starting"
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={SPRING_UI}
              className="flex justify-center"
            >
              <Button
                variant="secondary"
                onClick={() =>
                  void run(async () => {
                    await finish({ kind: "stopped_here" });
                  })
                }
                disabled={busy}
              >
                取消
              </Button>
            </motion.div>
          ) : (
            <motion.div
              key={state}
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={SPRING_UI}
              className="space-y-3"
            >
              {/* 三档直达庆典触发条 */}
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                <Button
                  variant="spotlight"
                  className="h-11"
                  disabled={busy}
                  onClick={() => openFinishWith("completed")}
                >
                  ● 搞定了
                </Button>
                <Button
                  variant="secondary"
                  className="h-11"
                  disabled={busy}
                  onClick={() => openFinishWith("partial")}
                >
                  ◐ 推进了一步
                </Button>
                <Button
                  variant="ghost"
                  className="h-11 border border-line"
                  disabled={busy}
                  onClick={() => openFinishWith("stopped_here")}
                >
                  ○ 先停在这里
                </Button>
              </div>

              {/* 辅助控制条 */}
              <div className="flex flex-wrap items-center justify-center gap-2">
                {state === "running" ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      playTactileClick(420);
                      void run(pause);
                    }}
                  >
                    <Pause size={14} aria-hidden />
                    暂停
                  </Button>
                ) : state === "paused" ? (
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      playTactileClick(620);
                      void run(resume);
                    }}
                  >
                    <Play size={14} aria-hidden />
                    继续
                  </Button>
                ) : null}

                {isOvertime ? (
                  <>
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={busy}
                      onClick={() => void run(() => extend(5))}
                    >
                      再 5 分钟
                    </Button>
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={busy}
                      onClick={() => void run(() => extend(10))}
                    >
                      再 10 分钟
                    </Button>
                  </>
                ) : null}

                <Button
                  variant="ghost"
                  size="sm"
                  disabled={busy || !task}
                  onClick={() => {
                    playTactileClick(440);
                    if (task) onOpenBlocker(task);
                  }}
                >
                  <CircleHelp size={14} aria-hidden />
                  我卡住了
                </Button>
              </div>

              {isOvertime ? <p className="t-micro text-ink-3">{LOW_ENERGY_ENOUGH_COPY}</p> : null}
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      {actionError ? (
        <p role="alert" className="relative z-10 t-caption text-ink">
          {actionError}
        </p>
      ) : null}

      <Dialog open={finishOpen} onOpenChange={setFinishOpen}>
        <DialogContent label="刻录这一步" description="只记录真实发生，不评价做得好不好。">
          <div className="space-y-2">
            {FINISH_OPTIONS.map((option) => {
              const active = finishKind === option.kind;
              return (
                <button
                  key={option.kind}
                  type="button"
                  aria-pressed={active}
                  onClick={() => {
                    playTactileClick(560);
                    setFinishKind(option.kind);
                  }}
                  className={cn(
                    "pressable flex min-h-14 w-full flex-col items-start justify-center rounded-control border px-4 py-2 text-left transition-colors",
                    "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
                    active
                      ? "border-action bg-action-soft"
                      : "border-line bg-surface hover:bg-sunken",
                  )}
                >
                  <span className="t-body-strong text-ink">{option.label}</span>
                  <span className="t-caption text-ink-2">{option.hint}</span>
                </button>
              );
            })}
          </div>
          <Textarea
            className="mt-3"
            value={note}
            aria-label="留一句记录（可选）"
            placeholder="留一句给未来的自己（可选）"
            onChange={(event) => setNote(event.target.value)}
          />
          <div className="mt-4 flex items-center justify-end gap-2">
            <Button variant="ghost" onClick={() => setFinishOpen(false)} disabled={busy}>
              再继续一会
            </Button>
            <Button
              variant="spotlight"
              disabled={!finishKind || busy}
              onClick={() => void confirmFinish()}
            >
              刻录并庆祝
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </section>
  );
}

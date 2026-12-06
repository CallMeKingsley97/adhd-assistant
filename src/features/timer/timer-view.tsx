import { useDataGuard } from "../../store/data.store";
import { CircleHelp, Pause, Play, Square } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useMemo, useState } from "react";

import { RingTimer } from "../../components/ring-timer";
import { Button } from "../../components/ui/button";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { Textarea } from "../../components/ui/input";
import { FINISH_OPTIONS, LOW_ENERGY_ENOUGH_COPY } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { FinishOutcome, Task } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
import { formatEndTime, formatOvertime, formatRemaining } from "../../lib/time";
import { cn } from "../../components/ui/cn";
import { useSessionStore } from "../../store/session.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";

export interface TimerViewProps {
  onOpenBlocker: (task: Task) => void;
}

/**
 * 计时器：绝对结束时间 + 收缩环，超时只变灰蓝。
 * 无催促文案、无失败状态；结束方式只有“记下来”。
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
  const currentTick = tick && (!tick.sessionId || tick.sessionId === session?.id) ? tick : null;
  const state = currentTick?.state ?? session?.state ?? "starting";
  const remaining = currentTick?.remainingSec ?? Math.max(0, (session?.plannedSec ?? 0) - (session?.actualSec ?? 0));
  const overtime = currentTick?.overtimeSec ?? 0;
  // Starting 的三秒也由后端单调累计决定，重挂载不会重新给满三秒。
  const elapsed = Math.max(0, session?.actualSec ?? 0, (session?.plannedSec ?? 0) - remaining + overtime);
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

  async function confirmFinish(): Promise<void> {
    if (!isCurrent() || !finishKind) return;
    setBusy(true);
    try {
      await finish({ kind: finishKind, note: note.trim() || null });
      if (!isCurrent()) return;
      setFinishOpen(false);
      useUiStore.getState().showToast("记下了。");
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  return (
    <section className="session-stage mx-auto flex w-full max-w-[42rem] flex-1 flex-col items-center justify-center gap-5">
      <div className="text-center">
        <p className="eyebrow text-action">ONE STEP AT A TIME</p>
        <h2 className="editorial-title mt-2 text-ink">{task?.title ?? "这一小步"}</h2>
        {step ? <p className="t-caption mt-1 text-ink-2">{step.action}</p> : null}
      </div>

      <div className="relative rounded-full border border-line/70 bg-canvas/55 p-3 shadow-[inset_0_2px_6px_#261a2a0a,0_1px_0_var(--highlight-top)]">
        <div className="relative">
          <RingTimer
            remainingSec={isOvertime ? 0 : remaining}
            plannedSec={session.plannedSec}
            state={state}
            size={240}
            strokeWidth={10}
          />
          <div className="absolute inset-0 flex flex-col items-center justify-center">
            {state === "starting" ? (
              <>
                <span className="t-timer text-ink">{Math.max(1, countdown)}</span>
                <span className="t-caption mt-1 text-ink-2">准备开始</span>
              </>
            ) : (
              <>
                <span
                  className={cn("t-timer", isOvertime ? "text-overtime" : "text-ink")}
                  aria-hidden
                >
                  {display}
                </span>
                <span className="mt-1.5 inline-flex items-center gap-1.5 rounded-pill border border-line/80 bg-surface/90 px-2.5 py-0.5 t-micro text-ink-2">
                  <span
                    className={cn(
                      "h-1.5 w-1.5 rounded-full",
                      state === "running"
                        ? "animate-pulse bg-time"
                        : isOvertime
                          ? "bg-overtime"
                          : "bg-ink-3",
                    )}
                    aria-hidden
                  />
                  {state === "paused" ? "已暂停" : isOvertime ? "已超时" : "专注中"}
                </span>
              </>
            )}
          </div>
        </div>
      </div>

      <div className="min-h-7 text-center">
        {state === "starting" ? (
          <p className="t-caption text-ink-3">3 秒内可以取消，不会记录。</p>
        ) : state === "paused" ? (
          <p className="t-caption text-ink-3">已暂停，结束时间会顺延。</p>
        ) : isOvertime ? (
          <p className="t-caption text-overtime">时间到了，停下来也可以。</p>
        ) : end ? (
          <p className="num inline-flex items-center gap-1.5 rounded-pill border border-line bg-canvas/70 px-3 py-1 t-caption text-ink-2">
            预计 {end.time} 结束{end.crossesDay ? "（次日）" : ""}
          </p>
        ) : null}
      </div>

      <p aria-live="polite" className="sr-only">
        {announcement}
      </p>

      <AnimatePresence mode="wait" initial={false}>
        {state === "starting" ? (
          <motion.div
            key="starting"
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={SPRING_UI}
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
        ) : state === "running" ? (
          <motion.div
            key="running"
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={SPRING_UI}
            className="flex flex-wrap items-center justify-center gap-2"
          >
            <Button
              variant="primary"
              className="min-w-40"
              disabled={busy}
              onClick={() => void run(pause)}
            >
              <Pause size={16} aria-hidden />
              暂停
            </Button>
            <Button variant="secondary" disabled={busy} onClick={() => setFinishOpen(true)}>
              <Square size={14} aria-hidden />
              提前结束
            </Button>
            <Button
              variant="ghost"
              disabled={busy || !task}
              onClick={() => {
                if (task) onOpenBlocker(task);
              }}
            >
              <CircleHelp size={15} aria-hidden />
              我卡住了
            </Button>
          </motion.div>
        ) : state === "paused" ? (
          <motion.div
            key="paused"
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={SPRING_UI}
            className="flex flex-wrap items-center justify-center gap-2"
          >
            <Button variant="primary" className="min-w-40" disabled={busy} onClick={() => void run(resume)}>
              <Play size={16} aria-hidden />
              继续
            </Button>
            <Button variant="secondary" disabled={busy} onClick={() => setFinishOpen(true)}>
              结束这一小步
            </Button>
          </motion.div>
        ) : isOvertime ? (
          <motion.div
            key="overtime"
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={SPRING_UI}
            className="flex flex-col items-center gap-3"
          >
            <Button variant="primary" className="min-w-48" disabled={busy} onClick={() => setFinishOpen(true)}>
              结束这一小步
            </Button>
            <div className="flex items-center gap-2">
              <Button variant="secondary" disabled={busy} onClick={() => void run(() => extend(5))}>
                再 5 分钟
              </Button>
              <Button variant="secondary" disabled={busy} onClick={() => void run(() => extend(10))}>
                再 10 分钟
              </Button>
            </div>
            <p className="t-micro text-ink-3">{LOW_ENERGY_ENOUGH_COPY}</p>
          </motion.div>
        ) : null}
      </AnimatePresence>

      {actionError ? (
        <p role="alert" className="t-caption text-ink">
          {actionError}
        </p>
      ) : null}

      <Dialog open={finishOpen} onOpenChange={setFinishOpen}>
        <DialogContent label="这一步停在哪里？" description="只记录事实，不评价做得好不好。">
          <div className="space-y-2">
            {FINISH_OPTIONS.map((option) => {
              const active = finishKind === option.kind;
              return (
                <button
                  key={option.kind}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setFinishKind(option.kind)}
                  className={cn(
                    "pressable flex min-h-14 w-full flex-col items-start justify-center rounded-control border px-4 py-2 text-left transition-colors",
                    "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
                    active ? "border-ink bg-sunken" : "border-line bg-surface hover:bg-sunken",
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
            placeholder="留一句就好（可选）"
            onChange={(event) => setNote(event.target.value)}
          />
          <div className="mt-4 flex items-center justify-end gap-2">
            <Button variant="ghost" onClick={() => setFinishOpen(false)} disabled={busy}>
              先不记
            </Button>
            <Button
              variant="primary"
              disabled={!finishKind || busy}
              onClick={() => void confirmFinish()}
            >
              记下这一笔
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </section>
  );
}

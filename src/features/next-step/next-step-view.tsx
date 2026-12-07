import { useDataGuard } from "../../store/data.store";
import { Archive, ArrowRight, CircleHelp, ListTree, Play, RefreshCw } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";

import { AiBadge } from "../../components/ai-badge";
import { Button } from "../../components/ui/button";
import { errorMessage } from "../../lib/errors";
import type { Task } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { t } from "../../lib/i18n";
import { LOW_ENERGY_HINT_COPY } from "../../lib/domain";
import { SPRING_UI } from "../../lib/motion";
import { isReducedMotionActive, playIgniteTone, playTactileClick } from "../../lib/sensory";
import { openWindow } from "../../lib/windows";
import { usePlanStore } from "../../store/plan.store";
import { useSessionStore } from "../../store/session.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";

export interface NextStepViewProps {
  onOpenBreakdown: (task: Task) => void;
  onOpenBlocker: (task: Task) => void;
}

/** 聚光舱（下一步）：3D 光学聚光单体 + 单一信号色点火按钮 + 极简次要操作条。 */
export function NextStepView({ onOpenBreakdown, onOpenBlocker }: NextStepViewProps) {
  const isCurrent = useDataGuard();
  const tasks = useTasksStore((state) => state.tasks);
  const loading = useTasksStore((state) => state.loading);
  const plan = usePlanStore((state) => state.plan);
  const start = useSessionStore((state) => state.start);
  const updateTask = useTasksStore((state) => state.upsert);
  const [index, setIndex] = useState(0);
  const [busy, setBusy] = useState(false);
  const monolithRef = useRef<HTMLElement | null>(null);

  const candidates = useMemo(
    () => tasks.filter((task) => task.status === "ready" || task.status === "scheduled"),
    [tasks],
  );
  const capturedTasks = useMemo(
    () => tasks.filter((task) => task.status === "captured"),
    [tasks],
  );

  useEffect(() => {
    setIndex((current) => (candidates.length === 0 ? 0 : Math.min(current, candidates.length - 1)));
  }, [candidates.length]);

  const task = candidates.length > 0 ? candidates[index % candidates.length] : null;

  function onMonolithMove(event: MouseEvent<HTMLElement>): void {
    if (isReducedMotionActive()) return;
    const node = monolithRef.current;
    if (!node) return;
    const rect = node.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const rx = (y / rect.height - 0.5) * -3.5;
    const ry = (x / rect.width - 0.5) * 4.5;
    node.style.setProperty("--monolith-mx", `${x}px`);
    node.style.setProperty("--monolith-my", `${y}px`);
    node.style.transform = `perspective(960px) rotateX(${rx}deg) rotateY(${ry}deg)`;
  }

  function onMonolithLeave(): void {
    const node = monolithRef.current;
    if (!node) return;
    node.style.transform = "perspective(960px) rotateX(0deg) rotateY(0deg)";
  }

  if (loading && !task) {
    return <p className="t-body py-10 text-center text-ink-2">{t("common.loading")}</p>;
  }

  if (!task) {
    return (
      <div className="flex w-full flex-col gap-4">
        <div className="spotlight spotlight-orbit min-h-[22rem] items-start justify-center">
          <span className="spotlight-label eyebrow">
            <span className="h-1.5 w-1.5 rounded-full bg-action" aria-hidden />
            STANDBY · 这里留给你
          </span>
          <h2 className="editorial-title mt-4 max-w-xl text-spotlight-ink">
            空一点，也是一种很好的开始。
          </h2>
          <p className="spotlight-muted t-body mt-3 max-w-md">
            没有待办需要追赶。愿意的话，记下一件此刻放在心上的事。
          </p>
          <Button
            variant="spotlight"
            className="mt-7 h-12 px-6"
            onClick={() => {
              playTactileClick(580);
              void openWindow("capture");
            }}
          >
            记下一件事
            <ArrowRight size={16} aria-hidden />
          </Button>
        </div>
        <CapturedTaskShelf tasks={capturedTasks} onRestore={updateTask} />
      </div>
    );
  }

  const steps = task.steps ?? [];
  const nextStep = steps.find((step) => !step.completedAt) ?? steps[0] ?? null;
  const stepIndex = nextStep ? Math.max(0, steps.indexOf(nextStep)) : 0;
  const others = Math.max(0, candidates.length - 1);
  const lowEnergy = plan?.energy === "e1" || plan?.energy === "e2";
  const plannedMin = Math.max(1, nextStep?.estMin ?? task.estMin ?? 10);

  async function begin(): Promise<void> {
    if (!isCurrent() || !task || busy) return;
    setBusy(true);
    playIgniteTone();
    try {
      await start(task.id, stepIndex, plannedMin);
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  return (
    <div className="flex w-full flex-col gap-4">
      <AnimatePresence mode="wait" initial={false}>
        <motion.article
          ref={monolithRef}
          key={task.id}
          initial={{ opacity: 0, y: 8, scale: 0.99 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: -6, scale: 0.99 }}
          transition={SPRING_UI}
          onMouseMove={onMonolithMove}
          onMouseLeave={onMonolithLeave}
          style={{ transition: "transform 220ms cubic-bezier(0.2, 0.8, 0.2, 1)" }}
          className="spotlight spotlight-orbit gap-5"
        >
          <div className="flex items-center justify-between gap-2">
            <span className="spotlight-label eyebrow">
              <span
                className="h-1.5 w-1.5 rounded-full bg-[var(--spotlight-accent)] shadow-[0_0_8px_var(--spotlight-accent)]"
                aria-hidden
              />
              NEXT ACTION · {String(index + 1).padStart(2, "0")}/
              {String(candidates.length).padStart(2, "0")}
            </span>
            {task.inference ? (
              <AiBadge
                mode={task.inference}
                className="border-white/15 bg-white/8 text-spotlight-muted"
              />
            ) : null}
          </div>

          <h2 className="editorial-title text-spotlight-ink">{task.title}</h2>

          {nextStep ? (
            <div className="spotlight-step">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="eyebrow spotlight-muted">FIRST STEP · 先从这里开始</p>
                <span className="num rounded-pill border border-[var(--spotlight-accent)]/40 bg-[var(--action-soft)] px-2.5 py-0.5 font-mono text-[11px] font-semibold text-[var(--spotlight-accent)]">
                  {String(nextStep.estMin).padStart(2, "0")} MIN
                </span>
              </div>
              <p className="t-h2 mt-2.5 text-spotlight-ink">{nextStep.action}</p>
              {nextStep.doneWhen ? (
                <p className="t-caption mt-3 border-t border-white/10 pt-2.5 font-mono text-[12px] text-spotlight-muted">
                  DONE WHEN → {nextStep.doneWhen}
                </p>
              ) : null}
            </div>
          ) : (
            <p className="t-body spotlight-muted">
              这件事还没有拆成小步。可以先坐下来两分钟，从哪里开始再慢慢决定。
            </p>
          )}

          <Button
            variant="spotlight"
            className="h-13 w-full text-[15px] tracking-wide"
            disabled={busy}
            aria-label={
              nextStep
                ? `开始做「${task.title}」，约 ${nextStep.estMin} 分钟`
                : `开始做「${task.title}」`
            }
            onClick={() => void begin()}
          >
            <Play size={16} fill="currentColor" aria-hidden />
            {busy ? "正在启动力场…" : `启动 ${plannedMin} 分钟专注力场`}
          </Button>
        </motion.article>
      </AnimatePresence>

      {/* 克制黑白操作条 */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 px-1">
        <p className="t-caption text-ink-2">
          {lowEnergy ? LOW_ENERGY_HINT_COPY : `还留有 ${others} 件可选，不必一次做完。`}
        </p>
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              playTactileClick(560);
              onOpenBreakdown(task);
            }}
          >
            <ListTree size={14} aria-hidden />
            拆小一点
          </Button>
          <Button
            variant="secondary"
            size="sm"
            className="border-action/45 bg-action-soft text-action hover:border-action hover:bg-action-soft"
            onClick={() => {
              playTactileClick(440);
              onOpenBlocker(task);
            }}
          >
            <CircleHelp size={14} aria-hidden />
            我卡住了
          </Button>
          <Button
            variant="secondary"
            size="sm"
            disabled={candidates.length <= 1}
            onClick={() => {
              playTactileClick(620);
              setIndex((current) => (current + 1) % candidates.length);
            }}
          >
            <RefreshCw size={14} aria-hidden />
            换一件
          </Button>
        </div>
      </div>

      <CapturedTaskShelf tasks={capturedTasks} onRestore={updateTask} />
    </div>
  );
}

function CapturedTaskShelf({
  tasks,
  onRestore,
}: {
  tasks: Task[];
  onRestore: (task: Task) => void;
}) {
  const isCurrent = useDataGuard();
  const [busyId, setBusyId] = useState<string | null>(null);

  if (tasks.length === 0) return null;

  async function restore(task: Task): Promise<void> {
    if (!isCurrent() || busyId) return;
    setBusyId(task.id);
    playTactileClick(600);
    try {
      const next = await ipc.taskUpdate(task.id, { status: "ready" });
      if (!isCurrent()) return;
      onRestore({ ...task, ...next, steps: task.steps });
      useUiStore.getState().showToast("已放回聚光舱队列。");
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusyId(null);
    }
  }

  return (
    <section
      className="card-surface rounded-card border border-line bg-surface p-4.5"
      aria-label="暂存的事情"
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Archive size={15} aria-hidden className="text-ink-2" />
          <h3 className="t-body-strong text-ink">先收着的事情</h3>
          <span className="font-mono text-[11px] text-ink-3">SHELF</span>
        </div>
        <span className="num rounded-pill border border-line bg-sunken px-2 py-0.5 font-mono t-micro text-ink-2">
          {tasks.length} 件
        </span>
      </div>
      <p className="t-micro mt-1 text-ink-3">它们安静地留在这里，等你准备好再拉回聚光舱。</p>
      <div className="mt-3 divide-y divide-line">
        {tasks.slice(0, 6).map((task) => (
          <div
            key={task.id}
            className="-mx-2 flex items-center gap-3 rounded-control px-2 py-2 transition-colors hover:bg-sunken/60 first:pt-2 last:pb-2"
          >
            <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-ink-3" aria-hidden />
            <p className="min-w-0 flex-1 truncate t-caption text-ink">{task.title}</p>
            <Button
              variant="secondary"
              size="sm"
              className="h-8 px-3"
              disabled={busyId !== null}
              onClick={() => void restore(task)}
            >
              {busyId === task.id ? "取回中…" : "拿出来"}
            </Button>
          </div>
        ))}
      </div>
    </section>
  );
}

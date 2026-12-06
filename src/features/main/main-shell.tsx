import { useDataGuard } from "../../store/data.store";
import { BookOpen, CalendarDays, Check, Clock3, Leaf, PenLine, Settings, Sparkles } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";

import { Button } from "../../components/ui/button";
import { Kbd } from "../../components/ui/kbd";
import { EVENTS, useAppEvent } from "../../lib/events";
import { errorMessage } from "../../lib/errors";
import { ENERGY_META } from "../../lib/domain";
import type { Task } from "../../lib/ipc";
import { SPRING_SNAPPY, SPRING_UI } from "../../lib/motion";
import { formatMonthDay, weekdayLabel } from "../../lib/time";
import { hideWindow, openWindow } from "../../lib/windows";
import { usePlanStore } from "../../store/plan.store";
import { useSessionStore } from "../../store/session.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";
import { BlockerFlow } from "../blocker/blocker-flow";
import { BreakdownPanel } from "../breakdown/breakdown-panel";
import { LedgerView } from "../ledger/ledger-view";
import { NextStepView } from "../next-step/next-step-view";
import { PlanView } from "../plan/plan-view";
import { TimeView } from "../time/time-view";
import { TimerView } from "../timer/timer-view";

type Tab = "today" | "ledger" | "plan" | "time";
type Overlay = "breakdown" | "blocker";

export interface MainShellProps {
  initialTab?: Tab;
  initialOverlay?: Overlay | null;
  /** 预览页用：直接落到某个时间范围。 */
  initialTimeRange?: "today" | "7d" | "30d";
  /** 预览页用：把弹层渲染成页内卡片，避免遮住场景切换。 */
  embeddedOverlays?: boolean;
}

const TABS: Array<{ value: Tab; label: string; icon: typeof Sparkles }> = [
  { value: "today", label: "今天", icon: Sparkles },
  { value: "ledger", label: "记录", icon: BookOpen },
  { value: "plan", label: "计划", icon: CalendarDays },
  { value: "time", label: "时间", icon: Clock3 },
];

/** 主窗口：四个页签共用一条侧栏；其余入口保持次要。 */
export function MainShell({
  initialTab = "today",
  initialOverlay = null,
  initialTimeRange = "today",
  embeddedOverlays = false,
}: MainShellProps) {
  const isCurrent = useDataGuard();
  const [tab, setTab] = useState<Tab>(initialTab);
  const [breakdownTask, setBreakdownTask] = useState<Task | null>(null);
  const [blockerTask, setBlockerTask] = useState<Task | null>(null);
  const session = useSessionStore((state) => state.session);
  const sessionStart = useSessionStore((state) => state.start);
  const tasks = useTasksStore((state) => state.tasks);
  const plan = usePlanStore((state) => state.plan);
  const initialApplied = useRef(false);
  const demoApplied = useRef(false);

  useEffect(() => {
    if (!isCurrent() || !initialOverlay || initialApplied.current) return;
    const first = tasks.find((task) => task.status === "ready" || task.status === "scheduled");
    if (!first) return;
    initialApplied.current = true;
    if (initialOverlay === "breakdown") setBreakdownTask(first);
    else setBlockerTask(first);
  }, [initialOverlay, tasks, isCurrent]);

  useEffect(() => {
    if (!isCurrent() || demoApplied.current || tasks.length === 0) return;
    const params = new URLSearchParams(window.location.search);
    const demoStart = params.get("demoStart");
    const demoBreakdown = params.get("demoBreakdown");
    if (!demoStart && !demoBreakdown) {
      demoApplied.current = true;
      return;
    }
    const first = tasks.find((task) => task.status === "ready" || task.status === "scheduled");
    if (!first) return;
    demoApplied.current = true;
    if (demoStart) {
      const minutes = Math.max(1, Number(demoStart) || 10);
      void sessionStart(first.id, 0, minutes)
        .then(() => { if (isCurrent()) setTab("today"); })
        .catch((caught) => { if (isCurrent()) useUiStore.getState().showToast(errorMessage(caught)); });
    }
    if (demoBreakdown) {
      setBreakdownTask(first);
      setTab("today");
    }
  }, [tasks, sessionStart, isCurrent]);

  // 捕获窗点「改一下」：按后端广播的 taskId 精确打开那一条的拆解面板。
  // 事件可能引用列表以外的旧任务，按 ID 补齐后打开。
  const pendingBreakdownId = useRef<string | null>(null);
  useAppEvent(EVENTS.breakdownRequested, ({ taskId }) => {
    if (!isCurrent()) return;
    const target = useTasksStore.getState().tasks.find((task) => task.id === taskId);
    pendingBreakdownId.current = taskId;
    void useTasksStore.getState().ensureByIds([taskId]).catch((caught) => {
      if (!isCurrent() || pendingBreakdownId.current !== taskId) return;
      pendingBreakdownId.current = null;
      useUiStore.getState().showToast(errorMessage(caught));
    });
    if (target) {
      pendingBreakdownId.current = null;
      setBreakdownTask(target);
      setTab("today");
      return;
    }
  });
  useEffect(() => {
    const pending = pendingBreakdownId.current;
    if (!isCurrent() || !pending) return;
    const target = tasks.find((task) => task.id === pending);
    if (!target) return;
    pendingBreakdownId.current = null;
    setBreakdownTask(target);
    setTab("today");
  }, [tasks, isCurrent]);

  function openBreakdown(task: Task): void {
    setBreakdownTask(task);
  }

  function openBlocker(task: Task): void {
    setBlockerTask(task);
  }

  function selectTab(nextTab: Tab): void {
    pendingBreakdownId.current = null;
    setTab(nextTab);
    void hideWindow("capture");
    setBreakdownTask(null);
    setBlockerTask(null);
  }

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent): void {
      const mod = event.metaKey || event.ctrlKey;
      if (!mod || event.altKey || event.shiftKey || event.repeat) return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (event.key === "1") {
        event.preventDefault();
        selectTab("today");
      } else if (event.key === "2") {
        event.preventDefault();
        selectTab("ledger");
      } else if (event.key === "3") {
        event.preventDefault();
        selectTab("plan");
      } else if (event.key === "4") {
        event.preventDefault();
        selectTab("time");
      } else if (event.key.toLowerCase() === "n") {
        event.preventDefault();
        void openWindow("capture");
      } else if (event.key === ",") {
        event.preventDefault();
        void hideWindow("capture");
        setBreakdownTask(null);
        setBlockerTask(null);
        void openWindow("settings");
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  return (
    <div className="workspace bg-canvas text-ink">
      <header className="workspace-titlebar" aria-label="窗口标题栏">
        <div className="workspace-titlebar-controls" data-tauri-drag-region aria-hidden />
        <div className="workspace-titlebar-content" data-tauri-drag-region>
          <span className="workspace-titlebar-label">工作区</span>
          <span className="workspace-titlebar-divider" aria-hidden>/</span>
          <span>{TABS.find((item) => item.value === tab)?.label}</span>
          <span className="workspace-titlebar-note" aria-hidden>
            {session ? "专注进行中" : "一步就好"}
          </span>
        </div>
      </header>
      <aside className="workspace-rail" aria-label="工作区侧边栏">
        <div className="flex items-center gap-2.5 px-1">
          <span className="relative flex h-9 w-9 shrink-0 items-center justify-center rounded-control border border-[var(--spotlight-line)]/60 bg-[linear-gradient(145deg,var(--spotlight),var(--spotlight-deep))] text-spotlight-accent shadow-[inset_0_1px_0_var(--highlight-spotlight),0_3px_10px_#261a2a29]">
            <Sparkles size={17} aria-hidden />
          </span>
          <div className="workspace-brand-copy min-w-0">
            <p className="t-body-strong leading-5 text-ink">ADHD 卡点救援</p>
            <p className="t-micro text-ink-3">陪你迈出下一步</p>
          </div>
        </div>

        <nav aria-label="主导航" className="workspace-nav">
          {TABS.map((item) => {
            const Icon = item.icon;
            const active = tab === item.value;
            return (
              <button
                key={item.value}
                type="button"
                aria-current={active ? "page" : undefined}
                onClick={() => selectTab(item.value)}
                className="workspace-nav-button pressable t-body-strong"
              >
                {active ? (
                  <motion.span
                    layoutId="workspace-nav-pill"
                    transition={SPRING_SNAPPY}
                    aria-hidden
                    className="absolute inset-0 -z-10 rounded-control border border-line bg-surface shadow-[inset_0_1px_0_var(--highlight-top),0_2px_6px_#261a2a0e]"
                  >
                    <span className="absolute left-1.5 top-1/2 h-3.5 w-0.5 -translate-y-1/2 rounded-pill bg-action" />
                  </motion.span>
                ) : null}
                <Icon size={17} aria-hidden />
                {item.label}
              </button>
            );
          })}
        </nav>

        <div className="workspace-rail-footer">
          <div className="card-surface rounded-card border border-line bg-surface p-3.5">
            <div className="flex items-center justify-between gap-2">
              <span className="section-kicker eyebrow"><Leaf size={13} aria-hidden /> 今日节奏</span>
              {plan ? (
                <span className="flex items-center gap-0.5" aria-hidden>
                  {(["e1", "e2", "e3", "e4", "e5"] as const).map((lvl, idx) => {
                    const currentIdx = (["e1", "e2", "e3", "e4", "e5"] as const).indexOf(plan.energy);
                    return (
                      <span
                        key={lvl}
                        className={
                          idx <= currentIdx
                            ? "h-1.5 w-1.5 rounded-full bg-action"
                            : "h-1.5 w-1.5 rounded-full bg-border"
                        }
                      />
                    );
                  })}
                </span>
              ) : null}
            </div>
            {plan ? (
              <p className="t-caption mt-2 text-ink-2">
                {ENERGY_META[plan.energy].label} · <span className="num">{plan.items.length}</span> 件安排
              </p>
            ) : (
              <p className="t-caption mt-2 text-ink-2">不必安排满，留一点余地。</p>
            )}
          </div>
          <Button
            variant="primary"
            className="w-full justify-between max-[44rem]:w-auto"
            aria-label="记下一件事"
            onClick={() => void openWindow("capture")}
          >
            <span className="inline-flex items-center gap-2">
              <PenLine size={16} aria-hidden />
              <span>记下一件事</span>
            </span>
            <Kbd className="hidden border-white/25 bg-white/15 text-[var(--action-fg)] min-[44rem]:inline-flex">
              ⌘N
            </Kbd>
          </Button>
          <button
            type="button"
            aria-label="设置与偏好"
            onClick={() => {
              void hideWindow("capture");
              setBreakdownTask(null);
              setBlockerTask(null);
              void openWindow("settings");
            }}
            className="pressable flex min-h-10 w-full items-center gap-2 rounded-control px-3 text-left t-caption text-ink-2 transition-colors hover:bg-sunken/80 hover:text-ink focus-visible:ring-2 focus-visible:ring-focus-ring max-[44rem]:w-auto"
          >
            <Settings size={16} aria-hidden />
            <span>设置与偏好</span>
          </button>
        </div>
      </aside>

      <main className="min-h-0 overflow-y-auto">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={tab}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={SPRING_UI}
          >
            {tab === "today" ? (
              <div className="workspace-page">
                <header className="mb-7 flex flex-wrap items-end justify-between gap-3">
                  <div>
                    <p className="eyebrow text-action">
                      {formatMonthDay()} · {weekdayLabel()}
                      {plan?.energy ? ` · ${ENERGY_META[plan.energy].label}` : ""}
                    </p>
                    <h1 className="editorial-title mt-1 text-ink">今天，先照顾眼前这一步。</h1>
                    <p className="t-caption mt-2 text-ink-2">不用想完整天，先给现在的自己一个小小的开始。</p>
                  </div>
                  {session ? (
                    <span className="card-surface inline-flex items-center gap-2 rounded-pill border border-line bg-surface px-3.5 py-1.5 t-caption text-ink-2">
                      <span className="h-2 w-2 animate-pulse rounded-pill bg-time" aria-hidden />
                      专注进行中
                    </span>
                  ) : null}
                </header>

                <div className="workspace-grid">
                  <section aria-label={session ? "当前专注" : "下一步"}>
                    {session ? (
                      <TimerView onOpenBlocker={openBlocker} />
                    ) : (
                      <NextStepView onOpenBreakdown={openBreakdown} onOpenBlocker={openBlocker} />
                    )}
                  </section>
                  <aside className="space-y-3.5" aria-label="今日提示">
                    <div className="card-surface rounded-card border border-line bg-surface p-4.5">
                      <div className="flex items-center justify-between gap-2">
                        <div className="section-kicker eyebrow">
                          <Clock3 size={13} aria-hidden />
                          给今天一点余地
                        </div>
                        {plan ? (
                          <span className="num rounded-pill bg-sunken px-2 py-0.5 t-micro text-ink-2">
                            {plan.capacityMin} 分钟
                          </span>
                        ) : null}
                      </div>
                      <p className="t-caption mt-2.5 text-ink-2">
                        {plan
                          ? `已为今天留出 ${plan.capacityMin} 分钟的空间。做完一小步，也可以停下来。`
                          : "还没有计划也没关系。今天可以从眼前的一小步开始。"}
                      </p>
                      {plan?.items.length ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          className="mt-3 -ml-2"
                          onClick={() => selectTab("plan")}
                        >
                          看看今天的安排
                        </Button>
                      ) : null}
                    </div>
                    <div className="card-surface rounded-card border border-action/15 bg-action-soft/75 p-4.5">
                      <div className="section-kicker eyebrow">
                        <Check size={13} aria-hidden />
                        轻轻记下就好
                      </div>
                      <p className="t-caption mt-2.5 text-ink-2">做了多少不重要，记下发生过的一件小事，也是一种进展。</p>
                      <Button
                        variant="ghost"
                        size="sm"
                        className="mt-3 -ml-2"
                        onClick={() => selectTab("ledger")}
                      >
                        <BookOpen size={14} aria-hidden />
                        回看今日记录
                      </Button>
                    </div>
                  </aside>
                </div>
              </div>
            ) : tab === "ledger" ? (
              <LedgerView />
            ) : tab === "plan" ? (
              <PlanView onStarted={() => selectTab("today")} />
            ) : (
              <TimeView
                initialRange={initialTimeRange}
                onStartFocus={() => selectTab("today")}
              />
            )}
          </motion.div>
        </AnimatePresence>

        {embeddedOverlays ? (
          <div className="mt-5 space-y-4">
            {breakdownTask ? (
              <BreakdownPanel
                embedded
                task={breakdownTask}
                onClose={() => setBreakdownTask(null)}
                onApplied={(updated) => {
                  useTasksStore.getState().upsert(updated);
                  setBreakdownTask(null);
                  useUiStore.getState().showToast("步骤已经更新。");
                }}
              />
            ) : null}
            {blockerTask ? (
              <BlockerFlow
                embedded
                task={blockerTask}
                onClose={() => setBlockerTask(null)}
              />
            ) : null}
          </div>
        ) : null}
      </main>

      {!embeddedOverlays && breakdownTask ? (
        <BreakdownPanel
          task={breakdownTask}
          onClose={() => setBreakdownTask(null)}
          onApplied={(updated) => {
            useTasksStore.getState().upsert(updated);
            setBreakdownTask(null);
            useUiStore.getState().showToast("步骤已经更新。");
          }}
        />
      ) : null}

      {!embeddedOverlays && blockerTask ? (
        <BlockerFlow task={blockerTask} onClose={() => setBlockerTask(null)} />
      ) : null}
    </div>
  );
}

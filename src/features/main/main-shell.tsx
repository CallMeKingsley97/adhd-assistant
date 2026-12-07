import { useDataGuard } from "../../store/data.store";
import { CalendarDays, Clock3, Compass, PenLine, Settings, Sparkles } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";

import { CelebrationOverlay } from "../../components/celebration-overlay";
import { Kbd } from "../../components/ui/kbd";
import { EVENTS, useAppEvent } from "../../lib/events";
import { errorMessage } from "../../lib/errors";
import { ENERGY_META, ENERGY_ORDER } from "../../lib/domain";
import type { Task } from "../../lib/ipc";
import { SPRING_SNAPPY, SPRING_UI } from "../../lib/motion";
import { playTactileClick } from "../../lib/sensory";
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
  { value: "today", label: "聚光舱", icon: Sparkles },
  { value: "ledger", label: "星图", icon: Compass },
  { value: "plan", label: "计划", icon: CalendarDays },
  { value: "time", label: "时间", icon: Clock3 },
];

/** 主窗口：去侧边栏全画布空间舞台 + 顶部遥测栏 + 底部悬浮玻璃空间坞。 */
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
        .then(() => {
          if (isCurrent()) setTab("today");
        })
        .catch((caught) => {
          if (isCurrent()) useUiStore.getState().showToast(errorMessage(caught));
        });
    }
    if (demoBreakdown) {
      setBreakdownTask(first);
      setTab("today");
    }
  }, [tasks, sessionStart, isCurrent]);

  const pendingBreakdownId = useRef<string | null>(null);
  useAppEvent(EVENTS.breakdownRequested, ({ taskId }) => {
    if (!isCurrent()) return;
    const target = useTasksStore.getState().tasks.find((task) => task.id === taskId);
    pendingBreakdownId.current = taskId;
    void useTasksStore
      .getState()
      .ensureByIds([taskId])
      .catch((caught) => {
        if (!isCurrent() || pendingBreakdownId.current !== taskId) return;
        pendingBreakdownId.current = null;
        useUiStore.getState().showToast(errorMessage(caught));
      });
    if (target) {
      pendingBreakdownId.current = null;
      setBreakdownTask(target);
      setTab("today");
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
    playTactileClick(540);
    setTab(nextTab);
    void hideWindow("capture");
    setBreakdownTask(null);
    setBlockerTask(null);
  }

  function openSettingsWindow(): void {
    playTactileClick(480);
    void hideWindow("capture");
    setBreakdownTask(null);
    setBlockerTask(null);
    void openWindow("settings");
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
        openSettingsWindow();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const currentEnergyIdx = plan ? ENERGY_ORDER.indexOf(plan.energy) : -1;

  return (
    <div className="workspace bg-canvas text-ink">
      {/* 顶部集成遥测栏（兼顾 macOS 窗口拖动区域） */}
      <header className="spatial-topbar" data-tauri-drag-region aria-label="顶部遥测栏">
        <div className="flex min-w-0 items-center gap-2.5" data-tauri-drag-region>
          <span
            className="h-2 w-2 shrink-0 rounded-full bg-action shadow-[0_0_8px_var(--action)]"
            aria-hidden
          />
          <span className="font-mono text-[12px] font-bold tracking-[0.14em] text-ink">
            MONO PULSE
          </span>
          <span className="spatial-topbar-hide-sm font-mono text-[11px] text-ink-3" aria-hidden>
            / ADHD 卡点救援
          </span>
        </div>

        {/* 今日能量精密均衡条（点击可进入计划调整能量） */}
        <button
          type="button"
          onClick={() => selectTab("plan")}
          title="点击调整今日能量与安排"
          className="pressable inline-flex items-center gap-2 rounded-pill border border-line bg-surface/90 px-3 py-1 text-left transition-colors hover:border-line-strong"
        >
          <span className="font-mono text-[10px] tracking-widest text-ink-3">ENERGY</span>
          <span className="flex h-3 items-end gap-0.5" aria-hidden>
            {ENERGY_ORDER.map((lvl, idx) => {
              const heights = ["h-1", "h-1.5", "h-2", "h-2.5", "h-3"];
              const lit = currentEnergyIdx >= 0 ? idx <= currentEnergyIdx : idx < 3;
              return (
                <span
                  key={lvl}
                  className={`w-1 rounded-full transition-colors ${heights[idx]} ${
                    lit ? "bg-action" : "bg-line-strong/40"
                  }`}
                />
              );
            })}
          </span>
          <span className="num font-mono text-[11px] font-medium text-ink-2">
            {plan ? `${ENERGY_META[plan.energy].label} · ${plan.capacityMin}m` : "未设能量"}
          </span>
        </button>

        {/* 右侧：进行中提示 + 快速捕获 + 设置入口 */}
        <div className="flex items-center gap-1.5">
          {session ? (
            <span className="spatial-topbar-hide-sm inline-flex items-center gap-1.5 rounded-pill border border-action/40 bg-action-soft px-2.5 py-1 font-mono text-[11px] font-semibold text-action">
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-action" aria-hidden />
              FOCUS ACTIVE
            </span>
          ) : null}

          <button
            type="button"
            aria-label="记下一件事"
            onClick={() => {
              playTactileClick(600);
              void openWindow("capture");
            }}
            className="pressable inline-flex h-8 items-center gap-1.5 rounded-pill border border-line-strong bg-surface px-3 t-micro font-medium text-ink transition-colors hover:bg-sunken"
          >
            <PenLine size={13} aria-hidden className="text-action" />
            <span>记一条</span>
            <Kbd className="spatial-topbar-hide-sm ml-0.5 h-4 px-1 text-[10px]">⌘N</Kbd>
          </button>

          <button
            type="button"
            aria-label="设置与偏好"
            title="设置与偏好 (⌘,)"
            onClick={openSettingsWindow}
            className="pressable grid size-8 place-items-center rounded-pill border border-line bg-surface text-ink-2 transition-colors hover:border-line-strong hover:text-ink"
          >
            <Settings size={15} aria-hidden />
          </button>
        </div>
      </header>

      {/* 主聚焦舞台 */}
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
              <div className="workspace-page mx-auto max-w-[54rem]">
                <header className="mb-6 flex flex-wrap items-end justify-between gap-3">
                  <div>
                    <p className="eyebrow text-ink-3">
                      {formatMonthDay()} · {weekdayLabel()}
                      {plan?.energy ? ` · ${ENERGY_META[plan.energy].label}` : " · ONE STEP AT A TIME"}
                    </p>
                    <h1 className="editorial-title mt-1 text-ink">
                      {session ? "保持眼前这一段节奏。" : "只处理眼前这一步。"}
                    </h1>
                  </div>
                  {plan ? (
                    <button
                      type="button"
                      onClick={() => selectTab("plan")}
                      className="pressable inline-flex items-center gap-2 rounded-pill border border-line bg-surface px-3 py-1 font-mono text-[11px] text-ink-2 hover:border-line-strong hover:text-ink"
                    >
                      <span className="num">今日安排 {plan.items.length} 件</span>
                      <span aria-hidden className="text-ink-3">·</span>
                      <span className="num">{plan.capacityMin} MIN</span>
                    </button>
                  ) : null}
                </header>

                <section aria-label={session ? "当前专注" : "下一步"}>
                  {session ? (
                    <TimerView onOpenBlocker={openBlocker} />
                  ) : (
                    <NextStepView onOpenBreakdown={openBreakdown} onOpenBlocker={openBlocker} />
                  )}
                </section>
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
          <div className="mx-auto mt-4 max-w-[54rem] space-y-4 px-4 pb-24">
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

      {/* 底部悬浮玻璃空间坞（Spatial Dock） */}
      <div className="spatial-dock-wrap">
        <nav aria-label="主导航" className="spatial-dock">
          {TABS.map((item) => {
            const Icon = item.icon;
            const active = tab === item.value;
            return (
              <button
                key={item.value}
                type="button"
                aria-current={active ? "page" : undefined}
                onClick={() => selectTab(item.value)}
                className="spatial-dock-btn t-caption font-medium"
              >
                {active ? (
                  <motion.span
                    layoutId="spatial-dock-pill"
                    transition={SPRING_SNAPPY}
                    aria-hidden
                    className="absolute inset-0 -z-10 rounded-pill bg-action shadow-[inset_0_1px_0_rgba(255,255,255,0.22),0_4px_14px_-4px_rgba(0,0,0,0.4)]"
                  />
                ) : null}
                <Icon size={15} aria-hidden />
                <span>{item.label}</span>
              </button>
            );
          })}
        </nav>
      </div>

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

      <CelebrationOverlay onOpenLedger={() => selectTab("ledger")} />
    </div>
  );
}

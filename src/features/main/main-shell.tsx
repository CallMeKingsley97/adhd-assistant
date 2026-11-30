import { PenLine, Settings } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Button } from "../../components/ui/button";
import { IconButton } from "../../components/ui/icon-button";
import { cn } from "../../components/ui/cn";
import { EVENTS, useAppEvent } from "../../lib/events";
import { errorMessage } from "../../lib/errors";
import type { Task } from "../../lib/ipc";
import { hideWindow, openWindow } from "../../lib/windows";
import { useSessionStore } from "../../store/session.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";
import { BlockerFlow } from "../blocker/blocker-flow";
import { BreakdownPanel } from "../breakdown/breakdown-panel";
import { LedgerView } from "../ledger/ledger-view";
import { NextStepView } from "../next-step/next-step-view";
import { PlanView } from "../plan/plan-view";
import { TimerView } from "../timer/timer-view";

type Tab = "today" | "ledger" | "plan";
type Overlay = "breakdown" | "blocker";

export interface MainShellProps {
  initialTab?: Tab;
  initialOverlay?: Overlay | null;
  /** 预览页用：把弹层渲染成页内卡片，避免遮住场景切换。 */
  embeddedOverlays?: boolean;
}

const TABS: Array<{ value: Tab; label: string }> = [
  { value: "today", label: "今天" },
  { value: "ledger", label: "账本" },
  { value: "plan", label: "计划" },
];

/** 主窗口：三个页签共用一个主操作；其余入口保持次要。 */
export function MainShell({ initialTab = "today", initialOverlay = null, embeddedOverlays = false }: MainShellProps) {
  const [tab, setTab] = useState<Tab>(initialTab);
  const [breakdownTask, setBreakdownTask] = useState<Task | null>(null);
  const [blockerTask, setBlockerTask] = useState<Task | null>(null);
  const session = useSessionStore((state) => state.session);
  const sessionStart = useSessionStore((state) => state.start);
  const tasks = useTasksStore((state) => state.tasks);
  const initialApplied = useRef(false);
  const demoApplied = useRef(false);

  useEffect(() => {
    if (!initialOverlay || initialApplied.current) return;
    const first = tasks.find((task) => task.status === "ready" || task.status === "scheduled");
    if (!first) return;
    initialApplied.current = true;
    if (initialOverlay === "breakdown") setBreakdownTask(first);
    else setBlockerTask(first);
  }, [initialOverlay, tasks]);

  useEffect(() => {
    if (demoApplied.current || tasks.length === 0) return;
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
        .then(() => setTab("today"))
        .catch((caught) => useUiStore.getState().showToast(errorMessage(caught)));
    }
    if (demoBreakdown) {
      setBreakdownTask(first);
      setTab("today");
    }
  }, [tasks, sessionStart]);

  // 捕获窗点「改一下」：按后端广播的 taskId 精确打开那一条的拆解面板。
  // 事件可能先于任务列表到达（主窗刚被唤起），所以没找到就等下一次 tasks 更新。
  const pendingBreakdownId = useRef<string | null>(null);
  useAppEvent(EVENTS.breakdownRequested, ({ taskId }) => {
    const target = useTasksStore.getState().tasks.find((task) => task.id === taskId);
    if (target) {
      setBreakdownTask(target);
      setTab("today");
      return;
    }
    pendingBreakdownId.current = taskId;
    void useTasksStore.getState().refresh();
  });
  useEffect(() => {
    const pending = pendingBreakdownId.current;
    if (!pending) return;
    const target = tasks.find((task) => task.id === pending);
    if (!target) return;
    pendingBreakdownId.current = null;
    setBreakdownTask(target);
    setTab("today");
  }, [tasks]);

  function openBreakdown(task: Task): void {
    setBreakdownTask(task);
  }

  function openBlocker(task: Task): void {
    setBlockerTask(task);
  }

  function selectTab(nextTab: Tab): void {
    setTab(nextTab);
    void hideWindow("capture");
    setBreakdownTask(null);
    setBlockerTask(null);
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-canvas text-ink">
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-line px-5">
        <nav role="tablist" aria-label="主导航" className="flex h-full items-stretch gap-5">
          {TABS.map((item) => (
            <button
              key={item.value}
              type="button"
              role="tab"
              aria-selected={tab === item.value}
              onClick={() => selectTab(item.value)}
              className={cn(
                "h-full border-b-2 px-1 t-body-strong transition-colors",
                tab === item.value
                  ? "border-ink text-ink"
                  : "border-transparent text-ink-2 hover:text-ink",
              )}
            >
              {item.label}
            </button>
          ))}
        </nav>
        <div className="flex items-center gap-1.5">
          <Button variant="secondary" size="sm" onClick={() => void openWindow("capture")}>
            <PenLine size={15} aria-hidden />
            记一条
          </Button>
          <IconButton
            label="打开设置"
            onClick={() => {
              void hideWindow("capture");
              setBreakdownTask(null);
              setBlockerTask(null);
              void openWindow("settings");
            }}
          >
            <Settings size={18} aria-hidden />
          </IconButton>
        </div>
      </header>

      <main className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        {tab === "today" ? (
          session ? (
            <TimerView onOpenBlocker={openBlocker} />
          ) : (
            <NextStepView onOpenBreakdown={openBreakdown} onOpenBlocker={openBlocker} />
          )
        ) : null}
        {tab === "ledger" ? <LedgerView /> : null}
        {tab === "plan" ? <PlanView onStarted={() => setTab("today")} /> : null}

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

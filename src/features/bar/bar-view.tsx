import { Pause, Play, Plus, Sparkles } from "lucide-react";
import { motion } from "motion/react";
import { useState } from "react";

import { IconButton } from "../../components/ui/icon-button";
import { cn } from "../../components/ui/cn";
import { errorMessage } from "../../lib/errors";
import { useBarState, useSessionTick } from "../../lib/events";
import type { BarState } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { SPRING_SNAPPY } from "../../lib/motion";
import { formatOvertime, formatRemaining } from "../../lib/time";
import { openWindow } from "../../lib/windows";
import { useUiStore } from "../../store/ui.store";

export interface BarViewProps {
  previewState?: BarState;
}

/** 320×44 悬浮条：只显示一条状态与两个动作，不抢焦点。 */
export function BarView({ previewState }: BarViewProps) {
  const [live, setLive] = useState<BarState | null>(null);
  useBarState(setLive);
  useSessionTick((tick) => {
    // 无会话的心跳只带 hasSession:false。若把它当成「还在跑」，
    // 悬浮条会在会话刚结束时短暂显示 running，看上去像卡住了。
    if (tick.hasSession === false) return;
    setLive((current) => {
      if (!current) return current;
      const mode =
        tick.state === "paused"
          ? "paused"
          : tick.state === "overtime"
            ? "overtime"
            : "running";
      return {
        ...current,
        mode,
        remainingSec: tick.remainingSec,
        overtimeSec: tick.overtimeSec,
      };
    });
  });
  const state = previewState ?? live;

  if (!state || state.mode === "hidden") return null;

  const isRunning = state.mode === "running";
  const isPaused = state.mode === "paused";
  const isOvertime = state.mode === "overtime";
  const hasSession = isRunning || isPaused || isOvertime;

  const label = isPaused
    ? `已暂停 · ${state.title ?? "这一小步"}`
    : isOvertime
      ? state.title ?? "这一小步"
      : isRunning
        ? state.title ?? "这一小步"
        : state.mode === "capture_hint"
          ? "按快捷键记一条"
          : state.idleCount > 0
            ? `今天 ${state.idleCount} 件${state.title ? ` · 下一件：${state.title}` : ""}`
            : "今天没有安排 · 记一条？";

  const time = isOvertime
    ? formatOvertime(state.overtimeSec ?? 0)
    : hasSession
      ? formatRemaining(state.remainingSec ?? 0)
      : null;

  async function togglePause(): Promise<void> {
    if (!state?.sessionId) {
      useUiStore.getState().showToast("计时状态还在同步，请稍后再试。");
      return;
    }
    try {
      if (isPaused) await ipc.sessionResume(state.sessionId);
      else if (isRunning || isOvertime) await ipc.sessionPause(state.sessionId);
    } catch (caught) {
      useUiStore.getState().showToast(errorMessage(caught));
    }
  }

  return (
    <motion.div
      data-tauri-drag-region
      layout
      transition={SPRING_SNAPPY}
      className={cn(
        "relative flex h-11 w-full items-center gap-1.5 overflow-hidden rounded-pill pl-3 pr-1.5",
        hasSession
          ? "border border-[var(--spotlight-line)] bg-[linear-gradient(135deg,var(--spotlight),var(--spotlight-deep))] text-[var(--spotlight-ink)] shadow-[inset_0_1px_0_var(--highlight-spotlight),var(--shadow-spotlight)]"
          : "bar-surface border border-border-strong/30 text-ink shadow-float",
      )}
    >
      <button
        type="button"
        onClick={() => void openWindow("main")}
        className={cn(
          "pressable flex min-w-0 flex-1 items-center gap-2 rounded-pill py-1 text-left focus-visible:ring-2 focus-visible:ring-offset-2",
          hasSession
            ? "focus-visible:ring-[var(--spotlight-accent)] focus-visible:ring-offset-[var(--spotlight-deep)]"
            : "focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-[var(--bg-canvas)]",
        )}
        aria-label="打开主窗口"
      >
        {hasSession ? (
          <span aria-hidden className="relative grid size-4 shrink-0 place-items-center">
            {isRunning ? (
              <span className="absolute inset-0 animate-ping rounded-full bg-[var(--spotlight-accent)]/30" />
            ) : null}
            <span
              className={cn(
                "h-2 w-2 rounded-full",
                isRunning
                  ? "bg-[var(--spotlight-accent)] shadow-[0_0_8px_var(--spotlight-accent)]"
                  : isOvertime
                    ? "bg-overtime shadow-[0_0_8px_var(--overtime)]"
                    : "bg-[var(--spotlight-muted)]/60",
              )}
            />
          </span>
        ) : (
          <span
            aria-hidden
            className="grid size-5 shrink-0 place-items-center rounded-full bg-action-soft text-action"
          >
            <Sparkles size={11} />
          </span>
        )}

        <span
          className={cn(
            "min-w-0 flex-1 truncate t-caption font-medium",
            hasSession ? "text-[var(--spotlight-ink)]" : "text-ink",
          )}
        >
          {label}
        </span>

        {time ? (
          <span
            className={cn(
              "num shrink-0 rounded-pill px-2 py-0.5 font-mono text-[12px] font-semibold tracking-tight",
              isOvertime
                ? "bg-white/12 text-[var(--overtime)]"
                : isPaused
                  ? "bg-white/10 text-[var(--spotlight-muted)]"
                  : "bg-white/14 text-[var(--spotlight-accent)]",
            )}
          >
            {time}
          </span>
        ) : null}
      </button>

      {hasSession ? (
        <IconButton
          label={isPaused ? "继续计时" : "暂停计时"}
          onClick={() => void togglePause()}
          className="h-8 w-8 rounded-full bg-white/12 text-[var(--spotlight-ink)] hover:bg-white/22"
        >
          {isPaused ? <Play size={14} aria-hidden /> : <Pause size={14} aria-hidden />}
        </IconButton>
      ) : null}

      <IconButton
        label="记一条"
        onClick={() => void openWindow("capture")}
        className={cn(
          "h-8 w-8 rounded-full",
          hasSession
            ? "bg-white/12 text-[var(--spotlight-ink)] hover:bg-white/22"
            : "bg-action text-[var(--action-fg)] shadow-[inset_0_1px_0_rgb(255_255_255/0.25)] hover:bg-action-hover",
        )}
      >
        <Plus size={15} aria-hidden />
      </IconButton>
    </motion.div>
  );
}

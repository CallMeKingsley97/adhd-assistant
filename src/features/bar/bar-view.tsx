import { Pause, Play, Plus } from "lucide-react";
import { useState } from "react";

import { IconButton } from "../../components/ui/icon-button";
import { cn } from "../../components/ui/cn";
import { errorMessage } from "../../lib/errors";
import { useBarState, useSessionTick } from "../../lib/events";
import type { BarState } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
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
    <div
      data-tauri-drag-region
      className="bar-surface flex h-11 w-full items-center gap-1 rounded-pill border border-line pl-3 pr-1 shadow-float"
    >
      <button
        type="button"
        onClick={() => void openWindow("main")}
        className="pressable flex min-w-0 flex-1 items-center gap-2 text-left focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]"
        aria-label="打开主窗口"
      >
        <span
          aria-hidden
          className={cn(
            "h-2 w-2 shrink-0 rounded-full",
            isRunning
              ? "animate-pulse bg-time shadow-[0_0_6px_var(--time)]"
              : isPaused
                ? "bg-ink-3"
                : isOvertime
                  ? "bg-overtime"
                  : "bg-ink-3",
          )}
        />
        <span className="min-w-0 flex-1 truncate t-caption text-ink">{label}</span>
        {time ? (
          <span
            className={cn(
              "num shrink-0 t-caption",
              isOvertime ? "text-overtime" : isPaused ? "text-ink-2" : "text-time",
            )}
          >
            {time}
          </span>
        ) : null}
      </button>

      {hasSession ? (
        <IconButton label={isPaused ? "继续计时" : "暂停计时"} onClick={() => void togglePause()}>
          {isPaused ? <Play size={15} aria-hidden /> : <Pause size={15} aria-hidden />}
        </IconButton>
      ) : null}

      <IconButton label="记一条" onClick={() => void openWindow("capture")}>
        <Plus size={16} aria-hidden />
      </IconButton>
    </div>
  );
}

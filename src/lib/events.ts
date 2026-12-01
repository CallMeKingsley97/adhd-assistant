/** 事件总线封装（带窗口过滤与自动清理）。 */
import { useEffect, useRef } from "react";

import type {
  BarState,
  BreakdownChunkPayload,
  BreakdownDonePayload,
  BreakdownFailedPayload,
  ConsentRequiredPayload,
  CrisisTriggeredPayload,
  SessionTick,
  SettingsChangedPayload,
  TaskChangedPayload,
  UpdateAvailablePayload,
} from "./ipc";
import { ensureTransport, type UnlistenFn } from "./transport";

export const EVENTS = {
  barState: "bar://state",
  sessionTick: "session://tick",
  breakdownChunk: "breakdown://chunk",
  breakdownDone: "breakdown://done",
  breakdownRequested: "breakdown://requested",
  breakdownFailed: "breakdown://failed",
  taskChanged: "task://changed",
  planChanged: "plan://changed",
  consentRequired: "consent://required",
  crisisTriggered: "crisis://triggered",
  settingsChanged: "settings://changed",
  closeRequested: "window://close-requested",
  updateAvailable: "app://update-available",
} as const;

export type EventName = (typeof EVENTS)[keyof typeof EVENTS];

export interface AppEventMap {
  "bar://state": BarState;
  "session://tick": SessionTick;
  "breakdown://chunk": BreakdownChunkPayload;
  "breakdown://done": BreakdownDonePayload;
  "breakdown://requested": import("./ipc").BreakdownRequestedPayload;
  "breakdown://failed": BreakdownFailedPayload;
  "task://changed": TaskChangedPayload;
  "plan://changed": import("./ipc").DayPlan;
  "consent://required": ConsentRequiredPayload;
  "crisis://triggered": CrisisTriggeredPayload;
  "settings://changed": SettingsChangedPayload;
  "window://close-requested": null;
  "app://update-available": UpdateAvailablePayload;
}

export async function subscribe<K extends keyof AppEventMap>(
  event: K,
  handler: (payload: AppEventMap[K]) => void,
): Promise<UnlistenFn> {
  const transport = await ensureTransport();
  return transport.listen<AppEventMap[K]>(event, handler);
}

/** React 侧订阅：组件卸载时自动注销。 */
export function useAppEvent<K extends keyof AppEventMap>(
  event: K,
  handler: (payload: AppEventMap[K]) => void,
  enabled = true,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    if (!enabled) return undefined;
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;

    subscribe(event, (payload) => {
      handlerRef.current(payload);
    })
      .then((off) => {
        if (cancelled) off();
        else unlisten = off;
      })
      .catch(() => {
        // 传输层尚未就绪时静默跳过；入口已保证初始化顺序。
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [event, enabled]);
}

export function useBarState(handler: (state: BarState) => void): void {
  useAppEvent(EVENTS.barState, handler);
}

export function useSessionTick(handler: (tick: SessionTick) => void): void {
  useAppEvent(EVENTS.sessionTick, handler);
}

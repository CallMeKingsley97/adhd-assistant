/** 本机日历：恢复前台与每次提交都同步校历，timer 只负责主动刷新。 */
import { create } from "zustand";

import { localDateString, nextLocalMidnight } from "../lib/time";

export const useCalendarStore = create<{
  today: string;
  revision: number;
  sync: () => string;
}>((set, get) => ({
  today: localDateString(),
  revision: 0,
  sync() {
    const today = localDateString();
    if (today !== get().today) set((state) => ({ today, revision: state.revision + 1 }));
    return today;
  },
}));

export function syncCalendarDay(): string {
  return useCalendarStore.getState().sync();
}

let clockOwners = 0;
let midnightTimer: ReturnType<typeof setTimeout> | null = null;

function refreshClock(): void {
  if (midnightTimer !== null) clearTimeout(midnightTimer);
  syncCalendarDay();
  const now = new Date();
  midnightTimer = setTimeout(refreshClock, Math.max(1, nextLocalMidnight(now).getTime() - now.getTime()));
}

function onVisibilityChange(): void {
  if (document.visibilityState === "visible") refreshClock();
}

/** 每个窗口进程只持有一个 timer；Providers 卸载后释放监听与定时器。 */
export function startCalendarClock(): () => void {
  if (clockOwners++ === 0) {
    window.addEventListener("focus", refreshClock);
    document.addEventListener("visibilitychange", onVisibilityChange);
    refreshClock();
  }
  let released = false;
  return () => {
    if (released) return;
    released = true;
    if (--clockOwners !== 0) return;
    window.removeEventListener("focus", refreshClock);
    document.removeEventListener("visibilitychange", onVisibilityChange);
    if (midnightTimer !== null) clearTimeout(midnightTimer);
    midnightTimer = null;
  };
}

/** 当前会话镜像。计时以 `session://tick` 为准，组件不自行累计。 */
import { create } from "zustand";

import { errorMessage } from "../lib/errors";
import type { FinishOutcome, Session, SessionTick } from "../lib/ipc";
import { ipc } from "../lib/ipc";

interface SessionState {
  session: Session | null;
  tick: SessionTick | null;
  loading: boolean;
  error: string | null;
  hydrate: () => Promise<void>;
  start: (taskId: string, stepIndex: number, plannedMin: number) => Promise<Session>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  extend: (addMin: 5 | 10) => Promise<void>;
  finish: (outcome: FinishOutcome) => Promise<Session | null>;
  applyTick: (tick: SessionTick) => void;
  clear: () => void;
}

function tickFromSession(session: Session, state = session.state): SessionTick {
  const elapsed = Math.max(0, session.actualSec || 0);
  return {
    remainingSec: Math.max(0, session.plannedSec - elapsed),
    overtimeSec: Math.max(0, elapsed - session.plannedSec),
    state,
  };
}

export const useSessionStore = create<SessionState>((set, get) => ({
  session: null,
  tick: null,
  loading: true,
  error: null,

  async hydrate() {
    try {
      const session = await ipc.sessionActive();
      set({
        session,
        tick: session ? tickFromSession(session) : null,
        loading: false,
        error: null,
      });
    } catch (error) {
      set({ loading: false, error: errorMessage(error) });
    }
  },

  async start(taskId, stepIndex, plannedMin) {
    try {
      const session = await ipc.sessionStart(taskId, stepIndex, plannedMin);
      set({
        session,
        tick: { remainingSec: session.plannedSec, overtimeSec: 0, state: session.state },
        error: null,
      });
      return session;
    } catch (error) {
      set({ error: errorMessage(error) });
      throw error;
    }
  },

  async pause() {
    const session = get().session;
    if (!session) return;
    try {
      const next = await ipc.sessionPause(session.id);
      set({ session: next, tick: tickFromSession(next, "paused"), error: null });
    } catch (error) {
      set({ error: errorMessage(error) });
      throw error;
    }
  },

  async resume() {
    const session = get().session;
    if (!session) return;
    try {
      const next = await ipc.sessionResume(session.id);
      set({ session: next, tick: tickFromSession(next, "running"), error: null });
    } catch (error) {
      set({ error: errorMessage(error) });
      throw error;
    }
  },

  async extend(addMin) {
    const session = get().session;
    if (!session) return;
    try {
      const next = await ipc.sessionExtend(session.id, addMin);
      set({
        session: next,
        tick: { remainingSec: Math.max(0, next.plannedSec - next.actualSec), overtimeSec: 0, state: "running" },
        error: null,
      });
    } catch (error) {
      set({ error: errorMessage(error) });
      throw error;
    }
  },

  async finish(outcome) {
    const session = get().session;
    if (!session) return null;
    try {
      const finished = await ipc.sessionFinish(session.id, outcome);
      set({ session: null, tick: null, error: null });
      return finished;
    } catch (error) {
      set({ error: errorMessage(error) });
      throw error;
    }
  },

  applyTick(tick) {
    set((current) => {
      if (!current.session) return current;
      // 防御：载荷缺字段时（旧后端 / 事件乱序）不要用 undefined 参与计算，
      // 否则 actualSec 会变成 NaN，计时器整块 UI 跟着崩。
      const remaining = Number.isFinite(tick.remainingSec) ? tick.remainingSec : current.tick?.remainingSec ?? current.session.plannedSec;
      const overtime = Number.isFinite(tick.overtimeSec) ? tick.overtimeSec : current.tick?.overtimeSec ?? 0;
      const state = tick.state ?? current.tick?.state ?? current.session.state;
      const normalized: SessionTick = {
        hasSession: true,
        sessionId: tick.sessionId ?? current.session.id,
        remainingSec: remaining,
        overtimeSec: overtime,
        state,
      };
      const elapsed = Math.max(0, current.session.plannedSec - remaining + overtime);
      return {
        tick: normalized,
        session: {
          ...current.session,
          actualSec: elapsed,
          state,
          updatedAt: new Date().toISOString(),
        },
      };
    });
  },

  clear() {
    set({ session: null, tick: null });
  },
}));

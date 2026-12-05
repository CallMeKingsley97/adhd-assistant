/** 当前会话镜像。计时以 `session://tick` 为准，组件不自行累计。 */
import { create } from "zustand";

import { assertDataGeneration, errorMessage } from "../lib/errors";
import type { FinishOutcome, Session, SessionTick } from "../lib/ipc";
import { ipc } from "../lib/ipc";
import { dataGeneration } from "./data.store";

interface SessionState {
  session: Session | null;
  tick: SessionTick | null;
  /** 仅用于 ETA 展示，与 tick 的剩余秒配对；不参与实际时长计算。 */
  tickReceivedAt: number | null;
  loading: boolean;
  error: string | null;
  hydrate: () => Promise<void>;
  start: (taskId: string, stepIndex: number, plannedMin: number, expectedActiveId?: string | null) => Promise<Session>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  extend: (addMin: 5 | 10) => Promise<void>;
  finish: (outcome: FinishOutcome) => Promise<Session | null>;
  applyTick: (tick: SessionTick, receivedAt?: number) => void;
  clear: () => void;
}

function tickFromSession(session: Session, state = session.state): SessionTick {
  const elapsed = Math.max(0, session.actualSec || 0);
  return {
    hasSession: true,
    sessionId: session.id,
    plannedSec: session.plannedSec,
    actualSec: elapsed,
    remainingSec: Math.max(0, session.plannedSec - elapsed),
    overtimeSec: Math.max(0, elapsed - session.plannedSec),
    state,
  };
}

export const useSessionStore = create<SessionState>((set, get) => {
  let hydrateSequence = 0;
  let revision = 0;
  let clearSequence = 0;
  return {
  session: null,
  tick: null,
  tickReceivedAt: null,
  loading: true,
  error: null,

  async hydrate() {
    const generation = dataGeneration();
    const sequence = ++hydrateSequence;
    const startedRevision = revision;
    try {
      const session = await ipc.sessionActive();
      assertDataGeneration(generation);
      if (sequence !== hydrateSequence || startedRevision !== revision) return;
      revision += 1;
      set({
        session,
        tick: session ? tickFromSession(session) : null,
        // active 返回持久累计基数，运行期剩余秒还需等实时 tick 校正。
        tickReceivedAt: null,
        loading: false,
        error: null,
      });
    } catch (error) {
      assertDataGeneration(generation);
      if (sequence !== hydrateSequence || startedRevision !== revision) return;
      set({ loading: false, error: errorMessage(error) });
    }
  },

  async start(taskId, stepIndex, plannedMin, expectedActiveId) {
    const generation = dataGeneration();
    const startedRevision = revision;
    const previousId = get().session?.id;
    const startedClearSequence = clearSequence;
    hydrateSequence += 1;
    try {
      const session = await ipc.sessionStart(taskId, stepIndex, plannedMin, expectedActiveId);
      assertDataGeneration(generation);
      if (startedClearSequence !== clearSequence) return session;
      // 期间的新 ID 心跳可能已经水合了更晚的一段，旧 start 返回不能覆盖它。
      const mirrored = get().session;
      if (startedRevision !== revision && mirrored?.id !== previousId && mirrored?.id !== session.id) return session;
      const preserveMirror = startedRevision !== revision && mirrored?.id === session.id;
      const preserveTick = get().session?.id === session.id && get().tick !== null;
      revision += 1;
      set({
        session: preserveMirror ? mirrored : session,
        tick: get().session?.id === session.id && get().tick ? get().tick : tickFromSession(session),
        tickReceivedAt: preserveTick ? get().tickReceivedAt : Date.now(),
        loading: false,
        error: null,
      });
      return session;
    } catch (error) {
      assertDataGeneration(generation);
      if (startedClearSequence === clearSequence) set({ error: errorMessage(error) });
      throw error;
    }
  },

  async pause() {
    const generation = dataGeneration();
    const session = get().session;
    if (!session) return;
    const startedClearSequence = clearSequence;
    try {
      const next = await ipc.sessionPause(session.id);
      assertDataGeneration(generation);
      if (startedClearSequence !== clearSequence) return;
      if (get().session?.id !== session.id) return;
      revision += 1;
      set({ session: next, tick: tickFromSession(next, "paused"), tickReceivedAt: Date.now(), error: null });
    } catch (error) {
      assertDataGeneration(generation);
      if (startedClearSequence === clearSequence && get().session?.id === session.id) {
        set({ error: errorMessage(error) });
      }
      throw error;
    }
  },

  async resume() {
    const generation = dataGeneration();
    const session = get().session;
    if (!session) return;
    const startedClearSequence = clearSequence;
    const startedRevision = revision;
    try {
      const next = await ipc.sessionResume(session.id);
      assertDataGeneration(generation);
      if (startedClearSequence !== clearSequence) return;
      if (get().session?.id !== session.id) return;
      const latest = get();
      const preserveTick = startedRevision !== revision && latest.tickReceivedAt !== null &&
        (latest.tick?.state === "running" || latest.tick?.state === "overtime") &&
        latest.session!.actualSec >= next.actualSec;
      revision += 1;
      set({
        session: preserveTick ? latest.session : next,
        tick: preserveTick ? latest.tick : tickFromSession(next, "running"),
        tickReceivedAt: preserveTick ? latest.tickReceivedAt : Date.now(),
        error: null,
      });
    } catch (error) {
      assertDataGeneration(generation);
      if (startedClearSequence === clearSequence && get().session?.id === session.id) {
        set({ error: errorMessage(error) });
      }
      throw error;
    }
  },

  async extend(addMin) {
    const generation = dataGeneration();
    const session = get().session;
    if (!session) return;
    const startedClearSequence = clearSequence;
    try {
      const next = await ipc.sessionExtend(session.id, addMin);
      assertDataGeneration(generation);
      if (startedClearSequence !== clearSequence) return;
      if (get().session?.id !== session.id) return;
      const latest = get().session!;
      const merged = { ...next, actualSec: Math.max(next.actualSec, latest.actualSec) };
      revision += 1;
      set({
        session: merged,
        tick: tickFromSession(merged),
        // 沿用较新 actualSec 时必须沿用其取样时刻，不能把网络等待再加到 ETA。
        // extend 的回包也可能只是持久基数，没有可信旧样本时等待实时 tick。
        tickReceivedAt: latest.actualSec >= next.actualSec ? get().tickReceivedAt : null,
        error: null,
      });
    } catch (error) {
      assertDataGeneration(generation);
      if (startedClearSequence === clearSequence && get().session?.id === session.id) {
        set({ error: errorMessage(error) });
      }
      throw error;
    }
  },

  async finish(outcome) {
    const generation = dataGeneration();
    const session = get().session;
    if (!session) return null;
    const startedClearSequence = clearSequence;
    try {
      const finished = await ipc.sessionFinish(session.id, outcome);
      assertDataGeneration(generation);
      if (startedClearSequence !== clearSequence) return finished;
      if (get().session?.id === session.id) {
        revision += 1;
        clearSequence += 1;
        hydrateSequence += 1;
        set({ session: null, tick: null, tickReceivedAt: null, error: null });
      }
      return finished;
    } catch (error) {
      assertDataGeneration(generation);
      if (startedClearSequence === clearSequence && get().session?.id === session.id) {
        set({ error: errorMessage(error) });
      }
      throw error;
    }
  },

  applyTick(tick, receivedAt = Date.now()) {
    set((current) => {
      if (!current.session) return current;
      if (tick.sessionId && tick.sessionId !== current.session.id) return current;
      // 同一会话离开准备期后，迟到的 Starting tick 不能重新开放三秒取消展示。
      if (tick.state === "starting" && current.session.state !== "starting") return current;
      // 防御：载荷缺字段时（旧后端 / 事件乱序）不要用 undefined 参与计算，
      // 否则 actualSec 会变成 NaN，计时器整块 UI 跟着崩。
      const remaining = Number.isFinite(tick.remainingSec) ? tick.remainingSec : current.tick?.remainingSec ?? current.session.plannedSec;
      const overtime = Number.isFinite(tick.overtimeSec) ? tick.overtimeSec : current.tick?.overtimeSec ?? 0;
      const state = tick.state ?? current.tick?.state ?? current.session.state;
      const planned = Number.isFinite(tick.plannedSec) ? Math.max(0, tick.plannedSec!) : current.session.plannedSec;
      const elapsed = Number.isFinite(tick.actualSec) ? Math.max(0, tick.actualSec!) : Math.max(0, planned - remaining + overtime);
      const normalized: SessionTick = {
        hasSession: true,
        sessionId: tick.sessionId ?? current.session.id,
        plannedSec: planned,
        actualSec: elapsed,
        remainingSec: remaining,
        overtimeSec: overtime,
        state,
      };
      revision += 1;
      return {
        tick: normalized,
        tickReceivedAt: receivedAt,
        session: {
          ...current.session,
          plannedSec: planned,
          actualSec: elapsed,
          state,
          updatedAt: new Date().toISOString(),
        },
      };
    });
  },

  clear() {
    revision += 1;
    clearSequence += 1;
    hydrateSequence += 1;
    set({ session: null, tick: null, tickReceivedAt: null, loading: false, error: null });
  },
  };
});

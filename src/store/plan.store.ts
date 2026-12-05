/** 今日计划镜像。 */
import { create } from "zustand";

import { assertDataGeneration, errorMessage, StaleDataError } from "../lib/errors";
import type { DayPlan, EnergyLevel, PlanItemInput, PlanSuggestion } from "../lib/ipc";
import { ipc } from "../lib/ipc";
import { dataGeneration } from "./data.store";
import { syncCalendarDay, useCalendarStore } from "./calendar.store";
import { useTasksStore } from "./tasks.store";

interface PlanState {
  plan: DayPlan | null;
  targetDay: string;
  loading: boolean;
  error: string | null;
  load: (date: string) => Promise<void>;
  setPlan: (plan: DayPlan) => void;
  setEnergy: (date: string, level: EnergyLevel) => Promise<DayPlan>;
  setItems: (date: string, items: PlanItemInput[]) => Promise<DayPlan>;
  replan: (date: string, level: EnergyLevel) => Promise<PlanSuggestion>;
  changeDay: (date: string) => void;
  clear: () => void;
}

export const usePlanStore = create<PlanState>((set, get) => {
  let readSequence = 0;
  function assertDay(date: string, generation: number, revision: number): void {
    assertDataGeneration(generation);
    if (syncCalendarDay() !== date || get().targetDay !== date || useCalendarStore.getState().revision !== revision) {
      throw new StaleDataError();
    }
  }
  function acceptPlan(plan: DayPlan | null): void {
    useTasksStore.getState().replacePlanReferences(plan?.items.map((item) => item.taskId) ?? []);
    set({ plan, loading: false, error: null });
  }
  return {
  plan: null,
  targetDay: useCalendarStore.getState().today,
  loading: true,
  error: null,

  async load(date) {
    const generation = dataGeneration();
    const revision = useCalendarStore.getState().revision;
    assertDay(date, generation, revision);
    const sequence = ++readSequence;
    set({ loading: true, error: null });
    try {
      const plan = await ipc.planGet(date);
      assertDay(date, generation, revision);
      if (sequence !== readSequence) return;
      if (plan && plan.date !== date) throw new StaleDataError();
      acceptPlan(plan);
    } catch (error) {
      assertDay(date, generation, revision);
      if (sequence !== readSequence) return;
      set({ loading: false, error: errorMessage(error) });
    }
  },

  setPlan(plan) {
    if (syncCalendarDay() !== plan.date || get().targetDay !== plan.date) return;
    readSequence += 1;
    acceptPlan(plan);
  },

  async setEnergy(date, level) {
    const generation = dataGeneration();
    const revision = useCalendarStore.getState().revision;
    assertDay(date, generation, revision);
    try {
      const plan = await ipc.planSetEnergy(date, level);
      assertDay(date, generation, revision);
      if (plan.date !== date) throw new StaleDataError();
      readSequence += 1;
      acceptPlan(plan);
      return plan;
    } catch (error) {
      assertDay(date, generation, revision);
      throw error;
    }
  },

  async setItems(date, items) {
    const generation = dataGeneration();
    const revision = useCalendarStore.getState().revision;
    assertDay(date, generation, revision);
    try {
      const plan = await ipc.planSetItems(date, items);
      assertDay(date, generation, revision);
      if (plan.date !== date) throw new StaleDataError();
      readSequence += 1;
      acceptPlan(plan);
      return plan;
    } catch (error) {
      assertDay(date, generation, revision);
      throw error;
    }
  },

  async replan(date, level) {
    const generation = dataGeneration();
    const revision = useCalendarStore.getState().revision;
    assertDay(date, generation, revision);
    try {
      const suggestion = await ipc.planReplan(date, level);
      assertDay(date, generation, revision);
      return suggestion;
    } catch (error) {
      assertDay(date, generation, revision);
      throw error;
    }
  },

  changeDay(date) {
    if (get().targetDay === date) return;
    readSequence += 1;
    useTasksStore.getState().replacePlanReferences([]);
    set({ targetDay: date, plan: null, loading: true, error: null });
  },

  clear() {
    readSequence += 1;
    useTasksStore.getState().replacePlanReferences([]);
    set({ plan: null, loading: false, error: null });
  },
  };
});

// 同步失效先于 React effect：休眠恢复后的旧按钮也无法向昨日提交。
useCalendarStore.subscribe((state) => usePlanStore.getState().changeDay(state.today));

/** 今日计划镜像。 */
import { create } from "zustand";

import { errorMessage } from "../lib/errors";
import type { DayPlan, EnergyLevel, PlanItemInput, PlanSuggestion } from "../lib/ipc";
import { ipc } from "../lib/ipc";

interface PlanState {
  plan: DayPlan | null;
  loading: boolean;
  error: string | null;
  load: (date: string) => Promise<void>;
  setPlan: (plan: DayPlan) => void;
  setEnergy: (date: string, level: EnergyLevel) => Promise<DayPlan>;
  setItems: (date: string, items: PlanItemInput[]) => Promise<DayPlan>;
  replan: (date: string, level: EnergyLevel) => Promise<PlanSuggestion>;
}

export const usePlanStore = create<PlanState>((set) => ({
  plan: null,
  loading: true,
  error: null,

  async load(date) {
    try {
      const plan = await ipc.planGet(date);
      set({ plan, loading: false, error: null });
    } catch (error) {
      set({ loading: false, error: errorMessage(error) });
    }
  },

  setPlan(plan) {
    set({ plan, loading: false });
  },

  async setEnergy(date, level) {
    const plan = await ipc.planSetEnergy(date, level);
    set({ plan, error: null });
    return plan;
  },

  async setItems(date, items) {
    const plan = await ipc.planSetItems(date, items);
    set({ plan, error: null });
    return plan;
  },

  async replan(date, level) {
    return ipc.planReplan(date, level);
  },
}));

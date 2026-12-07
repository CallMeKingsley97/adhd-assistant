/** 全局轻量 UI 状态：提示、授权弹层、危机弹层与完成庆典状态。 */
import { create } from "zustand";

import type { ConsentId, FinishOutcome } from "../lib/ipc";

export interface ToastMessage {
  id: number;
  text: string;
}

export interface ConsentPrompt {
  consentId: ConsentId;
  onDecided?: (granted: boolean) => void;
}

export interface CelebrationPayload {
  id: number;
  kind: FinishOutcome["kind"];
  taskTitle: string;
  stepAction?: string | null;
  minutes: number;
  note?: string | null;
}

interface UiState {
  toast: ToastMessage | null;
  toastSeq: number;
  consentPrompt: ConsentPrompt | null;
  crisisOpen: boolean;
  celebration: CelebrationPayload | null;
  celebrationSeq: number;
  showToast: (text: string) => void;
  dismissToast: () => void;
  openConsent: (consentId: ConsentId, onDecided?: (granted: boolean) => void) => void;
  closeConsent: () => void;
  openCrisis: () => void;
  closeCrisis: () => void;
  openCelebration: (payload: Omit<CelebrationPayload, "id">) => void;
  closeCelebration: () => void;
  clear: () => void;
  reset: () => void;
}

export const useUiStore = create<UiState>((set) => ({
  toast: null,
  toastSeq: 0,
  consentPrompt: null,
  crisisOpen: false,
  celebration: null,
  celebrationSeq: 0,

  showToast(text) {
    if (!text.trim()) return;
    set((current) => ({ toast: { id: current.toastSeq + 1, text }, toastSeq: current.toastSeq + 1 }));
  },

  dismissToast() {
    set({ toast: null });
  },

  openConsent(consentId, onDecided) {
    set({ consentPrompt: { consentId, onDecided } });
  },

  closeConsent() {
    set({ consentPrompt: null });
  },

  openCrisis() {
    set({ crisisOpen: true });
  },

  closeCrisis() {
    set({ crisisOpen: false });
  },

  openCelebration(payload) {
    set((current) => ({
      celebrationSeq: current.celebrationSeq + 1,
      celebration: { ...payload, id: current.celebrationSeq + 1 },
    }));
  },

  closeCelebration() {
    set({ celebration: null });
  },

  clear() {
    set({ toast: null, consentPrompt: null, crisisOpen: false, celebration: null });
  },

  reset() {
    // 清库直接丢弃回调，不触发携带旧业务上下文的 onDecided。
    set({ toast: null, consentPrompt: null, crisisOpen: false, celebration: null });
  },
}));

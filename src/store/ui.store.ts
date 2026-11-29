/** 全局轻量 UI 状态：提示、授权弹层、危机弹层。 */
import { create } from "zustand";

import type { ConsentId } from "../lib/ipc";

export interface ToastMessage {
  id: number;
  text: string;
}

export interface ConsentPrompt {
  consentId: ConsentId;
  onDecided?: (granted: boolean) => void;
}

interface UiState {
  toast: ToastMessage | null;
  toastSeq: number;
  consentPrompt: ConsentPrompt | null;
  crisisOpen: boolean;
  showToast: (text: string) => void;
  dismissToast: () => void;
  openConsent: (consentId: ConsentId, onDecided?: (granted: boolean) => void) => void;
  closeConsent: () => void;
  openCrisis: () => void;
  closeCrisis: () => void;
}

export const useUiStore = create<UiState>((set) => ({
  toast: null,
  toastSeq: 0,
  consentPrompt: null,
  crisisOpen: false,

  showToast(text) {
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
}));

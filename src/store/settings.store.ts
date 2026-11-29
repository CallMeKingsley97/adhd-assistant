/** 设置与授权状态（只读镜像；写入一律经 lib/ipc）。 */
import { create } from "zustand";

import { errorMessage } from "../lib/errors";
import type { AppSettings, ConsentId, ConsentState, SettingsPatch } from "../lib/ipc";
import { ipc } from "../lib/ipc";

interface SettingsState {
  settings: AppSettings | null;
  consents: Partial<Record<ConsentId, ConsentState>>;
  /** 后端下发的同意文案版本；`consent_set` 必须用它。 */
  consentVersion: string | null;
  /** 后端下发的删除确认令牌；`privacy_delete_all` 必须用它。 */
  deleteConfirmToken: string | null;
  loading: boolean;
  error: string | null;
  load: () => Promise<void>;
  patch: (patch: SettingsPatch) => Promise<AppSettings>;
  applyConsent: (state: ConsentState) => void;
  resetConsents: () => void;
  consentOf: (id: ConsentId) => ConsentState | undefined;
}

export const useSettingsStore = create<SettingsState>((set, get) => ({
  settings: null,
  consents: {},
  consentVersion: null,
  deleteConfirmToken: null,
  loading: true,
  error: null,

  async load() {
    try {
      const snapshot = await ipc.settingsGet();
      const { consents, consentVersion, deleteConfirmToken, ...settings } = snapshot;
      set({
        settings,
        consents: consents ?? get().consents,
        consentVersion: consentVersion ?? get().consentVersion,
        deleteConfirmToken: deleteConfirmToken ?? get().deleteConfirmToken,
        loading: false,
        error: null,
      });
    } catch (error) {
      set({ loading: false, error: errorMessage(error) });
    }
  },

  async patch(patch) {
    const settings = await ipc.settingsSet(patch);
    set({ settings });
    return settings;
  },

  applyConsent(state) {
    set((current) => ({ consents: { ...current.consents, [state.consentId]: state } }));
  },

  resetConsents() {
    set({ consents: {} });
  },

  consentOf(id) {
    return get().consents[id];
  },
}));

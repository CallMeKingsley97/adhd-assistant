/** 设置与授权状态（只读镜像；写入一律经 lib/ipc）。 */
import { create } from "zustand";

import { errorMessage } from "../lib/errors";
import type {
  AppSettings,
  ConsentId,
  ConsentState,
  LlmProfileSummary,
  SettingsPatch,
} from "../lib/ipc";
import { ipc } from "../lib/ipc";

interface SettingsState {
  settings: AppSettings | null;
  consents: Partial<Record<ConsentId, ConsentState>>;
  /** 后端下发的同意文案版本；`consent_set` 必须用它。 */
  consentVersion: string | null;
  /** 后端下发的删除确认令牌；`privacy_delete_all` 必须用它。 */
  deleteConfirmToken: string | null;
  /**
   * 模型配置摘要（**永不包含 apiKey**）。
   *
   * 独立于 `settings`：它是快照的加性字段，不属于 `AppSettings` 的 patch 面；
   * 混进 settings 会让 `settings_set` 的语义变模糊。
   */
  llmProfiles: LlmProfileSummary[];
  /** 当前启用的配置 id；停用时为 null。 */
  llmActiveId: string | null;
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
  llmProfiles: [],
  llmActiveId: null,
  loading: true,
  error: null,

  async load() {
    try {
      const snapshot = await ipc.settingsGet();
      const {
        consents,
        consentVersion,
        deleteConfirmToken,
        llmProfiles,
        llmActiveId,
        ...settings
      } = snapshot;
      set({
        settings,
        consents: consents ?? get().consents,
        consentVersion: consentVersion ?? get().consentVersion,
        deleteConfirmToken: deleteConfirmToken ?? get().deleteConfirmToken,
        llmProfiles: llmProfiles ?? [],
        llmActiveId: llmActiveId ?? null,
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

/** 设置与授权状态（只读镜像；写入一律经 lib/ipc）。 */
import { create } from "zustand";

import { assertDataGeneration, errorMessage } from "../lib/errors";
import type {
  AppSettings,
  ConsentId,
  ConsentState,
  LlmProfileSummary,
  SettingsPatch,
} from "../lib/ipc";
import { ipc } from "../lib/ipc";
import { dataGeneration } from "./data.store";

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
  clear: () => void;
}

export const useSettingsStore = create<SettingsState>((set, get) => {
  let readSequence = 0;
  /**
   * 失败重试：窗口在 Tauri `setup()` 之前就已创建，首次安装时建库与
   * Keychain 主密钥初始化较慢，页面会先于应用状态就绪发起 `settings_get`，
   * 命中「state not managed」。这个失败是瞬时的，但 store 只在启动时
   * 水合一次，不重试就会让 `consentVersion` 永久为空——同意卡显示
   * 「版本 —」，用户点同意永远只会得到「设置还没加载完」。
   *
   * 退避上限 8 秒；成功读取后自动停止。
   */
  let retryTimer: ReturnType<typeof setTimeout> | null = null;
  let retryDelay = 400;
  const MAX_RETRY_DELAY = 8000;

  function cancelRetry(): void {
    if (retryTimer !== null) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
  }

  function scheduleRetry(): void {
    if (retryTimer !== null) return;
    if (typeof window === "undefined") return;
    const delay = retryDelay;
    retryDelay = Math.min(retryDelay * 2, MAX_RETRY_DELAY);
    retryTimer = setTimeout(() => {
      retryTimer = null;
      void get().load();
    }, delay);
  }

  return {
  settings: null,
  consents: {},
  consentVersion: null,
  deleteConfirmToken: null,
  llmProfiles: [],
  llmActiveId: null,
  loading: true,
  error: null,

  async load() {
    const generation = dataGeneration();
    const sequence = ++readSequence;
    try {
      const snapshot = await ipc.settingsGet();
      assertDataGeneration(generation);
      if (sequence !== readSequence) return;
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
      // 已水合：清掉退避状态，后续失败（如清库后重读）从头计起。
      cancelRetry();
      retryDelay = 400;
    } catch (error) {
      assertDataGeneration(generation);
      if (sequence !== readSequence) return;
      set({ loading: false, error: errorMessage(error) });
      scheduleRetry();
    }
  },

  async patch(patch) {
    const generation = dataGeneration();
    const sequence = readSequence;
    const settings = await ipc.settingsSet(patch);
    assertDataGeneration(generation);
    if (sequence === readSequence) {
      readSequence += 1;
      set({ settings });
    } else {
      // 事件读取可能先于写回包；并发写入的回包顺序也不代表提交顺序。
      // 发生竞争后重读权威设置，既不覆盖新读取，也不漏掉最后提交的写入。
      await get().load();
    }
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

  clear() {
    readSequence += 1;
    cancelRetry();
    retryDelay = 400;
    set({ settings: null, consents: {}, consentVersion: null, deleteConfirmToken: null,
      llmProfiles: [], llmActiveId: null, loading: false, error: null });
  },
  };
});

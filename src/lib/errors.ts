import type { AppErrorShape, ConsentId, ErrorCode } from "./ipc";
import { t } from "./i18n";
import { isCurrentGeneration } from "../store/data.store";

/** 不携带旧业务结果、原错误或 cause，避免清库后继续传播旧内容。 */
export class StaleDataError extends Error {
  constructor() {
    super("Data generation expired");
    this.name = "StaleDataError";
  }
}

export function assertDataGeneration(generation: number): void {
  if (!isCurrentGeneration(generation)) throw new StaleDataError();
}

const DEFAULT_KEYS: Record<ErrorCode, string> = {
  E001: "error.invalid_argument",
  E002: "error.not_found",
  E003: "error.state_conflict",
  E004: "error.storage_failed",
  E005: "error.crypto_failed",
  E006: "error.network_unreachable",
  E007: "error.ai_timeout",
  E008: "error.ai_schema_mismatch",
  E009: "error.ai_quota_exceeded",
  E010: "error.consent_required",
  E011: "error.crisis_intercepted",
  E012: "error.hotkey_conflict",
  E013: "error.permission_missing",
  E014: "error.provider_rate_limited",
  E015: "error.internal",
};

export function toAppError(error: unknown): AppErrorShape {
  if (error instanceof StaleDataError) {
    return { code: "E015", messageKey: DEFAULT_KEYS.E015, retryable: false, detail: null };
  }
  if (typeof error === "object" && error !== null && "code" in error) {
    const candidate = error as Partial<AppErrorShape>;
    if (typeof candidate.code === "string" && Object.prototype.hasOwnProperty.call(DEFAULT_KEYS, candidate.code)) {
      const code = candidate.code as ErrorCode;
      return {
        code,
        messageKey: candidate.messageKey ?? DEFAULT_KEYS[code],
        retryable: candidate.retryable ?? false,
        detail: candidate.detail ?? null,
        consentId: candidate.consentId ?? null,
        version: candidate.version ?? null,
      };
    }
  }
  if (error instanceof Error) {
    return {
      code: "E015",
      messageKey: DEFAULT_KEYS.E015,
      retryable: true,
      detail: error.message,
    };
  }
  return { code: "E015", messageKey: DEFAULT_KEYS.E015, retryable: true, detail: null };
}

/** UI 只按 message_key 取本地化文案，不解析原始字符串。 */
export function errorMessage(error: unknown): string {
  if (error instanceof StaleDataError) return "";
  const appError = toAppError(error);
  const localized = t(appError.messageKey);
  if (localized !== appError.messageKey) return localized;
  return t(DEFAULT_KEYS[appError.code]);
}

export function isConsentRequired(error: unknown): boolean {
  return toAppError(error).code === "E010";
}

export function isCrisisIntercepted(error: unknown): boolean {
  return toAppError(error).code === "E011";
}

const CONSENT_IDS: readonly ConsentId[] = [
  "sensitive_health",
  "cloud_llm",
  "cloud_asr",
  "telemetry",
];

/** 约定：E010 优先读 consentId 字段；旧后端只在 detail 携带 id 时降级解析。 */
export function consentIdFromError(error: unknown): ConsentId | null {
  const appError = toAppError(error);
  if (appError.consentId) return appError.consentId;
  const detail = appError.detail;
  if (!detail) return null;
  return CONSENT_IDS.find((id) => detail.includes(id)) ?? null;
}

export function isRetryable(error: unknown): boolean {
  return toAppError(error).retryable;
}

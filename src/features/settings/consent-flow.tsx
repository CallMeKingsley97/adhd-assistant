import { useDataGuard } from "../../store/data.store";
import { ShieldCheck } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Button } from "../../components/ui/button";
import { cn } from "../../components/ui/cn";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { CONSENT_COPY, CONSENT_NAME } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { ConsentId } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { useSettingsStore } from "../../store/settings.store";
import { useUiStore } from "../../store/ui.store";

export interface ConsentFlowProps {
  consentId: ConsentId;
  granted?: boolean | null;
  onDecided: (granted: boolean) => void;
  embedded?: boolean;
  className?: string;
}

/**
 * 同意卡：四要素（内容、目的、保护、拒绝后果）齐全。
 * 拒绝与同意两个按钮等宽等高，不做视觉诱导。
 */
export function ConsentFlow({
  consentId,
  granted = null,
  onDecided,
  embedded = false,
  className,
}: ConsentFlowProps) {
  const isCurrent = useDataGuard();
  const copy = CONSENT_COPY[consentId];
  const consentVersion = useSettingsStore((state) => state.consentVersion);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function decide(nextGranted: boolean): Promise<void> {
    if (!isCurrent() || busy) return;
    // 版本只认后端下发的；拿不到就别发请求——发一个猜的版本只会换来 E001，
    // 用户看到的却是「同意失败」，比不动更让人困惑。
    //
    // 但也不能就此停住：早期 `settings_get` 在应用状态就绪前会失败，
    // 而 settings store 只水合一次。这里主动补一次读取，把 consentVersion
    // 补上，而不是让用户对着一个永远点不动的按钮等下去。
    if (!consentVersion) {
      setBusy(true);
      setError(null);
      try {
        await useSettingsStore.getState().load();
        if (!isCurrent()) return;
        if (!useSettingsStore.getState().consentVersion) {
          setError("设置还没加载完，稍等一下再试。");
        }
        // 拿到版本后不自动替用户做选择：让用户再看一眼四要素再点。
      } finally {
        if (isCurrent()) setBusy(false);
      }
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const state = await ipc.consentSet(consentId, consentVersion, nextGranted);
      if (!isCurrent()) return;
      useSettingsStore.getState().applyConsent(state);
      onDecided(nextGranted);
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  return (
    <div className={cn(embedded ? "rounded-card border border-line bg-surface p-6" : "", className)}>
      <div className="flex items-start gap-2">
        <ShieldCheck size={20} aria-hidden className="mt-0.5 shrink-0 text-ink-2" />
        <div>
          <p className="t-body-strong text-ink">{CONSENT_NAME[consentId]}</p>
          <p className="t-caption mt-0.5 text-ink-2">
            {granted === true
              ? "当前状态：已同意，可以随时撤回。"
              : granted === false
                ? "当前状态：未同意。拒绝后仍可使用基础功能。"
                : "当前状态：尚未做出选择。"}
          </p>
        </div>
      </div>

      <dl className="mt-4 space-y-3">
        <div>
          <dt className="t-micro text-ink-3">会用到什么</dt>
          <dd className="t-caption mt-0.5 text-ink">{copy.what}</dd>
        </div>
        <div>
          <dt className="t-micro text-ink-3">为什么</dt>
          <dd className="t-caption mt-0.5 text-ink">{copy.why}</dd>
        </div>
        <div>
          <dt className="t-micro text-ink-3">怎么保护</dt>
          <dd className="t-caption mt-0.5 text-ink">{copy.protect}</dd>
        </div>
        <div>
          <dt className="t-micro text-ink-3">拒绝会怎样</dt>
          <dd className="t-caption mt-0.5 text-ink">{copy.refuse}</dd>
        </div>
      </dl>

      <p className="t-micro mt-3 text-ink-3">版本 {consentVersion ?? "—"}</p>
      {error ? (
        <p role="alert" className="t-caption mt-2 text-ink">
          {error}
        </p>
      ) : null}

      <div className="mt-5 grid grid-cols-2 gap-3">
        <Button
          variant="secondary"
          className="h-12 w-full"
          disabled={busy}
          onClick={() => void decide(false)}
        >
          {copy.rejectLabel}
        </Button>
        <Button
          variant="primary"
          className="h-12 w-full"
          disabled={busy}
          onClick={() => void decide(true)}
        >
          {copy.agreeLabel}
        </Button>
      </div>
    </div>
  );
}

/** 全局同意弹层：任何命令返回 E010 时由 Providers 打开。 */
export function ConsentDialog() {
  const isCurrent = useDataGuard();
  const prompt = useUiStore((state) => state.consentPrompt);
  const close = useUiStore((state) => state.closeConsent);
  const consents = useSettingsStore((state) => state.consents);
  const consentVersion = useSettingsStore((state) => state.consentVersion);

  if (!prompt) return null;
  const copy = CONSENT_COPY[prompt.consentId];

  return (
    <DialogShell
      label={copy.title}
      description={`${CONSENT_NAME[prompt.consentId]} · 版本 ${consentVersion ?? "—"}`}
      onClose={close}
    >
      <ConsentFlow
        consentId={prompt.consentId}
        granted={consents[prompt.consentId]?.granted ?? null}
        onDecided={(granted) => {
          if (!isCurrent() || useUiStore.getState().consentPrompt !== prompt) return;
          prompt.onDecided?.(granted);
          close();
          useUiStore
            .getState()
            .showToast(granted ? "已同意，可以随时在设置里撤回。" : "好的，保持简化模式。");
        }}
      />
    </DialogShell>
  );
}

function DialogShell({
  label,
  description,
  onClose,
  children,
}: {
  label: string;
  description: string;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent label={label} description={description}>
        {children}
      </DialogContent>
    </Dialog>
  );
}

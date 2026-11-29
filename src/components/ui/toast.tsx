import { CheckCircle2 } from "lucide-react";
import { useEffect } from "react";

import { useUiStore } from "../../store/ui.store";
import { FloatingCard } from "./card";

/** 全局提示：3.2 秒后自动消失，读屏以 status 播报。 */
export function ToastViewport() {
  const toast = useUiStore((state) => state.toast);
  const dismiss = useUiStore((state) => state.dismissToast);

  useEffect(() => {
    if (!toast) return undefined;
    const timer = window.setTimeout(() => dismiss(), 3200);
    return () => window.clearTimeout(timer);
  }, [toast, dismiss]);

  return (
    <div
      role="status"
      aria-live="polite"
      className="pointer-events-none fixed inset-x-0 bottom-6 z-[var(--z-toast)] flex justify-center px-4"
    >
      {toast ? (
        <FloatingCard className="anim-result flex max-w-[32rem] items-center gap-2 px-4 py-2.5">
          <CheckCircle2 size={16} aria-hidden className="shrink-0 text-evidence" />
          <span className="t-caption text-ink">{toast.text}</span>
        </FloatingCard>
      ) : null}
    </div>
  );
}

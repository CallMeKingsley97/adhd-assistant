import { CheckCircle2 } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect } from "react";

import { SPRING_BOUNCY } from "../../lib/motion";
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
      className="pointer-events-none fixed inset-x-0 bottom-20 z-[var(--z-toast)] flex justify-center px-4"
    >
      <AnimatePresence mode="wait">
        {toast ? (
          <motion.div
            key={toast.id}
            initial={{ opacity: 0, y: 12, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 8, scale: 0.97 }}
            transition={SPRING_BOUNCY}
          >
            <FloatingCard className="flex max-w-[32rem] items-center gap-2.5 rounded-pill border-line-strong px-4 py-2">
              <CheckCircle2 size={15} aria-hidden className="shrink-0 text-action" />
              <span className="t-caption font-medium text-ink">{toast.text}</span>
            </FloatingCard>
          </motion.div>
        ) : null}
      </AnimatePresence>
    </div>
  );
}

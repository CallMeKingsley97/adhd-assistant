import type { ReactNode } from "react";

import { cn } from "./cn";

/** 键盘提示。仅作视觉提示，不参与无障碍名称。 */
export function Kbd({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <kbd
      aria-hidden
      className={cn(
        "inline-flex h-5 min-w-5 items-center justify-center rounded-[0.25rem] border border-line bg-sunken px-1 font-mono text-[var(--text-micro)] leading-none text-ink-2",
        className,
      )}
    >
      {children}
    </kbd>
  );
}

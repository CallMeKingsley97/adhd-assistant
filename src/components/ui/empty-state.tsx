import type { ReactNode } from "react";

import { cn } from "./cn";

/** 空状态：一句话，无插画。 */
export function EmptyState({
  text,
  action,
  className,
}: {
  text: string;
  action?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col items-center gap-4 py-10 text-center", className)}>
      <p className="t-body text-ink-2">{text}</p>
      {action}
    </div>
  );
}

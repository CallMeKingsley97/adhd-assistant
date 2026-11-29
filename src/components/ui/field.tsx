import { CircleAlert } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "./cn";

export interface FieldProps {
  label: string;
  htmlFor?: string;
  hint?: string;
  error?: string | null;
  children: ReactNode;
  className?: string;
}

export function Field({ label, htmlFor, hint, error, children, className }: FieldProps) {
  return (
    <div className={cn("space-y-1.5", className)}>
      <label htmlFor={htmlFor} className="t-caption block text-ink-2">
        {label}
      </label>
      {children}
      {hint && !error ? <p className="t-caption text-ink-3">{hint}</p> : null}
      {error ? (
        <p role="alert" className="t-caption flex items-center gap-1.5 text-ink">
          <CircleAlert size={14} aria-hidden className="text-ink-2" />
          {error}
        </p>
      ) : null}
    </div>
  );
}

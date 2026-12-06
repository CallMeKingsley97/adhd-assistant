import { ChevronDown } from "lucide-react";
import {
  forwardRef,
  type InputHTMLAttributes,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from "react";

import { cn } from "./cn";

export const inputClass =
  "w-full rounded-control border border-line-strong bg-surface px-3 text-ink placeholder:text-ink-3 " +
  "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)] " +
  "disabled:opacity-50 aria-[invalid=true]:border-ink";

export const TextInput = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(
  function TextInput({ className, ...rest }, ref) {
    return <input ref={ref} className={cn(inputClass, "h-12", className)} {...rest} />;
  },
);

export const Textarea = forwardRef<HTMLTextAreaElement, TextareaHTMLAttributes<HTMLTextAreaElement>>(
  function Textarea({ className, rows = 3, ...rest }, ref) {
    return <textarea ref={ref} rows={rows} className={cn(inputClass, "py-2", className)} {...rest} />;
  },
);

export const Select = forwardRef<HTMLSelectElement, SelectHTMLAttributes<HTMLSelectElement>>(
  function Select({ className, children, ...rest }, ref) {
    return (
      <span className={cn("relative inline-flex shrink-0 items-center", className)}>
        <select
          ref={ref}
          className={cn(
            "h-8 w-full appearance-none rounded-pill border border-line bg-sunken/80 pl-3 pr-7 t-caption font-medium text-ink transition-colors",
            "hover:border-border-strong/70 hover:bg-sunken",
            "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
            "disabled:pointer-events-none disabled:opacity-50",
          )}
          {...rest}
        >
          {children}
        </select>
        <ChevronDown
          size={13}
          aria-hidden
          className="pointer-events-none absolute right-2.5 text-ink-3"
        />
      </span>
    );
  },
);

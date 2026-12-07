import { motion } from "motion/react";
import { useId, type ReactNode } from "react";

import { SPRING_SNAPPY } from "../../lib/motion";
import { cn } from "./cn";

export interface SegmentedOption<T extends string> {
  value: T;
  label: ReactNode;
  hint?: string;
}

export interface SegmentedProps<T extends string> {
  options: Array<SegmentedOption<T>>;
  value: T;
  onChange: (value: T) => void;
  label: string;
  disabled?: boolean;
  className?: string;
}

/** 单选用分段控件：带弹簧滑动高光胶囊，每个选项不小于 36px。 */
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  label,
  disabled = false,
  className,
}: SegmentedProps<T>) {
  const pillId = useId();

  return (
    <div
      role="group"
      aria-label={label}
      className={cn(
        "inline-flex flex-wrap items-center gap-1 rounded-control border border-line bg-sunken/85 p-1 shadow-[inset_0_1px_2px_rgba(0,0,0,0.08)]",
        className,
      )}
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={active}
            disabled={disabled}
            onClick={() => onChange(option.value)}
            title={option.hint}
            className={cn(
              "pressable relative isolate h-9 rounded-chip px-3.5 t-caption font-medium transition-colors",
              "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
              active ? "text-ink" : "text-ink-2 hover:text-ink",
              disabled && "opacity-50",
            )}
          >
            {active ? (
              <motion.span
                layoutId={`segmented-pill-${pillId}`}
                transition={SPRING_SNAPPY}
                aria-hidden
                className="absolute inset-0 -z-10 rounded-chip border border-line-strong/80 bg-surface shadow-[inset_0_1px_0_var(--highlight-top),0_1px_4px_rgba(0,0,0,0.14)]"
              />
            ) : null}
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

import { ENERGY_META, ENERGY_ORDER } from "../../lib/domain";
import type { EnergyLevel } from "../../lib/ipc";
import { cn } from "../../components/ui/cn";

export interface EnergyPickerProps {
  value: EnergyLevel | null;
  onChange: (level: EnergyLevel) => void;
  disabled?: boolean;
  className?: string;
}

/** 五档能量：只问今天能拿出多少时间，不评价状态。 */
export function EnergyPicker({ value, onChange, disabled = false, className }: EnergyPickerProps) {
  return (
    <div role="radiogroup" aria-label="今天的能量" className={cn("grid grid-cols-2 gap-2 min-[31rem]:grid-cols-3 lg:grid-cols-5", className)}>
      {ENERGY_ORDER.map((level, idx) => {
        const meta = ENERGY_META[level];
        const active = value === level;
        return (
          <button
            key={level}
            type="button"
            role="radio"
            aria-checked={active}
            disabled={disabled}
            onClick={() => onChange(level)}
            className={cn(
              "card-interactive card-surface flex min-h-[7rem] flex-col items-start justify-between gap-2.5 rounded-card border p-3.5 text-left",
              "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
              active
                ? "border-action bg-action-soft/85 ring-1 ring-action/25"
                : "border-line bg-surface hover:border-border-strong/50 hover:bg-sunken/40",
              disabled && "pointer-events-none opacity-50",
            )}
          >
            <div className="flex w-full items-center justify-between gap-2">
              <span className={cn("t-body-strong", active ? "text-action" : "text-ink")}>
                {meta.label}
              </span>
              <span className="flex items-center gap-0.5" aria-hidden>
                {ENERGY_ORDER.map((bar, barIdx) => (
                  <span
                    key={bar}
                    className={cn(
                      "h-2 w-1 rounded-pill transition-colors",
                      barIdx <= idx
                        ? active
                          ? "bg-action"
                          : "bg-ink-3/60"
                        : "bg-border",
                    )}
                  />
                ))}
              </span>
            </div>
            <span>
              <span className="num t-caption block text-ink-2">约 {meta.capacityMin} 分钟</span>
              <span className="t-micro block text-ink-3">{meta.maxFocus} 件以内</span>
            </span>
          </button>
        );
      })}
    </div>
  );
}

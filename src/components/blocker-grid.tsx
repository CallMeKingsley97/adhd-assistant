import { BatteryLow, Compass, Eye, Mountain } from "lucide-react";
import type { LucideIcon } from "lucide-react";

import { BLOCKER_META, BLOCKER_ORDER } from "../lib/domain";
import type { BlockerOption, BlockerType } from "../lib/ipc";
import { playTactileClick } from "../lib/sensory";
import { cn } from "./ui/cn";
import { Kbd } from "./ui/kbd";

const ICONS: Record<BlockerType, LucideIcon> = {
  too_big: Mountain,
  too_vague: Compass,
  too_afraid: Eye,
  no_energy: BatteryLow,
};

export interface BlockerGridProps {
  options?: BlockerOption[];
  onSelect: (blocker: BlockerType) => void;
  disabled?: boolean;
  className?: string;
}

/** 固定 2×2、恰好四项；统一黑白编号诊断矩阵，悬停亮起单一信号边。 */
export function BlockerGrid({ options, onSelect, disabled = false, className }: BlockerGridProps) {
  const byBlocker = new Map((options ?? []).map((option) => [option.blocker, option]));

  return (
    <div className={cn("grid grid-cols-1 gap-2.5 sm:grid-cols-2", className)}>
      {BLOCKER_ORDER.map((blocker, index) => {
        const meta = BLOCKER_META[blocker];
        const option = byBlocker.get(blocker);
        const Icon = ICONS[blocker];
        return (
          <button
            key={blocker}
            type="button"
            disabled={disabled}
            onClick={() => {
              playTactileClick(500 + index * 55);
              onSelect(blocker);
            }}
            className={cn(
              "card-interactive group flex min-h-[7.25rem] flex-col justify-between gap-3 rounded-card border border-line-strong/80 bg-surface p-4 text-left transition-colors",
              "hover:border-action hover:bg-sunken/70 focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
              "disabled:pointer-events-none disabled:opacity-40",
            )}
          >
            <span className="flex w-full items-center justify-between gap-2">
              <span className="inline-flex items-center gap-2 font-mono text-[11px] font-semibold text-ink-3 group-hover:text-action">
                <span>0{index + 1}</span>
                <Icon size={15} aria-hidden />
              </span>
              <Kbd>{index + 1}</Kbd>
            </span>
            <span>
              <span className="t-body-strong block text-ink">{option?.label ?? meta.label}</span>
              <span className="t-caption mt-0.5 block text-ink-2">{option?.hint ?? meta.hint}</span>
            </span>
          </button>
        );
      })}
    </div>
  );
}

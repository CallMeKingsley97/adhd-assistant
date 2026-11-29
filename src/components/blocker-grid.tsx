import { BatteryLow, Compass, Eye, Mountain } from "lucide-react";
import type { LucideIcon } from "lucide-react";

import { BLOCKER_META, BLOCKER_ORDER } from "../lib/domain";
import type { BlockerOption, BlockerType } from "../lib/ipc";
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

/** 固定 2×2、恰好四项；不提供第五个入口。 */
export function BlockerGrid({ options, onSelect, disabled = false, className }: BlockerGridProps) {
  const byBlocker = new Map((options ?? []).map((option) => [option.blocker, option]));

  return (
    <div className={cn("grid grid-cols-2 gap-3", className)}>
      {BLOCKER_ORDER.map((blocker, index) => {
        const meta = BLOCKER_META[blocker];
        const option = byBlocker.get(blocker);
        const Icon = ICONS[blocker];
        return (
          <button
            key={blocker}
            type="button"
            disabled={disabled}
            onClick={() => onSelect(blocker)}
            className={cn(
              "group flex min-h-[7.5rem] min-w-[7.5rem] flex-col justify-between gap-3 rounded-card border border-line bg-surface p-4 text-left transition-colors",
              "hover:bg-sunken focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
              "disabled:pointer-events-none disabled:opacity-40",
            )}
          >
            <span className="flex w-full items-start justify-between gap-2">
              <Icon size={20} aria-hidden className="text-ink-2" />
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

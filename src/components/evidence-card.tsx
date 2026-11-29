import {
  CheckCircle2,
  HeartHandshake,
  Lightbulb,
  PauseCircle,
  TrendingUp,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";

import { EVIDENCE_META } from "../lib/domain";
import type { EvidenceEvent, EvidenceKind } from "../lib/ipc";
import { formatTimeOfDay } from "../lib/time";
import { cn } from "./ui/cn";

const ICONS: Record<EvidenceKind, LucideIcon> = {
  session_completed: CheckCircle2,
  partial_progress: TrendingUp,
  stopped_here: PauseCircle,
  captured_thought: Lightbulb,
  self_care_action: HeartHandshake,
};

export interface EvidenceCardProps {
  event: EvidenceEvent;
  taskTitle?: string | null;
  variant?: "card" | "row";
  className?: string;
}

/** 记录条目：永远陈述事实，不比较、不评分。 */
export function EvidenceCard({ event, taskTitle, variant = "card", className }: EvidenceCardProps) {
  const meta = EVIDENCE_META[event.kind];
  const Icon = ICONS[event.kind];
  const primary = event.note?.trim() || taskTitle?.trim() || meta.label;

  return (
    <div
      className={cn(
        "flex items-start gap-3",
        variant === "card"
          ? "rounded-card border border-line bg-surface p-3"
          : "border-b border-line py-2.5 last:border-b-0",
        className,
      )}
    >
      <Icon
        size={16}
        aria-hidden
        className={cn("mt-0.5 shrink-0", event.kind === "session_completed" ? "text-evidence" : "text-ink-2")}
      />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-3">
          <p className="t-caption min-w-0 truncate text-ink">{primary}</p>
          <span className="num shrink-0 t-micro text-ink-3">{formatTimeOfDay(event.at)}</span>
        </div>
        <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0 t-micro text-ink-3">
          <span>{meta.label}</span>
          {event.minutes ? <span className="num">{event.minutes} 分钟</span> : null}
          {taskTitle && event.note ? <span className="truncate">{taskTitle}</span> : null}
        </div>
      </div>
    </div>
  );
}

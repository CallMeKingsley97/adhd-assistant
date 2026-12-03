import {
  CheckCircle2,
  HeartHandshake,
  Lightbulb,
  PauseCircle,
  TrendingUp,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";

import { EVIDENCE_META } from "../lib/domain";
import type { EvidenceEvent, EvidenceKind, TaskStatus } from "../lib/ipc";
import { formatTimeOfDay } from "../lib/time";
import { cn } from "./ui/cn";

const ICONS: Record<EvidenceKind, LucideIcon> = {
  session_completed: CheckCircle2,
  partial_progress: TrendingUp,
  stopped_here: PauseCircle,
  captured_thought: Lightbulb,
  self_care_action: HeartHandshake,
};

const OUTCOME_LABELS: Partial<Record<EvidenceKind, string>> = {
  session_completed: "本次选择：都完成",
  partial_progress: "本次选择：有进展但没做完",
  stopped_here: "本次选择：只是停在这里",
};

export interface EvidenceCardProps {
  event: EvidenceEvent;
  taskTitle?: string | null;
  taskStatus?: TaskStatus | null;
  variant?: "card" | "row";
  className?: string;
}

/** 记录条目：永远陈述事实，不比较、不评分。 */
export function EvidenceCard({ event, taskTitle, taskStatus, variant = "card", className }: EvidenceCardProps) {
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
          {OUTCOME_LABELS[event.kind] ? <span>{OUTCOME_LABELS[event.kind]}</span> : null}
          {event.minutes ? <span className="num">{event.minutes} 分钟</span> : null}
          {taskTitle ? <span className="truncate">事情：{taskTitle}</span> : null}
          {taskTitle && taskStatus ? (
            <span>事情状态：{taskStatus === "done" ? "已完成" : "还可以继续"}</span>
          ) : null}
          {event.kind === "session_completed" || event.kind === "partial_progress" || event.kind === "stopped_here" ? (
            <span>本次是否完整完成：{event.kind === "session_completed" ? "是" : "否"}</span>
          ) : null}
        </div>
        {event.note && taskTitle ? (
          <p className="mt-1 truncate t-micro text-ink-2">记录：{event.note}</p>
        ) : null}
      </div>
    </div>
  );
}

import { ArrowDown, ArrowUp, Check, Clock3, Plus, Trash2 } from "lucide-react";

import { EST_MIN_TIERS } from "../lib/domain";
import type { Step } from "../lib/ipc";
import { cn } from "./ui/cn";
import { IconButton } from "./ui/icon-button";
import { Select } from "./ui/input";

export interface StepListProps {
  steps: Step[];
  onChange: (steps: Step[]) => void;
  disabled?: boolean;
  className?: string;
}

let localSeq = 0;

function localId(): string {
  localSeq += 1;
  return `draft-${Date.now()}-${localSeq}`;
}

/** 可编辑步骤：文本、预计时间、上移、下移、删除、添加。 */
export function StepList({ steps, onChange, disabled = false, className }: StepListProps) {
  function update(index: number, patch: Partial<Step>): void {
    onChange(steps.map((step, current) => (current === index ? { ...step, ...patch } : step)));
  }

  function move(index: number, direction: -1 | 1): void {
    const target = index + direction;
    if (target < 0 || target >= steps.length) return;
    const next = [...steps];
    const current = next[index];
    const swap = next[target];
    if (!current || !swap) return;
    next[index] = swap;
    next[target] = current;
    onChange(next.map((step, seq) => ({ ...step, seq })));
  }

  function remove(index: number): void {
    if (steps.length <= 1) return;
    onChange(
      steps
        .filter((_, current) => current !== index)
        .map((step, seq) => ({ ...step, seq })),
    );
  }

  function add(): void {
    onChange([
      ...steps,
      {
        id: localId(),
        taskId: steps[0]?.taskId ?? "",
        seq: steps.length,
        action: "",
        doneWhen: "",
        estMin: 10,
        kind: "physical",
        hint: null,
        completedAt: null,
      },
    ]);
  }

  return (
    <div className={cn("space-y-2.5", className)}>
      <ol className="space-y-2.5">
        {steps.map((step, index) => {
          const tiers = EST_MIN_TIERS.includes(step.estMin as (typeof EST_MIN_TIERS)[number])
            ? EST_MIN_TIERS
            : ([...EST_MIN_TIERS, step.estMin].sort((a, b) => a - b) as readonly number[]);
          return (
            <li
              key={step.id || `step-${index}`}
              className="card-surface group rounded-card border border-line/85 bg-surface/85 p-3 transition-[border-color,box-shadow] focus-within:border-action/40"
            >
              <div className="flex items-center gap-2">
                <span className="num flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-action-soft t-micro font-semibold text-action">
                  {index + 1}
                </span>
                <input
                  type="text"
                  className={cn(
                    "h-9 min-w-0 flex-1 rounded-control bg-transparent px-2.5 t-body-strong text-ink placeholder:font-normal placeholder:text-ink-3",
                    "transition-colors hover:bg-sunken/55 focus:bg-sunken/75",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)]",
                    "disabled:opacity-50",
                  )}
                  value={step.action}
                  disabled={disabled}
                  aria-label={`第 ${index + 1} 步做什么`}
                  placeholder="这一步做什么"
                  onChange={(event) => update(index, { action: event.target.value })}
                />
                <div className="flex shrink-0 items-center gap-0.5 opacity-80 transition-opacity group-hover:opacity-100">
                  <IconButton
                    label="上移这一步"
                    disabled={disabled || index === 0}
                    onClick={() => move(index, -1)}
                    className="h-8 w-8 text-ink-3 hover:text-ink"
                  >
                    <ArrowUp size={15} aria-hidden />
                  </IconButton>
                  <IconButton
                    label="下移这一步"
                    disabled={disabled || index === steps.length - 1}
                    onClick={() => move(index, 1)}
                    className="h-8 w-8 text-ink-3 hover:text-ink"
                  >
                    <ArrowDown size={15} aria-hidden />
                  </IconButton>
                  <IconButton
                    label="删除这一步"
                    disabled={disabled || steps.length <= 1}
                    onClick={() => remove(index)}
                    className="h-8 w-8 text-ink-3 hover:text-action"
                  >
                    <Trash2 size={15} aria-hidden />
                  </IconButton>
                </div>
              </div>
              <div className="mt-2 flex items-center gap-2 border-t border-line/50 pt-2 pl-8">
                <Check size={13} aria-hidden className="shrink-0 text-ink-3" />
                <input
                  type="text"
                  className={cn(
                    "h-8 min-w-0 flex-1 rounded-control bg-transparent px-2 t-caption text-ink-2 placeholder:text-ink-3",
                    "transition-colors hover:bg-sunken/55 focus:bg-sunken/75 focus:text-ink",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)]",
                    "disabled:opacity-50",
                  )}
                  value={step.doneWhen ?? ""}
                  disabled={disabled}
                  aria-label={`第 ${index + 1} 步完成标志`}
                  placeholder="做到这里就够了（可选）"
                  onChange={(event) => update(index, { doneWhen: event.target.value })}
                />
                <div className="flex shrink-0 items-center gap-1.5">
                  <Clock3 size={13} aria-hidden className="text-ink-3" />
                  <Select
                    className="w-24"
                    value={String(step.estMin)}
                    disabled={disabled}
                    aria-label={`第 ${index + 1} 步预计分钟`}
                    onChange={(event) => update(index, { estMin: Number(event.target.value) })}
                  >
                    {tiers.map((tier) => (
                      <option key={tier} value={tier}>
                        {tier} 分钟
                      </option>
                    ))}
                  </Select>
                </div>
              </div>
            </li>
          );
        })}
      </ol>
      <button
        type="button"
        disabled={disabled}
        onClick={add}
        className={cn(
          "pressable flex h-10 w-full items-center justify-center gap-1.5 rounded-card border border-dashed border-line-strong/60 bg-surface/35 t-caption font-medium text-ink-2 transition-colors",
          "hover:border-action/45 hover:bg-action-soft/45 hover:text-ink",
          "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
          "disabled:pointer-events-none disabled:opacity-40",
        )}
      >
        <Plus size={15} aria-hidden />
        加一步
      </button>
    </div>
  );
}

import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";

import { EST_MIN_TIERS } from "../lib/domain";
import type { Step } from "../lib/ipc";
import { cn } from "./ui/cn";
import { IconButton } from "./ui/icon-button";
import { Select, TextInput } from "./ui/input";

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
    <div className={cn("space-y-2", className)}>
      <ol className="space-y-2">
        {steps.map((step, index) => {
          const tiers = EST_MIN_TIERS.includes(step.estMin as (typeof EST_MIN_TIERS)[number])
            ? EST_MIN_TIERS
            : ([...EST_MIN_TIERS, step.estMin].sort((a, b) => a - b) as readonly number[]);
          return (
            <li
              key={step.id || `step-${index}`}
              className="rounded-control border border-line bg-surface p-2.5"
            >
              <div className="flex items-center gap-2">
                <span className="num flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-sunken t-micro text-ink-2">
                  {index + 1}
                </span>
                <TextInput
                  className="h-9"
                  value={step.action}
                  disabled={disabled}
                  aria-label={`第 ${index + 1} 步做什么`}
                  placeholder="这一步做什么"
                  onChange={(event) => update(index, { action: event.target.value })}
                />
                <IconButton
                  label="上移这一步"
                  disabled={disabled || index === 0}
                  onClick={() => move(index, -1)}
                >
                  <ArrowUp size={16} aria-hidden />
                </IconButton>
                <IconButton
                  label="下移这一步"
                  disabled={disabled || index === steps.length - 1}
                  onClick={() => move(index, 1)}
                >
                  <ArrowDown size={16} aria-hidden />
                </IconButton>
                <IconButton
                  label="删除这一步"
                  disabled={disabled || steps.length <= 1}
                  onClick={() => remove(index)}
                >
                  <Trash2 size={16} aria-hidden />
                </IconButton>
              </div>
              <div className="mt-1.5 flex items-center gap-2 pl-8">
                <TextInput
                  className="h-9 flex-1 t-caption"
                  value={step.doneWhen ?? ""}
                  disabled={disabled}
                  aria-label={`第 ${index + 1} 步完成标志`}
                  placeholder="做到这里就够了（可选）"
                  onChange={(event) => update(index, { doneWhen: event.target.value })}
                />
                <Select
                  className="w-28"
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
            </li>
          );
        })}
      </ol>
      <button
        type="button"
        disabled={disabled}
        onClick={add}
        className={cn(
          "flex h-9 w-full items-center justify-center gap-2 rounded-control border border-dashed border-line-strong t-caption text-ink-2",
          "hover:bg-sunken focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
          "disabled:pointer-events-none disabled:opacity-40",
        )}
      >
        <Plus size={15} aria-hidden />
        加一步
      </button>
    </div>
  );
}

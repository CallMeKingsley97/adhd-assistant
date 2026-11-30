import { Check, Play } from "lucide-react";
import { useMemo, useState } from "react";

import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { EmptyState } from "../../components/ui/empty-state";
import { Select } from "../../components/ui/input";
import { cn } from "../../components/ui/cn";
import {
  BUCKET_META,
  BUCKET_ORDER,
  ENERGY_META,
  EST_MIN_TIERS,
  LOW_ENERGY_ENOUGH_COPY,
  energyMeta,
} from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { Bucket, EnergyLevel, PlanItemInput, PlanSuggestion, Task } from "../../lib/ipc";
import { localDateString } from "../../lib/time";
import { usePlanStore } from "../../store/plan.store";
import { useSessionStore } from "../../store/session.store";
import { useSettingsStore } from "../../store/settings.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";
import { EnergyPicker } from "./energy-picker";

type Stage = "auto" | "energy" | "pick";

interface PickedItem {
  bucket: Bucket;
  plannedMin: number;
}

function defaultMinutes(task: Task): number {
  const candidate = task.estMin ?? task.steps?.[0]?.estMin ?? 10;
  return EST_MIN_TIERS.includes(candidate as (typeof EST_MIN_TIERS)[number]) ? candidate : 10;
}

export interface PlanViewProps {
  onStarted?: () => void;
}

/** 计划：能量 → 5–7 个候选 → 开始第一件；超出容量 20% 才要求确认。 */
export function PlanView({ onStarted }: PlanViewProps) {
  const plan = usePlanStore((state) => state.plan);
  const planLoading = usePlanStore((state) => state.loading);
  const setEnergy = usePlanStore((state) => state.setEnergy);
  const setItems = usePlanStore((state) => state.setItems);
  const replan = usePlanStore((state) => state.replan);
  const tasks = useTasksStore((state) => state.tasks);
  const startSession = useSessionStore((state) => state.start);
  const ageGate = useSettingsStore((state) => state.settings?.ageGate ?? "adult");

  const today = localDateString();
  const [stage, setStage] = useState<Stage>("auto");
  const [selectedEnergy, setSelectedEnergy] = useState<EnergyLevel | null>(null);
  const [picked, setPicked] = useState<Record<string, PickedItem>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pendingSave, setPendingSave] = useState<PlanItemInput[] | null>(null);
  const [pendingEnergy, setPendingEnergy] = useState<EnergyLevel | null>(null);
  const [suggestion, setSuggestion] = useState<PlanSuggestion | null>(null);

  const candidates = useMemo(
    () =>
      tasks
        .filter((task) => task.status === "ready" || task.status === "scheduled")
        .slice(0, 7),
    [tasks],
  );

  const resolvedStage =
    stage !== "auto" ? stage : plan ? (plan.items.length > 0 ? "overview" : "pick") : "energy";
  const capacity =
    plan?.capacityMin ??
    (selectedEnergy ? ENERGY_META[selectedEnergy].capacityMin : ENERGY_META.e3.capacityMin);
  const selected = candidates.filter((task) => Boolean(picked[task.id]));
  const total = selected.reduce((sum, task) => sum + (picked[task.id]?.plannedMin ?? 0), 0);
  const energyChoice = selectedEnergy ?? plan?.energy ?? null;

  if (ageGate === "blocked_minor") {
    return (
      <Card className="mx-auto w-full max-w-[42rem] p-6">
        <h1 className="t-h2 text-ink">这一部分先不开放</h1>
        <p className="t-body mt-2 text-ink-2">
          你仍然可以记下事情、把步骤拆小。需要的时候，也可以找人一起看。
        </p>
      </Card>
    );
  }

  if (planLoading && !plan) {
    return <p className="t-body py-10 text-center text-ink-2">正在看今天的计划…</p>;
  }

  function toggle(task: Task): void {
    setPicked((current) => {
      if (current[task.id]) {
        const next = { ...current };
        delete next[task.id];
        return next;
      }
      const isFirst = Object.keys(current).length === 0;
      return {
        ...current,
        [task.id]: { bucket: isFirst ? "must" : "want", plannedMin: defaultMinutes(task) },
      };
    });
  }

  function updatePicked(taskId: string, patch: Partial<PickedItem>): void {
    setPicked((current) => {
      const existing = current[taskId];
      if (!existing) return current;
      return { ...current, [taskId]: { ...existing, ...patch } };
    });
  }

  function enterEnergy(): void {
    setSelectedEnergy(plan?.energy ?? null);
    setStage("energy");
    setError(null);
  }

  function enterPick(): void {
    if (plan && plan.items.length > 0) {
      const next: Record<string, PickedItem> = {};
      for (const item of plan.items) {
        next[item.taskId] = { bucket: item.bucket, plannedMin: item.plannedMin };
      }
      setPicked(next);
    }
    setStage("pick");
    setError(null);
  }

  async function commitEnergy(level: EnergyLevel): Promise<void> {
    setBusy(true);
    setError(null);
    try {
      if (plan && plan.items.length > 0) {
        try {
          const result = await replan(today, level);
          if (result.overCapacity) {
            setSuggestion(result);
            setPendingEnergy(level);
            return;
          }
        } catch (caught) {
          setError(errorMessage(caught));
          return;
        }
      }
      await setEnergy(today, level);
      setStage("auto");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function confirmEnergy(): Promise<void> {
    if (!pendingEnergy) return;
    setBusy(true);
    try {
      await setEnergy(today, pendingEnergy);
      setPendingEnergy(null);
      setSuggestion(null);
      setStage("auto");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function startFirst(taskId: string, plannedMin: number): Promise<void> {
    const task = tasks.find((item) => item.id === taskId);
    const steps = task?.steps ?? [];
    const step = steps.find((candidate) => !candidate.completedAt) ?? steps[0];
    const stepIndex = step ? Math.max(0, steps.indexOf(step)) : 0;
    try {
      await startSession(taskId, stepIndex, Math.max(1, plannedMin));
      onStarted?.();
      useUiStore.getState().showToast("开始第一件。");
    } catch (caught) {
      setError(errorMessage(caught));
    }
  }

  async function commitItems(items: PlanItemInput[]): Promise<void> {
    setBusy(true);
    setError(null);
    try {
      await setItems(today, items);
      setStage("auto");
      setPicked({});
      const first = items[0];
      if (first) await startFirst(first.taskId, first.plannedMin);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  function buildItems(): PlanItemInput[] {
    return selected.map((task) => ({
      taskId: task.id,
      bucket: picked[task.id]?.bucket ?? "want",
      plannedMin: picked[task.id]?.plannedMin ?? defaultMinutes(task),
    }));
  }

  async function saveAndStart(): Promise<void> {
    const items = buildItems();
    if (items.length === 0) return;
    if (total > capacity * 1.2) {
      setPendingSave(items);
      return;
    }
    await commitItems(items);
  }

  const errorLine = error ? (
    <p role="alert" className="t-caption text-ink">
      {error}
    </p>
  ) : null;

  return (
    <div className="workspace-page mx-auto flex w-full max-w-[60rem] flex-col gap-5">
      {resolvedStage === "energy" ? (
        <Card className="overflow-hidden p-0">
          <div className="bg-action-soft px-5 py-5 sm:px-7">
            <p className="eyebrow text-action">DAILY RHYTHM · 01</p>
            <h1 className="editorial-title mt-1 text-ink">今天有多少力气？</h1>
            <p className="t-body mt-2 text-ink-2">按能拿出的时间安排，不按应该做多少。</p>
          </div>
          <div className="mt-4">
            <EnergyPicker className="px-5 sm:px-7" value={energyChoice} onChange={setSelectedEnergy} disabled={busy} />
          </div>
          <div className="mt-5 flex items-center justify-between border-t border-line px-5 py-4 sm:px-7">
            {plan && plan.items.length > 0 ? (
              <Button variant="ghost" onClick={() => setStage("auto")} disabled={busy}>
                先不改
              </Button>
            ) : (
              <span />
            )}
            <Button
              variant="primary"
              disabled={!energyChoice || busy}
              onClick={() => {
                if (energyChoice) void commitEnergy(energyChoice);
              }}
            >
              开始安排
            </Button>
          </div>
          {errorLine}
        </Card>
      ) : null}

      {resolvedStage === "pick" ? (
        <Card className="overflow-hidden p-0">
          <div className="bg-action-soft px-5 py-5 sm:px-7">
            <p className="eyebrow text-action">DAILY RHYTHM · 02</p>
            <h1 className="editorial-title mt-1 text-ink">今天想安排哪几件？</h1>
            <p className="t-body mt-2 text-ink-2">
              只列出最近的几件；选不下的时候，留一件也可以。
            </p>
          </div>

          {candidates.length === 0 ? (
            <EmptyState text="现在没有可以安排的任务。" className="py-6" />
          ) : (
            <ul className="mt-3 divide-y divide-line">
              {candidates.map((task) => {
                const item = picked[task.id];
                const active = Boolean(item);
                return (
                  <li key={task.id} className="flex flex-wrap items-center gap-x-3 gap-y-2 py-3">
                    <button
                      type="button"
                      aria-pressed={active}
                      aria-label={`安排「${task.title}」`}
                      disabled={busy}
                      onClick={() => toggle(task)}
                      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-control focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]"
                    >
                      <span
                        className={cn(
                          "flex h-5 w-5 items-center justify-center rounded border",
                          active
                            ? "border-ink bg-ink text-[var(--bg-canvas)]"
                            : "border-line-strong bg-surface",
                        )}
                      >
                        {active ? <Check size={13} aria-hidden /> : null}
                      </span>
                    </button>
                    <div className="min-w-0 flex-1">
                      <p className="t-body-strong truncate text-ink">{task.title}</p>
                      <p className="num t-micro text-ink-3">约 {defaultMinutes(task)} 分钟</p>
                    </div>
                    {item ? (
                      <Select
                        className="w-24"
                        aria-label={`「${task.title}」预计分钟`}
                        value={String(item.plannedMin)}
                        disabled={busy}
                        onChange={(event) =>
                          updatePicked(task.id, { plannedMin: Number(event.target.value) })
                        }
                      >
                        {EST_MIN_TIERS.map((tier) => (
                          <option key={tier} value={tier}>
                            {tier} 分钟
                          </option>
                        ))}
                      </Select>
                    ) : null}
                    {item ? (
                      <div className="flex w-full gap-1 pl-12">
                        {BUCKET_ORDER.map((bucket) => (
                          <button
                            key={bucket}
                            type="button"
                            aria-pressed={item.bucket === bucket}
                            disabled={busy}
                            onClick={() => updatePicked(task.id, { bucket })}
                            title={BUCKET_META[bucket].hint}
                            className={cn(
                              "h-9 rounded-chip border px-2.5 t-micro transition-colors",
                              item.bucket === bucket
                                ? "border-ink bg-sunken text-ink"
                                : "border-line bg-surface text-ink-2 hover:bg-sunken",
                            )}
                          >
                            {BUCKET_META[bucket].label}
                          </button>
                        ))}
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          )}

          <div className="mt-4 flex items-center justify-between border-t border-line px-5 pt-3 sm:px-7">
            <p className="num t-caption text-ink-2">
              已选 {selected.length} 件 · 约 {total} 分钟
            </p>
            <p className="num t-caption text-ink-3">今天容量约 {capacity} 分钟</p>
          </div>
          {total > capacity ? (
            <p className="t-micro mt-1 text-ink-3">超出容量时，可以把最小的那件留到明天。</p>
          ) : null}
          {errorLine}

          <div className="mt-4 flex items-center justify-between border-t border-line px-5 py-4 sm:px-7">
            <Button
              variant="ghost"
              disabled={busy}
              onClick={() => {
                if (plan && plan.items.length > 0) setStage("auto");
                else enterEnergy();
              }}
            >
              上一步
            </Button>
            <Button
              variant="primary"
              disabled={busy || selected.length === 0}
              onClick={() => void saveAndStart()}
            >
              <Play size={15} aria-hidden />
              开始第一件
            </Button>
          </div>
        </Card>
      ) : null}

      {resolvedStage === "overview" && plan ? (
        <Card className="overflow-hidden p-0">
          <div className="flex flex-wrap items-start justify-between gap-3 bg-action-soft px-5 py-5 sm:px-7">
            <div>
              <p className="eyebrow text-action">DAILY RHYTHM · OVERVIEW</p>
              <h1 className="editorial-title mt-1 text-ink">今天的安排</h1>
              <p className="num t-caption mt-1 text-ink-2">
                {energyMeta(plan.energy).label} · 容量约 {plan.capacityMin} 分钟
              </p>
            </div>
            <Button variant="ghost" size="sm" onClick={enterEnergy} disabled={busy}>
              改能量
            </Button>
          </div>

          {plan.energy === "e1" || plan.energy === "e2" ? (
            <p className="t-caption mt-2 text-ink-2">{LOW_ENERGY_ENOUGH_COPY}</p>
          ) : null}

          <ul className="mt-3 divide-y divide-line px-5 sm:px-7">
            {plan.items.map((item) => {
              const task = tasks.find((candidate) => candidate.id === item.taskId);
              return (
                <li key={item.taskId} className="flex items-center gap-3 py-2.5">
                  <span className="shrink-0 rounded-chip border border-line px-2 py-0.5 t-micro text-ink-2">
                    {BUCKET_META[item.bucket].label}
                  </span>
                  <p
                    className={cn(
                      "min-w-0 flex-1 truncate t-body-strong",
                      item.done ? "text-ink-3" : "text-ink",
                    )}
                  >
                    {task?.title ?? "这件事"}
                  </p>
                  {item.done ? (
                    <span className="t-micro shrink-0 text-ink-3">已记录</span>
                  ) : (
                    <span className="num shrink-0 t-caption text-ink-3">{item.plannedMin} 分钟</span>
                  )}
                </li>
              );
            })}
          </ul>

          {errorLine}

          <div className="mt-4 flex items-center justify-between border-t border-line px-5 py-4 sm:px-7">
            <Button variant="ghost" onClick={enterPick} disabled={busy}>
              调整安排
            </Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => {
                const first = plan.items.find((item) => !item.done);
                if (first) void startFirst(first.taskId, first.plannedMin);
              }}
            >
              <Play size={15} aria-hidden />
              开始第一件
            </Button>
          </div>
        </Card>
      ) : null}

      <Dialog
        open={pendingSave !== null}
        onOpenChange={(open) => {
          if (!open) setPendingSave(null);
        }}
      >
        <DialogContent
          label="今天排得有点多"
          description="超过今天容量约 20%，仍然可以这样安排。"
        >
          <p className="num t-body text-ink">
            拟安排 {pendingSave?.reduce((sum, item) => sum + item.plannedMin, 0) ?? 0} 分钟，今天容量约{" "}
            {capacity} 分钟。
          </p>
          <div className="mt-4 flex items-center justify-end gap-2">
            <Button variant="secondary" onClick={() => setPendingSave(null)} disabled={busy}>
              回去调整
            </Button>
            <Button
              variant="primary"
              disabled={busy || !pendingSave}
              onClick={() => {
                if (pendingSave) void commitItems(pendingSave);
              }}
            >
              仍然这样
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      <Dialog
        open={pendingEnergy !== null}
        onOpenChange={(open) => {
          if (!open) setPendingEnergy(null);
        }}
      >
        <DialogContent
          label="能量和安排之间"
          description="按新的能量，现在的安排可能有点多。"
        >
          {suggestion ? (
            <ul className="space-y-1">
              {suggestion.suggestions.map((line) => (
                <li key={line} className="t-caption flex items-start gap-2 text-ink">
                  <span aria-hidden className="mt-2 h-1 w-1 shrink-0 rounded-full bg-ink-3" />
                  {line}
                </li>
              ))}
            </ul>
          ) : null}
          <div className="mt-4 flex items-center justify-end gap-2">
            <Button variant="secondary" onClick={() => setPendingEnergy(null)} disabled={busy}>
              先不改
            </Button>
            <Button variant="primary" disabled={busy} onClick={() => void confirmEnergy()}>
              仍然保存
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}

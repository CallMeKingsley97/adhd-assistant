import { useDataGuard } from "../../store/data.store";
import { CalendarDays, Check, Clock3, Play } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useMemo, useState } from "react";

import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { EmptyState } from "../../components/ui/empty-state";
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
import type { Bucket, DayPlan, EnergyLevel, PlanItemInput, PlanSuggestion, Task } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
import { syncCalendarDay, useCalendarStore } from "../../store/calendar.store";
import { usePlanStore } from "../../store/plan.store";
import { useSessionStore } from "../../store/session.store";
import { useSettingsStore } from "../../store/settings.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";
import { EnergyPicker } from "./energy-picker";
import { PlanChatPanel } from "./plan-chat-panel";

type Stage = "auto" | "energy" | "pick";

/** 与后端 MAX_PLAN_ITEMS 一致；历史超限条目仍完整保留。 */
const MAX_PLAN_ITEMS = 30;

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
  const targetDay = useCalendarStore((state) => state.today);
  const targetRevision = useCalendarStore((state) => state.revision);
  return <PlanDayView key={`${targetDay}:${targetRevision}`} targetDay={targetDay} targetRevision={targetRevision} onStarted={onStarted} />;
}

function PlanDayView({ targetDay, targetRevision, onStarted }: PlanViewProps & { targetDay: string; targetRevision: number }) {
  const isDataCurrent = useDataGuard();
  const isCurrent = useCallback(
    () => {
      const currentDay = syncCalendarDay();
      return isDataCurrent() && currentDay === targetDay && useCalendarStore.getState().revision === targetRevision;
    },
    [isDataCurrent, targetDay, targetRevision],
  );
  const plan = usePlanStore((state) => state.plan?.date === targetDay ? state.plan : null);
  const planLoading = usePlanStore((state) => state.loading);
  const setEnergy = usePlanStore((state) => state.setEnergy);
  const setItems = usePlanStore((state) => state.setItems);
  const replan = usePlanStore((state) => state.replan);
  const tasks = useTasksStore((state) => state.tasks);
  const ensureByIds = useTasksStore((state) => state.ensureByIds);
  const startSession = useSessionStore((state) => state.start);
  const ageGate = useSettingsStore((state) => state.settings?.ageGate ?? "adult");

  const [stage, setStage] = useState<Stage>("auto");
  const [selectedEnergy, setSelectedEnergy] = useState<EnergyLevel | null>(null);
  const [picked, setPicked] = useState<Record<string, PickedItem>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pendingSave, setPendingSave] = useState<PlanItemInput[] | null>(null);
  const [pendingEnergy, setPendingEnergy] = useState<EnergyLevel | null>(null);
  const [suggestion, setSuggestion] = useState<PlanSuggestion | null>(null);
  const [hydrationAttempt, setHydrationAttempt] = useState(0);
  const [hydrated, setHydrated] = useState<{
    plan: DayPlan | null;
    tasks: Task[];
    error: string | null;
  }>({ plan: null, tasks: [], error: null });

  useEffect(() => {
    let current = true;
    if (!isCurrent()) return;
    const missing = plan?.items.filter((item) => !tasks.some((task) => task.id === item.taskId)) ?? [];
    ensureByIds(missing.map((item) => item.taskId), "plan")
      .then((loaded) => {
        if (current && isCurrent()) setHydrated({ plan, tasks: loaded, error: null });
      })
      .catch((caught) => {
        if (current && isCurrent()) setHydrated({ plan, tasks: [], error: errorMessage(caught) });
      });
    return () => {
      current = false;
    };
  }, [plan, tasks, hydrationAttempt, ensureByIds, isCurrent]);

  const tasksById = useMemo(() => {
    const loaded = hydrated.plan === plan ? hydrated.tasks : [];
    return new Map([...loaded, ...tasks].map((task) => [task.id, task]));
  }, [hydrated, plan, tasks]);
  const incompletePlan = plan?.items.some((item) => !tasksById.has(item.taskId)) ?? false;
  const hydrationError = hydrated.plan === plan ? hydrated.error : null;
  const candidates = useMemo(() => {
    const existingIds = new Set(plan?.items.map((item) => item.taskId));
    const existing = (plan?.items ?? [])
      .map((item) => tasksById.get(item.taskId))
      .filter((task): task is Task => Boolean(task));
    const additions = tasks.filter(
      (task) => !existingIds.has(task.id) && (task.status === "ready" || task.status === "scheduled"),
    ).sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt) || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0));
    const selected = Object.keys(picked)
      .map((id) => tasksById.get(id))
      .filter((task): task is Task => Boolean(task));
    // 既有安排不受七个新增候选的上限影响，并保持原来的顺序。
    // 已选任务即使掉出新增窗口，也必须继续展示并随请求提交。
    return [...new Map([...existing, ...selected, ...additions.slice(0, 7)].map((task) => [task.id, task])).values()];
  }, [plan, tasks, tasksById, picked]);
  const incompleteSelection = Object.keys(picked).some((id) => !tasksById.has(id));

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
    const existing = plan?.items.find((item) => item.taskId === task.id);
    const limit = existing ? Math.max(MAX_PLAN_ITEMS, plan?.items.length ?? 0) : MAX_PLAN_ITEMS;
    if (!picked[task.id] && Object.keys(picked).length >= limit) {
      setError("今天最多安排 30 件，可以先移除一件再添加。");
      return;
    }
    setPicked((current) => {
      if (current[task.id]) {
        const next = { ...current };
        delete next[task.id];
        return next;
      }
      // 同一轮渲染的多个选择也不能越界，updater 内只计算选择状态。
      if (Object.keys(current).length >= limit) return current;
      const isFirst = Object.keys(current).length === 0;
      return {
        ...current,
        [task.id]: existing ?? {
          bucket: isFirst ? "must" : "want",
          plannedMin: defaultMinutes(task),
        },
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
    if (!isCurrent()) return;
    setBusy(true);
    setError(null);
    try {
      if (plan && plan.items.length > 0) {
        try {
          const result = await replan(targetDay, level);
          if (!isCurrent()) return;
          if (result.overCapacity) {
            setSuggestion(result);
            setPendingEnergy(level);
            return;
          }
        } catch (caught) {
          if (!isCurrent()) return;
          setError(errorMessage(caught));
          return;
        }
      }
      if (!isCurrent()) return;
      await setEnergy(targetDay, level);
      if (!isCurrent()) return;
      setStage("auto");
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  async function confirmEnergy(): Promise<void> {
    if (!isCurrent() || !pendingEnergy) return;
    setBusy(true);
    try {
      await setEnergy(targetDay, pendingEnergy);
      if (!isCurrent()) return;
      setPendingEnergy(null);
      setSuggestion(null);
      setStage("auto");
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  async function startFirst(taskId: string, plannedMin: number): Promise<void> {
    if (!isCurrent()) return;
    const task = tasksById.get(taskId);
    if (!task || (task.status !== "ready" && task.status !== "scheduled")) return;
    const steps = task.steps ?? [];
    const step = steps.find((candidate) => !candidate.completedAt) ?? steps[0];
    const stepIndex = step ? Math.max(0, steps.indexOf(step)) : 0;
    try {
      await startSession(taskId, stepIndex, Math.max(1, plannedMin));
      if (!isCurrent()) return;
      onStarted?.();
      useUiStore.getState().showToast("开始第一件。");
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    }
  }

  async function commitItems(items: PlanItemInput[]): Promise<void> {
    if (!isCurrent() || incompletePlan || incompleteSelection || busy) return;
    setBusy(true);
    setError(null);
    try {
      await setItems(targetDay, items);
      if (!isCurrent()) return;
      setPendingSave(null);
      setStage("auto");
      setPicked({});
      const first = items.find((item) => {
        const task = tasksById.get(item.taskId);
        return (
          !plan?.items.find((existing) => existing.taskId === item.taskId)?.done &&
          (task?.status === "ready" || task?.status === "scheduled")
        );
      });
      if (first) await startFirst(first.taskId, first.plannedMin);
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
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
    if (!isCurrent() || incompletePlan || busy) return;
    if (incompleteSelection) {
      setError("有已选任务无法读取，请重新读取任务后再保存。");
      return;
    }
    const items = buildItems();
    if (items.length === 0) return;
    if (
      items.length > MAX_PLAN_ITEMS &&
      ((plan?.items.length ?? 0) <= MAX_PLAN_ITEMS ||
        items.some((item) => !plan?.items.some((existing) => existing.taskId === item.taskId)))
    ) {
      setError("今天最多安排 30 件，可以先移除一件再添加。");
      return;
    }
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
          <div className="border-b border-line bg-sunken/70 px-5 py-4 sm:px-7">
            <p className="section-kicker eyebrow"><CalendarDays size={13} aria-hidden /> DAILY PLAN · 01</p>
            <h1 className="plan-page-title mt-1 text-ink">今天有多少力气？</h1>
            <p className="t-caption mt-1.5 text-ink-2">按能拿出的时间安排，不按应该做多少。</p>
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
          <div className="border-b border-line bg-sunken/70 px-5 py-4 sm:px-7">
            <p className="section-kicker eyebrow"><CalendarDays size={13} aria-hidden /> DAILY PLAN · 02</p>
            <h1 className="plan-page-title mt-1 text-ink">今天想安排哪几件？</h1>
            <p className="t-caption mt-1.5 text-ink-2">
              挑几件最想留给今天的事；选不下时，留一件也可以。
            </p>
          </div>

          <div className="px-5 pt-4 sm:px-7">
            {incompletePlan ? (
              <div role={hydrationError ? "alert" : "status"} className="t-caption text-ink-2">
                <p>
                  {hydrationError
                    ? `暂时无法读取全部既有安排，保存前需要重新读取：${hydrationError}`
                    : "正在读取既有安排，读取完成后可以保存。"}
                </p>
                {hydrationError ? (
                  <Button variant="ghost" size="sm" onClick={() => setHydrationAttempt((value) => value + 1)}>
                    重新读取
                  </Button>
                ) : null}
              </div>
            ) : (
              <PlanChatPanel
                targetDay={targetDay}
                targetRevision={targetRevision}
                candidates={candidates}
                picked={picked}
                energy={energyChoice}
                capacity={capacity}
              />
            )}
          </div>

          {candidates.length === 0 ? (
            <EmptyState text="现在没有可以安排的任务。" className="py-6" />
          ) : (
            <ul className="grid list-none gap-2.5 px-5 py-4 sm:px-7">
              {candidates.map((task) => {
                const item = picked[task.id];
                const active = Boolean(item);
                return (
                  <li
                    key={task.id}
                    className={cn(
                      "rounded-card border p-3.5 transition-colors",
                      active
                        ? "border-action/40 bg-action-soft/50"
                        : "border-line bg-surface hover:bg-bg-rail",
                      busy && "opacity-60",
                    )}
                  >
                    <div className="flex min-w-0 items-center gap-3">
                      <button
                        type="button"
                        aria-pressed={active}
                        aria-label={`${active ? "从今日计划移除" : "安排到今天"}：「${task.title}」`}
                        disabled={busy}
                        onClick={() => toggle(task)}
                        className="grid size-10 shrink-0 place-items-center rounded-control focus-visible:ring-2 focus-visible:ring-focus-ring focus-visible:ring-offset-2 focus-visible:ring-offset-canvas"
                      >
                        <span
                          className={cn(
                            "grid size-6 place-items-center rounded-[0.45rem] border transition-colors",
                            active
                              ? "border-action bg-action text-[var(--action-fg)]"
                              : "border-line-strong bg-surface text-transparent",
                          )}
                        >
                          <Check size={14} aria-hidden />
                        </span>
                      </button>
                      <div className="min-w-0 flex-1">
                        <p className="truncate t-body-strong text-ink">{task.title}</p>
                        <p className="mt-0.5 inline-flex items-center gap-1.5 t-micro text-ink-3">
                          <Clock3 size={12} aria-hidden />
                          大约 {item?.plannedMin ?? defaultMinutes(task)} 分钟
                        </p>
                      </div>
                      {!active ? (
                        <span className="shrink-0 rounded-pill border border-line px-2.5 py-1 t-micro text-ink-3">
                          可安排
                        </span>
                      ) : null}
                    </div>

                    <AnimatePresence initial={false}>
                      {item ? (
                        <motion.div
                          initial={{ opacity: 0, height: 0 }}
                          animate={{ opacity: 1, height: "auto" }}
                          exit={{ opacity: 0, height: 0 }}
                          transition={SPRING_UI}
                          className="mt-3 grid gap-3 overflow-hidden border-t border-action/15 pt-3"
                        >
                          <fieldset className="min-w-0">
                            <legend className="mb-1.5 t-micro text-ink-2">这件事对今天来说</legend>
                            <div className="flex flex-wrap gap-1.5">
                              {BUCKET_ORDER.map((bucket) => (
                                <button
                                  key={bucket}
                                  type="button"
                                  aria-pressed={item.bucket === bucket}
                                  disabled={busy}
                                  onClick={() => updatePicked(task.id, { bucket })}
                                  title={BUCKET_META[bucket].hint}
                                  className={cn(
                                    "pressable min-h-9 rounded-control border px-3 t-caption transition-colors focus-visible:ring-2 focus-visible:ring-focus-ring focus-visible:ring-offset-2 focus-visible:ring-offset-canvas",
                                    item.bucket === bucket
                                      ? "border-action bg-action text-[var(--action-fg)]"
                                      : "border-line bg-surface text-ink-2 hover:bg-bg-rail",
                                  )}
                                >
                                  {BUCKET_META[bucket].label}
                                </button>
                              ))}
                            </div>
                          </fieldset>
                          <fieldset className="min-w-0">
                            <legend className="mb-1.5 t-micro text-ink-2">预留时间</legend>
                            <div className="flex flex-wrap gap-1.5">
                              {[...new Set([...EST_MIN_TIERS, item.plannedMin])].sort((a, b) => a - b).map((tier) => (
                                <button
                                  key={tier}
                                  type="button"
                                  aria-pressed={item.plannedMin === tier}
                                  aria-label={`「${task.title}」预留 ${tier} 分钟`}
                                  disabled={busy}
                                  onClick={() => updatePicked(task.id, { plannedMin: tier })}
                                  className={cn(
                                    "pressable num min-h-9 rounded-control border px-3 t-caption transition-colors focus-visible:ring-2 focus-visible:ring-focus-ring focus-visible:ring-offset-2 focus-visible:ring-offset-canvas",
                                    item.plannedMin === tier
                                      ? "border-action bg-action text-[var(--action-fg)]"
                                      : "border-line bg-surface text-ink-2 hover:bg-bg-rail",
                                  )}
                                >
                                  {tier} 分钟
                                </button>
                              ))}
                            </div>
                          </fieldset>
                        </motion.div>
                      ) : null}
                    </AnimatePresence>
                  </li>
                );
              })}
            </ul>
          )}

          <div className="mx-5 flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-t border-line py-3 sm:mx-7">
            <p className="num t-caption text-ink-2">
              已选 {selected.length} 件 · 约 {total} 分钟
            </p>
            <p className="num t-caption text-ink-3">今天容量约 {capacity} 分钟</p>
          </div>
          {total > capacity ? (
            <p className="t-micro mt-1 text-ink-3">超出容量时，可以把最小的那件留到明天。</p>
          ) : null}
          {errorLine}

          <div className="mt-2 flex items-center justify-between border-t border-line px-5 py-4 sm:px-7">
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
              disabled={busy || incompletePlan || incompleteSelection || selected.length === 0}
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
          <div className="flex flex-wrap items-start justify-between gap-3 border-b border-line bg-sunken/70 px-5 py-5 sm:px-7">
            <div>
              <p className="section-kicker eyebrow"><CalendarDays size={13} aria-hidden /> DAILY PLAN</p>
              <h1 className="plan-page-title mt-1 text-ink">今天的安排</h1>
              <p className="num t-caption mt-1 font-mono text-ink-2">
                {energyMeta(plan.energy).label} · CAPACITY {plan.capacityMin} MIN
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
              const task = tasksById.get(item.taskId);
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
                const first = plan.items.find((item) => {
                  const task = tasksById.get(item.taskId);
                  return !item.done && (task?.status === "ready" || task?.status === "scheduled");
                });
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
              disabled={busy || incompletePlan || incompleteSelection || !pendingSave}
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

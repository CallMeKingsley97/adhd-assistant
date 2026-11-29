import { CircleHelp, ListTree, Play, RefreshCw } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import { AiBadge } from "../../components/ai-badge";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { EmptyState } from "../../components/ui/empty-state";
import { Kbd } from "../../components/ui/kbd";
import { errorMessage } from "../../lib/errors";
import type { Task } from "../../lib/ipc";
import { t } from "../../lib/i18n";
import { LOW_ENERGY_HINT_COPY } from "../../lib/domain";
import { openWindow } from "../../lib/windows";
import { usePlanStore } from "../../store/plan.store";
import { useSessionStore } from "../../store/session.store";
import { useTasksStore } from "../../store/tasks.store";
import { useUiStore } from "../../store/ui.store";

export interface NextStepViewProps {
  onOpenBreakdown: (task: Task) => void;
  onOpenBlocker: (task: Task) => void;
}

/** 下一件：一张大任务卡，一个主按钮，三个次要入口。 */
export function NextStepView({ onOpenBreakdown, onOpenBlocker }: NextStepViewProps) {
  const tasks = useTasksStore((state) => state.tasks);
  const loading = useTasksStore((state) => state.loading);
  const plan = usePlanStore((state) => state.plan);
  const start = useSessionStore((state) => state.start);
  const [index, setIndex] = useState(0);
  const [busy, setBusy] = useState(false);

  const candidates = useMemo(
    () => tasks.filter((task) => task.status === "ready" || task.status === "scheduled"),
    [tasks],
  );

  useEffect(() => {
    setIndex((current) => (candidates.length === 0 ? 0 : Math.min(current, candidates.length - 1)));
  }, [candidates.length]);

  const task = candidates.length > 0 ? candidates[index % candidates.length] : null;

  if (loading && !task) {
    return <p className="t-body py-10 text-center text-ink-2">{t("common.loading")}</p>;
  }

  if (!task) {
    return (
      <EmptyState
        text="现在没有要做的事。想记一条时，随时按快捷键。"
        action={
          <Button variant="secondary" onClick={() => void openWindow("capture")}>
            记一条
          </Button>
        }
      />
    );
  }

  const steps = task.steps ?? [];
  const nextStep = steps.find((step) => !step.completedAt) ?? steps[0] ?? null;
  const stepIndex = nextStep ? Math.max(0, steps.indexOf(nextStep)) : 0;
  const others = Math.max(0, candidates.length - 1);
  const lowEnergy = plan?.energy === "e1" || plan?.energy === "e2";

  async function begin(): Promise<void> {
    if (!task || busy) return;
    setBusy(true);
    try {
      await start(task.id, stepIndex, Math.max(1, nextStep?.estMin ?? task.estMin ?? 10));
    } catch (caught) {
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-[42rem] flex-col gap-3">
      <div className="flex items-baseline justify-between">
        <p className="t-caption text-ink-3">下一件</p>
        {lowEnergy ? <p className="t-micro text-ink-3">{LOW_ENERGY_HINT_COPY}</p> : null}
      </div>

      <Card className="p-7">
        <div className="flex items-start gap-2">
          <h1 className="t-h1 min-w-0 flex-1 text-ink">{task.title}</h1>
          {task.inference ? <AiBadge mode={task.inference} /> : null}
        </div>

        {nextStep ? (
          <div className="mt-5 rounded-control border border-line bg-sunken p-4">
            <p className="t-micro text-ink-3">下一步</p>
            <p className="t-h2 mt-1 text-ink">{nextStep.action}</p>
            {nextStep.doneWhen ? (
              <p className="t-caption mt-1.5 text-ink-2">做到这里就够了：{nextStep.doneWhen}</p>
            ) : null}
            <p className="num t-micro mt-2 text-ink-3">约 {nextStep.estMin} 分钟</p>
          </div>
        ) : (
          <p className="t-caption mt-4 text-ink-2">这一步还没有拆开。先直接坐下来两分钟也行。</p>
        )}

        <Button
          variant="primary"
          className="mt-5 h-12 w-full"
          disabled={busy}
          onClick={() => void begin()}
        >
          <Play size={16} aria-hidden />
          开始做
        </Button>

        <div className="mt-2 grid grid-cols-3 gap-2">
          <Button variant="ghost" className="h-10" onClick={() => onOpenBreakdown(task)}>
            <ListTree size={15} aria-hidden />
            拆小一点
          </Button>
          <Button variant="ghost" className="h-10" onClick={() => onOpenBlocker(task)}>
            <CircleHelp size={15} aria-hidden />
            我卡住了
          </Button>
          <Button
            variant="ghost"
            className="h-10"
            disabled={candidates.length <= 1}
            onClick={() => setIndex((current) => (current + 1) % candidates.length)}
          >
            <RefreshCw size={15} aria-hidden />
            换一件
          </Button>
        </div>
      </Card>

      <div className="flex items-center justify-center gap-2">
        <p className="t-caption text-ink-3">还有 {others} 件</p>
        <Kbd>Alt</Kbd>
        <Kbd>Space</Kbd>
        <span className="t-micro text-ink-3">随时记一条</span>
      </div>
    </div>
  );
}

import { useDataGuard } from "../../store/data.store";
import { useEffect, useState } from "react";

import { EvidenceCard } from "../../components/evidence-card";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { EMPTY_DAY_COPY } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { DayReview, EvidenceEvent } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { useTasksStore } from "../../store/tasks.store";
import {
  dateOffsetString,
  formatDayLabel,
  localDateString,
  parseLocalDate,
  weekdayLabel,
} from "../../lib/time";
import { DayReviewCard } from "./day-review";

/** 账本：最近 7 天，按时间倒序（今天在最上面），每天最多三行记录；不显示比率/连续天数。 */
export function LedgerView() {
  const isCurrent = useDataGuard();
  const tasks = useTasksStore((state) => state.tasks);
  const [events, setEvents] = useState<EvidenceEvent[]>([]);
  const [review, setReview] = useState<DayReview | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let alive = true;
    const today = localDateString();
    async function load(): Promise<void> {
      try {
        const [list, day] = await Promise.all([
          ipc.evidenceList({ from: dateOffsetString(-6), to: today }),
          ipc.reviewDay(today),
        ]);
        if (!alive || !isCurrent()) return;
        setEvents(list);
        setReview(day);
        setError(null);
      } catch (caught) {
        if (alive && isCurrent()) setError(errorMessage(caught));
      } finally {
        if (alive && isCurrent()) setLoading(false);
      }
    }
    void load();
    return () => {
      alive = false;
    };
  }, [reloadKey, isCurrent]);

  if (loading) {
    return <p className="t-body py-10 text-center text-ink-2">正在翻这几天的记录…</p>;
  }

  const today = localDateString();
  const taskTitleOf = (taskId?: string | null): string | null =>
    taskId ? tasks.find((task) => task.id === taskId)?.title ?? null : null;
  const taskStatusOf = (taskId?: string | null) =>
    taskId ? tasks.find((task) => task.id === taskId)?.status ?? null : null;
  // 倒序：今天 → 6 天前；每天的记录本身也由后端按 occurred_at DESC 返回。
  const days = Array.from({ length: 7 }, (_, index) => dateOffsetString(-index));

  return (
    <div className="workspace-page mx-auto flex w-full max-w-[58rem] flex-col gap-4">
      <div className="mb-2">
        <p className="eyebrow text-action">A GENTLE LOOK BACK</p>
        <h1 className="editorial-title mt-1 text-ink">留意已经发生的事。</h1>
        <p className="t-body mt-2 text-ink-2">只记录真实发生的，不比较多少。</p>
      </div>

      {error ? (
        <Card className="flex items-center justify-between gap-3 p-4">
          <p className="t-caption text-ink">{error}</p>
          <Button variant="secondary" size="sm" onClick={() => setReloadKey((key) => key + 1)}>
            重试
          </Button>
        </Card>
      ) : null}

      <div className="relative space-y-3.5 pl-5 before:absolute before:bottom-4 before:left-[7px] before:top-4 before:w-px before:bg-line">
        {days.map((day) => {
          const isToday = day === today;
          const dayEvents = events
            .filter((event) => localDateString(new Date(event.at)) === day)
            .slice(0, 3);
          return (
            <div key={day} className="relative">
              <span
                aria-hidden
                className={
                  isToday
                    ? "absolute -left-5 top-4 h-3.5 w-3.5 rounded-full border-2 border-action bg-surface shadow-[0_0_0_3px_var(--action-soft)]"
                    : dayEvents.length > 0
                      ? "absolute -left-[17px] top-4 h-2.5 w-2.5 rounded-full border border-border-strong bg-surface"
                      : "absolute -left-[16px] top-3.5 h-2 w-2 rounded-full bg-border-strong/60"
                }
              />
              <Card
                className={
                  isToday
                    ? "overflow-hidden border-action/25 p-0"
                    : dayEvents.length > 0
                      ? "overflow-hidden p-0"
                      : "overflow-hidden bg-surface/70 p-0 shadow-none"
                }
              >
                <div className="flex items-baseline justify-between">
                  <div
                    className={
                      isToday
                        ? "flex w-full items-baseline gap-2 border-b border-action/15 bg-action-soft/60 px-4 py-2.5"
                        : "flex w-full items-baseline gap-2 border-b border-line/80 bg-bg-rail/70 px-4 py-2"
                    }
                  >
                    <p className="t-body-strong text-ink">{formatDayLabel(day)}</p>
                    <span className="t-micro text-ink-3">{weekdayLabel(parseLocalDate(day))}</span>
                    {isToday ? (
                      <span className="rounded-pill bg-action/12 px-2 py-0.5 t-micro text-action">今天</span>
                    ) : null}
                    <span className="num ml-auto t-micro text-ink-3">{dayEvents.length} 条</span>
                  </div>
                </div>
                <div className="px-4 py-1">
                  {dayEvents.length > 0 ? (
                    dayEvents.map((event) => (
                      <EvidenceCard
                        key={event.id}
                        event={event}
                        taskTitle={taskTitleOf(event.taskId)}
                        taskStatus={taskStatusOf(event.taskId)}
                        variant="row"
                      />
                    ))
                  ) : (
                    <p className="t-caption py-2 text-ink-3">
                      {isToday ? EMPTY_DAY_COPY : "这天没有记录。"}
                    </p>
                  )}
                </div>
              </Card>
            </div>
          );
        })}
      </div>

      {review ? <DayReviewCard review={review} /> : null}
    </div>
  );
}

import { useDataGuard } from "../../store/data.store";
import { useEffect, useState } from "react";

import { EvidenceCard } from "../../components/evidence-card";
import { EvidenceStarChart } from "../../components/evidence-star-chart";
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

/** 星图与账本：顶部单色行动星图 + 下方最近 7 天倒序事实记录；不显示比率/连续天数。 */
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
  const days = Array.from({ length: 7 }, (_, index) => dateOffsetString(-index));

  return (
    <div className="workspace-page mx-auto flex w-full max-w-[60rem] flex-col gap-5">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="eyebrow text-action">EVIDENCE CONSTELLATION · 行动星图</p>
          <h1 className="editorial-title mt-1 text-ink">只记录真实发生过的光点。</h1>
          <p className="t-caption mt-2 text-ink-2">零完成率、零红叉、零中断焦虑。点击任意星点查看证据详情。</p>
        </div>
        <span className="num rounded-pill border border-line bg-surface px-3 py-1 font-mono text-[11px] text-ink-2">
          近 7 天共 {events.length} 条记录
        </span>
      </header>

      {error ? (
        <Card className="flex items-center justify-between gap-3 p-4">
          <p className="t-caption text-ink">{error}</p>
          <Button variant="secondary" size="sm" onClick={() => setReloadKey((key) => key + 1)}>
            重试
          </Button>
        </Card>
      ) : null}

      {/* 单色天文台星图 */}
      <EvidenceStarChart events={events} taskTitleOf={taskTitleOf} />

      {review ? <DayReviewCard review={review} /> : null}

      {/* 最近 7 天事实时间线 */}
      <div className="relative space-y-3 pl-5 before:absolute before:bottom-4 before:left-[7px] before:top-4 before:w-px before:bg-line">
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
                      ? "absolute -left-[17px] top-4 h-2.5 w-2.5 rounded-full border border-ink-2 bg-surface"
                      : "absolute -left-[16px] top-3.5 h-2 w-2 rounded-full bg-border-strong/60"
                }
              />
              <Card
                className={
                  isToday
                    ? "overflow-hidden border-action/35 p-0"
                    : dayEvents.length > 0
                      ? "overflow-hidden p-0"
                      : "overflow-hidden bg-surface/65 p-0 shadow-none"
                }
              >
                <div className="flex items-baseline justify-between">
                  <div
                    className={
                      isToday
                        ? "flex w-full items-baseline gap-2 border-b border-action/20 bg-action-soft px-4 py-2.5"
                        : "flex w-full items-baseline gap-2 border-b border-line bg-bg-rail/60 px-4 py-2"
                    }
                  >
                    <p className="t-body-strong text-ink">{formatDayLabel(day)}</p>
                    <span className="font-mono text-[11px] text-ink-3">
                      {weekdayLabel(parseLocalDate(day))}
                    </span>
                    {isToday ? (
                      <span className="rounded-pill border border-action/35 bg-action-soft px-2 py-0.5 font-mono text-[10px] font-semibold text-action">
                        TODAY
                      </span>
                    ) : null}
                    <span className="num ml-auto font-mono t-micro text-ink-3">
                      {dayEvents.length} 条
                    </span>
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
    </div>
  );
}

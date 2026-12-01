import { useState } from "react";

import { Button } from "../../components/ui/button";
import type { TimeTaskTotal } from "../../lib/ipc";
import { formatDurationSec } from "../../lib/time";

const COLLAPSE_LIMIT = 8;

export interface TaskRankingProps {
  totals: TimeTaskTotal[];
  title: string;
  /** 进行中任务额外叠加的专注秒数（tick 的实时增量）。 */
  liveDelta?: { taskId: string; sec: number } | null;
}

/**
 * 柔和排行：条宽以「本组最长任务」为满格，只显示标题与绝对时长。
 * 不出现序号、百分比与名次比较。
 */
export function TaskRanking({ totals, title, liveDelta = null }: TaskRankingProps) {
  const [expanded, setExpanded] = useState(false);

  const rows = totals.map((total) => ({
    ...total,
    actualSec:
      liveDelta && liveDelta.taskId === total.taskId
        ? total.actualSec + Math.max(0, liveDelta.sec)
        : total.actualSec,
  }));
  const maxSec = rows.reduce((max, row) => Math.max(max, row.actualSec), 0);
  const collapsed = !expanded && rows.length > COLLAPSE_LIMIT;
  const visible = collapsed ? rows.slice(0, COLLAPSE_LIMIT) : rows;

  return (
    <section aria-label={title} className="mt-4">
      <h2 className="t-body-strong text-ink">{title}</h2>
      <ul className="mt-3 space-y-3">
        {visible.map((row) => {
          const ratio = maxSec > 0 ? Math.max(0.04, row.actualSec / maxSec) : 0;
          return (
            <li key={row.taskId}>
              <div className="flex items-baseline justify-between gap-3">
                <span className="min-w-0 truncate t-caption text-ink">{row.taskTitle}</span>
                <span className="num shrink-0 t-micro text-ink-3">
                  {formatDurationSec(row.actualSec)}
                </span>
              </div>
              <div
                className="mt-1 h-2 overflow-hidden rounded-pill bg-time-soft"
                aria-hidden="true"
              >
                {/* 条宽以「本组最长任务」为满格；用 transform 而非 width，避免逐帧重排。 */}
                <div
                  className="h-full origin-left rounded-pill bg-time"
                  style={{ transform: `scaleX(${ratio})` }}
                />
              </div>
            </li>
          );
        })}
      </ul>
      {collapsed ? (
        <Button
          variant="ghost"
          size="sm"
          className="mt-3 px-0"
          aria-expanded={expanded}
          onClick={() => setExpanded(true)}
        >
          全部 {rows.length} 件
        </Button>
      ) : null}
    </section>
  );
}

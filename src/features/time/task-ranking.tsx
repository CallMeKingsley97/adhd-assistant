import { motion } from "motion/react";
import { useState } from "react";

import { Button } from "../../components/ui/button";
import type { TimeTaskTotal } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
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
    <section aria-label={title}>
      <div className="flex items-baseline justify-between gap-2">
        <h2 className="t-body-strong text-ink">{title}</h2>
        <span className="num t-micro text-ink-3">{rows.length} 件事</span>
      </div>
      <ul className="mt-3.5 space-y-1.5">
        {visible.map((row) => {
          const ratio = maxSec > 0 ? Math.max(0.04, row.actualSec / maxSec) : 0;
          const isLive = Boolean(liveDelta && liveDelta.taskId === row.taskId);
          return (
            <li
              key={row.taskId}
              className="-mx-2 rounded-md px-2 py-1.5 transition-colors hover:bg-sunken/50"
            >
              <div className="flex items-center justify-between gap-3">
                <span className="flex min-w-0 items-center gap-1.5 t-caption text-ink">
                  {isLive ? (
                    <span
                      aria-hidden
                      className="h-1.5 w-1.5 shrink-0 animate-pulse rounded-full bg-time"
                    />
                  ) : null}
                  <span className="truncate">{row.taskTitle}</span>
                </span>
                <span className="num shrink-0 rounded-pill bg-sunken/80 px-2 py-0.5 t-micro font-medium text-ink-2">
                  {formatDurationSec(row.actualSec)}
                </span>
              </div>
              <div
                className="mt-1.5 h-2.5 overflow-hidden rounded-pill bg-time-soft/80"
                aria-hidden="true"
              >
                {/* 条宽以「本组最长任务」为满格；用 transform 而非 width，避免逐帧重排。 */}
                <motion.div
                  className="h-full origin-left rounded-pill bg-time shadow-[inset_0_1px_0_rgb(255_255_255/0.28)]"
                  initial={false}
                  animate={{ scaleX: ratio }}
                  transition={SPRING_UI}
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
          className="mt-3 px-1"
          aria-expanded={expanded}
          onClick={() => setExpanded(true)}
        >
          展开全部 {rows.length} 件
        </Button>
      ) : null}
    </section>
  );
}

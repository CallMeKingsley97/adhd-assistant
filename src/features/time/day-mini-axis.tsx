import { useId } from "react";

import type { TimeDay } from "../../lib/ipc";
import { formatDayLabel, formatDurationSec } from "../../lib/time";

import { SessionPatternDefs, minutesIntoDay, textureKindOf } from "./time-axis";

const VIEW_W = 240;
const BAND_H = 18;

export interface DayMiniAxisProps {
  day: TimeDay;
}

/**
 * 7/30 天视图的一行：左侧日期，右侧横向 24h 条带。
 * 条带整体是一个 img（不可单独聚焦）；空日留白并写「这天留白」。
 */
export function DayMiniAxis({ day }: DayMiniAxisProps) {
  const rawId = useId();
  const uid = rawId.replace(/[^a-zA-Z0-9_-]/g, "");
  const stripeId = `mini-stripe-${uid}`;
  const dotId = `mini-dot-${uid}`;
  const isEmpty = day.sessions.length === 0;
  const label = isEmpty
    ? `${formatDayLabel(day.date)}，没有专注记录`
    : `${formatDayLabel(day.date)}，共 ${day.sessions.length} 段专注，总计 ${formatDurationSec(day.totalActualSec)}`;

  return (
    <div className="flex items-center gap-3 py-1.5">
      <span className="w-12 shrink-0 t-caption text-ink-2">{formatDayLabel(day.date)}</span>

      {isEmpty ? (
        <div className="flex h-[18px] min-w-0 flex-1 items-center rounded-chip border border-dashed border-line px-2">
          <span className="t-micro text-ink-3">这天留白</span>
        </div>
      ) : (
        <svg
          role="img"
          aria-label={label}
          viewBox={`0 0 ${VIEW_W} ${BAND_H}`}
          preserveAspectRatio="none"
          className="h-[18px] min-w-0 flex-1"
        >
          <SessionPatternDefs stripeId={stripeId} dotId={dotId} />
          <rect width={VIEW_W} height={BAND_H} rx="3" fill="var(--bg-sunken)" />
          {day.sessions.map((session) => {
            const startX = Math.min(
              VIEW_W,
              (minutesIntoDay(session.displayStartAt, day.date) / 1_440) * VIEW_W,
            );
            const endX = Math.min(
              VIEW_W,
              (minutesIntoDay(session.displayEndAt, day.date) / 1_440) * VIEW_W,
            );
            const width = Math.max(2, endX - startX);
            const kind = textureKindOf(session.taskId);
            const fill =
              kind === 0 ? "var(--time)" : kind === 1 ? `url(#${stripeId})` : `url(#${dotId})`;
            return (
              <rect
                key={session.id}
                x={Math.min(startX, VIEW_W - width)}
                y={2}
                width={width}
                height={BAND_H - 4}
                rx="2"
                fill={fill}
                stroke="var(--border)"
                strokeWidth="0.75"
              />
            );
          })}
        </svg>
      )}

      <span className="num w-20 shrink-0 text-right t-micro text-ink-3">
        {isEmpty ? "" : formatDurationSec(day.totalActualSec)}
      </span>
    </div>
  );
}

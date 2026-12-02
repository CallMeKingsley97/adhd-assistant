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
    <div className="group -mx-2 flex items-center gap-3 rounded-md px-2 py-2 transition-colors hover:bg-sunken/55">
      <div className="flex w-14 shrink-0 items-center gap-1.5">
        <span
          aria-hidden
          className={
            isEmpty
              ? "h-1.5 w-1.5 rounded-full bg-border-strong/50"
              : "h-1.5 w-1.5 rounded-full bg-time"
          }
        />
        <span className="t-caption font-medium text-ink-2 group-hover:text-ink">
          {formatDayLabel(day.date)}
        </span>
      </div>

      {isEmpty ? (
        <div className="flex h-[20px] min-w-0 flex-1 items-center rounded-chip border border-dashed border-line/85 bg-canvas/40 px-2.5">
          <span className="t-micro text-ink-3">这天留白</span>
        </div>
      ) : (
        <svg
          role="img"
          aria-label={label}
          viewBox={`0 0 ${VIEW_W} ${BAND_H}`}
          preserveAspectRatio="none"
          className="h-[20px] min-w-0 flex-1 overflow-visible"
        >
          <SessionPatternDefs stripeId={stripeId} dotId={dotId} />
          <rect width={VIEW_W} height={BAND_H} rx="4" fill="var(--bg-sunken)" />
          {[60, 120, 180].map((tickX) => (
            <line
              key={tickX}
              x1={tickX}
              x2={tickX}
              y1={1}
              y2={BAND_H - 1}
              stroke="var(--border)"
              strokeOpacity="0.65"
              strokeWidth="0.75"
              strokeDasharray="1.5 2"
            />
          ))}
          {day.sessions.map((session) => {
            const startX = Math.min(
              VIEW_W,
              (minutesIntoDay(session.displayStartAt, day.date) / 1_440) * VIEW_W,
            );
            const endX = Math.min(
              VIEW_W,
              (minutesIntoDay(session.displayEndAt, day.date) / 1_440) * VIEW_W,
            );
            const width = Math.max(2.5, endX - startX);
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
                rx="2.5"
                fill={fill}
                stroke="var(--bg-surface)"
                strokeOpacity="0.6"
                strokeWidth="0.75"
              />
            );
          })}
        </svg>
      )}

      <span className="num w-20 shrink-0 text-right t-micro font-medium text-ink-2">
        {isEmpty ? "—" : formatDurationSec(day.totalActualSec)}
      </span>
    </div>
  );
}

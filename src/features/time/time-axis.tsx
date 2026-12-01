import { useId, useState } from "react";

import type { TimeDay, TimeSession } from "../../lib/ipc";
import {
  formatClock,
  formatDurationSec,
  formatTimeOfDay,
  parseLocalDate,
  parseTs,
} from "../../lib/time";

const VIEW_W = 264;
const VIEW_H = 696;
const TOP = 12;
const HOUR_H = 28;
const TRACK_H = HOUR_H * 24;
const TRACK_X = 52;
const TRACK_W = 200;
const BLOCK_X = 56;
const BLOCK_W = 192;
const MIN_BLOCK_H = 6;
const HOUR_LABELS = [0, 6, 12, 18, 24];
const HOURS = Array.from({ length: 25 }, (_, hour) => hour);

/** 按 taskId 的稳定哈希选纹理：0 实底 / 1 细斜纹 / 2 点纹。 */
export function textureKindOf(taskId: string): 0 | 1 | 2 {
  let hash = 0;
  for (let index = 0; index < taskId.length; index += 1) {
    hash = (hash * 31 + taskId.charCodeAt(index)) >>> 0;
  }
  return (hash % 3) as 0 | 1 | 2;
}

/**
 * 时间块纹理定义。色弱模式下色相不可依赖，纹理充当第二重区分；
 * id 由调用方的 `useId` 派生，避免同页多实例互相覆盖。
 */
export function SessionPatternDefs({ stripeId, dotId }: { stripeId: string; dotId: string }) {
  return (
    <defs aria-hidden="true">
      <pattern
        id={stripeId}
        width="7"
        height="7"
        patternUnits="userSpaceOnUse"
        patternTransform="rotate(45)"
      >
        <rect width="7" height="7" fill="var(--time)" />
        {/* 纹理只改亮度不改色相，块内文字始终落在同一明度带上。 */}
        <line
          x1="0"
          y1="0"
          x2="0"
          y2="7"
          stroke="var(--time-soft)"
          strokeWidth="2"
          strokeOpacity="0.45"
        />
      </pattern>
      <pattern id={dotId} width="8" height="8" patternUnits="userSpaceOnUse">
        <rect width="8" height="8" fill="var(--time)" />
        <circle cx="4" cy="4" r="1.5" fill="var(--time-soft)" fillOpacity="0.5" />
      </pattern>
    </defs>
  );
}

/**
 * 把 ISO 时刻换算成「相对当天本地午夜」的分钟数，范围钳到 0..1440。
 * 直接取 `getHours()` 会把「结束于次日 00:00」错算成 0 点，块会塌到轴顶。
 */
export function minutesIntoDay(iso: string, dayDate: string): number {
  const dayStart = parseLocalDate(dayDate).getTime();
  const diffMs = parseTs(iso) - dayStart;
  return Math.min(1_440, Math.max(0, diffMs / 60_000));
}

function truncateTitle(title: string): string {
  return title.length > 8 ? `${title.slice(0, 8)}…` : title;
}

export interface TimeAxisProps {
  day: TimeDay;
  /** 进行中会话 id（快照里的 activeSessionId）。 */
  activeSessionId?: string | null;
  /** 进行中会话相对快照新增的专注秒数（tick 叠加）。 */
  liveDeltaSec?: number;
}

/**
 * 今日竖向 24h 轴：午夜到午夜的一条纸带。
 * 每个色块可 Tab 聚焦，悬停与聚焦共用同一选中态；详情在轴下常驻区。
 */
export function TimeAxis({ day, activeSessionId = null, liveDeltaSec = 0 }: TimeAxisProps) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const rawId = useId();
  const uid = rawId.replace(/[^a-zA-Z0-9_-]/g, "");
  const stripeId = `time-stripe-${uid}`;
  const dotId = `time-dot-${uid}`;
  const delta = Math.max(0, liveDeltaSec);

  function fillOf(session: TimeSession): string {
    const kind = textureKindOf(session.taskId);
    if (kind === 0) return "var(--time)";
    return kind === 1 ? `url(#${stripeId})` : `url(#${dotId})`;
  }

  function effectiveSecOf(session: TimeSession): number {
    return session.actualSec + (session.id === activeSessionId ? delta : 0);
  }

  function endIsoOf(session: TimeSession): string {
    const extra = session.id === activeSessionId ? delta : 0;
    if (extra <= 0) return session.displayEndAt;
    return new Date(parseTs(session.displayEndAt) + extra * 1000).toISOString();
  }

  const selected = day.sessions.find((session) => session.id === selectedId) ?? null;

  return (
    <div>
      <svg
        role="group"
        aria-label="今天的时间轴，按小时排列"
        viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
        className="block h-auto w-full"
      >
        <SessionPatternDefs stripeId={stripeId} dotId={dotId} />

        <g aria-hidden="true">
          <rect
            x={TRACK_X}
            y={TOP}
            width={TRACK_W}
            height={TRACK_H}
            rx="6"
            fill="var(--bg-sunken)"
          />
          {HOURS.map((hour) => {
            const y = TOP + hour * HOUR_H;
            return (
              <line
                key={`tick-${hour}`}
                x1={TRACK_X - 8}
                x2={TRACK_X - 2}
                y1={y}
                y2={y}
                stroke="var(--border)"
                strokeWidth="1"
              />
            );
          })}
          {HOUR_LABELS.map((hour) => (
            <text
              key={`label-${hour}`}
              x={TRACK_X - 14}
              y={TOP + hour * HOUR_H + 4}
              textAnchor="end"
              fontSize="10"
              fill="var(--ink-tertiary)"
              className="num"
            >
              {hour}
            </text>
          ))}
        </g>

        {day.sessions.map((session) => {
          const isActive = session.id === activeSessionId;
          const extraPx = ((isActive ? delta : 0) / 86_400) * TRACK_H;
          const startY =
            TOP + (minutesIntoDay(session.displayStartAt, day.date) / 1_440) * TRACK_H;
          const rawBottom =
            TOP + (minutesIntoDay(session.displayEndAt, day.date) / 1_440) * TRACK_H + extraPx;
          const bottom = Math.min(TOP + TRACK_H, rawBottom);
          const top = Math.min(startY, bottom);
          const height = Math.max(MIN_BLOCK_H, bottom - top);
          const showTitle = height >= 34;
          const showDuration = height >= 18;
          const showBoth = height >= 44;
          const durationSec = effectiveSecOf(session);
          const startLabel = formatTimeOfDay(session.displayStartAt);
          const endLabel = formatClock(new Date(parseTs(endIsoOf(session))));
          const label = `${session.taskTitle}，${startLabel}–${endLabel}，专注 ${formatDurationSec(durationSec)}`;
          const isSelected = session.id === selectedId;
          const isRunning = session.state !== "finished";

          return (
            <g
              key={session.id}
              tabIndex={0}
              role="img"
              aria-label={label}
              onFocus={() => setSelectedId(session.id)}
              onMouseEnter={() => setSelectedId(session.id)}
              onClick={() => setSelectedId(session.id)}
              className="cursor-pointer outline-none"
            >
              {isSelected ? (
                <rect
                  x={BLOCK_X - 3}
                  y={top - 3}
                  width={BLOCK_W + 6}
                  height={height + 6}
                  rx="4"
                  fill="none"
                  stroke="var(--focus-ring)"
                  strokeWidth="2"
                  aria-hidden="true"
                />
              ) : null}

              <g aria-hidden="true" className={isRunning ? "time-pulse" : undefined}>
                <rect
                  x={BLOCK_X}
                  y={top}
                  width={BLOCK_W}
                  height={height}
                  rx="3"
                  fill={fillOf(session)}
                  stroke="var(--border)"
                  strokeWidth="1"
                  strokeDasharray={isRunning ? "4 3" : undefined}
                />
                {showTitle ? (
                  <text
                    x={BLOCK_X + 8}
                    y={top + (showBoth ? 14 : height / 2 + 4)}
                    fontSize="11"
                    fill="var(--bg-surface)"
                  >
                    {truncateTitle(session.taskTitle)}
                  </text>
                ) : null}
                {showBoth ? (
                  <text
                    x={BLOCK_X + 8}
                    y={top + 27}
                    fontSize="10"
                    fill="var(--bg-surface)"
                    className="num"
                  >
                    {formatDurationSec(durationSec)}
                  </text>
                ) : showDuration ? (
                  <text
                    x={BLOCK_X + 8}
                    y={top + height / 2 + 3.5}
                    fontSize="10"
                    fill="var(--bg-surface)"
                    className="num"
                  >
                    {formatDurationSec(durationSec)}
                  </text>
                ) : null}
              </g>

              {session.clippedStart ? (
                <text
                  x={BLOCK_X + BLOCK_W - 4}
                  y={Math.max(TOP + 9, top - 3)}
                  textAnchor="end"
                  fontSize="9"
                  fill="var(--ink-tertiary)"
                  aria-hidden="true"
                >
                  延续
                </text>
              ) : null}

              {isRunning ? (
                <text
                  x={BLOCK_X + 8}
                  y={Math.min(TOP + TRACK_H - 2, bottom + 11)}
                  fontSize="9"
                  fill="var(--ink-secondary)"
                >
                  正在发生
                </text>
              ) : null}
            </g>
          );
        })}
      </svg>

      <div
        aria-live="polite"
        className="mt-3 min-h-11 border-t border-line px-1 pt-3"
      >
        {selected ? (
          <p className="t-caption text-ink-2">
            <span className="t-body-strong text-ink">{selected.taskTitle}</span>
            <span className="num">
              {" · "}
              {formatTimeOfDay(selected.displayStartAt)}–
              {formatClock(new Date(parseTs(endIsoOf(selected))))}
              {" · 专注 "}
              {formatDurationSec(effectiveSecOf(selected))}
            </span>
          </p>
        ) : (
          <p className="t-caption text-ink-3">点一段，看看那段时间。</p>
        )}
      </div>
    </div>
  );
}

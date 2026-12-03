import { Clock } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useId, useState } from "react";

import type { TimeDay, TimeSession } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
import {
  formatClock,
  formatDurationSec,
  formatTimeOfDay,
  parseLocalDate,
  parseTs,
} from "../../lib/time";

const VIEW_W = 760;
const VIEW_H = 244;
const TRACK_X = 22;
const TRACK_Y = 54;
const TRACK_W = 716;
const TRACK_H = 126;
const MIN_BLOCK_W = 8;
const HOUR_LABELS = [0, 6, 12, 18, 24];
const HOURS = Array.from({ length: 25 }, (_, hour) => hour);

export function textureKindOf(taskId: string): 0 | 1 | 2 {
  let hash = 0;
  for (let index = 0; index < taskId.length; index += 1) {
    hash = (hash * 31 + taskId.charCodeAt(index)) >>> 0;
  }
  return (hash % 3) as 0 | 1 | 2;
}

export function SessionPatternDefs({ stripeId, dotId }: { stripeId: string; dotId: string }) {
  return (
    <defs aria-hidden="true">
      <pattern id={stripeId} width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
        <rect width="7" height="7" fill="var(--time)" />
        <line x1="0" y1="0" x2="0" y2="7" stroke="var(--time-soft)" strokeWidth="2" strokeOpacity="0.45" />
      </pattern>
      <pattern id={dotId} width="8" height="8" patternUnits="userSpaceOnUse">
        <rect width="8" height="8" fill="var(--time)" />
        <circle cx="4" cy="4" r="1.5" fill="var(--time-soft)" fillOpacity="0.5" />
      </pattern>
    </defs>
  );
}

export function minutesIntoDay(iso: string, dayDate: string): number {
  const dayStart = parseLocalDate(dayDate).getTime();
  return Math.min(1_440, Math.max(0, (parseTs(iso) - dayStart) / 60_000));
}

function truncateTitle(title: string): string {
  return title.length > 12 ? `${title.slice(0, 12)}…` : title;
}

export interface TimeAxisProps {
  day: TimeDay;
  activeSessionId?: string | null;
  liveDeltaSec?: number;
  showNowLine?: boolean;
}

/** 今日横向 24 小时纸带：从午夜到午夜，时间沿 x 轴展开。 */
export function TimeAxis({ day, activeSessionId = null, liveDeltaSec = 0, showNowLine = false }: TimeAxisProps) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [nowMinutes, setNowMinutes] = useState(() => {
    const now = new Date();
    return now.getHours() * 60 + now.getMinutes();
  });
  const rawId = useId();
  const uid = rawId.replace(/[^a-zA-Z0-9_-]/g, "");
  const stripeId = `time-stripe-${uid}`;
  const dotId = `time-dot-${uid}`;
  const delta = Math.max(0, liveDeltaSec);

  useEffect(() => {
    if (!showNowLine) return undefined;
    const timer = window.setInterval(() => {
      const now = new Date();
      setNowMinutes(now.getHours() * 60 + now.getMinutes());
    }, 30_000);
    return () => window.clearInterval(timer);
  }, [showNowLine]);

  function fillOf(session: TimeSession): string {
    const kind = textureKindOf(session.taskId);
    return kind === 0 ? "var(--time)" : kind === 1 ? `url(#${stripeId})` : `url(#${dotId})`;
  }
  function effectiveSecOf(session: TimeSession): number {
    return session.actualSec + (session.id === activeSessionId ? delta : 0);
  }
  function endIsoOf(session: TimeSession): string {
    const extra = session.id === activeSessionId ? delta : 0;
    return extra <= 0 ? session.displayEndAt : new Date(parseTs(session.displayEndAt) + extra * 1000).toISOString();
  }

  const selected = day.sessions.find((session) => session.id === selectedId) ?? null;
  const nowX = TRACK_X + (Math.min(1_440, Math.max(0, nowMinutes)) / 1_440) * TRACK_W;

  return (
    <div>
      <svg role="group" aria-label="今天的时间轴，按小时排列" viewBox={`0 0 ${VIEW_W} ${VIEW_H}`} className="block h-auto w-full">
        <SessionPatternDefs stripeId={stripeId} dotId={dotId} />
        <g aria-hidden="true">
          <rect x={TRACK_X} y={TRACK_Y} width={TRACK_W} height={TRACK_H} rx="12" fill="var(--bg-sunken)" />
          <rect x={TRACK_X + 6 * (TRACK_W / 24)} y={TRACK_Y} width={6 * (TRACK_W / 24)} height={TRACK_H} fill="var(--bg-surface)" fillOpacity="0.45" />
          <rect x={TRACK_X + 12 * (TRACK_W / 24)} y={TRACK_Y} width={6 * (TRACK_W / 24)} height={TRACK_H} fill="var(--time-soft)" fillOpacity="0.32" />
          <rect x={TRACK_X + 18 * (TRACK_W / 24)} y={TRACK_Y} width={4 * (TRACK_W / 24)} height={TRACK_H} fill="var(--action-soft)" fillOpacity="0.22" />
          <rect x={TRACK_X} y={TRACK_Y} width={TRACK_W} height={TRACK_H} rx="12" fill="none" stroke="var(--border)" strokeOpacity="0.65" />
          {HOURS.map((hour) => {
            const x = TRACK_X + (hour / 24) * TRACK_W;
            const isMajor = HOUR_LABELS.includes(hour);
            return (
              <g key={`tick-${hour}`}>
                <line x1={x} x2={x} y1={TRACK_Y - (isMajor ? 9 : 5)} y2={TRACK_Y - 2} stroke={isMajor ? "var(--border-strong)" : "var(--border)"} strokeOpacity="0.7" />
                {isMajor && hour > 0 && hour < 24 ? <line x1={x} x2={x} y1={TRACK_Y + 2} y2={TRACK_Y + TRACK_H - 2} stroke="var(--border)" strokeOpacity="0.65" strokeDasharray="2 3" /> : null}
              </g>
            );
          })}
          {HOUR_LABELS.map((hour) => (
            <text key={`label-${hour}`} x={TRACK_X + (hour / 24) * TRACK_W} y={TRACK_Y - 15} textAnchor={hour === 0 ? "start" : hour === 24 ? "end" : "middle"} fontSize="11" fill="var(--ink-tertiary)" className="num">
              {String(hour).padStart(2, "0")}
            </text>
          ))}
        </g>

        {day.sessions.map((session) => {
          const isActive = session.id === activeSessionId;
          const startX = TRACK_X + (minutesIntoDay(session.displayStartAt, day.date) / 1_440) * TRACK_W;
          const rawRight = TRACK_X + (minutesIntoDay(session.displayEndAt, day.date) / 1_440) * TRACK_W + ((isActive ? delta : 0) / 86_400) * TRACK_W;
          const right = Math.min(TRACK_X + TRACK_W, rawRight);
          const left = Math.min(startX, right);
          const width = Math.max(MIN_BLOCK_W, right - left);
          const height = TRACK_H - 28;
          const top = TRACK_Y + 14;
          const showTitle = width >= 68;
          const showDuration = width >= 42;
          const showBoth = width >= 100;
          const durationSec = effectiveSecOf(session);
          const label = `${session.taskTitle}，${formatTimeOfDay(session.displayStartAt)}–${formatClock(new Date(parseTs(endIsoOf(session))))}，专注 ${formatDurationSec(durationSec)}`;
          const isSelected = session.id === selectedId;
          const isRunning = session.state !== "finished";
          return (
            <g key={session.id} tabIndex={0} role="img" aria-label={label} onFocus={() => setSelectedId(session.id)} onMouseEnter={() => setSelectedId(session.id)} onClick={() => setSelectedId(session.id)} className="cursor-pointer outline-none">
              {isSelected ? <rect x={left - 3} y={top - 3} width={width + 6} height={height + 6} rx="9" fill="none" stroke="var(--focus-ring)" strokeWidth="2" aria-hidden="true" /> : null}
              <g aria-hidden="true" className={isRunning ? "time-pulse" : undefined}>
                <rect x={left} y={top} width={width} height={height} rx="7" fill={fillOf(session)} stroke={isSelected ? "var(--bg-surface)" : "var(--border)"} strokeOpacity={isSelected ? 0.9 : 0.65} strokeDasharray={isRunning ? "4 3" : undefined} />
                {showTitle ? <text x={left + 10} y={top + 21} fontSize="11" fontWeight="600" fill="var(--bg-surface)">{truncateTitle(session.taskTitle)}</text> : null}
                {showBoth ? <text x={left + 10} y={top + 38} fontSize="10" fill="var(--bg-surface)" fillOpacity="0.88" className="num">{formatDurationSec(durationSec)}</text> : showDuration ? <text x={left + 10} y={top + 21} fontSize="10" fill="var(--bg-surface)" className="num">{formatDurationSec(durationSec)}</text> : null}
              </g>
              {session.clippedStart ? <text x={left + 4} y={top - 6} fontSize="9" fill="var(--ink-tertiary)" aria-hidden="true">延续</text> : null}
              {isRunning ? <text x={Math.min(TRACK_X + TRACK_W - 4, right)} y={top + height + 14} textAnchor="end" fontSize="9" fontWeight="600" fill="var(--action)">正在发生</text> : null}
            </g>
          );
        })}
        {showNowLine ? <g aria-hidden="true"><line x1={nowX} x2={nowX} y1={TRACK_Y} y2={TRACK_Y + TRACK_H} stroke="var(--action)" strokeWidth="1.5" strokeOpacity="0.85" /><circle cx={nowX} cy={TRACK_Y} r="3.5" fill="var(--action)" /><circle cx={nowX} cy={TRACK_Y} r="6" fill="var(--action)" fillOpacity="0.2" /></g> : null}
      </svg>

      <div aria-live="polite" className="mt-3">
        <AnimatePresence mode="wait" initial={false}>
          {selected ? (
            <motion.div key={selected.id} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }} transition={SPRING_UI} className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-line bg-sunken/60 px-3 py-2.5">
              <div className="min-w-0"><p className="truncate t-body-strong text-ink">{selected.taskTitle}</p><p className="num mt-0.5 t-micro text-ink-2">{formatTimeOfDay(selected.displayStartAt)} – {formatClock(new Date(parseTs(endIsoOf(selected))))}</p></div>
              <div className="flex shrink-0 items-center gap-1.5"><span className="num inline-flex items-center gap-1 rounded-pill bg-time-soft px-2.5 py-0.5 t-micro font-medium text-time"><Clock size={11} aria-hidden />{formatDurationSec(effectiveSecOf(selected))}</span>{selected.state !== "finished" ? <span className="rounded-pill bg-action-soft px-2 py-0.5 t-micro font-medium text-action">进行中</span> : null}</div>
            </motion.div>
          ) : <motion.p key="empty-inspector" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} className="rounded-md border border-dashed border-line/80 px-3 py-2.5 t-caption text-ink-3">点选或聚焦任意色块，查看那段时间的细节。</motion.p>}
        </AnimatePresence>
      </div>
    </div>
  );
}

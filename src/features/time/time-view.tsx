import { useEffect, useRef, useState } from "react";

import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { EmptyState } from "../../components/ui/empty-state";
import { Segmented } from "../../components/ui/segmented";
import { errorMessage } from "../../lib/errors";
import { EVENTS, useAppEvent } from "../../lib/events";
import type { SessionTick, TimeDay, TimeOverview, TimeSession } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { dateOffsetString, formatDurationSec, localDateString } from "../../lib/time";
import { DayMiniAxis } from "./day-mini-axis";
import { TaskRanking } from "./task-ranking";
import { TimeAxis } from "./time-axis";

type RangePreset = "today" | "7d" | "30d";

const RANGE_OPTIONS: Array<{ value: RangePreset; label: string }> = [
  { value: "today", label: "今天" },
  { value: "7d", label: "近 7 天" },
  { value: "30d", label: "近 30 天" },
];

/** tick 可能连续触发（结束、换会话、延长叠在一起），合并成一次重拉。 */
const RELOAD_DEBOUNCE_MS = 500;

function rangeOf(preset: RangePreset): { from: string; to: string } {
  const today = localDateString();
  if (preset === "today") return { from: today, to: today };
  return { from: dateOffsetString(preset === "7d" ? -6 : -29), to: today };
}

interface LiveState {
  sessionId: string;
  taskId: string;
  /** 进行中会话相对快照新增的专注秒数（保证「总计 = 排行之和」）。 */
  deltaSec: number;
}

interface PrevTick {
  hasSession: boolean;
  sessionId: string | null;
  remainingSec: number;
}

function findSession(days: TimeDay[], sessionId: string | null): TimeSession | null {
  if (!sessionId) return null;
  for (const day of days) {
    const hit = day.sessions.find((session) => session.id === sessionId);
    if (hit) return hit;
  }
  return null;
}

export interface TimeViewProps {
  initialRange?: RangePreset;
  onStartFocus?: () => void;
}

/**
 * 时间页签：范围切换 + 概览 + (今日 24h 竖轴 | 区间迷你带) + 柔和排行。
 * 数据只在切换范围、手动重试、或 tick 判定「该重拉了」时取一次。
 */
export function TimeView({ initialRange = "today", onStartFocus }: TimeViewProps) {
  const [preset, setPreset] = useState<RangePreset>(initialRange);
  const [overview, setOverview] = useState<TimeOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  const loadedPresetRef = useRef<RangePreset | null>(null);
  const reloadTimerRef = useRef<number | null>(null);

  useEffect(() => {
    let alive = true;
    // 同一预设的「补拉」（tick 触发）保留旧数据，避免整页闪一下加载态；
    // 切换预设时旧数据属于另一个范围，要回到加载态。
    const silent = loadedPresetRef.current === preset;
    if (!silent) {
      setLoading(true);
      setOverview(null);
    }
    setError(null);

    async function load(): Promise<void> {
      try {
        const data = await ipc.timeOverview(rangeOf(preset));
        if (!alive) return;
        loadedPresetRef.current = preset;
        setOverview(data);
        setError(null);
      } catch (caught) {
        if (!alive) return;
        setError(errorMessage(caught));
        setOverview(null);
        loadedPresetRef.current = null;
      } finally {
        if (alive) setLoading(false);
      }
    }

    void load();
    return () => {
      alive = false;
    };
  }, [preset, reloadKey]);

  useEffect(
    () => () => {
      if (reloadTimerRef.current !== null) {
        window.clearTimeout(reloadTimerRef.current);
        reloadTimerRef.current = null;
      }
    },
    [],
  );

  function scheduleReload(): void {
    if (reloadTimerRef.current !== null) return;
    reloadTimerRef.current = window.setTimeout(() => {
      reloadTimerRef.current = null;
      setReloadKey((key) => key + 1);
    }, RELOAD_DEBOUNCE_MS);
  }

  return (
    <div className="workspace-page mx-auto flex w-full max-w-[58rem] flex-col gap-5">
      <header>
        <p className="eyebrow text-action">A GENTLE TALLY</p>
        <h1 className="editorial-title mt-1 text-ink">时间都去哪儿了。</h1>
        <p className="t-body mt-2 text-ink-2">只记录已经发生的事，没有应该怎样。</p>
      </header>

      <Segmented<RangePreset>
        label="时间范围"
        options={RANGE_OPTIONS}
        value={preset}
        onChange={setPreset}
      />

      {loading ? (
        <p className="t-body py-10 text-center text-ink-2">正在整理这段时间…</p>
      ) : error ? (
        <Card className="flex flex-wrap items-center justify-between gap-3 p-4">
          <p role="alert" className="t-caption text-ink">
            {error}
          </p>
          <Button variant="secondary" size="sm" onClick={() => setReloadKey((key) => key + 1)}>
            再试一次
          </Button>
        </Card>
      ) : overview ? (
        // 按预设重建：切换范围时清掉上一个范围的实时叠加与 tick 记录。
        <TimeBody
          key={preset}
          overview={overview}
          preset={preset}
          onNeedReload={scheduleReload}
          onStartFocus={onStartFocus}
        />
      ) : null}
    </div>
  );
}

interface TimeBodyProps {
  overview: TimeOverview;
  preset: RangePreset;
  onNeedReload: () => void;
  onStartFocus?: () => void;
}

/**
 * 页体：实时叠加只影响这一层（tick 每秒钟最多触发一次局部 state 更新），
 * 页头与范围切换不跟随重渲染。
 */
function TimeBody({ overview, preset, onNeedReload, onStartFocus }: TimeBodyProps) {
  const [live, setLive] = useState<LiveState | null>(null);
  const prevTickRef = useRef<PrevTick | null>(null);

  const today = localDateString();
  const includesToday = overview.range.to === today;
  const isToday = preset === "today";

  useAppEvent(EVENTS.sessionTick, (tick: SessionTick) => {
    // 真实后端空闲也每秒发一次 tick（hasSession=false）；mock 只在有会话时发且不带该字段。
    // 缺字段按「有会话」处理，显式 false 才算结束。
    const hasSession = tick.hasSession !== false;
    const tickSessionId = tick.sessionId ?? null;
    const remainingSec = Number.isFinite(tick.remainingSec) ? tick.remainingSec : 0;
    const previous = prevTickRef.current;
    prevTickRef.current = { hasSession, sessionId: tickSessionId, remainingSec };

    if (includesToday) {
      const active = findSession(overview.days, overview.activeSessionId ?? null);
      // tick 未携带 sessionId 时只能归属到当前活动会话（同一时刻至多一段在跑）。
      const tickMatchesActive =
        active !== null && (tickSessionId === null || tickSessionId === active.id);
      if (hasSession && active && tickMatchesActive) {
        // plannedSec 取快照，剩余/超时取 tick 的权威值；暂停时二者冻结，delta 自然停住。
        const liveElapsed =
          Math.max(0, active.plannedSec - remainingSec) + Math.max(0, tick.overtimeSec);
        const deltaSec = Math.max(0, liveElapsed - active.actualSec);
        setLive((current) =>
          current &&
          current.sessionId === active.id &&
          current.deltaSec === deltaSec
            ? current
            : { sessionId: active.id, taskId: active.taskId, deltaSec },
        );
      } else {
        setLive((current) => (current === null ? current : null));
      }
    }

    // 重拉三条件：会话结束 / 换了会话 / 同一会话剩余时长回涨（浮条上延长了计划）。
    if (!previous) return;
    const ended = previous.hasSession && !hasSession;
    const switched =
      hasSession &&
      tickSessionId !== null &&
      tickSessionId !== (overview.activeSessionId ?? null);
    const extended =
      hasSession &&
      previous.sessionId !== null &&
      previous.sessionId === tickSessionId &&
      remainingSec >= previous.remainingSec + 1;
    if (ended || switched || extended) onNeedReload();
  });

  const allSessions = overview.days.flatMap((day) => day.sessions);
  const sessionCount = allSessions.length;
  const liveDeltaSec = includesToday && live ? live.deltaSec : 0;
  const liveTaskId = includesToday && live ? live.taskId : null;
  const totalWithLive = overview.totalActualSec + liveDeltaSec;
  // 最长的一段也要算上进行中会话的实时增量，而不是在历史最大值上直接加。
  const longestSec = allSessions.reduce(
    (max, session) =>
      Math.max(
        max,
        session.actualSec + (session.id === overview.activeSessionId ? liveDeltaSec : 0),
      ),
    0,
  );

  if (sessionCount === 0) {
    return isToday ? (
      <Card className="p-6">
        <EmptyState
          text="今天还没有专注记录。开始一小步，时间会留下痕迹。"
          action={
            <Button variant="primary" size="sm" onClick={() => onStartFocus?.()}>
              先开始一小步
            </Button>
          }
        />
      </Card>
    ) : (
      <Card className="p-6">
        <EmptyState text="这段时间还没有专注记录。" />
      </Card>
    );
  }

  const todayView = overview.days[0] ?? null;

  return (
    <>
      <Card className="p-4">
        {isToday ? (
          <p className="t-body text-ink">
            今天有 <span className="num">{sessionCount}</span> 段专注，共{" "}
            <span className="num">{formatDurationSec(totalWithLive)}</span>。
            {longestSec > 0 ? (
              <>
                {" "}
                最长的一段是 <span className="num">{formatDurationSec(longestSec)}</span>。
              </>
            ) : null}
          </p>
        ) : (
          <p className="t-body text-ink">
            近 {preset === "7d" ? 7 : 30} 天里，有 <span className="num">{sessionCount}</span>{" "}
            段专注，共 <span className="num">{formatDurationSec(totalWithLive)}</span>。
          </p>
        )}
      </Card>

      <Card>
        {isToday && todayView ? (
          <div className="p-4">
            <TimeAxis
              day={todayView}
              activeSessionId={overview.activeSessionId ?? null}
              liveDeltaSec={liveDeltaSec}
            />
          </div>
        ) : (
          <div className="divide-y divide-line px-4 py-2">
            {overview.days.map((day) => (
              <DayMiniAxis key={day.date} day={day} />
            ))}
          </div>
        )}
      </Card>

      <Card className="p-4">
        <TaskRanking
          totals={overview.taskTotals}
          title={isToday ? "今天的时间花在哪里" : "这段时间的时间分布"}
          liveDelta={
            liveTaskId && liveDeltaSec > 0 ? { taskId: liveTaskId, sec: liveDeltaSec } : null
          }
        />
      </Card>
    </>
  );
}

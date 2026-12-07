import { useDataGuard } from "../../store/data.store";
import { Clock, Flame, Layers } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useRef, useState } from "react";

import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { EmptyState } from "../../components/ui/empty-state";
import { Segmented } from "../../components/ui/segmented";
import { errorMessage } from "../../lib/errors";
import { EVENTS, useAppEvent } from "../../lib/events";
import type { SessionTick, TimeDay, TimeOverview, TimeSession } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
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
 * 时间页签：范围切换 + 概览 + (今日 24h 横向纸带 | 区间迷你带) + 柔和排行。
 * 数据只在切换范围、手动重试、或 tick 判定「该重拉了」时取一次。
 */
export function TimeView({ initialRange = "today", onStartFocus }: TimeViewProps) {
  const isCurrent = useDataGuard();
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
        if (!alive || !isCurrent()) return;
        loadedPresetRef.current = preset;
        setOverview(data);
        setError(null);
      } catch (caught) {
        if (!alive || !isCurrent()) return;
        setError(errorMessage(caught));
        setOverview(null);
        loadedPresetRef.current = null;
      } finally {
        if (alive && isCurrent()) setLoading(false);
      }
    }

    void load();
    return () => {
      alive = false;
    };
  }, [preset, reloadKey, isCurrent]);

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
    if (!isCurrent()) return;
    if (reloadTimerRef.current !== null) return;
    reloadTimerRef.current = window.setTimeout(() => {
      reloadTimerRef.current = null;
      if (!isCurrent()) return;
      setReloadKey((key) => key + 1);
    }, RELOAD_DEBOUNCE_MS);
  }

  return (
    <div className="workspace-page mx-auto flex w-full max-w-[68rem] flex-col gap-6">
      <header className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <p className="eyebrow text-action">TIME TELEMETRY · 时间节律</p>
          <h1 className="editorial-title mt-1 text-ink">时间都去哪儿了。</h1>
          <p className="t-caption mt-2 text-ink-2">只记录真实发生的时间块，不做评分与排名比较。</p>
        </div>

        <Segmented<RangePreset>
          label="时间范围"
          options={RANGE_OPTIONS}
          value={preset}
          onChange={setPreset}
        />
      </header>

      {loading ? (
        <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-3" aria-busy="true">
          {[0, 1, 2].map((idx) => (
            <Card key={idx} className="h-[104px] animate-pulse bg-sunken/50 p-4" />
          ))}
        </div>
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
  const isCurrent = useDataGuard();
  const [live, setLive] = useState<LiveState | null>(null);
  const prevTickRef = useRef<PrevTick | null>(null);

  const today = localDateString();
  const includesToday = overview.range.to === today;
  const isToday = preset === "today";

  useAppEvent(EVENTS.sessionTick, (tick: SessionTick) => {
    if (!isCurrent()) return;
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
  const rangeLabel = isToday ? "今天" : preset === "7d" ? "近 7 天" : "近 30 天";

  return (
    <motion.div
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={SPRING_UI}
      className="flex flex-col gap-5"
    >
      {/* 顶部 Bento 三联指标卡：绝对数值 + 等宽数字，无评分无百分比 */}
      <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-3">
        <Card className="relative overflow-hidden p-4 sm:p-5">
          <div
            aria-hidden
            className="pointer-events-none absolute -top-10 -right-10 h-28 w-28 rounded-full bg-time-soft/75 blur-2xl"
          />
          <div className="relative flex items-center justify-between gap-2">
            <span className="t-micro text-ink-3">{rangeLabel}累计专注</span>
            <span className="grid size-7 place-items-center rounded-chip bg-time-soft text-time">
              <Clock size={14} aria-hidden />
            </span>
          </div>
          <p className="num relative mt-2.5 t-h1 font-semibold text-ink">
            {formatDurationSec(totalWithLive)}
          </p>
          <p className="relative mt-1 flex items-center gap-1.5 t-micro text-ink-2">
            {liveDeltaSec > 0 ? (
              <>
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-time" aria-hidden />
                正在累积这一段
              </>
            ) : (
              "已经留下的时间"
            )}
          </p>
        </Card>

        <Card className="p-4 sm:p-5">
          <div className="flex items-center justify-between gap-2">
            <span className="t-micro text-ink-3">专注片段</span>
            <span className="grid size-7 place-items-center rounded-chip bg-sunken text-ink-2">
              <Layers size={14} aria-hidden />
            </span>
          </div>
          <p className="num mt-2.5 t-h1 font-semibold text-ink">{sessionCount} 段</p>
          <p className="mt-1 t-micro text-ink-2">每一次开始都算数</p>
        </Card>

        <Card className="p-4 sm:p-5">
          <div className="flex items-center justify-between gap-2">
            <span className="t-micro text-ink-3">最长一段</span>
            <span className="grid size-7 place-items-center rounded-chip bg-action-soft text-action">
              <Flame size={14} aria-hidden />
            </span>
          </div>
          <p className="num mt-2.5 t-h1 font-semibold text-ink">
            {longestSec > 0 ? formatDurationSec(longestSec) : "—"}
          </p>
          <p className="mt-1 t-micro text-ink-2">自然进入心流的长度</p>
        </Card>
      </div>

      {/* 主体双栏画廊：左为时间节律轴，右为任务分布 */}
      <div
        className={
          isToday
            ? "grid grid-cols-1 items-start gap-5 lg:grid-cols-[minmax(0,1.08fr)_minmax(0,1fr)]"
            : "grid grid-cols-1 items-start gap-5 lg:grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)]"
        }
      >
        <Card className="p-4 sm:p-5">
          <div className="mb-3 flex items-baseline justify-between gap-2">
            <h2 className="t-body-strong text-ink">
              {isToday ? "24 小时时间纸带" : `${rangeLabel}每日节律`}
            </h2>
            <span className="t-micro text-ink-3">
              {isToday ? "午夜至午夜 · 横向" : "横向 24 小时"}
            </span>
          </div>

          {isToday && todayView ? (
            <TimeAxis
              day={todayView}
              activeSessionId={overview.activeSessionId ?? null}
              liveDeltaSec={liveDeltaSec}
              showNowLine
            />
          ) : (
            <div>
              <div
                aria-hidden="true"
                className="mb-1.5 flex items-center gap-3 border-b border-line pb-1.5"
              >
                <span className="w-14 shrink-0 t-micro text-ink-3">日期</span>
                <div className="num flex min-w-0 flex-1 justify-between t-micro text-ink-3">
                  <span>00</span>
                  <span>06</span>
                  <span>12</span>
                  <span>18</span>
                  <span>24</span>
                </div>
                <span className="w-20 shrink-0 text-right t-micro text-ink-3">时长</span>
              </div>
              <div className="divide-y divide-line/60">
                {overview.days.map((day) => (
                  <DayMiniAxis key={day.date} day={day} />
                ))}
              </div>
            </div>
          )}
        </Card>

        <Card className="p-4 sm:p-5">
          <TaskRanking
            totals={overview.taskTotals}
            title={isToday ? "今天的时间花在哪里" : "这段时间的时间分布"}
            liveDelta={
              liveTaskId && liveDeltaSec > 0 ? { taskId: liveTaskId, sec: liveDeltaSec } : null
            }
          />
        </Card>
      </div>
    </motion.div>
  );
}

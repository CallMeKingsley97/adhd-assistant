import { MotionConfig } from "motion/react";
import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";

import { CrisisCard } from "../components/crisis-card";
import { Dialog, DialogContent } from "../components/ui/dialog";
import { ToastViewport } from "../components/ui/toast";
import { EVENTS, useAppEvent } from "../lib/events";
import { errorMessage } from "../lib/errors";
import type { SessionTick } from "../lib/ipc";
import { useSensoryPrefs, type AccentPreset } from "../lib/sensory";
import { ensureTransport } from "../lib/transport";
import { syncNativeWindowTheme } from "../lib/windows";
import { startCalendarClock, syncCalendarDay, useCalendarStore } from "../store/calendar.store";
import { dataGeneration, isCurrentGeneration, useDataStore } from "../store/data.store";
import { usePlanStore } from "../store/plan.store";
import { useSessionStore } from "../store/session.store";
import { useSettingsStore } from "../store/settings.store";
import { useTasksStore } from "../store/tasks.store";
import { useUiStore } from "../store/ui.store";
import { ErrorBoundary } from "./error-boundary";
import { CloseConfirmDialog } from "../features/main/close-confirm-dialog";
import { ConsentDialog } from "../features/settings/consent-flow";

export type WindowKind = "main" | "capture" | "bar" | "settings" | "preview";

export interface AppearanceOverride {
  theme?: "light" | "dark" | "auto" | null;
  accent?: AccentPreset | null;
  highContrast?: boolean | null;
  colorVisionFriendly?: boolean | null;
  /** 与设置同语义：`full` 强制完整动效、`reduce` 强制关闭，`auto` 跟随系统。 */
  reduceMotion?: "auto" | "reduce" | "full" | null;
}

export interface ProvidersProps {
  children: ReactNode;
  windowKind: WindowKind;
  /** 预览页专用：覆盖设备偏好，不影响真实设置。 */
  appearanceOverride?: AppearanceOverride;
}

function useSystemDark(): boolean {
  const [dark, setDark] = useState(
    () => typeof window !== "undefined" && window.matchMedia("(prefers-color-scheme: dark)").matches,
  );

  useEffect(() => {
    const query = window.matchMedia("(prefers-color-scheme: dark)");
    const handler = (event: MediaQueryListEvent): void => setDark(event.matches);
    query.addEventListener("change", handler);
    return () => query.removeEventListener("change", handler);
  }, []);

  return dark;
}

function CrisisDialog() {
  const open = useUiStore((state) => state.crisisOpen);
  const close = useUiStore((state) => state.closeCrisis);

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) close();
      }}
    >
      <DialogContent
        label="先停一下"
        description="这条提示来自本机关键词检查，内容没有上传。"
        className="max-w-[36rem]"
      >
        <CrisisCard embedded showTitle={false} onDismiss={close} className="border-0 p-0" />
      </DialogContent>
    </Dialog>
  );
}

/**
 * 应用级装配：传输初始化、数据水合、事件镜像、外观令牌。
 * 四个窗口共用，差异只通过 windowKind 控制。
 */
export function Providers({ children, windowKind, appearanceOverride }: ProvidersProps) {
  const generation = useDataStore((state) => state.generation);
  const today = useCalendarStore((state) => state.today);
  const calendarRevision = useCalendarStore((state) => state.revision);
  const settings = useSettingsStore((state) => state.settings);
  const plan = usePlanStore((state) => state.plan);
  const sessionTaskId = useSessionStore((state) => state.session?.taskId);
  const { accent: sensoryAccent } = useSensoryPrefs();
  const systemDark = useSystemDark();
  const [ready, setReady] = useState(false);
  const hydratingSession = useRef<{ id: string | null; sequence: number } | null>(null);
  const sessionHydrateSequence = useRef(0);
  const latestSessionTick = useRef<SessionTick | null>(null);
  const latestSessionTickReceivedAt = useRef<number | null>(null);

  useEffect(() => {
    let cancelled = false;
    async function bootstrap(): Promise<void> {
      await ensureTransport();
      if (cancelled) return;
      // 先放行子组件，再水合数据；子组件只读 store，不会在传输就绪前调用 ipc。
      setReady(true);
      syncCalendarDay();
      // 轻量窗口（捕获/悬浮条/设置）只读设置；任务、会话与计划由主窗持有，
      // 也避免触碰各自 capability 未授权的命令。能力不足时保留默认外观。
      const jobs: Array<Promise<unknown>> = [useSettingsStore.getState().load()];
      if (windowKind === "main" || windowKind === "preview") {
        jobs.push(
          useTasksStore.getState().refresh(),
          useSessionStore.getState().hydrate(),
        );
      }
      await Promise.allSettled(jobs);
    }
    void bootstrap();
    return () => {
      cancelled = true;
    };
    // windowKind 每个窗口内固定，列进依赖只为满足 lint；实际只跑一次。
  }, [windowKind]);

  const fullWindow = windowKind === "main" || windowKind === "preview";
  const dialogWindow =
    windowKind === "main" || windowKind === "settings" || windowKind === "preview";

  useEffect(() => startCalendarClock(), []);

  useEffect(() => {
    if (!ready || !fullWindow) return;
    const requestGeneration = dataGeneration();
    void usePlanStore.getState().load(today).catch((caught) => {
      const currentDay = syncCalendarDay();
      if (isCurrentGeneration(requestGeneration) && currentDay === today && useCalendarStore.getState().revision === calendarRevision) {
        useUiStore.getState().showToast(errorMessage(caught));
      }
    });
  }, [ready, fullWindow, today, calendarRevision]);

  useEffect(() => {
    if (!ready || !fullWindow) return;
    const store = useTasksStore.getState();
    void Promise.all([
      store.ensureByIds(plan?.items.map((item) => item.taskId) ?? [], "plan"),
      store.ensureByIds(sessionTaskId ? [sessionTaskId] : []),
    ]).catch((caught) => {
      useUiStore.getState().showToast(errorMessage(caught));
    });
  }, [ready, fullWindow, plan, sessionTaskId]);

  function refreshTasks(): Promise<unknown> {
    return useTasksStore.getState().refresh().catch((caught) => {
      useUiStore.getState().showToast(errorMessage(caught));
    });
  }

  function loadTodayPlan(): Promise<unknown> {
    const date = syncCalendarDay();
    const revision = useCalendarStore.getState().revision;
    const requestGeneration = dataGeneration();
    return usePlanStore.getState().load(date).catch((caught) => {
      const currentDay = syncCalendarDay();
      if (isCurrentGeneration(requestGeneration) && currentDay === date && useCalendarStore.getState().revision === revision) {
        useUiStore.getState().showToast(errorMessage(caught));
      }
    });
  }

  useAppEvent(
    EVENTS.taskChanged,
    () => {
      void refreshTasks();
    },
    fullWindow,
  );

  useAppEvent(
    EVENTS.planChanged,
    (changedPlan) => {
      // 事件可能排队跨过清库边界；只把它当失效信号，重新读取当前权威快照。
      if (changedPlan.date === syncCalendarDay()) void loadTodayPlan();
    },
    fullWindow,
  );

  useAppEvent(
    EVENTS.sessionTick,
    (tick) => {
      const store = useSessionStore.getState();
      if (tick.hasSession === false) {
        latestSessionTick.current = null;
        latestSessionTickReceivedAt.current = null;
        if (store.session || hydratingSession.current) {
          hydratingSession.current = null;
          sessionHydrateSequence.current += 1;
          store.clear();
        }
        if (store.session) {
          void refreshTasks();
          void loadTodayPlan();
        }
        return;
      }
      latestSessionTick.current = tick;
      latestSessionTickReceivedAt.current = Date.now();
      if (!store.session || (tick.sessionId && tick.sessionId !== store.session.id)) {
        // 每个 ID 合并水合和最新心跳；切到另一个 ID 时作废上一请求。
        const id = tick.sessionId ?? null;
        if (hydratingSession.current?.id === id) return;
        const sequence = ++sessionHydrateSequence.current;
        const requestGeneration = dataGeneration();
        hydratingSession.current = { id, sequence };
        void Promise.allSettled([
          store.hydrate(),
          refreshTasks(),
        ]).then(() => {
          if (!isCurrentGeneration(requestGeneration) || sequence !== sessionHydrateSequence.current) return;
          const latest = latestSessionTick.current;
          const current = useSessionStore.getState();
          if (latest && current.session && (!latest.sessionId || latest.sessionId === current.session.id)) {
            current.applyTick(latest, latestSessionTickReceivedAt.current ?? undefined);
          }
        }).finally(() => {
          if (isCurrentGeneration(requestGeneration) && sequence === sessionHydrateSequence.current) {
            hydratingSession.current = null;
          }
        });
        return;
      }
      store.applyTick(tick);
    },
    fullWindow,
  );

  useAppEvent(
    EVENTS.settingsChanged,
    (payload) => {
      if (payload.reason === "delete_all") {
        // 先同步作废所有旧回包，再清除镜像与携带旧上下文的 UI 回调。
        useDataStore.getState().advance();
        useUiStore.getState().reset();
        useSettingsStore.getState().clear();
        hydratingSession.current = null;
        sessionHydrateSequence.current += 1;
        latestSessionTick.current = null;
        latestSessionTickReceivedAt.current = null;
        if (fullWindow) {
          useTasksStore.getState().clear();
          useSessionStore.getState().clear();
          usePlanStore.getState().clear();
        }
      }
      const jobs: Array<Promise<unknown>> = [useSettingsStore.getState().load()];
      if (payload.reason === "delete_all" && fullWindow) {
        jobs.push(refreshTasks(), useSessionStore.getState().hydrate(), loadTodayPlan());
      }
      // 同意可能在另一个窗口里被处理（捕获窗内联同意、设置窗隐私页）。
      // 各窗口的弹层是独立状态：不在这里收掉，用户就会看到一个
      // 已经无效的「需要你的同意」一直浮着——这正是「同意完不消失」的成因之一。
      const prompt = useUiStore.getState().consentPrompt;
      void Promise.allSettled(jobs).then(() => {
        if (!prompt || useUiStore.getState().consentPrompt !== prompt) return;
        const latest = useSettingsStore.getState().consents[prompt.consentId];
        if (latest?.granted !== true) return;
        useUiStore.getState().closeConsent();
        prompt.onDecided?.(true);
      });
    },
  );

  // 全局同意弹层只挂在主窗/设置窗。capture/bar 不订阅：
  // 即便订阅了也无处渲染——捕获窗只有 64px 高，弹层会被裁成标题条；
  // 悬浮条干脆没有弹层容器。捕获链路的同意由 capture-bar 内联处理。
  useAppEvent(
    EVENTS.consentRequired,
    (payload) => {
      useUiStore.getState().openConsent(payload.consentId);
    },
    dialogWindow,
  );

  useAppEvent(
    EVENTS.crisisTriggered,
    () => {
      if (dialogWindow) useUiStore.getState().openCrisis();
    },
    dialogWindow,
  );

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.window = windowKind;
    const theme = appearanceOverride?.theme ?? settings?.theme ?? "auto";
    const resolved = theme === "auto" ? (systemDark ? "dark" : "light") : theme;
    root.dataset.theme = resolved;
    root.dataset.accent = appearanceOverride?.accent ?? sensoryAccent;
    if (windowKind === "main" && root.dataset.windowChrome === "macos") {
      void syncNativeWindowTheme(resolved);
    }

    const highContrast = appearanceOverride?.highContrast ?? settings?.highContrast ?? false;
    root.dataset.contrast = highContrast ? "high" : "normal";

    const cvd = appearanceOverride?.colorVisionFriendly ?? settings?.colorVisionFriendly ?? false;
    root.dataset.cvd = cvd ? "true" : "false";

    // `"auto"` 交给 CSS 的 prefers-reduced-motion 媒体查询；
    // `"reduce"` / `"full"` 是用户在应用内的显式选择，要覆盖系统偏好。
    // 之前用布尔表达，`"full"` 与 `"auto"` 塌缩成同一种，设置项名不副实。
    const reduceMotion = appearanceOverride?.reduceMotion ?? settings?.reduceMotion ?? "auto";
    root.dataset.motion =
      reduceMotion === "reduce" ? "reduce" : reduceMotion === "full" ? "full" : "auto";

    root.style.setProperty("--scale", String(settings?.fontScale ?? 1));
  }, [
    appearanceOverride?.theme,
    appearanceOverride?.accent,
    appearanceOverride?.highContrast,
    appearanceOverride?.colorVisionFriendly,
    appearanceOverride?.reduceMotion,
    sensoryAccent,
    settings,
    systemDark,
    windowKind,
  ]);

  const reduceMotionPref = appearanceOverride?.reduceMotion ?? settings?.reduceMotion ?? "auto";
  const motionConfigMode =
    reduceMotionPref === "reduce" ? "always" : reduceMotionPref === "full" ? "never" : "user";

  return (
    <MotionConfig reducedMotion={motionConfigMode}>
      <Fragment key={generation}>
        {ready ? <ErrorBoundary>{children}</ErrorBoundary> : null}
        {windowKind !== "capture" && windowKind !== "bar" ? <CrisisDialog /> : null}
        {/* 捕获窗只有 560×64，Portal 的 fixed 视口就是这条细条：
            同意弹层会被裁成一行标题，既看不到四要素也点不到按钮，
            却会作为一条置顶残影一直浮在主界面上。捕获链路的同意
            由 capture-bar 内联渲染，这里只给主窗/设置窗挂全局弹层。 */}
        {windowKind !== "capture" && windowKind !== "bar" ? <ConsentDialog /> : null}
        {windowKind === "main" ? <CloseConfirmDialog /> : null}
        <ToastViewport />
      </Fragment>
    </MotionConfig>
  );
}

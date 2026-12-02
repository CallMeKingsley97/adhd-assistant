import { MotionConfig } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { CrisisCard } from "../components/crisis-card";
import { Dialog, DialogContent } from "../components/ui/dialog";
import { ToastViewport } from "../components/ui/toast";
import { EVENTS, useAppEvent } from "../lib/events";
import { ensureTransport } from "../lib/transport";
import { localDateString } from "../lib/time";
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
  const settings = useSettingsStore((state) => state.settings);
  const systemDark = useSystemDark();
  const [ready, setReady] = useState(false);
  const hydratingSession = useRef(false);

  useEffect(() => {
    let cancelled = false;
    async function bootstrap(): Promise<void> {
      await ensureTransport();
      if (cancelled) return;
      // 先放行子组件，再水合数据；子组件只读 store，不会在传输就绪前调用 ipc。
      setReady(true);
      const today = localDateString();
      // 轻量窗口（捕获/悬浮条/设置）只读设置；任务、会话与计划由主窗持有，
      // 也避免触碰各自 capability 未授权的命令。能力不足时保留默认外观。
      const jobs: Array<Promise<unknown>> = [useSettingsStore.getState().load()];
      if (windowKind === "main" || windowKind === "preview") {
        jobs.push(
          useTasksStore.getState().refresh(),
          useSessionStore.getState().hydrate(),
          usePlanStore.getState().load(today),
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

  useAppEvent(
    EVENTS.taskChanged,
    () => {
      void useTasksStore.getState().refresh();
    },
    fullWindow,
  );

  useAppEvent(
    EVENTS.planChanged,
    (plan) => {
      if (plan.date === localDateString()) usePlanStore.getState().setPlan(plan);
    },
    fullWindow,
  );

  useAppEvent(
    EVENTS.sessionTick,
    (tick) => {
      const store = useSessionStore.getState();
      if (tick.hasSession === false) {
        // 无会话心跳就是「现在没有会话」，不是「去查一下有没有」。
        // 少了这个判断，空闲时主窗会每秒 hydrate + 全量刷新任务列表，
        // 长时间挂着纯属空转（耗电 + DB 抖动）。
        return;
      }
      if (!store.session) {
        // 捕获窗直接开启了会话时，主窗只收到 tick；先拉一次 active session。
        if (hydratingSession.current) return;
        hydratingSession.current = true;
        void Promise.allSettled([
          store.hydrate(),
          useTasksStore.getState().refresh(),
        ]).finally(() => {
          hydratingSession.current = false;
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
      void useSettingsStore.getState().load();
      // 「删除全部数据」会清空任务、计划、证据。若只重载设置，主窗里
      // 已删除的任务会一直挂在列表上，直到下一次事件或重启——用户刚被告知
      // 「已删除」，却还能看见它们。
      if (payload.reason === "delete_all") {
        void useTasksStore.getState().refresh();
        void useSessionStore.getState().hydrate();
        void usePlanStore.getState().load(localDateString());
      }
    },
    dialogWindow,
  );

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
    appearanceOverride?.highContrast,
    appearanceOverride?.colorVisionFriendly,
    appearanceOverride?.reduceMotion,
    settings,
    systemDark,
    windowKind,
  ]);

  const reduceMotionPref = appearanceOverride?.reduceMotion ?? settings?.reduceMotion ?? "auto";
  const motionConfigMode =
    reduceMotionPref === "reduce" ? "always" : reduceMotionPref === "full" ? "never" : "user";

  return (
    <MotionConfig reducedMotion={motionConfigMode}>
      {ready ? <ErrorBoundary>{children}</ErrorBoundary> : null}
      {windowKind !== "capture" && windowKind !== "bar" ? <CrisisDialog /> : null}
      {windowKind !== "bar" ? <ConsentDialog /> : null}
      {windowKind === "main" ? <CloseConfirmDialog /> : null}
      <ToastViewport />
    </MotionConfig>
  );
}

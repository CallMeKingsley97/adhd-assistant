import { RotateCcw } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Providers, type AppearanceOverride } from "../app/providers";
import { CelebrationOverlay } from "../components/celebration-overlay";
import { CrisisCard } from "../components/crisis-card";
import { Button } from "../components/ui/button";
import { cn } from "../components/ui/cn";
import { IconButton } from "../components/ui/icon-button";
import { Segmented } from "../components/ui/segmented";
import { BarView } from "../features/bar/bar-view";
import { CaptureBar } from "../features/capture/capture-bar";
import { MainShell } from "../features/main/main-shell";
import { ConsentFlow } from "../features/settings/consent-flow";
import { SettingsView } from "../features/settings/settings-view";
import type { BarState, ParsedTask } from "../lib/ipc";
import { mockPreset, type MockPresetName } from "../lib/mock-transport";
import { ACCENT_META, ACCENT_ORDER, type AccentPreset } from "../lib/sensory";
import { usePlanStore } from "../store/plan.store";
import { useSessionStore } from "../store/session.store";
import { useSettingsStore } from "../store/settings.store";
import { useTasksStore } from "../store/tasks.store";
import { useUiStore } from "../store/ui.store";

interface Scenario {
  id: string;
  group: string;
  label: string;
  preset: MockPresetName;
  width: number;
  height: number | null;
  floating?: boolean;
  render: () => ReactNode;
}

const AI_PARSED: ParsedTask = {
  taskId: "preview",
  title: "写周报",
  nextStep: {
    action: "打开周报文档，写 3 个关键词",
    estMin: 10,
    doneWhen: "文档里出现 3 个关键词",
    kind: "physical",
  },
  granularity: "L2",
  confidence: 0.82,
  warnings: [],
  clarify: null,
  inference: "ai",
};

const RULE_PARSED: ParsedTask = {
  ...AI_PARSED,
  nextStep: {
    action: "打开周报文档，写 3 个关键词",
    estMin: 10,
    doneWhen: "文档里出现 3 个关键词",
    kind: "physical",
  },
  inference: "rule",
  confidence: 0.58,
};

const BAR_IDLE: BarState = { mode: "idle", title: "写周报", idleCount: 2 };
const BAR_RUNNING: BarState = {
  mode: "running",
  title: "写周报",
  remainingSec: 462,
  overtimeSec: 0,
  idleCount: 2,
};
const BAR_PAUSED: BarState = { ...BAR_RUNNING, mode: "paused" };
const BAR_OVERTIME: BarState = {
  mode: "overtime",
  title: "写周报",
  remainingSec: 0,
  overtimeSec: 135,
  idleCount: 2,
};
const BAR_EMPTY: BarState = { mode: "idle", title: null, idleCount: 0 };

const SCENARIOS: Scenario[] = [
  {
    id: "capture-input",
    group: "捕获窗",
    label: "空白输入",
    preset: "default",
    width: 560,
    height: null,
    floating: true,
    render: () => <CaptureBar autoFocus={false} />,
  },
  {
    id: "capture-result-ai",
    group: "捕获窗",
    label: "结果 · AI 辅助",
    preset: "default",
    width: 560,
    height: null,
    floating: true,
    render: () => <CaptureBar previewStage="result" previewParsed={AI_PARSED} autoFocus={false} />,
  },
  {
    id: "capture-result-rule",
    group: "捕获窗",
    label: "结果 · 简化模式",
    preset: "default",
    width: 560,
    height: null,
    floating: true,
    render: () => <CaptureBar previewStage="result" previewParsed={RULE_PARSED} autoFocus={false} />,
  },
  {
    id: "capture-crisis",
    group: "捕获窗",
    label: "危机拦截",
    preset: "default",
    width: 560,
    height: null,
    floating: true,
    render: () => <CaptureBar previewStage="crisis" autoFocus={false} />,
  },
  {
    id: "bar-idle",
    group: "悬浮条",
    label: "空闲",
    preset: "default",
    width: 320,
    height: 44,
    floating: true,
    render: () => <BarView previewState={BAR_IDLE} />,
  },
  {
    id: "bar-running",
    group: "悬浮条",
    label: "计时中",
    preset: "default",
    width: 320,
    height: 44,
    floating: true,
    render: () => <BarView previewState={BAR_RUNNING} />,
  },
  {
    id: "bar-paused",
    group: "悬浮条",
    label: "已暂停",
    preset: "default",
    width: 320,
    height: 44,
    floating: true,
    render: () => <BarView previewState={BAR_PAUSED} />,
  },
  {
    id: "bar-overtime",
    group: "悬浮条",
    label: "超时（灰蓝）",
    preset: "default",
    width: 320,
    height: 44,
    floating: true,
    render: () => <BarView previewState={BAR_OVERTIME} />,
  },
  {
    id: "bar-empty",
    group: "悬浮条",
    label: "没有安排",
    preset: "empty",
    width: 320,
    height: 44,
    floating: true,
    render: () => <BarView previewState={BAR_EMPTY} />,
  },
  {
    id: "main-next",
    group: "主窗口",
    label: "下一件",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell />,
  },
  {
    id: "main-empty",
    group: "主窗口",
    label: "没有任务",
    preset: "empty",
    width: 900,
    height: 700,
    render: () => <MainShell />,
  },
  {
    id: "main-timer-starting",
    group: "主窗口",
    label: "计时 · 准备",
    preset: "timer-starting",
    width: 900,
    height: 700,
    render: () => <MainShell />,
  },
  {
    id: "main-timer-running",
    group: "主窗口",
    label: "计时 · 进行中",
    preset: "timer-running",
    width: 900,
    height: 700,
    render: () => <MainShell />,
  },
  {
    id: "main-timer-paused",
    group: "主窗口",
    label: "计时 · 暂停",
    preset: "timer-paused",
    width: 900,
    height: 700,
    render: () => <MainShell />,
  },
  {
    id: "main-timer-overtime",
    group: "主窗口",
    label: "计时 · 超时",
    preset: "timer-overtime",
    width: 900,
    height: 700,
    render: () => <MainShell />,
  },
  {
    id: "main-breakdown",
    group: "主窗口",
    label: "拆解面板",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialOverlay="breakdown" embeddedOverlays />,
  },
  {
    id: "main-celebration-breakthrough",
    group: "主窗口",
    label: "庆典 · 破壁拿下",
    preset: "default",
    width: 900,
    height: 700,
    render: () => (
      <div className="h-full p-6">
        <CelebrationOverlay
          embedded
          preview={{
            id: 1,
            kind: "completed",
            taskTitle: "写周报",
            stepAction: "打开周报文档，写 3 个关键词",
            minutes: 10,
            note: "其实写下第一个词之后就顺了。",
          }}
        />
      </div>
    ),
  },
  {
    id: "main-blocker",
    group: "主窗口",
    label: "卡住四宫格",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialOverlay="blocker" embeddedOverlays />,
  },
  {
    id: "ledger",
    group: "主窗口",
    label: "账本 · 最近 7 天",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="ledger" />,
  },
  {
    id: "ledger-empty",
    group: "主窗口",
    label: "账本 · 空状态",
    preset: "ledger-empty",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="ledger" />,
  },
  {
    id: "plan-energy",
    group: "主窗口",
    label: "计划 · 选能量",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="plan" />,
  },
  {
    id: "plan-candidates",
    group: "主窗口",
    label: "计划 · 选任务",
    preset: "plan-candidates",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="plan" />,
  },
  {
    id: "plan-overview",
    group: "主窗口",
    label: "计划 · 已安排",
    preset: "plan-ready",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="plan" />,
  },
  {
    id: "time-today",
    group: "主窗口",
    label: "时间 · 今天",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="time" />,
  },
  {
    id: "time-today-active",
    group: "主窗口",
    label: "时间 · 今天进行中",
    preset: "time-active",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="time" />,
  },
  {
    id: "time-7d",
    group: "主窗口",
    label: "时间 · 近 7 天",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="time" initialTimeRange="7d" />,
  },
  {
    id: "time-30d",
    group: "主窗口",
    label: "时间 · 近 30 天",
    preset: "default",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="time" initialTimeRange="30d" />,
  },
  {
    id: "time-empty",
    group: "主窗口",
    label: "时间 · 空状态",
    preset: "empty",
    width: 900,
    height: 700,
    render: () => <MainShell initialTab="time" initialTimeRange="today" />,
  },
  {
    id: "settings-general",
    group: "设置与同意",
    label: "设置 · 通用",
    preset: "default",
    width: 720,
    height: 640,
    render: () => (
      <div className="h-full overflow-y-auto">
        <SettingsView />
      </div>
    ),
  },
  {
    id: "settings-privacy",
    group: "设置与同意",
    label: "设置 · 隐私与数据",
    preset: "default",
    width: 720,
    height: 640,
    render: () => (
      <div className="h-full overflow-y-auto">
        <SettingsView initialTab="privacy" />
      </div>
    ),
  },
  {
    id: "consent",
    group: "设置与同意",
    label: "同意卡",
    preset: "default",
    width: 640,
    height: null,
    render: () => (
      <div className="p-6">
        <ConsentFlow consentId="cloud_llm" granted={null} onDecided={() => undefined} embedded />
      </div>
    ),
  },
  {
    id: "crisis",
    group: "设置与同意",
    label: "危机卡",
    preset: "default",
    width: 640,
    height: null,
    render: () => (
      <div className="p-6">
        <CrisisCard embedded onDismiss={() => undefined} />
      </div>
    ),
  },
];

const GROUPS = Array.from(new Set(SCENARIOS.map((scenario) => scenario.group)));

const INITIAL = SCENARIOS[0];
if (!INITIAL) throw new Error("预览场景为空");

/** 场景切换时清掉上一场的镜像，避免旧 id 与新的 mock 数据错位。 */
function resetClientState(): void {
  useTasksStore.setState({ tasks: [], loading: true, error: null });
  usePlanStore.setState({ plan: null, loading: true, error: null });
  useSessionStore.setState({ session: null, tick: null, loading: true, error: null });
  useSettingsStore.setState({ settings: null, loading: true, error: null, consents: {} });
  useUiStore.setState({ consentPrompt: null, crisisOpen: false, toast: null, celebration: null });
}

export function PreviewPage() {
  const [scenarioId, setScenarioId] = useState(INITIAL.id);
  const [theme, setTheme] = useState<"light" | "dark">("dark");
  const [accent, setAccent] = useState<AccentPreset>("vermilion");
  const [contrast, setContrast] = useState(false);
  const [colorVision, setColorVision] = useState(false);
  const [reduceMotion, setReduceMotion] = useState(false);
  const [nonce, setNonce] = useState(0);

  const scenario = SCENARIOS.find((item) => item.id === scenarioId) ?? INITIAL;
  const appearance: AppearanceOverride = {
    theme,
    accent,
    highContrast: contrast,
    colorVisionFriendly: colorVision,
    // 预览页只提供一个开关，映射成应用内的显式选择（而非跟随系统），
    // 否则系统本身开着「减少动效」时这个按钮看起来会失效。
    reduceMotion: reduceMotion ? "reduce" : "full",
  };

  function select(next: Scenario): void {
    resetClientState();
    mockPreset(next.preset);
    setScenarioId(next.id);
    setNonce((value) => value + 1);
  }

  function replay(): void {
    resetClientState();
    mockPreset(scenario.preset);
    setNonce((value) => value + 1);
  }

  return (
    <div className="flex h-screen flex-col bg-canvas text-ink">
      <header className="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-line px-5">
        <div className="min-w-0">
          <h1 className="t-body-strong truncate">界面走查</h1>
          <p className="t-micro truncate text-ink-3">
            真实组件 + 内存 mock；无需 Rust 后端，共 {SCENARIOS.length} 个场景
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <Segmented<"light" | "dark">
            label="预览主题"
            options={[
              { value: "light", label: "钛瓷白" },
              { value: "dark", label: "曜石黑" },
            ]}
            value={theme}
            onChange={setTheme}
          />
          <Segmented<AccentPreset>
            label="单一信号色"
            options={ACCENT_ORDER.map((value) => ({
              value,
              label: ACCENT_META[value].label.slice(0, 2),
            }))}
            value={accent}
            onChange={setAccent}
          />
          <Button
            variant={contrast ? "secondary" : "ghost"}
            size="sm"
            aria-pressed={contrast}
            onClick={() => setContrast((value) => !value)}
          >
            高对比
          </Button>
          <Button
            variant={colorVision ? "secondary" : "ghost"}
            size="sm"
            aria-pressed={colorVision}
            onClick={() => setColorVision((value) => !value)}
          >
            色弱
          </Button>
          <Button
            variant={reduceMotion ? "secondary" : "ghost"}
            size="sm"
            aria-pressed={reduceMotion}
            onClick={() => setReduceMotion((value) => !value)}
          >
            减少动效
          </Button>
          <IconButton label="重放当前场景" onClick={replay}>
            <RotateCcw size={17} aria-hidden />
          </IconButton>
        </div>
      </header>

      <div className="flex min-h-0 flex-1">
        <aside className="w-60 shrink-0 overflow-y-auto border-r border-line p-3">
          {GROUPS.map((group) => (
            <section key={group} className="mb-4">
              <h2 className="t-micro px-2 py-1 text-ink-3">{group}</h2>
              <div className="space-y-0.5">
                {SCENARIOS.filter((item) => item.group === group).map((item) => {
                  const active = item.id === scenario.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      aria-current={active ? "page" : undefined}
                      onClick={() => select(item)}
                      className={cn(
                        "flex h-9 w-full items-center rounded-control border px-2.5 text-left t-caption transition-colors",
                        "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
                        active
                          ? "border-line bg-sunken text-ink"
                          : "border-transparent text-ink-2 hover:bg-sunken hover:text-ink",
                      )}
                    >
                      {item.label}
                    </button>
                  );
                })}
              </div>
            </section>
          ))}
        </aside>

        <main className="min-w-0 flex-1 overflow-auto p-6">
          <div className="mb-3 flex items-baseline justify-between gap-3">
            <p className="t-caption text-ink-2">
              {scenario.group} · <span className="text-ink">{scenario.label}</span>
            </p>
            <p className="num t-micro text-ink-3">
              {scenario.width} × {scenario.height ?? "auto"}
            </p>
          </div>

          <div
            className={cn(
              "inline-block",
              scenario.floating ? "rounded-card bg-sunken p-4" : "",
            )}
          >
            <div
              className={cn(
                scenario.floating
                  ? ""
                  : "overflow-hidden rounded-card border border-line bg-canvas",
              )}
              style={{ width: scenario.width, height: scenario.height ?? undefined }}
            >
              <Providers
                key={`${scenario.id}-${nonce}`}
                windowKind="preview"
                appearanceOverride={appearance}
              >
                {scenario.render()}
              </Providers>
            </div>
          </div>

          <p className="t-micro mt-4 max-w-[46rem] text-ink-3">
            交互说明：捕获窗可直接输入并用回车提交；主窗口可开始计时、拆解、记录；所有数据只存在内存，刷新即重置。
          </p>
        </main>
      </div>
    </div>
  );
}

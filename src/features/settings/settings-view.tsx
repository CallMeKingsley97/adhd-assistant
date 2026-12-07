import { AnimatePresence, motion } from "motion/react";
import { Volume2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";

import { PrivacyNotice } from "../../components/privacy-notice";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { cn } from "../../components/ui/cn";
import { Field } from "../../components/ui/field";
import { TextInput } from "../../components/ui/input";
import { Segmented } from "../../components/ui/segmented";
import { Toggle } from "../../components/ui/switch";
import { TONE_META } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type {
  AsrMode,
  CloseBehavior,
  ConsentId,
  MotionPreference,
  SettingsPatch,
  ThemeMode,
  ToneStyle,
} from "../../lib/ipc";
import { SPRING_SNAPPY, SPRING_UI } from "../../lib/motion";
import {
  ACCENT_META,
  ACCENT_ORDER,
  playCelebrationChord,
  playTactileClick,
  useSensoryPrefs,
} from "../../lib/sensory";
import { trayCopy } from "../../lib/tray-copy";
import { useSettingsStore } from "../../store/settings.store";
import { useUiStore } from "../../store/ui.store";
import { LlmProfilesSection } from "./llm-profiles-section";
import { PrivacyView } from "./privacy-view";

type Tab = "general" | "privacy";

export interface SettingsViewProps {
  initialTab?: Tab;
}

function Section({
  index,
  code,
  title,
  description,
  children,
}: {
  index: string;
  code: string;
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <Card className="overflow-hidden p-0">
      <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line bg-sunken/60 px-5 py-3.5">
        <div className="flex items-baseline gap-2.5">
          <span className="font-mono text-[11px] font-semibold text-action">{index}</span>
          <h2 className="t-h2 text-ink">{title}</h2>
        </div>
        <span className="font-mono text-[10px] tracking-[0.14em] text-ink-3 uppercase">{code}</span>
      </div>
      <div className="p-5">
        {description ? <p className="t-caption mb-4 text-ink-2">{description}</p> : null}
        <div className="space-y-4">{children}</div>
      </div>
    </Card>
  );
}

/** 设置窗（MONO PULSE 控制台风格）：所有改动即时生效；涉及云端的开关先问同意。 */
export function SettingsView({ initialTab = "general" }: SettingsViewProps) {
  const settings = useSettingsStore((state) => state.settings);
  const consents = useSettingsStore((state) => state.consents);
  const patch = useSettingsStore((state) => state.patch);
  const openConsent = useUiStore((state) => state.openConsent);
  const { accent, soundEnabled, setAccent, setSound } = useSensoryPrefs();
  const [tab, setTab] = useState<Tab>(initialTab);
  const [captureKey, setCaptureKey] = useState("");
  const [barKey, setBarKey] = useState("");
  const [dayClose, setDayClose] = useState("");
  const copy = trayCopy();

  useEffect(() => {
    if (!settings) return;
    setCaptureKey(settings.hotkeyCapture);
    setBarKey(settings.hotkeyBarToggle);
    setDayClose(settings.dayCloseTime);
  }, [settings]);

  if (!settings) {
    return <p className="t-body py-10 text-center text-ink-2">正在读取设置…</p>;
  }

  async function save(patchValue: SettingsPatch): Promise<boolean> {
    try {
      await patch(patchValue);
      return true;
    } catch (caught) {
      useUiStore.getState().showToast(errorMessage(caught));
      return false;
    }
  }

  function askConsent(consentId: ConsentId, onGranted: () => void): void {
    openConsent(consentId, (granted) => {
      if (granted) onGranted();
    });
  }

  function onCloudChange(next: boolean): void {
    if (!next) {
      void save({ cloudLlmEnabled: false });
      return;
    }
    if (consents.cloud_llm?.granted === true) {
      void save({ cloudLlmEnabled: true });
      return;
    }
    askConsent("cloud_llm", () => {
      void save({ cloudLlmEnabled: true });
    });
  }

  function onAsrChange(next: AsrMode): void {
    if (next === "local") {
      void save({ asrMode: "local" });
      return;
    }
    if (consents.cloud_asr?.granted === true) {
      void save({ asrMode: "cloud" });
      return;
    }
    askConsent("cloud_asr", () => {
      void save({ asrMode: "cloud" });
    });
  }

  function onTelemetryChange(next: boolean): void {
    if (!next) {
      void save({ telemetryEnabled: false });
      return;
    }
    if (consents.telemetry?.granted === true) {
      void save({ telemetryEnabled: true });
      return;
    }
    askConsent("telemetry", () => {
      void save({ telemetryEnabled: true });
    });
  }

  function commitHotkey(which: "capture" | "bar"): void {
    const latest = useSettingsStore.getState().settings;
    if (!latest) return;
    const value = (which === "capture" ? captureKey : barKey).trim();
    const current = which === "capture" ? latest.hotkeyCapture : latest.hotkeyBarToggle;
    if (!value || value === current) return;
    if (!value.includes("+")) {
      useUiStore.getState().showToast("快捷键需要包含修饰键，例如 Alt+Shift+Space。");
      if (which === "capture") setCaptureKey(current);
      else setBarKey(current);
      return;
    }
    void save(which === "capture" ? { hotkeyCapture: value } : { hotkeyBarToggle: value }).then(
      (ok) => {
        if (ok) useUiStore.getState().showToast("快捷键已保存。");
      },
    );
  }

  function commitDayClose(): void {
    const latest = useSettingsStore.getState().settings;
    if (!latest) return;
    if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(dayClose)) {
      useUiStore.getState().showToast("日终时间需要是 HH:MM。");
      setDayClose(latest.dayCloseTime);
      return;
    }
    if (dayClose === latest.dayCloseTime) return;
    void save({ dayCloseTime: dayClose });
  }

  const isDarkPreview =
    settings.theme === "dark" ||
    (settings.theme === "auto" &&
      typeof document !== "undefined" &&
      document.documentElement.dataset.theme === "dark");

  return (
    <div className="settings-page">
      {/* 顶部仪表盘抬头 */}
      <header className="flex flex-wrap items-end justify-between gap-4 border-b border-line pb-5">
        <div>
          <div className="flex items-center gap-2">
            <span className="h-2 w-2 rounded-full bg-action shadow-[0_0_8px_var(--action)]" aria-hidden />
            <p className="eyebrow text-action">SYSTEM PREFERENCES · MONO PULSE</p>
          </div>
          <h1 className="editorial-title mt-1.5 text-ink">让这里更贴合你的节奏。</h1>
          <p className="t-caption mt-1.5 text-ink-2">
            所有偏好即时生效，仅保存在本机并跨窗口同步。
          </p>
        </div>

        {/* 胶囊式分区切换 */}
        <div
          role="tablist"
          aria-label="设置分区"
          className="inline-flex items-center gap-1 rounded-pill border border-line-strong bg-surface p-1 shadow-card"
        >
          {(
            [
              ["general", "通用"],
              ["privacy", "隐私与数据"],
            ] as Array<[Tab, string]>
          ).map(([value, label]) => {
            const active = tab === value;
            return (
              <button
                key={value}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => {
                  playTactileClick(540);
                  setTab(value);
                }}
                className={cn(
                  "pressable relative isolate h-9 rounded-pill px-4 t-caption font-medium transition-colors",
                  active ? "text-[var(--action-fg)] font-semibold" : "text-ink-2 hover:text-ink",
                )}
              >
                {active ? (
                  <motion.span
                    layoutId="settings-tab-pill"
                    transition={SPRING_SNAPPY}
                    aria-hidden
                    className="absolute inset-0 -z-10 rounded-pill bg-action shadow-[inset_0_1px_0_rgba(255,255,255,0.22)]"
                  />
                ) : null}
                {label}
              </button>
            );
          })}
        </div>
      </header>

      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={tab}
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -4 }}
          transition={SPRING_UI}
        >
          {tab === "general" ? (
            <div className="mt-6 space-y-4">
              <Section
                index="01"
                code="APPEARANCE & SENSORY"
                title="外观与感官"
                description="92% 纯粹建筑黑白灰 + 唯一信号色，改动即时同步到主窗、悬浮条与捕获窗。"
              >
                <div>
                  <p className="t-caption mb-1.5 text-ink-2">明暗主题</p>
                  <Segmented<ThemeMode>
                    label="主题"
                    options={[
                      { value: "auto", label: "跟随系统" },
                      { value: "light", label: "钛瓷白" },
                      { value: "dark", label: "曜石黑" },
                    ]}
                    value={settings.theme}
                    onChange={(next) => {
                      playTactileClick(520);
                      void save({ theme: next });
                    }}
                  />
                </div>

                {/* 单一信号色选择 */}
                <div>
                  <p className="t-caption mb-2 text-ink-2">单一信号色（全站克制单色）</p>
                  <div role="radiogroup" aria-label="单一信号色" className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                    {ACCENT_ORDER.map((preset) => {
                      const meta = ACCENT_META[preset];
                      const active = accent === preset;
                      const swatch = isDarkPreview ? meta.swatchDark : meta.swatchLight;
                      return (
                        <button
                          key={preset}
                          type="button"
                          role="radio"
                          aria-checked={active}
                          onClick={() => {
                            setAccent(preset);
                            playTactileClick(640);
                          }}
                          className={cn(
                            "pressable flex items-start gap-2.5 rounded-control border p-3 text-left transition-colors",
                            active
                              ? "border-action bg-action-soft"
                              : "border-line bg-surface hover:border-line-strong hover:bg-sunken/60",
                          )}
                        >
                          <span
                            aria-hidden
                            className="mt-1 h-3 w-3 shrink-0 rounded-full border border-black/15"
                            style={{ backgroundColor: swatch }}
                          />
                          <span className="min-w-0">
                            <span className="t-caption block font-semibold text-ink">{meta.label}</span>
                            <span className="t-micro mt-0.5 block text-ink-3">{meta.hint}</span>
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* 合成音效开关与试听 */}
                <div className="flex flex-wrap items-center justify-between gap-3 rounded-control border border-line bg-sunken/50 px-3.5 py-2.5">
                  <div className="min-w-0 flex-1">
                    <Toggle
                      label="交互与庆典音效"
                      description="Web Audio 本地合成轻响与破壁和弦，不联网、不加载音频文件。"
                      checked={soundEnabled}
                      onCheckedChange={(next) => {
                        setSound(next);
                        if (next) playTactileClick(660);
                      }}
                    />
                  </div>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!soundEnabled}
                    onClick={() => playCelebrationChord("breakthrough")}
                  >
                    <Volume2 size={14} aria-hidden />
                    试听庆典和弦
                  </Button>
                </div>

                <div>
                  <p className="t-caption mb-1.5 text-ink-2">字号</p>
                  <Segmented<string>
                    label="字号"
                    options={[
                      { value: "1", label: "标准" },
                      { value: "1.15", label: "大" },
                      { value: "1.3", label: "特大" },
                    ]}
                    value={String(settings.fontScale)}
                    onChange={(next) => void save({ fontScale: Number(next) })}
                  />
                </div>

                <Toggle
                  label="高对比"
                  description="提高文字与边界的对比度，关闭装饰点阵与微晕光。"
                  checked={settings.highContrast}
                  onCheckedChange={(next) => void save({ highContrast: next })}
                />
                <Toggle
                  label="色弱友好"
                  description="状态不只靠颜色区分，同时保留文字、图标与几何符号（● / ◐ / ○）。"
                  checked={settings.colorVisionFriendly}
                  onCheckedChange={(next) => void save({ colorVisionFriendly: next })}
                />
                <div>
                  <p className="t-caption mb-1.5 text-ink-2">动效强度</p>
                  <Segmented<MotionPreference>
                    label="动效"
                    options={[
                      { value: "auto", label: "跟随系统" },
                      { value: "reduce", label: "减少" },
                      { value: "full", label: "完整" },
                    ]}
                    value={settings.reduceMotion}
                    onChange={(next) => void save({ reduceMotion: next })}
                  />
                </div>
              </Section>

              <Section
                index="02"
                code="TONE & EMPATHY"
                title="语气风格"
                description="影响破壁庆典文案、安慰与卡点解药的措辞，不改变核心功能。"
              >
                <Segmented<ToneStyle>
                  label="语气风格"
                  options={(["gentle", "neutral", "direct"] as ToneStyle[]).map((value) => ({
                    value,
                    label: TONE_META[value].label,
                  }))}
                  value={settings.tone}
                  onChange={(next) => {
                    playTactileClick(560);
                    void save({ tone: next });
                  }}
                />
              </Section>

              <Section
                index="03"
                code="INTELLIGENCE & VOICE"
                title="AI 与语音"
                description="涉及云端的步骤都需要单独同意；拒绝时保持本地规则简化模式。"
              >
                <Toggle
                  label="云端 AI"
                  description="把当次文字与计划信息发给你配置的模型；不授权时用本地规则。"
                  checked={settings.cloudLlmEnabled}
                  onCheckedChange={onCloudChange}
                />
                {consents.cloud_llm?.granted !== true ? (
                  <div className="flex items-start justify-between gap-3 rounded-control border border-line bg-sunken/70 p-3">
                    <p className="t-caption text-ink-2">云端 AI 尚未授权，当前步骤由本地规则生成。</p>
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() =>
                        askConsent("cloud_llm", () => {
                          void save({ cloudLlmEnabled: true });
                        })
                      }
                    >
                      去授权
                    </Button>
                  </div>
                ) : null}

                <div>
                  <p className="t-caption mb-1.5 text-ink-2">语音输入</p>
                  <Segmented<AsrMode>
                    label="语音输入方式"
                    options={[
                      { value: "local", label: "本地转写" },
                      { value: "cloud", label: "云端转写" },
                    ]}
                    value={settings.asrMode}
                    onChange={onAsrChange}
                  />
                </div>
                {settings.asrMode === "cloud" && consents.cloud_asr?.granted !== true ? (
                  <p className="t-caption text-ink-2">云端转写未授权，会回到本地转写。</p>
                ) : null}

                <Toggle
                  label="匿名使用统计"
                  description="只含事件名与数值，不含你写的内容。"
                  checked={settings.telemetryEnabled}
                  onCheckedChange={onTelemetryChange}
                />
              </Section>

              <LlmProfilesSection />

              <Section
                index="05"
                code="COMPANION BAR & TRAY"
                title="悬浮条与托盘"
                description={`悬浮胶囊挂在屏幕角落随时陪伴；${copy.settingsDescription}`}
              >
                <Toggle
                  label="显示悬浮条"
                  description="隐藏后仍可用快捷键呼出；计时照常进行。"
                  checked={settings.barVisible}
                  onCheckedChange={(next) => void save({ barVisible: next })}
                />
                <Toggle
                  label="全屏时自动隐藏"
                  description="看视频或演示时让开，退出全屏后自动回来。"
                  checked={settings.hideBarOnFullscreen}
                  onCheckedChange={(next) => void save({ hideBarOnFullscreen: next })}
                />
                <div className="border-t border-line pt-4">
                  <p className="t-caption mb-1.5 text-ink-2">关闭主窗口时</p>
                  <Segmented<CloseBehavior>
                    label="关闭主窗口时"
                    options={[
                      { value: "ask", label: "询问我" },
                      { value: "minimize_to_tray", label: copy.minimizeOption },
                      { value: "quit", label: "退出程序" },
                    ]}
                    value={settings.closeBehavior ?? "ask"}
                    onChange={(next) => void save({ closeBehavior: next })}
                  />
                  <p className="t-micro mt-2 text-ink-3">
                    {`选「${copy.minimizeOption}」后，可在${copy.location}找到图标并重新打开；选「退出程序」会结束本次使用。`}
                  </p>
                </div>
              </Section>

              <Section index="06" code="ALERTS & HOTKEYS" title="提醒与快捷键">
                <Toggle
                  label="允许系统通知"
                  description="默认关闭；开启后只发送你选择的提醒。"
                  checked={settings.notificationsEnabled}
                  onCheckedChange={(next) => void save({ notificationsEnabled: next })}
                />
                <Toggle
                  label="久坐提醒"
                  description="每 45 分钟提示站起来，不显示倒计时。"
                  checked={settings.breakReminderEnabled}
                  onCheckedChange={(next) => void save({ breakReminderEnabled: next })}
                />
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                  <Field label="日终时间（HH:MM）" htmlFor="day-close">
                    <TextInput
                      id="day-close"
                      type="time"
                      className="font-mono"
                      value={dayClose}
                      onChange={(event) => setDayClose(event.target.value)}
                      onBlur={commitDayClose}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") event.currentTarget.blur();
                      }}
                    />
                  </Field>
                  <Field
                    label="记一条的快捷键"
                    htmlFor="hotkey-capture"
                    hint="需要包含修饰键；冲突时会提示。"
                  >
                    <TextInput
                      id="hotkey-capture"
                      className="font-mono"
                      value={captureKey}
                      spellCheck={false}
                      onChange={(event) => setCaptureKey(event.target.value)}
                      onBlur={() => commitHotkey("capture")}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") event.currentTarget.blur();
                      }}
                    />
                  </Field>
                </div>
                <Field label="悬浮条的快捷键" htmlFor="hotkey-bar">
                  <TextInput
                    id="hotkey-bar"
                    className="font-mono"
                    value={barKey}
                    spellCheck={false}
                    onChange={(event) => setBarKey(event.target.value)}
                    onBlur={() => commitHotkey("bar")}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") event.currentTarget.blur();
                    }}
                  />
                </Field>
                <p className="t-micro text-ink-3">
                  年龄模式：
                  {settings.ageGate === "blocked_minor"
                    ? "未成年人保护，计划功能不开放"
                    : settings.ageGate === "adult"
                      ? "成人"
                      : "尚未确认"}
                  。首次启动时确认，不在这里修改。
                </p>
              </Section>

              <div className="px-1 pb-4">
                <PrivacyNotice />
              </div>
            </div>
          ) : (
            <div className="mt-6 pb-4">
              <PrivacyView />
            </div>
          )}
        </motion.div>
      </AnimatePresence>
    </div>
  );
}

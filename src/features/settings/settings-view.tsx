import { AnimatePresence, motion } from "motion/react";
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
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <Card className="p-5">
      <h2 className="t-h2 text-ink">{title}</h2>
      {description ? <p className="t-caption mt-1 text-ink-2">{description}</p> : null}
      <div className="mt-4 space-y-4">{children}</div>
    </Card>
  );
}

/** 设置窗：所有改动即时生效；涉及云端的开关先问同意。 */
export function SettingsView({ initialTab = "general" }: SettingsViewProps) {
  const settings = useSettingsStore((state) => state.settings);
  const consents = useSettingsStore((state) => state.consents);
  const patch = useSettingsStore((state) => state.patch);
  const openConsent = useUiStore((state) => state.openConsent);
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

  return (
    <div className="workspace-page mx-auto w-full max-w-[54rem]">
      <header>
        <p className="eyebrow text-action">MAKE IT YOURS</p>
        <h1 className="editorial-title mt-1 text-ink">让这里更像你的节奏。</h1>
        <p className="t-body mt-2 text-ink-2">改动会自动保存，只影响这台电脑。</p>
      </header>

      <div role="tablist" aria-label="设置分区" className="mt-6 flex gap-2 border-b border-line">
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
              onClick={() => setTab(value)}
              className={cn(
                "pressable relative min-h-11 rounded-control px-4 t-body-strong transition-colors",
                active ? "text-ink" : "text-ink-2 hover:text-ink",
              )}
            >
              {label}
              {active ? (
                <motion.span
                  layoutId="settings-tab-indicator"
                  transition={SPRING_SNAPPY}
                  aria-hidden
                  className="absolute inset-x-2 -bottom-px h-0.5 rounded-full bg-ink"
                />
              ) : null}
            </button>
          );
        })}
      </div>

      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={tab}
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -4 }}
          transition={SPRING_UI}
        >

      {tab === "general" ? (
        <div className="mt-5 space-y-4">
          <Section title="语气" description="影响安慰与解药的措辞，不改变功能。">
            <Segmented<ToneStyle>
              label="语气风格"
              options={(["gentle", "neutral", "direct"] as ToneStyle[]).map((value) => ({
                value,
                label: TONE_META[value].label,
              }))}
              value={settings.tone}
              onChange={(next) => void save({ tone: next })}
            />
          </Section>

          <Section title="外观与阅读" description="颜色、字号与动效只在本机生效。">
            <div>
              <p className="t-caption mb-1.5 text-ink-2">主题</p>
              <Segmented<ThemeMode>
                label="主题"
                options={[
                  { value: "auto", label: "跟随系统" },
                  { value: "light", label: "浅色" },
                  { value: "dark", label: "深色" },
                ]}
                value={settings.theme}
                onChange={(next) => void save({ theme: next })}
              />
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
              description="提高文字与边界的对比度。"
              checked={settings.highContrast}
              onCheckedChange={(next) => void save({ highContrast: next })}
            />
            <Toggle
              label="色弱友好"
              description="状态不只靠颜色区分，同时保留文字与图标。"
              checked={settings.colorVisionFriendly}
              onCheckedChange={(next) => void save({ colorVisionFriendly: next })}
            />
            <div>
              <p className="t-caption mb-1.5 text-ink-2">动效</p>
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

          <Section title="AI 与语音" description="涉及云端的步骤都需要单独同意；拒绝时保持简化模式。">
            <Toggle
              label="云端 AI"
              description="把当次文字与计划信息发给你配置的模型；不授权时用本地规则。"
              checked={settings.cloudLlmEnabled}
              onCheckedChange={onCloudChange}
            />
            {consents.cloud_llm?.granted !== true ? (
              <div className="flex items-start justify-between gap-3 rounded-control bg-sunken p-3">
                <p className="t-caption text-ink-2">云端 AI 尚未授权，当前步骤由本地规则生成。</p>
                <Button
                  variant="ghost"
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

          <Section title="悬浮条" description="一直挂在屏幕角落的那条。随时可以隐藏，不影响计时。">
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
          </Section>

          <Section title="关闭与托盘" description={copy.settingsDescription}>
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
            <p className="t-micro text-ink-3">
              {`选「${copy.minimizeOption}」后，可在${copy.location}找到图标并重新打开；选「退出程序」会结束本次使用。`}
            </p>
          </Section>

          <Section title="提醒与快捷键">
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
            <Field label="日终时间（HH:MM）" htmlFor="day-close">
              <TextInput
                id="day-close"
                type="time"
                className="w-40"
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

          <div className="px-1 pb-6">
            <PrivacyNotice />
          </div>
        </div>
      ) : (
        <div className="mt-4 pb-6">
          <PrivacyView />
        </div>
      )}
        </motion.div>
      </AnimatePresence>
    </div>
  );
}

import { useDataGuard } from "../../store/data.store";
import { Archive, CornerDownLeft, ListTree, PenLine, Play, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";

import { AiBadge } from "../../components/ai-badge";
import { CrisisCard } from "../../components/crisis-card";
import { PrivacyNotice } from "../../components/privacy-notice";
import { Button } from "../../components/ui/button";
import { FloatingCard } from "../../components/ui/card";
import { IconButton } from "../../components/ui/icon-button";
import { Kbd } from "../../components/ui/kbd";
import {
  consentIdFromError,
  errorMessage,
  isConsentRequired,
  isCrisisIntercepted,
} from "../../lib/errors";
import type { CaptureResult, ConsentId, ParsedTask } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { t } from "../../lib/i18n";
import { SPRING_UI } from "../../lib/motion";
import {
  CAPTURE_HEIGHT,
  closeCurrentWindow,
  hideWindow,
  isBrowserDemo,
  moveToMain,
  setCaptureHeight,
} from "../../lib/windows";
import { useUiStore } from "../../store/ui.store";
import { ConsentFlow } from "../settings/consent-flow";const PREVIEW_PARSED: ParsedTask = {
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

type Stage = "input" | "result" | "crisis" | "consent";

export interface CaptureBarProps {
  previewStage?: Stage;
  previewParsed?: ParsedTask;
  autoFocus?: boolean;
}

/**
 * 捕获窗：回车落入收件箱，Esc 保存草稿。
 * 提交后 1/2/3 可直接开始、去拆解、先收着。
 */
export function CaptureBar({ previewStage, previewParsed, autoFocus = true }: CaptureBarProps) {
  const isCurrent = useDataGuard();
  const isPreview = previewStage !== undefined;
  const [stage, setStage] = useState<Stage>(previewStage ?? "input");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /**
   * 待同意的项与重试载荷。
   *
   * 捕获窗必须**在窗内**完成同意：它是 560×64 的透明浮窗，全屏 Dialog
   * 的 `fixed inset-0` 以这条细条为视口，弹层会被裁得只剩标题，
   * 按钮点不到，用户永远关不掉。
   */
  const [pendingConsent, setPendingConsent] = useState<{
    consentId: ConsentId;
    text: string;
  } | null>(null);
  const [result, setResult] = useState<CaptureResult | null>(
    previewStage === "result"
      ? {
          taskId: "preview",
          parsed: previewParsed ?? PREVIEW_PARSED,
          mode: (previewParsed ?? PREVIEW_PARSED).inference,
          latencyMs: 0,
        }
      : null,
  );
  const inputRef = useRef<HTMLInputElement>(null);
  const resultPrimaryRef = useRef<HTMLButtonElement>(null);
  const busyRef = useRef(false);
  const startedTaskRef = useRef<string | null>(null);

  useEffect(() => {
    if (isPreview) return undefined;
    let alive = true;
    ipc
      .captureDraftGet()
      .then((draft) => {
        if (alive && isCurrent() && draft?.text) setText(draft.text);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [isPreview, isCurrent]);

  useEffect(() => {
    if (stage !== "input") return;
    const target = inputRef.current;
    if (!target) return;
    if (autoFocus && !isPreview) target.focus();
  }, [stage, autoFocus, isPreview]);

  useEffect(() => {
    if (stage !== "result" || isPreview || busy) return;
    // 输入框卸载后焦点会落回 body；把焦点放到主操作，保证 1/2/3 与 Esc 可用。
    resultPrimaryRef.current?.focus();
  }, [stage, isPreview, busy]);

  function previewHint(): void {
    useUiStore.getState().showToast("这是静态预览；启动应用后可执行。");
  }

  function beginAction(): boolean {
    if (!isCurrent() || busyRef.current) return false;
    busyRef.current = true;
    setBusy(true);
    return true;
  }

  function finishAction(): void {
    busyRef.current = false;
    setBusy(false);
  }

  async function resetConsumedResult(): Promise<void> {
    if (!isCurrent()) return;
    setStage("input");
    setResult(null);
    setText("");
    setError(null);
    startedTaskRef.current = null;
    await setCaptureHeight(CAPTURE_HEIGHT.input);
  }

  async function submit(raw?: string): Promise<void> {
    if (busyRef.current) return;
    const value = (raw ?? text).trim();
    if (value.length < 2) {
      setError(t("capture.tooShort"));
      return;
    }
    if (isPreview) {
      previewHint();
      return;
    }
    if (!beginAction()) return;
    setError(null);
    try {
      const response = await ipc.captureSubmit({ text: value, source: "hotkey", locale: "zh-CN" });
      if (!isCurrent()) return;
      setResult(response);
      setText("");
      setStage("result");
    } catch (caught) {
      if (!isCurrent()) return;
      if (isCrisisIntercepted(caught)) {
        setStage("crisis");
      } else if (isConsentRequired(caught)) {
        // 在窗内展开同意卡（窗口会被加高），不走全屏 Dialog。
        const consentId = consentIdFromError(caught) ?? "sensitive_health";
        setPendingConsent({ consentId, text: value });
        setStage("consent");
        await setCaptureHeight(CAPTURE_HEIGHT.consent);
      } else {
        setError(errorMessage(caught));
      }
    } finally {
      if (isCurrent()) finishAction();
    }
  }

  /** 同意卡回退：回到输入态，保留用户原文，窗口收回输入高度。 */
  async function leaveConsent(): Promise<void> {
    setPendingConsent(null);
    setStage("input");
    if (!isPreview) await setCaptureHeight(CAPTURE_HEIGHT.input);
  }

  function onConsentDecided(granted: boolean): void {
    const pending = pendingConsent;
    setPendingConsent(null);
    if (!pending) return;
    if (granted) {
      // 重新提交：窗口先收回输入高度，避免结果卡出现时留下空白。
      setStage("input");
      void setCaptureHeight(CAPTURE_HEIGHT.input)
        .then(() => {
          if (isCurrent()) void submit(pending.text);
        })
        .catch(() => {
          // 调整高度失败不该吞掉用户刚刚做出的同意：照常重试提交。
          if (isCurrent()) void submit(pending.text);
        });
      return;
    }
    setStage("input");
    setError("好的，保持简化模式。需要时可以在设置里再授权。");
    if (!isPreview) void setCaptureHeight(CAPTURE_HEIGHT.input).catch(() => undefined);
  }

  async function startNow(): Promise<void> {
    if (!result || busyRef.current) return;
    if (isPreview) {
      previewHint();
      return;
    }
    const minutes = Math.max(1, result.parsed.nextStep.estMin || 1);
    if (!beginAction()) return;
    try {
      // 会话启动与窗口交接不是同一事务；交接失败时只重试显示主窗。
      if (startedTaskRef.current !== result.taskId) {
        await ipc.sessionStart(result.taskId, 0, minutes);
        if (!isCurrent()) return;
        startedTaskRef.current = result.taskId;
      }
      if (!isCurrent()) return;
      await moveToMain({ demoStart: String(minutes) });
      if (!isCurrent()) return;
      await resetConsumedResult();
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) finishAction();
    }
  }

  async function adjust(): Promise<void> {
    if (!result || busyRef.current) return;
    if (isPreview) {
      previewHint();
      return;
    }
    if (!beginAction()) return;
    try {
      // 把 taskId 一起交给主窗，打开这一条任务的拆解面板。
      await moveToMain({ demoBreakdown: "1", taskId: result.taskId });
      if (!isCurrent()) return;
      await resetConsumedResult();
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) finishAction();
    }
  }

  async function keep(): Promise<void> {
    if (busyRef.current) return;
    if (isPreview) {
      previewHint();
      return;
    }
    if (!beginAction()) return;
    try {
      await resetConsumedResult();
      if (!isCurrent()) return;
      if (isBrowserDemo()) closeCurrentWindow();
      else await hideWindow("capture");
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) finishAction();
    }
  }

  async function dismissCapture(): Promise<void> {
    if (busyRef.current) return;
    if (isPreview) {
      previewHint();
      return;
    }

    if (!beginAction()) return;
    try {
      if (stage === "result") {
        await resetConsumedResult();
      } else {
        const value = text.trim();
        if (value) {
          try {
            await ipc.captureDraftSave({ text: value, updatedAt: new Date().toISOString() });
          } catch {
            // 保存失败不阻止关闭。
          }
        }
      }

      if (!isCurrent()) return;
      if (isBrowserDemo()) closeCurrentWindow();
      else await hideWindow("capture");
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) finishAction();
    }
  }

  async function handleEscape(): Promise<void> {
    if (busyRef.current) return;
    if (stage === "result") {
      if (!beginAction()) return;
      try {
        await resetConsumedResult();
      } catch (caught) {
        if (!isCurrent()) return;
        useUiStore.getState().showToast(errorMessage(caught));
      } finally {
        if (isCurrent()) finishAction();
      }
      return;
    }
    if (stage === "crisis" || isPreview) return;
    if (!beginAction()) return;
    const value = text.trim();
    try {
      try {
        if (value) {
          await ipc.captureDraftSave({ text: value, updatedAt: new Date().toISOString() });
          if (!isCurrent()) return;
          useUiStore.getState().showToast(t("capture.draftSaved"));
        }
      } catch {
        // 草稿保存失败不阻塞关闭。
      }
      if (!isCurrent()) return;
      if (isBrowserDemo()) closeCurrentWindow();
      else await hideWindow("capture");
    } catch (caught) {
      if (!isCurrent()) return;
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      if (isCurrent()) finishAction();
    }
  }

  function handleRootKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    if (event.key === "Escape") {
      event.preventDefault();
      void handleEscape();
      return;
    }
    if (stage !== "result" || event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === "1") {
      event.preventDefault();
      void startNow();
    } else if (event.key === "2") {
      event.preventDefault();
      void adjust();
    } else if (event.key === "3") {
      event.preventDefault();
      void keep();
    }
  }

  if (stage === "crisis") {
    return (
      <div className="anim-capture" onKeyDown={handleRootKeyDown}>
        <CrisisCard
          compact
          className="w-full"
          onDismiss={() => {
            setStage(isPreview ? "crisis" : "input");
            setError(null);
            setText("");
            // 后端把窗口加到了危机卡高度；关掉卡就收回去，
            // 否则会留下一大片空白窗口。
            void setCaptureHeight(CAPTURE_HEIGHT.input);
          }}
        />
      </div>
    );
  }

  if (stage === "consent" && pendingConsent) {
    return (
      <div
        className="anim-capture"
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            void leaveConsent();
          }
        }}
      >
        <FloatingCard className="w-full overflow-hidden rounded-[18px] border-line-strong">
          <div className="flex max-h-[calc(100vh-12px)] flex-col gap-2 overflow-y-auto p-3.5">
            <div className="flex items-center justify-between gap-2">
              <p className="t-caption font-medium text-ink">需要你的同意</p>
              <IconButton
                label="先不授权，返回输入"
                onClick={() => void leaveConsent()}
                className="h-7 w-7 rounded-full hover:bg-sunken/80"
              >
                <X size={14} aria-hidden />
              </IconButton>
            </div>
            {/* 不传 embedded：它会加第二层边框和内边距。外层 FloatingCard
                已经是唯一的卡片容器，这里只要内容本身。 */}
            <ConsentFlow
              consentId={pendingConsent.consentId}
              granted={false}
              onDecided={onConsentDecided}
            />
          </div>
        </FloatingCard>
      </div>
    );
  }

  const parsed = result?.parsed;

  return (
    <div className="anim-capture" onKeyDown={handleRootKeyDown}>
      <FloatingCard className="w-full overflow-hidden rounded-[18px] border-line-strong">
        <AnimatePresence mode="wait" initial={false}>
          {stage === "input" ? (
            <motion.div
              key="input"
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={SPRING_UI}
              className="flex h-[62px] items-center gap-2.5 px-2.5"
            >
              <label className="flex h-[46px] min-w-0 flex-1 cursor-text items-center gap-2.5 rounded-[12px] px-2 transition-all focus-within:bg-surface/90 focus-within:shadow-[inset_0_1px_0_var(--highlight-top),0_0_0_1.5px_var(--focus-ring)]">
                <span className="grid size-8 shrink-0 place-items-center rounded-[10px] border border-action/30 bg-action-soft text-action">
                  <PenLine size={15} aria-hidden />
                </span>
                <span className="sr-only">记下脑中这件事</span>
                <input
                  ref={inputRef}
                  value={text}
                  disabled={busy}
                  placeholder={t("capture.placeholder")}
                  className="h-full min-w-0 flex-1 border-0 bg-transparent text-[15.5px] font-medium tracking-[-0.01em] text-ink caret-action outline-none placeholder:font-normal placeholder:text-ink-3"
                  onChange={(event) => {
                    setText(event.target.value);
                    setError(null);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                      event.preventDefault();
                      void submit();
                    }
                  }}
                />
              </label>
              <PrivacyNotice compact className="hidden shrink-0 min-[470px]:flex" />
              <IconButton
                label={text.trim() ? "保存草稿并关闭" : "关闭记一条"}
                onClick={() => void dismissCapture()}
                className="h-10 w-10 rounded-full hover:bg-sunken/80"
              >
                <X size={16} aria-hidden />
              </IconButton>
              <button
                type="button"
                disabled={busy || text.trim().length < 2}
                onClick={() => void submit()}
                className="pressable inline-flex h-[44px] shrink-0 items-center justify-center gap-1.5 rounded-[12px] bg-action px-4 t-caption font-semibold whitespace-nowrap text-[var(--action-fg)] shadow-[inset_0_1px_0_rgb(255_255_255/0.22),0_4px_12px_rgba(0,0,0,0.22)] transition-colors enabled:hover:bg-action-hover disabled:bg-sunken disabled:text-ink-3 disabled:shadow-none"
              >
                <CornerDownLeft size={14} aria-hidden />
                记下
              </button>
            </motion.div>
          ) : null}

          {stage === "result" && parsed ? (
            <motion.div
              key="result"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={SPRING_UI}
              className="bg-bg-rail/60 px-3.5 py-2.5"
            >
              <div className="flex items-center gap-2">
                <p className="t-body-strong min-w-0 truncate text-ink">{parsed.title}</p>
                <AiBadge mode={parsed.inference} />
                <span className="num ml-auto shrink-0 rounded-pill border border-action/30 bg-action-soft px-2 py-0.5 font-mono t-micro font-semibold text-action">
                  {String(parsed.nextStep.estMin).padStart(2, "0")} MIN
                </span>
                <IconButton
                  label="关闭，任务已收进待处理箱"
                  onClick={() => void dismissCapture()}
                  className="h-8 w-8 rounded-full hover:bg-sunken/80"
                >
                  <X size={15} aria-hidden />
                </IconButton>
              </div>
              <div className="mt-2 flex items-center gap-2 rounded-[10px] border border-line/85 bg-surface/85 px-2.5 py-1.5 shadow-[inset_0_1px_0_var(--highlight-top)]">
                <span className="shrink-0 rounded-chip bg-action-soft px-1.5 py-0.5 t-micro font-medium text-action">
                  下一步
                </span>
                <p className="t-caption min-w-0 truncate text-ink-2">{parsed.nextStep.action}</p>
              </div>
              <div className="mt-2.5 grid grid-cols-3 gap-2">
                <Button
                  ref={resultPrimaryRef}
                  variant="primary"
                  className="h-10 px-2"
                  disabled={busy}
                  onClick={() => void startNow()}
                >
                  <Play size={14} aria-hidden />
                  开始做
                  <Kbd className="border-white/25 bg-white/15 text-[var(--action-fg)]">1</Kbd>
                </Button>
                <Button
                  variant="secondary"
                  className="h-10 px-2"
                  disabled={busy}
                  onClick={() => void adjust()}
                >
                  <ListTree size={14} aria-hidden />
                  改一下
                  <Kbd>2</Kbd>
                </Button>
                <Button
                  variant="ghost"
                  className="h-10 px-2"
                  disabled={busy}
                  onClick={() => void keep()}
                >
                  <Archive size={14} aria-hidden />
                  先收着
                  <Kbd>3</Kbd>
                </Button>
              </div>
            </motion.div>
          ) : null}
        </AnimatePresence>

        {error ? (
          <p role="alert" className="px-3.5 pb-2 t-caption text-ink">
            {error}
          </p>
        ) : null}
      </FloatingCard>
    </div>
  );
}

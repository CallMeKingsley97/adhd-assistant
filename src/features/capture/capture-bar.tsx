import { Archive, CornerDownLeft, ListTree, PenLine, Play } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";

import { AiBadge } from "../../components/ai-badge";
import { CrisisCard } from "../../components/crisis-card";
import { PrivacyNotice } from "../../components/privacy-notice";
import { Button } from "../../components/ui/button";
import { FloatingCard } from "../../components/ui/card";
import { Kbd } from "../../components/ui/kbd";
import {
  consentIdFromError,
  errorMessage,
  isConsentRequired,
  isCrisisIntercepted,
} from "../../lib/errors";
import type { CaptureResult, ParsedTask } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { t } from "../../lib/i18n";
import {
  CAPTURE_HEIGHT,
  closeCurrentWindow,
  moveToMain,
  setCaptureHeight,
} from "../../lib/windows";
import { useUiStore } from "../../store/ui.store";

const PREVIEW_PARSED: ParsedTask = {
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

type Stage = "input" | "result" | "crisis";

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
  const isPreview = previewStage !== undefined;
  const [stage, setStage] = useState<Stage>(previewStage ?? "input");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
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

  useEffect(() => {
    if (isPreview) return undefined;
    let alive = true;
    ipc
      .captureDraftGet()
      .then((draft) => {
        if (alive && draft?.text) setText(draft.text);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [isPreview]);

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

  async function submit(raw?: string): Promise<void> {
    if (busy) return;
    const value = (raw ?? text).trim();
    if (value.length < 2) {
      setError(t("capture.tooShort"));
      return;
    }
    if (isPreview) {
      previewHint();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const response = await ipc.captureSubmit({ text: value, source: "hotkey", locale: "zh-CN" });
      setResult(response);
      setText("");
      setStage("result");
    } catch (caught) {
      if (isCrisisIntercepted(caught)) {
        setStage("crisis");
      } else if (isConsentRequired(caught)) {
        const consentId = consentIdFromError(caught) ?? "sensitive_health";
        useUiStore.getState().openConsent(consentId, (granted) => {
          if (granted) {
            void submit(value);
          } else {
            setError("好的，保持简化模式。需要时可以在设置里再授权。");
          }
        });
      } else {
        setError(errorMessage(caught));
      }
    } finally {
      setBusy(false);
    }
  }

  async function startNow(): Promise<void> {
    if (!result) return;
    if (isPreview) {
      previewHint();
      return;
    }
    const minutes = Math.max(1, result.parsed.nextStep.estMin || 1);
    setBusy(true);
    try {
      await ipc.sessionStart(result.taskId, 0, minutes);
      await moveToMain({ demoStart: String(minutes) });
    } catch (caught) {
      useUiStore.getState().showToast(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function adjust(): Promise<void> {
    if (!result) return;
    if (isPreview) {
      previewHint();
      return;
    }
    // 把 taskId 一起交给主窗：主窗据此打开**这一条**的拆解面板，
    // 而不是自己猜「第一个 ready 的任务」。
    await moveToMain({ demoBreakdown: "1", taskId: result.taskId });
  }

  async function keep(): Promise<void> {
    if (isPreview) {
      previewHint();
      return;
    }
    setStage("input");
    setResult(null);
    setText("");
    closeCurrentWindow();
  }

  async function handleEscape(): Promise<void> {
    if (stage === "result") {
      setStage("input");
      setResult(null);
      // 后端把窗口加高到结果卡尺寸；回输入态必须收回去，
      // 否则结果区消失后留下一大片空白。
      void setCaptureHeight(CAPTURE_HEIGHT.input);
      return;
    }
    if (stage === "crisis" || isPreview) return;
    const value = text.trim();
    try {
      if (value) {
        await ipc.captureDraftSave({ text: value, updatedAt: new Date().toISOString() });
        useUiStore.getState().showToast(t("capture.draftSaved"));
      }
    } catch {
      // 草稿保存失败不阻塞关闭。
    }
    closeCurrentWindow();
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

  const parsed = result?.parsed;

  return (
    <div className="anim-capture" onKeyDown={handleRootKeyDown}>
      <FloatingCard className="w-full overflow-hidden">
        {stage === "input" ? (
          <div className="flex h-16 items-center gap-2.5 px-3">
            <PenLine size={17} aria-hidden className="shrink-0 text-ink-3" />
            <input
              ref={inputRef}
              value={text}
              disabled={busy}
              aria-label="记下脑中这件事"
              placeholder={t("capture.placeholder")}
              className="h-full min-w-0 flex-1 border-0 bg-transparent t-body text-ink placeholder:text-ink-3 focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-inset"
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
            <PrivacyNotice compact className="hidden min-[470px]:flex" />
            <Button
              variant="primary"
              size="sm"
              disabled={busy || text.trim().length < 2}
              onClick={() => void submit()}
              className="shrink-0"
            >
              <CornerDownLeft size={15} aria-hidden />
              记下
            </Button>
          </div>
        ) : null}

        {stage === "result" && parsed ? (
        <div className="bg-bg-rail px-3 py-3">
            <div className="flex items-center gap-2">
              <p className="t-body-strong min-w-0 truncate text-ink">{parsed.title}</p>
              <AiBadge mode={parsed.inference} />
              <span className="num ml-auto shrink-0 t-micro text-ink-3">
                约 {parsed.nextStep.estMin} 分钟
              </span>
            </div>
            <p className="t-micro mt-0.5 min-w-0 truncate text-ink-2">{parsed.nextStep.action}</p>
            <div className="mt-2 grid grid-cols-3 gap-2">
              <Button
                ref={resultPrimaryRef}
                variant="primary"
                className="h-12 px-2"
                disabled={busy}
                onClick={() => void startNow()}
              >
                <Play size={14} aria-hidden />
                开始做
                <Kbd>1</Kbd>
              </Button>
              <Button
                variant="secondary"
                className="h-12 px-2"
                disabled={busy}
                onClick={() => void adjust()}
              >
                <ListTree size={14} aria-hidden />
                改一下
                <Kbd>2</Kbd>
              </Button>
              <Button
                variant="ghost"
                className="h-12 px-2"
                disabled={busy}
                onClick={() => void keep()}
              >
                <Archive size={14} aria-hidden />
                先收着
                <Kbd>3</Kbd>
              </Button>
            </div>
          </div>
        ) : null}

        {error ? (
          <p role="alert" className="px-3 pb-2 t-caption text-ink">
            {error}
          </p>
        ) : null}
      </FloatingCard>
    </div>
  );
}

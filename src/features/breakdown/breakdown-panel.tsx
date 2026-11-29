import { ListTree, RefreshCw, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { AiBadge } from "../../components/ai-badge";
import { StepList } from "../../components/step-list";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { IconButton } from "../../components/ui/icon-button";
import { Segmented } from "../../components/ui/segmented";
import { EVENTS, useAppEvent } from "../../lib/events";
import {
  consentIdFromError,
  errorMessage,
  isConsentRequired,
} from "../../lib/errors";
import type {
  DraftStep,
  Granularity,
  InferenceMode,
  Step,
  Task,
} from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { useSettingsStore } from "../../store/settings.store";
import { useUiStore } from "../../store/ui.store";

const GRANULARITY_OPTIONS = [
  { value: "L1" as const, label: "粗", hint: "3 步以内" },
  { value: "L2" as const, label: "中", hint: "4–6 步" },
  { value: "L3" as const, label: "细", hint: "8–12 步" },
];

/** `breakdown_apply` 接受 nil UUID 表示「这一步是新步骤，请分配 id」。 */
const NIL_UUID = "00000000-0000-0000-0000-000000000000";

function draftsToSteps(taskId: string, drafts: DraftStep[]): Step[] {
  const stamp = Date.now();
  return drafts.map((draft, index) => ({
    id: `draft-${stamp}-${index}`,
    taskId,
    seq: index,
    action: draft.action,
    doneWhen: draft.doneWhen,
    estMin: draft.estMin,
    kind: draft.kind ?? "physical",
    hint: draft.hint ?? null,
    completedAt: null,
  }));
}

export interface BreakdownPanelProps {
  task: Task;
  onClose: () => void;
  onApplied: (task: Task) => void;
  embedded?: boolean;
}

/** 拆解面板：流式显示步骤、可编辑、最多重新生成 3 次。 */
export function BreakdownPanel({ task, onClose, onApplied, embedded = false }: BreakdownPanelProps) {
  const defaultGranularity = task.granularity ?? "L1";
  const [granularity, setGranularity] = useState<Granularity>(defaultGranularity);
  const [steps, setSteps] = useState<Step[]>([]);
  const [inference, setInference] = useState<InferenceMode>(task.inference ?? "rule");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [regenUsed, setRegenUsed] = useState(0);
  const requestRef = useRef<string | null>(null);
  /**
   * 用户是否亲手改过步骤。
   *
   * AI 的 chunk/done 到达时只能覆盖「还没动过」的列表；否则用户在等待期间
   * 改的字会被静默冲掉。
   */
  const editedRef = useRef(false);

  function updateSteps(next: Step[]): void {
    editedRef.current = true;
    setSteps(next);
  }

  /** 新一轮拆解：结果会整体替换，先把「已编辑」标记清掉。 */
  function replaceSteps(taskId: string, drafts: DraftStep[]): void {
    editedRef.current = false;
    setSteps(draftsToSteps(taskId, drafts));
  }

  async function cancelCurrent(): Promise<void> {
    const current = requestRef.current;
    if (!current) return;
    requestRef.current = null;
    await ipc.breakdownCancel(current).catch(() => undefined);
  }

  async function begin(nextGranularity: Granularity): Promise<void> {
    await cancelCurrent();
    setLoading(true);
    setError(null);
    setInference("rule");
    try {
      const latest = useSettingsStore.getState();
      const allow = Boolean(latest.settings?.cloudLlmEnabled) &&
        latest.consents.cloud_llm?.granted === true;
      const start = await ipc.breakdownBegin(task.id, nextGranularity, { allowCloud: allow });
      requestRef.current = start.requestId;
      // 规则结果随返回值同步到达；不等事件，界面立刻可用。
      setInference(start.mode);
      replaceSteps(task.id, start.steps);
      setLoading(false);
    } catch (caught) {
      setLoading(false);
      if (isConsentRequired(caught)) {
        const consentId = consentIdFromError(caught) ?? "cloud_llm";
        setError("需要单独同意后才会使用云端；现在也可以用简化模式。");
        useUiStore.getState().openConsent(consentId, () => {
          void begin(nextGranularity);
        });
      } else {
        setError(errorMessage(caught));
      }
    }
  }

  useEffect(() => {
    void begin(defaultGranularity);
    return () => {
      const current = requestRef.current;
      if (current) void ipc.breakdownCancel(current).catch(() => undefined);
      requestRef.current = null;
    };
    // 只在任务切换时重新开始；设置变化不打断编辑。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [task.id]);

  useAppEvent(EVENTS.breakdownChunk, (payload) => {
    if (requestRef.current && payload.requestId !== requestRef.current) return;
    if (!payload.partial.taskId || payload.partial.taskId !== task.id) return;
    requestRef.current = payload.requestId;
    // 用户已经动手改过：保留他的版本，不被增量覆盖。
    if (editedRef.current) return;
    // chunk 携带校验后的全量步骤（不是只有 nextStep），整体替换是安全的。
    if (payload.partial.stepsSoFar.length > 0) {
      setSteps(draftsToSteps(task.id, payload.partial.stepsSoFar));
    }
  });

  useAppEvent(EVENTS.breakdownDone, (payload) => {
    if (requestRef.current && payload.requestId !== requestRef.current) return;
    if (payload.taskId && payload.taskId !== task.id) return;
    requestRef.current = payload.requestId;
    setInference(payload.inference ?? payload.mode ?? "rule");
    setLoading(false);
    // done 携带完整步骤：规则结果已在 `begin` 里渲染，AI 增强到这里才真正覆盖。
    // 用户改过就不覆盖；没有 steps 时退回只用 nextStep 补齐空列表。
    if (payload.steps && payload.steps.length > 0) {
      if (!editedRef.current) setSteps(draftsToSteps(task.id, payload.steps));
    } else if (payload.parsed?.nextStep) {
      setSteps((current) =>
        current.length > 0 ? current : draftsToSteps(task.id, [payload.parsed!.nextStep!]),
      );
    }
  });

  useAppEvent(EVENTS.breakdownFailed, (payload) => {
    if (requestRef.current && payload.requestId !== requestRef.current) return;
    requestRef.current = null;
    setLoading(false);
    setError(
      payload.fallback
        ? "这次没能生成更细的步骤，可以先用简化模式，或再试一次。"
        : "生成没有完成，可以再试一次。",
    );
  });

  async function regenerate(): Promise<void> {
    if (loading || regenUsed >= 3) return;
    await cancelCurrent();
    setRegenUsed((count) => count + 1);
    setLoading(true);
    setError(null);
    try {
      const start = await ipc.breakdownRegenerate(task.id);
      requestRef.current = start.requestId;
      setInference(start.mode);
      replaceSteps(task.id, start.steps);
      setLoading(false);
    } catch (caught) {
      setLoading(false);
      setError(errorMessage(caught));
    }
  }

  async function apply(): Promise<void> {
    const cleaned = steps
      .map((step) => ({
        ...step,
        // 草稿步骤没有真实 UUID：后端以 nil UUID 表示「请生成新 id」。
        // 空串在反序列化阶段就会被拒绝，必须用全零 UUID。
        id: step.id.startsWith("draft-") ? NIL_UUID : step.id,
        action: step.action.trim(),
        doneWhen: (step.doneWhen ?? "").trim(),
      }))
      .filter((step) => step.action.length > 0)
      .map((step, index) => ({ ...step, seq: index }));

    if (cleaned.length === 0) {
      useUiStore.getState().showToast("至少留一个步骤。");
      return;
    }

    setSaving(true);
    setError(null);
    try {
      const updated = await ipc.breakdownApply(task.id, cleaned);
      onApplied(updated);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  const body = (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Segmented
          label="拆解粒度"
          options={GRANULARITY_OPTIONS}
          value={granularity}
          disabled={loading || saving}
          onChange={(next) => {
            setGranularity(next);
            void begin(next);
          }}
        />
        <AiBadge mode={inference} />
      </div>

      {loading && steps.length === 0 ? (
        <div className="space-y-2" aria-label="正在生成步骤" role="status">
          {[0, 1, 2].map((row) => (
            <div key={row} className="h-14 rounded-control bg-sunken" />
          ))}
        </div>
      ) : (
        <StepList steps={steps} onChange={updateSteps} disabled={loading || saving} />
      )}

      {loading && steps.length > 0 ? (
        <p className="t-caption text-ink-3">正在把细节补全…已出现的步骤可以先改。</p>
      ) : null}

      <div className="rounded-control border border-line bg-sunken px-3 py-2">
        <p className="t-caption text-ink-2">
          {regenUsed >= 3
            ? "已经到第 3 次，先用这一组，也可以直接改。"
            : `重新生成还剩 ${3 - regenUsed} 次。改到够用就好。`}
        </p>
      </div>

      {error ? (
        <p role="alert" className="t-caption text-ink">
          {error}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button variant="ghost" onClick={onClose} disabled={saving}>
          取消
        </Button>
        <Button
          variant="secondary"
          disabled={loading || saving || regenUsed >= 3}
          onClick={() => void regenerate()}
        >
          <RefreshCw size={15} aria-hidden />
          重新生成
        </Button>
        <Button
          variant="primary"
          disabled={loading || saving || steps.length === 0}
          onClick={() => void apply()}
        >
          就用这组
        </Button>
      </div>
    </div>
  );

  if (embedded) {
    return (
      <Card className="p-5">
        <div className="mb-3 flex items-start justify-between gap-3">
          <div>
            <div className="flex items-center gap-2">
              <ListTree size={18} aria-hidden className="text-ink-2" />
              <h2 className="t-h2 text-ink">把这一步拆小</h2>
            </div>
            <p className="t-caption mt-0.5 text-ink-2">{task.title}</p>
          </div>
          <IconButton label="关闭拆解" onClick={onClose}>
            <X size={18} aria-hidden />
          </IconButton>
        </div>
        {body}
      </Card>
    );
  }

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent label="把这一步拆小" description={task.title} widthClass="w-[min(94vw,42rem)]">
        {body}
      </DialogContent>
    </Dialog>
  );
}

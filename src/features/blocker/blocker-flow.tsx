import { ArrowLeft, Play, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";

import { AiBadge } from "../../components/ai-badge";
import { BlockerGrid } from "../../components/blocker-grid";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { IconButton } from "../../components/ui/icon-button";
import { BLOCKER_ORDER } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { BlockerOption, BlockerType, Intervention, Task } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { SPRING_UI } from "../../lib/motion";
import { useSessionStore } from "../../store/session.store";
import { useUiStore } from "../../store/ui.store";
import { cn } from "../../components/ui/cn";

type Stage = "choose" | "remedy" | "rest";

const MAX_ROUNDS = 3;

export interface BlockerFlowProps {
  task: Task;
  onClose: () => void;
  embedded?: boolean;
}

/** 卡住流：四选一 → 200ms 内出现的解药 → 只开始这一小步。 */
export function BlockerFlow({ task, onClose, embedded = false }: BlockerFlowProps) {
  const start = useSessionStore((state) => state.start);
  const [options, setOptions] = useState<BlockerOption[]>([]);
  const [stage, setStage] = useState<Stage>("choose");
  const [round, setRound] = useState(0);
  const [intervention, setIntervention] = useState<Intervention | null>(null);
  const [altIndex, setAltIndex] = useState<number | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    ipc
      .blockerOptions(task.id)
      .then((list) => {
        if (alive) setOptions(list);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [task.id]);

  useEffect(() => {
    if (stage !== "choose") return undefined;
    function onKeyDown(event: KeyboardEvent): void {
      if (event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
      const index = Number(event.key) - 1;
      const blocker = BLOCKER_ORDER[index];
      if (!blocker) return;
      event.preventDefault();
      void choose(blocker);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
    // choose 每次渲染都是新引用，这里只依赖阶段与任务。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stage, task.id]);

  async function choose(blocker: BlockerType): Promise<void> {
    if (loading) return;
    setRound((value) => value + 1);
    setStage("remedy");
    setLoading(true);
    setError(null);
    setAltIndex(null);
    try {
      const result = await ipc.blockerApply(task.id, blocker);
      setIntervention(result);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setLoading(false);
    }
  }

  async function begin(): Promise<void> {
    if (!intervention || busy) return;
    const alternative = altIndex !== null ? intervention.alternatives[altIndex] : null;
    const minutes = alternative
      ? alternative.estMin
      : Math.max(1, Math.round((intervention.sessionTemplate ?? intervention.estMin * 60) / 60));
    setBusy(true);
    try {
      await start(task.id, 0, Math.max(1, minutes));
      onClose();
      useUiStore.getState().showToast("只做这一小步。");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  function takeRest(): void {
    onClose();
    useUiStore.getState().showToast("先离开屏幕 10 分钟，喝口水。回来再决定。");
  }

  async function tryTwoMinutes(): Promise<void> {
    setBusy(true);
    try {
      await start(task.id, 0, 2);
      onClose();
      useUiStore.getState().showToast("只做 2 分钟。");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  const action = intervention
    ? altIndex !== null
      ? intervention.alternatives[altIndex]?.action ?? intervention.action
      : intervention.action
    : "";
  const estMin = intervention
    ? altIndex !== null
      ? intervention.alternatives[altIndex]?.estMin ?? intervention.estMin
      : intervention.estMin
    : 0;

  const body =
    stage === "choose" ? (
      <div className="space-y-4">
        <p className="t-caption text-ink-2">不用解释，选一个最接近的就好。</p>
        <BlockerGrid options={options} onSelect={(blocker) => void choose(blocker)} disabled={loading} />
        {error ? (
          <p role="alert" className="t-caption text-ink">
            {error}
          </p>
        ) : null}
        <div className="flex justify-end">
          <Button variant="ghost" onClick={onClose}>
            先不选
          </Button>
        </div>
      </div>
    ) : stage === "rest" ? (
      <div className="space-y-4">
        <div>
          <h3 className="t-h1 text-ink">可能需要先休息</h3>
          <p className="t-body mt-2 text-ink-2">
            这不是失败。先离开屏幕 10 分钟，喝口水，回来再决定要不要继续。
          </p>
          <p className="t-caption mt-2 text-ink-3">已经试了 3 轮，先让大脑停一下。</p>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <Button variant="ghost" onClick={() => setStage("remedy")} disabled={busy}>
            <ArrowLeft size={15} aria-hidden />
            回到刚才那一步
          </Button>
          <div className="flex flex-wrap gap-2">
            <Button variant="secondary" onClick={() => void tryTwoMinutes()} disabled={busy}>
              只做 2 分钟
            </Button>
            <Button variant="primary" onClick={takeRest}>
              先休息一下
            </Button>
          </div>
        </div>
        {error ? (
          <p role="alert" className="t-caption text-ink">
            {error}
          </p>
        ) : null}
      </div>
    ) : (
      <div className="space-y-4">
        {loading || !intervention ? (
          <div className="space-y-3" role="status" aria-label="正在准备一小步">
            <div className="h-8 w-3/4 rounded-control bg-sunken" />
            <div className="h-5 w-full rounded-control bg-sunken" />
            <div className="h-12 w-full rounded-control bg-sunken" />
          </div>
        ) : (
          <div key={`${intervention.blocker}-${altIndex ?? "base"}`} className="anim-remedy space-y-3">
            <div className="flex items-center gap-2">
              <h3 className="t-h1 text-ink">{action}</h3>
              <AiBadge mode={intervention.inference} />
            </div>
            <p className="t-body text-ink-2">{intervention.rationale}</p>
            {intervention.alternatives.length > 0 ? (
              <div className="flex flex-wrap gap-2">
                {intervention.alternatives.map((alternative, index) => (
                  <button
                    key={`${alternative.action}-${index}`}
                    type="button"
                    aria-pressed={altIndex === index}
                    onClick={() => setAltIndex(altIndex === index ? null : index)}
                    className={cn(
                      "pressable h-9 rounded-chip border px-3 t-caption transition-colors",
                      altIndex === index
                        ? "border-ink bg-sunken text-ink"
                        : "border-line bg-surface text-ink-2 hover:bg-sunken",
                    )}
                  >
                    {alternative.action} · {alternative.estMin} 分钟
                  </button>
                ))}
              </div>
            ) : null}
            <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
              {round >= MAX_ROUNDS ? (
                <Button variant="ghost" onClick={() => setStage("rest")} disabled={busy}>
                  先休息一下
                </Button>
              ) : (
                <Button variant="ghost" onClick={() => setStage("choose")} disabled={busy}>
                  <ArrowLeft size={15} aria-hidden />
                  重新选
                </Button>
              )}
              <Button variant="primary" onClick={() => void begin()} disabled={busy}>
                <Play size={15} aria-hidden />
                开始这 {Math.max(1, estMin)} 分钟
              </Button>
            </div>
          </div>
        )}
        {error ? (
          <p role="alert" className="t-caption text-ink">
            {error}
          </p>
        ) : null}
      </div>
    );

  const animatedBody = (
    <AnimatePresence mode="wait" initial={false}>
      <motion.div
        key={stage}
        initial={{ opacity: 0, y: 6 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: -4 }}
        transition={SPRING_UI}
      >
        {body}
      </motion.div>
    </AnimatePresence>
  );

  if (embedded) {
    return (
      <Card className="p-5">
        <div className="mb-3 flex items-start justify-between gap-3">
          <div>
            <h2 className="t-h2 text-ink">
              {stage === "choose" ? "现在卡在哪一步？" : stage === "rest" ? "先休息一下" : "先做这一小步"}
            </h2>
            <p className="t-caption mt-0.5 text-ink-2">{task.title}</p>
          </div>
          <IconButton label="关闭卡住处理" onClick={onClose}>
            <X size={18} aria-hidden />
          </IconButton>
        </div>
        {animatedBody}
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
      <DialogContent
        label={stage === "choose" ? "现在卡在哪一步？" : stage === "rest" ? "先休息一下" : "先做这一小步"}
        description={task.title}
        widthClass="w-[min(94vw,36rem)]"
      >
        {animatedBody}
      </DialogContent>
    </Dialog>
  );
}

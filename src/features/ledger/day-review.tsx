import { useDataGuard } from "../../store/data.store";
import { Heart } from "lucide-react";
import { useState } from "react";

import { AiBadge } from "../../components/ai-badge";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { COMPASSION_TAG_LABEL, EVIDENCE_META, LOW_ENERGY_ENOUGH_COPY } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { CompassionUtterance, DayReview } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { useSettingsStore } from "../../store/settings.store";

/** 回看今天：只陈述事实；“说点有用的”给出可选下一步，不做评价。 */
export function DayReviewCard({ review }: { review: DayReview }) {
  const isCurrent = useDataGuard();
  const settings = useSettingsStore((state) => state.settings);
  const [utterance, setUtterance] = useState<CompassionUtterance | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function ask(): Promise<void> {
    if (!isCurrent() || busy) return;
    setBusy(true);
    setError(null);
    try {
      const result = await ipc.compassionGet({
        tone: settings?.tone ?? "gentle",
        evidence: review.smallest ?? review.evidence[0] ?? null,
        taskTitle: null,
      });
      if (!isCurrent()) return;
      setUtterance(result);
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  const smallestLabel = review.smallest
    ? review.smallest.note?.trim() || EVIDENCE_META[review.smallest.kind].label
    : null;

  return (
    <Card className="overflow-hidden border-action/20 p-0">
      <div className="border-b border-action/15 bg-action-soft/75 px-5 py-4.5">
        <div className="flex items-center gap-2">
          <span className="flex h-7 w-7 items-center justify-center rounded-full bg-surface text-action shadow-sm">
            <Heart size={15} aria-hidden />
          </span>
          <h2 className="editorial-title text-ink">回看今天</h2>
        </div>

        {review.lowEnergy ? (
          <p className="t-body mt-3 text-ink">{LOW_ENERGY_ENOUGH_COPY}</p>
        ) : (
          <p className="t-caption mt-2 text-ink-2">只记录发生了什么，不比较多少。</p>
        )}
      </div>

      <dl className="divide-y divide-line px-5">
        <div className="flex items-baseline justify-between gap-3 py-2.5">
          <dt className="t-caption text-ink-3">今天做了</dt>
          <dd className="num t-body-strong text-ink">{review.kindCount} 件</dd>
        </div>
        <div className="flex items-baseline justify-between gap-3 py-2.5">
          <dt className="t-caption text-ink-3">其中最小的一件</dt>
          <dd className="min-w-0 truncate t-caption text-ink">
            {smallestLabel ?? "今天还没有记录"}
            {review.smallest?.minutes ? (
              <span className="num"> · {review.smallest.minutes} 分钟</span>
            ) : null}
          </dd>
        </div>
        <div className="flex items-baseline justify-between gap-3 py-2.5">
          <dt className="t-caption text-ink-3">明天想留一件什么</dt>
          <dd className="min-w-0 truncate t-caption text-ink-2">
            {review.promptNext?.trim() || "可以先空着"}
          </dd>
        </div>
      </dl>

      <div className="flex items-center gap-2 px-5 pb-5 pt-4">
        <Button variant="primary" disabled={busy} onClick={() => void ask()}>
          {busy ? "正在想…" : utterance ? "再说一句" : "说点有用的"}
        </Button>
        {utterance ? <AiBadge mode={utterance.mode} /> : null}
      </div>

      {error ? (
        <p role="alert" className="t-caption mt-2 text-ink">
          {error}
        </p>
      ) : null}

      {utterance ? (
        <div
          aria-live="polite"
          className="anim-result mx-5 mb-5 rounded-control border border-line bg-sunken p-4"
        >
          <p className="t-body text-ink">{utterance.text}</p>
          <p className="t-micro mt-2 text-ink-3">
            {utterance.structureTags
              .map((tag) => COMPASSION_TAG_LABEL[tag] ?? tag)
              .join(" · ")}
          </p>
        </div>
      ) : null}
    </Card>
  );
}

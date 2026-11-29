import { LifeBuoy } from "lucide-react";

import { CRISIS_COPY } from "../lib/domain";
import { cn } from "./ui/cn";
import { Button } from "./ui/button";
import { Card } from "./ui/card";

export interface CrisisCardProps {
  onDismiss?: () => void;
  compact?: boolean;
  embedded?: boolean;
  showTitle?: boolean;
  className?: string;
}

/**
 * 危机拦截卡：固定文案来自设计文档 §4.4，不随后端或模型变化。
 * 不含任何评判、不提供“解决方案”，只给可立即使用的求助通道。
 */
export function CrisisCard({
  onDismiss,
  compact = false,
  embedded = false,
  showTitle = true,
  className,
}: CrisisCardProps) {
  const body = (
    <>
      {showTitle ? (
        <div className="flex items-center gap-2 text-ink">
          <LifeBuoy size={20} aria-hidden className="text-ink-2" />
          <h2 className="t-h2">先停一下</h2>
        </div>
      ) : null}
      <p className={cn("t-body text-ink", showTitle ? "mt-3" : "", compact ? "" : "leading-relaxed")}>
        {CRISIS_COPY}
      </p>
      <p className="t-caption mt-3 text-ink-3">
        这段提示来自本机关键词检查，你写的内容没有被上传。
      </p>
      {onDismiss ? (
        <div className="mt-5">
          <Button variant="primary" onClick={onDismiss}>
            我明白了，先停一下
          </Button>
        </div>
      ) : null}
    </>
  );

  if (embedded) {
    return (
      <Card role="alert" className={cn("border-line-strong", compact ? "p-4" : "p-6", className)}>
        {body}
      </Card>
    );
  }

  return (
    <Card role="alert" className={cn("surface-float shadow-float", compact ? "p-4" : "p-6", className)}>
      {body}
    </Card>
  );
}

import { LockKeyhole } from "lucide-react";

import { cn } from "./ui/cn";

/** 隐私提示：始终可见、不可关闭，不做成营销文案。 */
export function PrivacyNotice({ compact = false, className }: { compact?: boolean; className?: string }) {
  return (
    <p className={cn("flex gap-1.5 text-ink-3", compact ? "items-center t-micro" : "items-start t-caption", className)}>
      <LockKeyhole size={13} aria-hidden className={cn("shrink-0", !compact && "mt-1")} />
      {compact ? (
        <span title="本机加密保存，不上传原文">
          本机加密<span className="sr-only">保存，不上传原文</span>
        </span>
      ) : (
        <span>原始记录只在本机加密保存；涉及云端的步骤需要你单独同意，拒绝时保持简化模式。</span>
      )}
    </p>
  );
}

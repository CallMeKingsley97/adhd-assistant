import { Cpu, Sparkles } from "lucide-react";

import type { InferenceMode } from "../lib/ipc";
import { cn } from "./ui/cn";

export interface AiBadgeProps {
  mode?: InferenceMode | null;
  className?: string;
}

/**
 * AI / 简化模式标记。不可关闭、不隐藏：
 * 只要文字来自模型就带「AI 辅助」，规则引擎则明确写「简化模式」。
 */
export function AiBadge({ mode, className }: AiBadgeProps) {
  const resolved = mode ?? "rule";
  const isAi = resolved === "ai";
  const Icon = isAi ? Sparkles : Cpu;
  const label = isAi ? "AI 辅助" : resolved === "cached" ? "缓存结果" : "简化模式";
  const title = isAi
    ? "这段文字由 AI 辅助生成；本地规则拆解始终可用。"
    : resolved === "cached"
      ? "这段文字来自上次的 AI 结果缓存，仍按缓存结果标注。"
      : "这段文字由本地规则生成，不联网。";
  return (
    <span
      title={title}
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1 rounded-chip border border-line bg-sunken px-1.5 t-micro font-medium text-ink-2",
        className,
      )}
    >
      <Icon size={11} aria-hidden />
      {label}
    </span>
  );
}

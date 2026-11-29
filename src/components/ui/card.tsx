import type { HTMLAttributes } from "react";

import { cn } from "./cn";

/** 卡片：1px 边线 + 纸面背景；仅浮窗层允许阴影。 */
export function Card({ className, ...rest }: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn("rounded-card border border-line bg-surface", className)}
      {...rest}
    />
  );
}

export function FloatingCard({ className, ...rest }: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        "surface-float rounded-card border border-line shadow-float",
        className,
      )}
      {...rest}
    />
  );
}

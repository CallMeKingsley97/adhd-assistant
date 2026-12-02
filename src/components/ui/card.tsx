import type { HTMLAttributes } from "react";

import { cn } from "./cn";

/** 卡片：1px 边线 + 顶部微高光 + 分层轻阴影；浮窗层使用高透磨砂材质。 */
export function Card({ className, ...rest }: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn("card-surface rounded-card border border-line bg-surface", className)}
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

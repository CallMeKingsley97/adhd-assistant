import { Slot } from "@radix-ui/react-slot";
import { forwardRef, type ButtonHTMLAttributes } from "react";

import { cn } from "./cn";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "ink" | "spotlight";
export type ButtonSize = "sm" | "md" | "icon";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  asChild?: boolean;
}

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    "bg-action text-[var(--action-fg)] shadow-[inset_0_1px_0_rgb(255_255_255/0.22),0_1px_2px_#261a2a1f] hover:bg-action-hover",
  secondary:
    "border border-line-strong bg-surface text-ink shadow-[inset_0_1px_0_var(--highlight-top),0_1px_2px_#261a2a0a] hover:bg-sunken",
  ghost: "text-ink-2 hover:bg-sunken/80 hover:text-ink",
  ink: "bg-ink text-canvas shadow-[inset_0_1px_0_rgb(255_255_255/0.14)] hover:bg-ink-2",
  spotlight:
    "bg-spotlight-accent text-spotlight-deep shadow-[inset_0_1px_0_rgb(255_255_255/0.4),0_2px_8px_#00000024] hover:bg-spotlight-hover",
};

const SIZES: Record<ButtonSize, string> = {
  sm: "h-9 px-3.5 t-caption",
  md: "h-11 px-5 t-body-strong",
  icon: "h-9 w-9 p-0",
};

const BASE =
  "pressable relative inline-flex select-none items-center justify-center gap-2 whitespace-nowrap rounded-control font-medium transition-[background-color,border-color,color,box-shadow,transform] duration-150 " +
  "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)] " +
  "disabled:pointer-events-none disabled:opacity-40";

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant = "secondary", size = "md", asChild = false, type, ...rest },
  ref,
) {
  const Component = asChild ? Slot : "button";
  return (
    <Component
      ref={ref}
      type={asChild ? undefined : (type ?? "button")}
      className={cn(BASE, VARIANTS[variant], SIZES[size], className)}
      {...rest}
    />
  );
});

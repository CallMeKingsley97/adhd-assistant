import * as SwitchPrimitive from "@radix-ui/react-switch";
import { useId } from "react";

import { cn } from "./cn";

export interface SwitchProps {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  label: string;
  id?: string;
  disabled?: boolean;
  className?: string;
}

export function Switch({ checked, onCheckedChange, label, id, disabled, className }: SwitchProps) {
  return (
    <SwitchPrimitive.Root
      id={id}
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      aria-label={label}
      className={cn(
        "relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border border-line-strong transition-colors",
        "data-[state=checked]:border-action data-[state=checked]:bg-action data-[state=unchecked]:bg-sunken",
        "after:absolute after:-inset-2 after:content-['']",
        "focus-visible:ring-2 focus-visible:ring-[var(--focus-ring)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--bg-canvas)]",
        disabled && "opacity-50",
        className,
      )}
    >
      <SwitchPrimitive.Thumb
        className={cn(
          "block h-5 w-5 rounded-full bg-surface shadow-[0_1px_3px_#261a2a2e,0_1px_1px_#261a2a14] transition-transform duration-200 ease-[cubic-bezier(0.22,1,0.36,1)]",
          "data-[state=checked]:translate-x-[1.375rem] data-[state=unchecked]:translate-x-0.5",
        )}
      />
    </SwitchPrimitive.Root>
  );
}

export interface ToggleProps {
  label: string;
  description?: string;
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  disabled?: boolean;
}

/** 设置行：标题/说明在左，开关在右；整行高度不小于 36px。 */
export function Toggle({ label, description, checked, onCheckedChange, disabled }: ToggleProps) {
  const id = useId();
  return (
    <div className="flex min-h-9 items-start justify-between gap-6 py-1">
      <div className="min-w-0">
        <label htmlFor={id} className="t-body-strong text-ink">
          {label}
        </label>
        {description ? <p className="t-caption mt-0.5 text-ink-2">{description}</p> : null}
      </div>
      <Switch
        id={id}
        label={label}
        checked={checked}
        onCheckedChange={onCheckedChange}
        disabled={disabled}
      />
    </div>
  );
}

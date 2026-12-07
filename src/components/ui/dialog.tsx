import * as DialogPrimitive from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import type { ComponentPropsWithoutRef, ReactNode } from "react";

import { cn } from "./cn";
import { IconButton } from "./icon-button";

export const Dialog = DialogPrimitive.Root;
export const DialogTrigger = DialogPrimitive.Trigger;
export const DialogClose = DialogPrimitive.Close;

export interface DialogContentProps extends ComponentPropsWithoutRef<typeof DialogPrimitive.Content> {
  label: string;
  description?: string;
  children: ReactNode;
  hideClose?: boolean;
  widthClass?: string;
}

export function DialogContent({
  label,
  description,
  children,
  className,
  hideClose = false,
  widthClass = "w-[min(92vw,34rem)]",
  ...rest
}: DialogContentProps) {
  return (
    <DialogPrimitive.Portal>
      <DialogPrimitive.Overlay className="fixed inset-0 z-[var(--z-overlay)] bg-[var(--overlay-dim)] backdrop-blur-[6px] transition-opacity" />
      <DialogPrimitive.Content
        className={cn(
          "surface-float fixed left-1/2 top-1/2 z-[var(--z-modal)] max-h-[85vh] -translate-x-1/2 -translate-y-1/2",
          "overflow-y-auto rounded-card border border-line-strong p-6 shadow-float anim-result",
          widthClass,
          className,
        )}
        {...rest}
      >
        <DialogPrimitive.Title className="t-h2 pr-10 text-ink">{label}</DialogPrimitive.Title>
        {description ? (
          <DialogPrimitive.Description className="t-caption mt-1 text-ink-2">
            {description}
          </DialogPrimitive.Description>
        ) : null}
        <div className="mt-4">{children}</div>
        {hideClose ? null : (
          <div className="absolute right-4 top-4">
            <DialogPrimitive.Close asChild>
              <IconButton label="关闭">
                <X size={17} aria-hidden />
              </IconButton>
            </DialogPrimitive.Close>
          </div>
        )}
      </DialogPrimitive.Content>
    </DialogPrimitive.Portal>
  );
}

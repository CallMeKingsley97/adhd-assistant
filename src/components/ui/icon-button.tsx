import { forwardRef, type ReactNode } from "react";

import { Button, type ButtonProps } from "./button";
import { cn } from "./cn";

export interface IconButtonProps extends Omit<ButtonProps, "children" | "aria-label"> {
  label: string;
  children: ReactNode;
}

/** 图标按钮必须带可读标签（同时用于 title 与无障碍名）。 */
export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, className, variant = "ghost", size = "icon", children, ...rest },
  ref,
) {
  return (
    <Button
      ref={ref}
      size={size}
      variant={variant}
      aria-label={label}
      title={label}
      className={cn("shrink-0", className)}
      {...rest}
    >
      {children}
    </Button>
  );
});

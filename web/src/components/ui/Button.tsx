import {
  Button as SdkButton,
  type ButtonProps as SdkButtonProps,
} from "@ui-sdk/react/button";
import { cn } from "./cn";

export type ButtonVariant =
  | "primary"
  | "secondary"
  | "outline"
  | "ghost"
  | "danger";
export type ButtonSize = "sm" | "md" | "icon";

export interface ButtonProps extends SdkButtonProps {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary:
    "bg-primary text-primary-fg border border-primary hover:bg-primary/90 shadow-[var(--shadow-sm)]",
  secondary:
    "bg-surface-raised text-fg border border-border-input/70 hover:border-border-input",
  outline:
    "bg-transparent text-fg border border-border-input hover:bg-surface-raised",
  ghost:
    "bg-transparent text-fg-subtle border border-transparent hover:bg-surface-raised hover:text-fg",
  danger:
    "bg-negative-bg text-negative border border-negative/40 hover:border-negative",
};

const SIZE_CLASSES: Record<ButtonSize, string> = {
  sm: "h-[calc(var(--control-h)-0.25rem)] px-2.5 text-xs gap-1.5",
  md: "h-[var(--control-h)] px-3.5 text-xs font-medium gap-1.5",
  icon: "h-[var(--control-h)] w-[var(--control-h)] p-0 justify-center",
};

export function Button({
  variant = "secondary",
  size = "md",
  className,
  ...props
}: ButtonProps) {
  return (
    <SdkButton
      className={cn(
        "inline-flex items-center justify-center rounded-app-sm font-medium whitespace-nowrap cursor-pointer select-none transition-[transform,background-color,border-color,color,opacity] duration-140 ease-out active:not-disabled:scale-[0.98] disabled:opacity-50 disabled:cursor-not-allowed data-pending:opacity-80",
        VARIANT_CLASSES[variant],
        SIZE_CLASSES[size],
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

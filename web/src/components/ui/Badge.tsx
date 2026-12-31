import type { HTMLAttributes } from "react";
import { cn } from "./cn";

export type BadgeVariant =
  | "neutral"
  | "primary"
  | "positive"
  | "negative"
  | "warning"
  | "outline";

export const BADGE_VARIANT_CLASSES: Record<BadgeVariant, string> = {
  neutral: "bg-surface-raised text-fg-subtle border border-border",
  primary: "bg-accent text-accent-fg border border-primary/35",
  positive: "bg-positive-bg text-positive border border-positive/35",
  negative: "bg-negative-bg text-negative border border-negative/35",
  warning: "bg-warning-bg text-warning border border-warning/35",
  outline: "bg-transparent text-fg-subtle border border-border-strong",
};

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
}

export function Badge({
  variant = "neutral",
  className,
  ...props
}: BadgeProps) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 rounded-app-sm px-2 py-0.5 text-[0.6875rem] font-medium leading-tight whitespace-nowrap",
        BADGE_VARIANT_CLASSES[variant],
        className,
      )}
      {...props}
    />
  );
}

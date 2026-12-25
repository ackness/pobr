import type { ComponentProps } from "react";
import {
  Field as SdkField,
  FieldDescription as SdkFieldDescription,
  FieldError as SdkFieldError,
  FieldLabel as SdkFieldLabel,
} from "@ui-sdk/react/field";
import { Input as SdkInput } from "@ui-sdk/react/input";
import { Textarea as SdkTextarea } from "@ui-sdk/react/textarea";
import { cn } from "./cn";

export function Field({ className, ...props }: ComponentProps<typeof SdkField>) {
  return (
    <SdkField
      className={cn(
        "flex flex-col gap-1.5 min-w-0",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function FieldLabel({
  className,
  ...props
}: ComponentProps<typeof SdkFieldLabel>) {
  return (
    <SdkFieldLabel
      className={cn(
        "text-xs font-medium text-fg-subtle leading-none",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function FieldDescription({
  className,
  ...props
}: ComponentProps<typeof SdkFieldDescription>) {
  return (
    <SdkFieldDescription
      className={cn(
        "text-[11px] text-muted m-0 leading-relaxed",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function FieldError({
  className,
  ...props
}: ComponentProps<typeof SdkFieldError>) {
  return (
    <SdkFieldError
      className={cn(
        "text-[11px] font-medium text-negative m-0",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function Input({ className, ...props }: ComponentProps<typeof SdkInput>) {
  return (
    <SdkInput
      className={cn(
        "h-[var(--control-h)] w-full min-w-0 px-2.5 rounded-app-sm border border-border-strong bg-surface-raised text-fg text-xs placeholder:text-muted focus:border-primary transition-colors disabled:opacity-50",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function Textarea({
  className,
  ...props
}: ComponentProps<typeof SdkTextarea>) {
  return (
    <SdkTextarea
      className={cn(
        "w-full min-w-0 px-3 py-2 rounded-app-sm border border-border-strong bg-surface-raised text-fg text-xs font-mono leading-relaxed placeholder:text-muted focus:border-primary transition-colors disabled:opacity-50 resize-y",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

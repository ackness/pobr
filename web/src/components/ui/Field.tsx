import type { ComponentProps } from "react";
import {
  Field as SdkField,
  FieldDescription as SdkFieldDescription,
  FieldLabel as SdkFieldLabel,
} from "@ui-sdk/react/field";
import { Input as SdkInput } from "@ui-sdk/react/input";
import { Textarea as SdkTextarea } from "@ui-sdk/react/textarea";
import { cn } from "./cn";

const control =
  "min-w-0 rounded-app-sm border border-border-strong bg-surface-raised text-fg text-xs focus:border-primary disabled:opacity-50";
const singleLine = cn(control, "h-[var(--control-h)] px-2.5");
const text = "w-full placeholder:text-muted transition-colors";

function withClass<Props extends { className?: unknown }>(props: Props, ...base: string[]) {
  return { ...props, className: cn(...base, typeof props.className === "string" && props.className) };
}

export function Field(props: ComponentProps<typeof SdkField>) {
  return <SdkField {...withClass(props, "flex flex-col gap-1.5 min-w-0")} />;
}

export function FieldLabel(props: ComponentProps<typeof SdkFieldLabel>) {
  return <SdkFieldLabel {...withClass(props, "text-xs font-medium text-fg-subtle leading-none")} />;
}

export function FieldDescription(props: ComponentProps<typeof SdkFieldDescription>) {
  return <SdkFieldDescription {...withClass(props, "text-[11px] text-muted leading-relaxed")} />;
}

export function Input(props: ComponentProps<typeof SdkInput>) {
  return <SdkInput {...withClass(props, singleLine, text)} />;
}

export function boundedNumberProps(
  [min, max]: readonly [number, number],
  value: number,
  onChange: (value: number) => void,
  fallback = min,
) {
  return {
    type: "number",
    min,
    max,
    value: String(value),
    onValueChange: (raw: string) => onChange(Math.max(min, Math.min(max, Number(raw) || fallback))),
  };
}

export function Textarea(props: ComponentProps<typeof SdkTextarea>) {
  return <SdkTextarea {...withClass(props, control, text, "px-3 py-2 font-mono leading-relaxed resize-y")} />;
}

export function NativeSelect({
  onValueChange, ...props
}: Omit<ComponentProps<"select">, "multiple" | "onChange"> & {
  onValueChange: (value: string) => void;
}) {
  return (
    <select
      {...withClass(props, singleLine, "max-w-full")}
      onChange={(event) => onValueChange(event.currentTarget.value)}
    />
  );
}

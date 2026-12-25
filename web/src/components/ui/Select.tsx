import type { ComponentProps } from "react";
import {
  Select as SdkSelect,
  SelectContent as SdkSelectContent,
  SelectItem as SdkSelectItem,
  SelectItemIndicator,
  SelectLabel,
  SelectTrigger as SdkSelectTrigger,
  SelectValue,
} from "@ui-sdk/react/select";
import { CheckIcon, ChevronDownIcon } from "lucide-react";
import { cn } from "./cn";

export const Select = SdkSelect;
export { SelectLabel, SelectValue };

export function SelectTrigger({
  className,
  children,
  ...props
}: ComponentProps<typeof SdkSelectTrigger>) {
  return (
    <SdkSelectTrigger
      className={cn(
        "inline-flex items-center justify-between gap-2 h-[var(--control-h)] min-w-[6.5rem] px-2.5 rounded-app-sm border border-border-strong bg-surface-raised text-fg text-xs font-medium cursor-pointer hover:border-primary/60 disabled:opacity-50 disabled:cursor-not-allowed transition-colors",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    >
      {(state) => (
        <>
          <span className="truncate">
            {typeof children === "function"
              ? children(state)
              : (children ?? <SelectValue />)}
          </span>
          <ChevronDownIcon
            className="size-3.5 shrink-0 text-muted"
            aria-hidden="true"
          />
        </>
      )}
    </SdkSelectTrigger>
  );
}

export const SelectContent = SdkSelectContent;

export function SelectItem({
  children,
  ...props
}: ComponentProps<typeof SdkSelectItem>) {
  return (
    <SdkSelectItem {...props}>
      {(state) => (
        <>
          <span className="truncate">
            {typeof children === "function" ? children(state) : children}
          </span>
          <SelectItemIndicator>
            <CheckIcon className="size-3.5" aria-hidden="true" />
          </SelectItemIndicator>
        </>
      )}
    </SdkSelectItem>
  );
}

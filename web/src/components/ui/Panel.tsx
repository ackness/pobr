import { Button } from "@ui-sdk/react/button";
import { SearchIcon } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "./cn";
import { Input } from "./Field";

export function PanelHeader({ title, description, children }: {
  title: string;
  description: string;
  children: ReactNode;
}) {
  return (
    <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
      <div>
        <h1 className="text-xl font-semibold text-fg tracking-tight">{title}</h1>
        <p className="text-xs text-muted mt-1">{description}</p>
      </div>
      {children}
    </div>
  );
}

const choiceStyles = {
  tab: "px-3 py-1.5 not-aria-pressed:hover:bg-surface-raised aria-pressed:border aria-pressed:border-primary/40 aria-pressed:font-semibold",
  filter: "px-2.5 py-1 border border-border bg-surface aria-pressed:border-primary aria-pressed:font-semibold",
  subtle: "px-2.5 py-1 border border-border aria-pressed:border-primary/40 aria-pressed:font-medium",
};

export function PanelChoices<Value extends string | boolean, Id extends Value>({
  options, value, onValueChange, variant = "tab",
}: {
  options: readonly (readonly [Id, string])[];
  value: Value;
  onValueChange: (id: Id) => void;
  variant?: keyof typeof choiceStyles;
}) {
  const className = cn(
    "rounded-app-sm text-xs cursor-pointer text-muted not-aria-pressed:hover:text-fg aria-pressed:bg-accent aria-pressed:text-accent-fg",
    choiceStyles[variant],
  );
  return options.map(([id, label]) => (
    <Button
      key={String(id)}
      aria-pressed={value === id}
      onClick={() => onValueChange(id)}
      className={className}
    >
      {label}
    </Button>
  ));
}

export function PanelSearch({ label, className, ...props }: {
  label: string;
  className: string;
  value: string;
  onValueChange: (value: string) => void;
}) {
  return (
    <div className={cn("relative w-full", className)}>
      <SearchIcon aria-hidden="true" className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
      <Input {...props} aria-label={label} placeholder={label} className="pl-8" />
    </div>
  );
}

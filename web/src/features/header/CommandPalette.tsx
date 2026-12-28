import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandItemText,
  CommandList,
} from "@ui-sdk/react/command";
import { SearchIcon, type LucideIcon } from "lucide-react";
import { useI18n } from "../../i18n";

interface PaletteItem {
  id: string;
  label: string;
  meta?: string;
  icon?: LucideIcon;
  disabled?: boolean;
  run: () => void;
}

export function CommandPalette({ groups, onAction }: {
  groups: { title: string; items: PaletteItem[] }[];
  onAction: (id: string) => void;
}) {
  const { t } = useI18n();
  return (
    <Command filter="contains" onAction={onAction}>
      <div className="flex items-center gap-2 pl-3 pr-12 py-2.5 border-b border-border focus-within:border-primary">
        <SearchIcon className="size-4 text-muted shrink-0" aria-hidden="true" />
        <CommandInput
          autoFocus
          aria-label={t("cmd.placeholder")}
          placeholder={t("cmd.placeholder")}
          className="h-7 min-w-0 flex-1 bg-transparent text-base sm:text-sm placeholder:text-muted focus:outline-none"
        />
      </div>
      <CommandEmpty className="text-xs text-muted text-center py-6">
        {t("cmd.empty")}
      </CommandEmpty>
      <CommandList className="max-h-[min(22rem,55dvh)] overflow-y-auto overscroll-contain p-2">
        {groups.filter(({ items }) => items.length).map(({ title, items }) => (
          <CommandGroup key={title}>
            <CommandGroupLabel className="px-2 py-1.5 text-[0.6875rem] font-medium text-muted">
              {title}
            </CommandGroupLabel>
            {items.map(({ id, label, meta, icon: Icon, run, disabled }) => (
              <CommandItem
                key={id}
                value={id}
                label={label}
                keywords={meta ? [meta] : undefined}
                onSelect={run}
                disabled={disabled}
                className="flex items-center gap-2 px-2.5 py-2.5 rounded-app-sm text-xs cursor-pointer data-highlighted:bg-accent data-highlighted:text-accent-fg data-disabled:cursor-default data-disabled:text-muted"
              >
                {Icon && <Icon className="size-3.5 shrink-0" aria-hidden="true" />}
                <CommandItemText className="truncate">{label}</CommandItemText>
                {meta && <span className="ml-auto shrink-0 text-[0.6875rem] text-muted font-mono">{meta}</span>}
              </CommandItem>
            ))}
          </CommandGroup>
        ))}
      </CommandList>
    </Command>
  );
}

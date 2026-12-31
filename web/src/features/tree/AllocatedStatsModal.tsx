import { useMemo, useState } from "react";
import { SearchIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Input } from "../../components/ui/Field";
import { aggregateAllocatedTreeStats, type PassiveStatCategory } from "../../engine/jewelRadius";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n, type TranslationKey } from "../../i18n";

interface AllocatedStatsModalProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  allocated: ReadonlySet<number>;
  treeCount: number;
  onFocusNode: (nodeId: number) => void;
}

export function AllocatedStatsModal({
  open,
  onOpenChange,
  allocated,
  treeCount,
  onFocusNode,
}: AllocatedStatsModalProps) {
  const { t } = useI18n();
  const { build, catalog, translateMod } = useBuild();
  const [query, setQuery] = useState("");

  const groups = useMemo(() => {
    if (!open || !catalog) return [];
    return aggregateAllocatedTreeStats({
      passives: catalog.raw.passives,
      allocated,
      translateMod,
      attributeChoices: build.passive_attribute_choices,
      formatAttributeStat: (code) => `+5 ${t(`attr.${code}` as TranslationKey)}`,
    });
  }, [open, catalog, allocated, translateMod, build.passive_attribute_choices, t]);

  const totalUnique = useMemo(
    () => groups.reduce((sum, g) => sum + g.lines.length, 0),
    [groups],
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return groups;
    return groups
      .map((group) => ({
        ...group,
        lines: group.lines.filter(
          (line) => line.text.toLowerCase().includes(q) || line.raw.toLowerCase().includes(q),
        ),
      }))
      .filter((group) => group.lines.length > 0);
  }, [groups, query]);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="max-w-xl max-h-[82vh] flex flex-col gap-3">
        <div className="flex items-start justify-between gap-3 shrink-0">
          <div className="min-w-0">
            <DialogTitle>{t("tree.allocatedStatsBtn")}</DialogTitle>
            <DialogDescription>
              {t("tree.allocatedStatsDesc", { nodes: treeCount, lines: totalUnique })}
            </DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="relative shrink-0">
          <SearchIcon className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 size-3.5 text-muted" />
          <Input
            type="search"
            value={query}
            onValueChange={setQuery}
            placeholder={t("tree.allocatedStatsSearch")}
            aria-label={t("tree.allocatedStatsSearch")}
            className="pl-8"
          />
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto space-y-3 pr-0.5">
          {filtered.length === 0 ? (
            <p className="text-xs text-muted py-6 text-center">
              {t(totalUnique === 0 ? "tree.summaryEmpty" : "tree.allocatedStatsEmpty")}
            </p>
          ) : (
            filtered.map((group) => (
              <section key={group.category} className="space-y-1">
                <div className="flex items-center justify-between text-[0.6875rem] font-semibold uppercase tracking-wide text-muted px-1">
                  <span>{t(`tree.statCat.${group.category as PassiveStatCategory}` as TranslationKey)}</span>
                  <span className="tabular-nums">{group.lines.length}</span>
                </div>
                <ul className="p-0 list-none divide-y divide-border/70 rounded-app-sm border border-border bg-bg/40">
                  {group.lines.map((line) => (
                    <li key={line.raw}>
                      <button
                        type="button"
                        onClick={() => {
                          const targetId = line.nodeIds[0];
                          if (targetId != null) {
                            onFocusNode(targetId);
                            onOpenChange(false);
                          }
                        }}
                        className="w-full px-2.5 py-1.5 text-left text-xs flex items-center justify-between gap-2 hover:bg-surface-raised/70 cursor-pointer transition-colors"
                      >
                        <span className="text-fg leading-snug">{line.text}</span>
                        {line.count > 1 ? (
                          <Badge variant="primary" className="tabular-nums shrink-0 font-mono">
                            ×{line.count}
                          </Badge>
                        ) : null}
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            ))
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

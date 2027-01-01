import { useEffect, useMemo, useState } from "react";
import {
  CheckIcon,
  CopyPlusIcon,
  LayersIcon,
  LoaderCircleIcon,
  RefreshCwIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP } from "../../engine/presets";
import type { BuildStageEntry } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  diffStageRefresh,
  type JewelDiffStatus,
  type SkillGroupDiffStatus,
} from "../compare/compareDiff";

export interface PendingRefreshImport {
  title: string;
  nextStage: BuildStageEntry;
}

const STATUS_VARIANT: Record<JewelDiffStatus | SkillGroupDiffStatus, "positive" | "negative" | "warning"> = {
  added: "positive",
  removed: "negative",
  changed: "warning",
};

const SKILL_STATUS_LABEL: Record<SkillGroupDiffStatus, TranslationKey> = {
  added: "compare.skillAdded",
  removed: "compare.skillRemoved",
  changed: "compare.skillChanged",
};

const JEWEL_STATUS_LABEL: Record<JewelDiffStatus, TranslationKey> = {
  added: "compare.jewelAdded",
  removed: "compare.jewelRemoved",
  changed: "compare.jewelChanged",
};

export function RefreshPreviewDialog({
  open,
  stageName,
  currentStage,
  pending,
  applying,
  error,
  onReplaceStage,
  onSaveNewStage,
  onCancel,
}: {
  open: boolean;
  stageName: string;
  currentStage: BuildStageEntry;
  pending: PendingRefreshImport | null;
  applying: boolean;
  error: string;
  onReplaceStage: (keepScenario: boolean) => void;
  onSaveNewStage: (keepScenario: boolean) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const { catalog, localizeBase, localizePassive, localizeSkill, translateName } = useBuild();
  const [keepScenario, setKeepScenario] = useState(true);

  useEffect(() => {
    if (pending) setKeepScenario(true);
  }, [pending]);

  const diff = useMemo(() => {
    if (!pending) return null;
    return diffStageRefresh(currentStage, pending.nextStage, {
      baseById: catalog?.baseById,
      skillById: catalog?.skillById,
      passives: catalog?.raw.passives,
      passiveById: catalog?.passiveById,
      localizePassive,
      formatSocketNear: (name) => t("tradePage.jewelSocketNear", { name }),
    });
  }, [currentStage, pending, catalog, localizePassive, t]);

  if (!pending || !diff) return null;

  const majorPassivesAdded = diff.passives.added.filter(
    (n) => n.kind === "keystone" || n.kind === "notable",
  );
  const majorPassivesRemoved = diff.passives.removed.filter(
    (n) => n.kind === "keystone" || n.kind === "notable",
  );

  return (
    <Dialog open={open} onOpenChange={(next) => !next && !applying && onCancel()}>
      <DialogBackdrop />
      <DialogContent className="space-y-4 max-w-2xl max-h-[85vh] flex flex-col">
        <div className="flex items-start justify-between gap-3 shrink-0">
          <div className="min-w-0">
            <DialogTitle className="flex items-center gap-2">
              <RefreshCwIcon className="size-4 text-primary shrink-0" aria-hidden="true" />
              <span>{t("refresh.title")}</span>
            </DialogTitle>
            <DialogDescription className="wrap-anywhere">
              {t("refresh.desc", { stage: stageName })}
            </DialogDescription>
          </div>
          <DialogCloseIconButton label={t("library.confirmCancel")} />
        </div>

        {/* Summary Counters */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 shrink-0 tabular-nums">
          <div className="rounded-app-sm border border-border bg-surface-raised/60 px-3 py-2">
            <div className="text-[0.6875rem] text-muted">{t("refresh.summaryGear")}</div>
            <div className="text-base font-semibold font-mono text-fg">{diff.gear.length}</div>
          </div>
          <div className="rounded-app-sm border border-border bg-surface-raised/60 px-3 py-2">
            <div className="text-[0.6875rem] text-muted">{t("refresh.summaryPassives")}</div>
            <div className="text-base font-semibold font-mono">
              <span className="text-positive">+{diff.passives.added.length}</span>
              <span className="text-muted mx-1">/</span>
              <span className="text-negative">-{diff.passives.removed.length}</span>
            </div>
          </div>
          <div className="rounded-app-sm border border-border bg-surface-raised/60 px-3 py-2">
            <div className="text-[0.6875rem] text-muted">{t("refresh.summarySkills")}</div>
            <div className="text-base font-semibold font-mono text-fg">{diff.skills.length}</div>
          </div>
          <div className="rounded-app-sm border border-border bg-surface-raised/60 px-3 py-2">
            <div className="text-[0.6875rem] text-muted">{t("refresh.summaryJewels")}</div>
            <div className="text-base font-semibold font-mono text-fg">{diff.jewels.length}</div>
          </div>
        </div>

        {/* Detailed Diff Lists */}
        <div className="flex-1 min-h-0 overflow-y-auto space-y-3 pr-0.5 text-xs">
          {/* Gear slots */}
          <div className="rounded-app-sm border border-border/80 bg-surface p-2.5 space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-fg">{t("refresh.summaryGear")}</span>
              <Badge variant="outline" className="tabular-nums">{diff.gear.length}</Badge>
            </div>
            {diff.gear.length === 0 ? (
              <p className="text-muted">{t("refresh.noChanges")}</p>
            ) : (
              <ul className="p-0 m-0 list-none space-y-1">
                {diff.gear.map((row) => {
                  const slotMeta = PAPER_SLOT_MAP.get(row.slot);
                  const slotLabel = slotMeta ? t(slotMeta.labelKey) : row.slot;
                  // In diffStageRefresh, cur = incoming, ref = current
                  const incomingLabel = row.curItem?.title
                    ? translateName(row.curItem.title)
                    : row.curBaseId
                      ? localizeBase(row.curBaseId)
                      : t("compare.gearEmpty");
                  const currentLabel = row.refItem?.title
                    ? translateName(row.refItem.title)
                    : row.refBaseId
                      ? localizeBase(row.refBaseId)
                      : t("compare.gearEmpty");
                  return (
                    <li key={row.slot} className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                      <span className="font-medium text-fg-subtle shrink-0">{slotLabel}</span>
                      <span className="truncate text-right text-muted">
                        {currentLabel} → <strong className="text-fg font-medium">{incomingLabel}</strong>
                      </span>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>

          {/* Passives highlight */}
          {(diff.passives.added.length > 0 || diff.passives.removed.length > 0) && (
            <div className="rounded-app-sm border border-border/80 bg-surface p-2.5 space-y-1.5">
              <div className="flex items-center justify-between gap-2">
                <span className="font-semibold text-fg">{t("refresh.summaryPassives")}</span>
                <span className="font-mono text-[0.6875rem] tabular-nums">
                  <span className="text-positive">+{diff.passives.added.length}</span>
                  {" / "}
                  <span className="text-negative">-{diff.passives.removed.length}</span>
                </span>
              </div>
              {(majorPassivesAdded.length > 0 || majorPassivesRemoved.length > 0) && (
                <div className="flex flex-wrap gap-1">
                  {majorPassivesAdded.slice(0, 8).map((n) => (
                    <Badge key={`+p${n.id}`} variant="positive" className="font-normal">
                      + {localizePassive(n.id)}
                    </Badge>
                  ))}
                  {majorPassivesRemoved.slice(0, 8).map((n) => (
                    <Badge key={`-p${n.id}`} variant="negative" className="font-normal">
                      - {localizePassive(n.id)}
                    </Badge>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* Skill groups */}
          <div className="rounded-app-sm border border-border/80 bg-surface p-2.5 space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-fg">{t("refresh.summarySkills")}</span>
              <Badge variant="outline" className="tabular-nums">{diff.skills.length}</Badge>
            </div>
            {diff.skills.length === 0 ? (
              <p className="text-muted">{t("refresh.noChanges")}</p>
            ) : (
              <ul className="p-0 m-0 list-none space-y-1">
                {diff.skills.map((s) => (
                  <li key={s.key} className="flex items-center justify-between gap-2">
                    <span className="truncate text-fg">
                      {s.activeSkillId ? localizeSkill(s.activeSkillId) : s.label}
                    </span>
                    <Badge variant={STATUS_VARIANT[s.status]} className="shrink-0">
                      {t(SKILL_STATUS_LABEL[s.status])}
                    </Badge>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {/* Jewel sockets */}
          <div className="rounded-app-sm border border-border/80 bg-surface p-2.5 space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-fg">{t("refresh.summaryJewels")}</span>
              <Badge variant="outline" className="tabular-nums">{diff.jewels.length}</Badge>
            </div>
            {diff.jewels.length === 0 ? (
              <p className="text-muted">{t("refresh.noChanges")}</p>
            ) : (
              <ul className="p-0 m-0 list-none space-y-1">
                {diff.jewels.map((j) => (
                  <li key={j.socketId} className="flex items-center justify-between gap-2">
                    <span className="truncate text-fg">{j.socketLabel}</span>
                    <Badge variant={STATUS_VARIANT[j.status]} className="shrink-0">
                      {t(JEWEL_STATUS_LABEL[j.status])}
                    </Badge>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>

        {/* Preservation guarantees + Keep Scenario checkbox */}
        <div className="shrink-0 space-y-2.5 border-t border-border pt-3">
          <div className="flex items-center gap-2 text-xs text-muted">
            <LayersIcon className="size-3.5 shrink-0 text-primary" aria-hidden="true" />
            <span>{t("refresh.preservedNote")}</span>
          </div>

          <label className="flex items-start gap-2 rounded-app-sm border border-border bg-surface-raised/50 px-3 py-2 text-xs cursor-pointer select-none">
            <input
              type="checkbox"
              checked={keepScenario}
              onChange={(e) => setKeepScenario(e.currentTarget.checked)}
              className="mt-0.5 accent-[var(--color-primary)] cursor-pointer"
            />
            <span className="space-y-0.5">
              <span className="block font-medium text-fg">{t("refresh.keepScenario")}</span>
              {diff.scenario.length > 0 && (
                <span className="block text-[0.6875rem] text-muted">
                  {t("refresh.keepScenarioHint", { count: diff.scenario.length })}
                </span>
              )}
            </span>
          </label>

          {error && (
            <p role="alert" className="text-xs text-negative wrap-anywhere">
              {error}
            </p>
          )}

          <div className="flex flex-wrap items-center justify-end gap-2 pt-1">
            <Button size="sm" variant="ghost" disabled={applying} onClick={onCancel}>
              {t("library.confirmCancel")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={applying}
              onClick={() => onSaveNewStage(keepScenario)}
            >
              {applying ? (
                <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
              ) : (
                <CopyPlusIcon className="size-3.5" aria-hidden="true" />
              )}
              {t("refresh.saveNewStageAction")}
            </Button>
            <Button
              size="sm"
              variant="primary"
              disabled={applying}
              onClick={() => onReplaceStage(keepScenario)}
            >
              {applying ? (
                <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
              ) : (
                <CheckIcon className="size-3.5" aria-hidden="true" />
              )}
              {t("refresh.replaceAction")}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

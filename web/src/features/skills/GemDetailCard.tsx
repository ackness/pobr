import { Fragment, useMemo, useState } from "react";
import { ChevronRightIcon, LoaderCircleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { itemTerms } from "../../engine/itemHelp";
import {
  formatStatPairs,
  type SkillDescriptionScope,
} from "../../engine/statDescriptions";
import type { SkillLevelSummary } from "../../engine/types";
import { useAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";
import { LOCALES, type Locale } from "../../i18n/types";
import { ItemTermHint } from "../items/ItemTermHint";
import { formatTagLabel } from "../items/Poe2ItemFrame";
import { formatSkillTypeRpn } from "./skillTags";

const KEY_LEVELS = [1, 5, 10, 15, 19, 20, 21, 25, 30] as const;
const ALL_LEVELS = Array.from({ length: 40 }, (_, i) => i + 1);

function buildLevelList(currentLevel: number, showAll: boolean): number[] {
  if (showAll) return ALL_LEVELS;
  const set = new Set<number>(KEY_LEVELS);
  const clamped = Math.max(1, Math.min(40, Math.round(currentLevel)));
  set.add(clamped);
  if (clamped < 40) set.add(clamped + 1);
  return [...set].sort((a, b) => a - b);
}

const HIDDEN_SENTINEL_STATS = new Set(["dummy_stat_display_nothing"]);

function formatFallbackStat(id: string, value: number): string {
  const clean = Number(value.toFixed(2));
  return `${id}: ${clean}`;
}

function mergeWithBase(
  base: ReadonlyMap<string, number>,
  levelStats: readonly [string, number][],
): [string, number][] {
  // Matches pobr-core resolve.rs: additive level deltas stack onto constant base values.
  const map = new Map(base);
  for (const [id, val] of levelStats) map.set(id, (map.get(id) ?? 0) + val);
  return [...map.entries()];
}

const RESOURCE_LABELS: Record<string, [string, string, string]> = {
  mana: ["Mana", "魔力", "魔力"],
  life: ["Life", "生命", "生命"],
  es: ["ES", "护盾", "護盾"],
  energyshield: ["ES", "护盾", "護盾"],
  ward: ["Ward", "结界", "結界"],
  rage: ["Rage", "盛怒", "盛怒"],
};

export function formatOtherCost(kind: string, amount: number, locale: Locale): string {
  const perMinute = kind.endsWith("PerMinute");
  const withoutRate = perMinute ? kind.slice(0, -"PerMinute".length) : kind;
  const percent = withoutRate.endsWith("Percent");
  const rawResource = percent ? withoutRate.slice(0, -"Percent".length) : withoutRate;
  const value = Number((perMinute ? amount / 60 : amount).toFixed(2));
  const resource =
    RESOURCE_LABELS[rawResource.toLowerCase()]?.[LOCALES.indexOf(locale)] ?? rawResource;
  const unit = `${percent ? "%" : ""}${perMinute ? "/s" : ""}`;
  return `${value}${unit} ${resource}`;
}

function rowCostLabel(row: SkillLevelSummary, locale: Locale): string {
  const parts: string[] = [];
  if (row.base_mana_cost > 0) parts.push(`${row.base_mana_cost}M`);
  if (row.spirit_reservation > 0) parts.push(`${row.spirit_reservation}S`);
  for (const [kind, amount] of row.other_costs ?? []) {
    if (amount > 0) parts.push(formatOtherCost(kind, amount, locale));
  }
  return parts.length ? parts.join(" / ") : "—";
}

function rowCritPct(row: SkillLevelSummary): number | undefined {
  return row.spell_crit_chance_pct ?? row.attack_crit_chance_pct;
}

function ScalingTable({
  levels,
  currentLevel,
  constantMap,
  scope,
  pending,
  showAllLevels,
  onToggleAllLevels,
  developerMode,
}: {
  levels: readonly SkillLevelSummary[];
  currentLevel: number;
  constantMap: ReadonlyMap<string, number>;
  scope: SkillDescriptionScope;
  pending: boolean;
  showAllLevels: boolean;
  onToggleAllLevels: () => void;
  developerMode: boolean;
}) {
  const { t, locale } = useI18n();
  const { statDescriptions } = useBuild();
  const [open, setOpen] = useState(false);

  const columns = useMemo(() => {
    const hasCost = levels.some(
      (r) =>
        r.base_mana_cost > 0 ||
        r.spirit_reservation > 0 ||
        (r.other_costs?.some(([, v]) => v > 0) ?? false),
    );
    const multValues = new Set(
      levels.map((r) => r.attack_multiplier).filter((v): v is number => v != null),
    );
    const critValues = new Set(
      levels.map(rowCritPct).filter((v): v is number => v != null),
    );
    return {
      hasCost,
      hasMult: multValues.size > 0,
      hasCrit: critValues.size > 1,
    };
  }, [levels]);

  return (
    <details
      className="group border-t border-border/60 pt-2"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="flex flex-wrap items-center justify-between gap-2 cursor-pointer select-none list-none text-[0.6875rem] font-semibold text-muted hover:text-fg transition-colors [&::-webkit-details-marker]:hidden">
        <span className="inline-flex items-center gap-1">
          <ChevronRightIcon
            className="size-3.5 transition-transform group-open:rotate-90"
            aria-hidden="true"
          />
          {t("skills.detailsScalingTitle")}
        </span>
        <span className="font-normal text-muted tabular-nums">
          Lv.{levels[0]?.level}–{levels[levels.length - 1]?.level}
        </span>
      </summary>

      {open && (
        <div className="mt-2 space-y-2">
          <div className="flex justify-end">
            <Button size="sm" variant="ghost" disabled={pending} onClick={onToggleAllLevels}>
              {t(showAllLevels ? "skills.detailsKeyLevels" : "skills.detailsAllLevels")}
            </Button>
          </div>

          <div className="max-h-64 overflow-auto rounded-app-sm border border-border">
            <table className="w-full border-collapse text-[0.6875rem] tabular-nums">
              <thead className="sticky top-0 bg-surface-raised text-muted">
                <tr className="border-b border-border text-left">
                  <th className="py-1.5 px-2 font-medium">{t("skills.detailsColLv")}</th>
                  {columns.hasCost && (
                    <th className="py-1.5 px-2 font-medium text-right">{t("skills.detailsColCost")}</th>
                  )}
                  {columns.hasMult && (
                    <th className="py-1.5 px-2 font-medium text-right">{t("skills.detailsColMult")}</th>
                  )}
                  {columns.hasCrit && (
                    <th className="py-1.5 px-2 font-medium text-right">{t("skills.detailsColCrit")}</th>
                  )}
                  <th className="py-1.5 px-2 font-medium">{t("skills.detailsColEffects")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/70 bg-surface">
                {levels.map((row) => {
                  const isCurrent = row.level === currentLevel;
                  const levelStatIds = new Set((row.level_stats ?? []).map(([id]) => id));
                  // Merge constant_stats so multi-stat CSD tuples (e.g. skill_specific_stat_description_mode + level stat) resolve cleanly.
                  const merged = mergeWithBase(constantMap, row.level_stats ?? []);
                  const formatted = formatStatPairs(statDescriptions, merged, scope)
                    .filter(
                      (item) =>
                        item.ids.some((id) => levelStatIds.has(id)) &&
                        !item.ids.every((id) => HIDDEN_SENTINEL_STATS.has(id)) &&
                        (item.text !== null || developerMode),
                    )
                    .map(
                      (item) =>
                        item.text ??
                        item.ids.map((id, i) => formatFallbackStat(id, item.values[i]!)).join(", "),
                    )
                    .join(" · ");
                  const crit = rowCritPct(row);
                  return (
                    <tr
                      key={row.level}
                      className={cn(
                        isCurrent
                          ? "bg-accent/55 font-semibold text-fg"
                          : "hover:bg-surface-raised/50 text-fg-subtle",
                      )}
                    >
                      <td className="py-1 px-2 font-mono whitespace-nowrap">Lv.{row.level}</td>
                      {columns.hasCost && (
                        <td className="py-1 px-2 text-right font-mono whitespace-nowrap">
                          {rowCostLabel(row, locale)}
                        </td>
                      )}
                      {columns.hasMult && (
                        <td className="py-1 px-2 text-right font-mono whitespace-nowrap">
                          {row.attack_multiplier != null
                            ? `${Number((row.attack_multiplier * 100).toFixed(1))}%`
                            : "—"}
                        </td>
                      )}
                      {columns.hasCrit && (
                        <td className="py-1 px-2 text-right font-mono whitespace-nowrap">
                          {crit != null ? `${Number(crit.toFixed(2))}%` : "—"}
                        </td>
                      )}
                      <td className="py-1 px-2 leading-snug">{formatted || "—"}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </details>
  );
}

export function GemDetailCard({
  effectId,
  currentLevel,
  currentQuality = 0,
  setIndex = 0,
  isSupport = false,
  compact = false,
}: {
  effectId: string;
  currentLevel: number;
  currentQuality?: number;
  setIndex?: number;
  isSupport?: boolean;
  compact?: boolean;
}) {
  const { t, locale } = useI18n();
  const { adapter, catalog, statDescriptions, translateSupport, itemHelp, developerMode } = useBuild();
  const [showAllLevels, setShowAllLevels] = useState(false);

  const entry = catalog?.skillById.get(effectId);
  const levels = useMemo(
    () => buildLevelList(currentLevel, showAllLevels),
    [currentLevel, showAllLevels],
  );
  const cachedDetail = useMemo(
    () => adapter.peekSkillDetail?.(effectId, setIndex, levels) ?? null,
    [adapter, effectId, setIndex, levels],
  );
  const request = useMemo(() => {
    if (!adapter.skillDetail || cachedDetail) return null;
    return (signal: AbortSignal) =>
      adapter.skillDetail!(effectId, setIndex, levels, locale, signal);
  }, [adapter, cachedDetail, effectId, setIndex, levels, locale]);
  const analysis = useAnalysis(request);
  const detail = cachedDetail ?? analysis.data;
  const pending = !cachedDetail && analysis.pending;
  const error = cachedDetail ? null : analysis.error;

  const scope = useMemo<SkillDescriptionScope>(
    () => ({ activeId: detail?.active_id ?? entry?.active_id ?? effectId, statSetIndex: setIndex }),
    [detail?.active_id, entry?.active_id, effectId, setIndex],
  );

  const supportText = entry?.support_text
    ? translateSupport(effectId, entry.support_text)
    : undefined;
  const supportNodes = useMemo(() => {
    if (!supportText) return null;
    const raw = entry?.support_text ?? supportText;
    const terms = itemTerms(supportText, raw, itemHelp);
    if (!terms.length) return supportText;
    return terms.map((term, i) => (
      <Fragment key={term.start}>
        {supportText.slice(terms[i - 1]?.end ?? 0, term.start)}
        <ItemTermHint
          entry={term}
          tag={term.affinity && formatTagLabel(term.affinity.tag, locale)}
        >
          {supportText.slice(term.start, term.end)}
        </ItemTermHint>
        {i === terms.length - 1 ? supportText.slice(term.end) : null}
      </Fragment>
    ));
  }, [supportText, entry?.support_text, itemHelp, locale]);

  const currentRow = useMemo(() => {
    if (!detail?.levels.length) return undefined;
    return (
      detail.levels.find((row) => row.level === currentLevel) ??
      detail.levels.reduce((best, row) =>
        Math.abs(row.level - currentLevel) < Math.abs(best.level - currentLevel) ? row : best,
      )
    );
  }, [detail, currentLevel]);

  const constantMap = useMemo(() => {
    const map = new Map<string, number>();
    for (const [id, val] of detail?.constant_stats ?? []) {
      map.set(id, (map.get(id) ?? 0) + val);
    }
    return map;
  }, [detail]);

  const currentEffectLines = useMemo(() => {
    if (!detail) return [];
    const merged = mergeWithBase(constantMap, currentRow?.level_stats ?? []).filter(
      ([id]) => !HIDDEN_SENTINEL_STATS.has(id),
    );
    return formatStatPairs(statDescriptions, merged, scope)
      .filter((item) => item.text !== null || developerMode)
      .map((item) => ({
        key: item.ids.join("+"),
        text:
          item.text ??
          item.ids.map((id, i) => formatFallbackStat(id, item.values[i]!)).join(" · "),
        isFallback: item.text === null,
      }));
  }, [detail, constantMap, currentRow, statDescriptions, scope, developerMode]);

  const qualityLines = useMemo(() => {
    const qStats = (detail?.quality_stats ?? []).filter(
      ([statId, pm]) => pm !== 0 && !HIDDEN_SENTINEL_STATS.has(statId),
    );
    if (!qStats.length) return [];
    const previewQ = currentQuality > 0 ? currentQuality : 20;
    const pmById = new Map<string, number>();
    const qPairs: [string, number][] = [];
    for (const [statId, pm] of qStats) {
      pmById.set(statId, (pmById.get(statId) ?? 0) + pm);
      // Exact PoE2 quality formula from pobr-data-model: floor(q * pm / 1000).
      const atPreview = Math.trunc((previewQ * pm) / 1000);
      if (atPreview !== 0) qPairs.push([statId, atPreview]);
    }
    if (!qPairs.length) return [];
    const qIdSet = new Set(qPairs.map(([id]) => id));
    const modeVal = constantMap.get("skill_specific_stat_description_mode");
    const pairsWithContext: [string, number][] =
      modeVal !== undefined && !qIdSet.has("skill_specific_stat_description_mode")
        ? [["skill_specific_stat_description_mode", modeVal], ...qPairs]
        : qPairs;
    return formatStatPairs(statDescriptions, pairsWithContext, scope)
      .filter((item) => item.ids.some((id) => qIdSet.has(id)) && (item.text !== null || developerMode))
      .map((item) => {
        const primaryId = item.ids.find((id) => qIdSet.has(id)) ?? item.ids[0]!;
        const pm = pmById.get(primaryId) ?? 0;
        const perPct = Number((pm / 1000).toFixed(3));
        return {
          statId: item.ids.join("+"),
          previewQ,
          text:
            item.text ??
            item.ids.map((id, i) => `${id}: ${item.values[i]! >= 0 ? "+" : ""}${item.values[i]!}`).join(" · "),
          rate: `${perPct >= 0 ? "+" : ""}${perPct} / 1% Q`,
        };
      });
  }, [detail, constantMap, currentQuality, statDescriptions, scope, developerMode]);

  const metaPills = useMemo(() => {
    if (!currentRow) return [];
    const pills: string[] = [];
    const timeMs = currentRow.cast_time_ms || currentRow.attack_time_ms;
    if (timeMs > 0) {
      pills.push(t("skills.detailsCastTime", { sec: Number((timeMs / 1000).toFixed(2)) }));
    }
    if (currentRow.cooldown_ms > 0) {
      pills.push(t("skills.detailsCooldown", { sec: Number((currentRow.cooldown_ms / 1000).toFixed(2)) }));
    }
    const crit = rowCritPct(currentRow);
    if (crit != null && crit > 0) {
      pills.push(t("skills.detailsCrit", { pct: Number(crit.toFixed(2)) }));
    }
    if (currentRow.base_mana_cost > 0) {
      pills.push(t("skills.detailsMana", { cost: currentRow.base_mana_cost }));
    }
    if (currentRow.spirit_reservation > 0) {
      pills.push(t("skills.detailsSpirit", { cost: currentRow.spirit_reservation }));
    }
    for (const [kind, amount] of currentRow.other_costs ?? []) {
      if (amount <= 0) continue;
      if (kind.toLowerCase() === "life") {
        pills.push(t("skills.detailsLife", { cost: amount }));
      } else {
        pills.push(formatOtherCost(kind, amount, locale));
      }
    }
    if (currentRow.cost_multiplier > 0 && currentRow.cost_multiplier !== 100) {
      pills.push(t("skills.detailsCostMult", { pct: currentRow.cost_multiplier }));
    }
    if (currentRow.attack_multiplier != null && currentRow.attack_multiplier > 0) {
      pills.push(
        t("skills.detailsBaseMult", {
          pct: Number((currentRow.attack_multiplier * 100).toFixed(1)),
        }),
      );
    }
    if (currentRow.attack_speed_multiplier_pct !== 100) {
      pills.push(t("skills.detailsAtkSpd", { pct: currentRow.attack_speed_multiplier_pct }));
    }
    return pills;
  }, [currentRow, t, locale]);

  const allowedLabel = useMemo(
    () =>
      formatSkillTypeRpn(
        detail?.allowed_skill_types?.length ? detail.allowed_skill_types : (entry?.allowed ?? []),
        locale,
      ),
    [detail?.allowed_skill_types, entry?.allowed, locale],
  );
  const excludedLabel = useMemo(
    () =>
      formatSkillTypeRpn(
        detail?.excluded_skill_types?.length ? detail.excluded_skill_types : (entry?.excluded ?? []),
        locale,
      ),
    [detail?.excluded_skill_types, entry?.excluded, locale],
  );

  return (
    <div
      className={cn(
        "rounded-app-sm border border-border bg-bg/65 text-xs space-y-3",
        compact ? "p-2.5" : "p-3.5",
      )}
    >
      {supportNodes && (
        <p className="text-fg-subtle leading-relaxed">{supportNodes}</p>
      )}

      {(entry?.uncraftable_gem || entry?.is_lineage || metaPills.length > 0) && (
        <div className="flex flex-wrap items-center gap-1.5 tabular-nums">
          {entry?.is_lineage ? (
            <Badge variant="primary">{t("skills.lineageBadge")}</Badge>
          ) : null}
          {entry?.uncraftable_gem ? (
            <Badge variant="outline">{t("skills.uncraftableBadge")}</Badge>
          ) : null}
          {metaPills.map((pill) => (
            <Badge key={pill} variant="outline">{pill}</Badge>
          ))}
        </div>
      )}

      {isSupport && (allowedLabel || excludedLabel) && (
        <div className="flex flex-wrap gap-x-4 gap-y-1 text-[0.6875rem] text-muted">
          {allowedLabel && (
            <span>
              <strong className="font-medium text-fg-subtle">{t("skills.detailsAllowed")}:</strong>{" "}
              {allowedLabel}
            </span>
          )}
          {excludedLabel && (
            <span>
              <strong className="font-medium text-warning">{t("skills.detailsExcluded")}:</strong>{" "}
              {excludedLabel}
            </span>
          )}
        </div>
      )}

      {!adapter.skillDetail ? (
        <p className="text-[0.6875rem] text-muted">{t("skills.detailsWasmHint")}</p>
      ) : pending && !detail ? (
        <p role="status" className="inline-flex items-center gap-1.5 text-muted">
          <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
          {t("skills.detailsLoading")}
        </p>
      ) : error ? (
        <p role="alert" className="text-negative wrap-anywhere">{error}</p>
      ) : detail ? (
        <>
          {currentEffectLines.length > 0 && (
            <div className="space-y-1">
              <div className="text-[0.6875rem] font-semibold text-muted">
                {t("skills.detailsCurrentStats", { level: currentRow?.level ?? currentLevel })}
              </div>
              <ul className="p-0 list-none space-y-0.5 text-fg">
                {currentEffectLines.map(({ key, text, isFallback }) => (
                  <li
                    key={key}
                    className={cn(
                      "leading-snug whitespace-pre-line",
                      isFallback ? "font-mono text-[0.6875rem] text-muted" : "text-[#9eb6ff]",
                    )}
                  >
                    {text}
                  </li>
                ))}
              </ul>
            </div>
          )}

          {qualityLines.length > 0 && (
            <div className="space-y-1 border-t border-border/60 pt-2">
              <div className="flex flex-wrap items-center justify-between gap-2 text-[0.6875rem] font-semibold text-muted">
                <span>{t("skills.detailsQuality")}</span>
                <span className="font-normal tabular-nums">
                  {t("skills.detailsQualityAt", { q: qualityLines[0]!.previewQ })}
                </span>
              </div>
              <ul className="p-0 list-none space-y-0.5">
                {qualityLines.map(({ statId, text, rate }) => (
                  <li key={statId} className="flex flex-wrap items-baseline justify-between gap-2">
                    <span className="text-[#88a8ff]">{text}</span>
                    <span className="font-mono text-[0.6875rem] text-muted tabular-nums">{rate}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}

          {detail.levels.length > 1 && (
            <ScalingTable
              levels={detail.levels}
              currentLevel={currentLevel}
              constantMap={constantMap}
              scope={scope}
              pending={pending}
              showAllLevels={showAllLevels}
              onToggleAllLevels={() => setShowAllLevels((v) => !v)}
              developerMode={developerMode}
            />
          )}
        </>
      ) : null}
    </div>
  );
}

import { useMemo, useState } from "react";
import { ArrowRightIcon, GemIcon, LoaderCircleIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "../../components/ui/Card";
import { useBuild } from "../../engine/BuildProvider";
import {
  evaluateEquipment,
  findItemBase,
  impactMetrics,
  occupiedSlots,
  type Impact,
} from "../../engine/equipment";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { parseRawItemText, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import {
  assignBasesToPaperSlots,
  PAPER_SLOTS,
  selectEvalMetrics,
  type PaperSlotId,
  type PaperSlotMeta,
} from "../../engine/presets";
import { useAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { RARITY_TEXT } from "../items/ItemPreview";
import {
  ALL_RESIST_METRICS,
  computeRemovalContribution,
  findWeakestSlotId,
  nearestNotableName,
  type CharacterGoals,
  type RemovalContribution,
  type WeakestSlotFocus,
} from "./tradeHelpers";

interface EquippedRow {
  slot: PaperSlotMeta;
  item?: ParsedItemMeta;
  baseId?: string;
  contribution?: RemovalContribution;
}

interface JewelRow {
  socketId: number;
  label: string;
  item?: ParsedItemMeta;
  contribution?: RemovalContribution;
}

export function TradeEquippedView({
  goals,
  onSelectSlot,
  onSelectSocket,
}: {
  goals: CharacterGoals;
  onSelectSlot: (slot: PaperSlotId) => void;
  onSelectSocket: (socketId: number) => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const engine = useBuild();
  const {
    build,
    catalog,
    localeNames,
    localizeBase,
    translateName,
    slotItemIds,
    slotItemTexts,
    vaultItems,
    jewelSocketItemIds,
    evalReport,
    evalBatch,
    evalSpec,
    navigate,
    developerMode,
  } = engine;

  const occupied = useMemo(() => occupiedSlots(engine), [build, catalog, slotItemIds, slotItemTexts]);
  const occupiedIds = useMemo(() => new Set(occupied.map((s) => s.id)), [occupied]);
  const emptyBodySlots = useMemo(
    () => PAPER_SLOTS.filter((s) => s.section === "body" && !occupiedIds.has(s.id)),
    [occupiedIds],
  );

  const socketIds = useMemo(() => {
    const set = new Set<number>();
    for (const [id] of build.socketed_jewels ?? []) set.add(id);
    for (const [id] of build.socketed_jewel_anoints ?? []) set.add(id);
    for (const [id] of build.radius_jewel_grants ?? []) set.add(id);
    for (const key of Object.keys(jewelSocketItemIds)) {
      const id = Number(key);
      if (Number.isSafeInteger(id) && id > 0) set.add(id);
    }
    return [...set].sort((a, b) => a - b);
  }, [build.socketed_jewels, build.socketed_jewel_anoints, build.radius_jewel_grants, jewelSocketItemIds]);

  const evalGear = useMemo(() => {
    if (!occupied.length) return null;
    return async (signal: AbortSignal) => {
      const impacts = await evaluateEquipment(
        engine,
        occupied.map((s) => ({ slot: s.id })),
        signal,
      );
      return new Map<PaperSlotId, RemovalContribution>(
        occupied.map((s, i) => [s.id, computeRemovalContribution(impacts[i]!)]),
      );
    };
  }, [occupied, build, catalog, slotItemIds, slotItemTexts, evalBatch, evalSpec]);

  const evalJewels = useMemo(() => {
    if (!socketIds.length) return null;
    return async (signal: AbortSignal) => {
      const available = selectEvalMetrics(build);
      const metrics = impactMetrics.filter((m) => available.includes(m));
      const batch = await evalBatch(
        [[], ...socketIds.map((graph_id) => [{ op: "remove_jewel" as const, graph_id }])],
        metrics,
        signal,
      );
      if (!batch) return new Map<number, RemovalContribution>();
      const read = (idx: number) => ({
        complete: batch.complete[idx]!,
        metrics: Object.fromEntries(
          batch.metric_ids.map((m, mi) => [m, batch.values[idx * batch.metric_ids.length + mi]]),
        ),
      });
      const before = read(0);
      return new Map<number, RemovalContribution>(
        socketIds.map((id, i) => {
          const impact: Impact = { before, after: read(i + 1) };
          return [id, computeRemovalContribution(impact)];
        }),
      );
    };
  }, [socketIds, build, evalBatch]);

  const gearAnalysis = useAnalysis(evalGear);
  const jewelAnalysis = useAnalysis(evalJewels);

  const bindings = useMemo(
    () => assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, { slotItemIds, slotItemTexts }),
    [build.equipped_bases, catalog, slotItemIds, slotItemTexts],
  );
  const vaultById = useMemo(() => new Map(vaultItems.map((v) => [v.id, v])), [vaultItems]);

  const gearRows = useMemo<EquippedRow[]>(
    () =>
      occupied.map((slot) => {
        const bound = bindings.get(slot.id);
        const raw = slotItemTexts[slot.id];
        const stored = slotItemIds[slot.id] ? vaultById.get(slotItemIds[slot.id]!) : undefined;
        const item = stored ?? (raw ? parseRawItemText(`slot:${slot.id}`, raw) : undefined);
        const baseId =
          bound?.baseId ?? (item ? findItemBase(item, catalog, localeNames)?.id : undefined);
        return {
          slot,
          item,
          baseId,
          contribution: gearAnalysis.data?.get(slot.id),
        };
      }),
    [occupied, bindings, slotItemTexts, slotItemIds, vaultById, catalog, localeNames, gearAnalysis.data],
  );

  const [weakestFocus, setWeakestFocus] = useState<WeakestSlotFocus>("combined");

  const weakestSlot = useMemo(() => {
    const scored = gearRows
      .filter((r): r is EquippedRow & { contribution: RemovalContribution } => !!r.contribution)
      .map((r) => ({ slot: r.slot.id, contribution: r.contribution }));
    return findWeakestSlotId(scored, weakestFocus);
  }, [gearRows, weakestFocus]);

  const weakestBadgeKey =
    weakestFocus === "dps"
      ? "tradePage.weakestDps"
      : weakestFocus === "ehp"
        ? "tradePage.weakestEhp"
        : "tradePage.weakestCombined";

  const jewelRows = useMemo<JewelRow[]>(
    () =>
      socketIds.map((socketId) => {
        const near = nearestNotableName(socketId, catalog?.raw.passives, translateName);
        const label = near
          ? t("tradePage.jewelSocketNear", { name: near })
          : t("tradePage.jewelSocketId", { id: socketId });
        const itemId = jewelSocketItemIds[socketId];
        return {
          socketId,
          label,
          item: itemId ? vaultById.get(itemId) : undefined,
          contribution: jewelAnalysis.data?.get(socketId),
        };
      }),
    [socketIds, catalog, translateName, t, jewelSocketItemIds, vaultById, jewelAnalysis.data],
  );

  const metrics = evalReport?.metrics ?? {};
  const hasIncompleteGear = gearRows.some((r) => r.contribution && !r.contribution.complete);
  const showEhpColumn = gearRows.some(
    (r) => r.contribution?.ehpPct !== null && r.contribution?.ehpPct !== undefined,
  );

  return (
    <div className="space-y-4">
      <div className="surface-card overflow-hidden grid grid-cols-2 sm:grid-cols-4 divide-y sm:divide-y-0 sm:divide-x divide-border">
        {ALL_RESIST_METRICS.map((res) => {
          const val = metrics[res];
          const goal = goals[res];
          const low = goal > 0 && val !== undefined && val < goal;
          return (
            <div
              key={res}
              className={`px-3.5 py-2.5 text-xs ${low ? "bg-warning-bg/25" : ""}`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-[0.6875rem] text-muted">{t(`metric.${res}`)}</span>
                {goal > 0 && (
                  <span className="text-[0.6875rem] text-muted tabular-nums">
                    {t("tradePage.localGoalBadge", { value: `${goal}%` })}
                  </span>
                )}
              </div>
              <div className={`mt-1 text-sm font-semibold tabular-nums ${low ? "text-warning" : "text-fg"}`}>
                {formatMetricValue(res, val)}
              </div>
            </div>
          );
        })}
      </div>

      <Card>
        <CardHeader>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <CardTitle>{t("tradePage.equippedHeading")}</CardTitle>
              {developerMode && hasIncompleteGear && (
                <Badge variant="warning">{t("plan.incomplete")}</Badge>
              )}
            </div>
            <CardDescription>{t("tradePage.equippedHint")}</CardDescription>
          </div>
          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <div
              role="group"
              aria-label={t("tradePage.weakestFocusLabel")}
              className="inline-flex items-center rounded-app-sm border border-border bg-bg/60 p-0.5 text-[0.6875rem]"
            >
              {(
                [
                  ["combined", "tradePage.weakestFocusCombined"],
                  ["dps", "tradePage.weakestFocusDps"],
                  ["ehp", "tradePage.weakestFocusEhp"],
                ] as const
              ).map(([id, key]) => (
                <button
                  key={id}
                  type="button"
                  aria-pressed={weakestFocus === id}
                  onClick={() => setWeakestFocus(id)}
                  className={`px-2 py-0.5 rounded-[3px] font-medium cursor-pointer transition-colors ${
                    weakestFocus === id
                      ? "bg-primary text-primary-fg"
                      : "text-muted hover:text-fg"
                  }`}
                >
                  {t(key)}
                </button>
              ))}
            </div>
            {gearAnalysis.pending && (
              <LoaderCircleIcon className="size-4 text-primary motion-safe:animate-spin shrink-0" aria-hidden="true" />
            )}
          </div>
        </CardHeader>
        <CardContent className="space-y-2">
          {gearAnalysis.error && (
            <p role="alert" className="text-xs text-negative">
              {gearAnalysis.error}
            </p>
          )}
          {!gearRows.length ? (
            <p className="text-xs text-muted py-2">{t("overview.ablationEmpty")}</p>
          ) : (
            <div>
              <div className="hidden sm:grid sm:grid-cols-[2.25rem_4.75rem_minmax(0,1fr)_5.25rem_5.25rem_1rem] items-center gap-3 px-2 pb-2 border-b border-border text-[0.6875rem] font-medium text-muted">
                <span aria-hidden="true" />
                <span>{t("tradePage.targetModeSlot")}</span>
                <span>{t("nav.items")}</span>
                <span className="text-right">{t("tradePage.contributionDps")}</span>
                <span className="text-right">
                  {t(showEhpColumn ? "tradePage.contributionEhp" : "tradePage.contributionLife")}
                </span>
                <span aria-hidden="true" />
              </div>
              <div className="divide-y divide-border/70">
                {gearRows.map(({ slot, item, baseId, contribution }) => {
                  const isWeakest = weakestSlot === slot.id;
                  const sprite = resolveItemSprite(
                    manifest,
                    baseId,
                    item?.rarity === "UNIQUE" ? item.title : undefined,
                    item?.baseName,
                  );
                  const title = item
                    ? translateName(item.title)
                    : baseId
                      ? localizeBase(baseId)
                      : t(slot.labelKey);
                  const sub = baseId
                    ? localizeBase(baseId)
                    : item?.baseName
                      ? translateName(item.baseName)
                      : undefined;
                  const dpsVal =
                    contribution?.dpsPct !== null && contribution?.dpsPct !== undefined
                      ? formatPct(contribution.dpsPct)
                      : "—";
                  const dpsPositive = (contribution?.dpsPct ?? 0) > 0.05;
                  const defVal =
                    contribution?.ehpPct !== null && contribution?.ehpPct !== undefined
                      ? formatPct(contribution.ehpPct)
                      : contribution
                        ? formatDelta(contribution.lifeDelta, "max_life")
                        : "—";
                  const defPositive =
                    (contribution?.ehpPct ?? 0) > 0.05 || (contribution?.lifeDelta ?? 0) > 0;

                  return (
                    <button
                      key={slot.id}
                      type="button"
                      onClick={() => onSelectSlot(slot.id)}
                      className="group w-full py-2.5 px-2 rounded-app-sm grid grid-cols-[2.25rem_minmax(0,1fr)_auto] sm:grid-cols-[2.25rem_4.75rem_minmax(0,1fr)_5.25rem_5.25rem_1rem] items-center gap-3 text-left hover:bg-accent/60 transition-colors cursor-pointer"
                    >
                      <span className="flex items-center justify-center w-9 h-9 shrink-0">
                        <ArtSprite manifest={manifest} frame={sprite} size={30} />
                      </span>
                      <span className="hidden sm:block text-[0.6875rem] font-medium text-muted truncate">
                        {t(slot.labelKey)}
                      </span>
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span className="sm:hidden text-[0.6875rem] font-medium text-muted shrink-0">
                            {t(slot.labelKey)}
                          </span>
                          <span
                            className={`text-xs font-semibold truncate ${
                              item ? RARITY_TEXT[item.rarity] : "text-fg"
                            }`}
                          >
                            {title}
                          </span>
                          {isWeakest && (
                            <Badge variant="warning" className="shrink-0">
                              {t(weakestBadgeKey)}
                            </Badge>
                          )}
                        </div>
                        {sub && sub !== title && (
                          <div className="text-[0.6875rem] text-muted truncate mt-0.5">{sub}</div>
                        )}
                      </div>
                      <div className="flex items-center gap-3 sm:contents text-xs tabular-nums">
                        <span
                          className={`text-right font-medium ${
                            dpsPositive ? "text-fg font-semibold" : "text-muted"
                          }`}
                        >
                          {dpsVal}
                        </span>
                        <span
                          className={`text-right font-medium ${
                            defPositive ? "text-fg font-semibold" : "text-muted"
                          }`}
                        >
                          {defVal}
                        </span>
                        <ArrowRightIcon
                          className="hidden sm:block size-3.5 text-muted/70 group-hover:text-fg group-hover:translate-x-0.5 transition-all"
                          aria-hidden="true"
                        />
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {emptyBodySlots.length > 0 && (
            <div className="pt-3 border-t border-border space-y-2">
              <div className="text-[0.6875rem] font-medium text-muted">
                {t("tradePage.emptySlotsHeading")}
              </div>
              <div className="flex flex-wrap gap-1.5">
                {emptyBodySlots.map((slot) => (
                  <Button
                    key={slot.id}
                    size="sm"
                    variant="outline"
                    onClick={() => onSelectSlot(slot.id)}
                  >
                    {t(slot.labelKey)}
                  </Button>
                ))}
              </div>
            </div>
          )}
        </CardContent>
      </Card>

      {jewelRows.length > 0 && (
        <Card>
          <CardHeader>
            <div className="flex items-center gap-2">
              <GemIcon className="size-4 text-primary" aria-hidden="true" />
              <CardTitle>{t("tradePage.jewelsHeading")}</CardTitle>
            </div>
            {jewelAnalysis.pending && (
              <LoaderCircleIcon className="size-4 text-primary motion-safe:animate-spin" aria-hidden="true" />
            )}
          </CardHeader>
          <CardContent className="divide-y divide-border">
            {jewelRows.map(({ socketId, label, item, contribution }) => (
              <div
                key={socketId}
                className="py-2 flex flex-wrap items-center justify-between gap-2 text-xs"
              >
                <button
                  type="button"
                  onClick={() => onSelectSocket(socketId)}
                  className="min-w-0 flex-1 text-left hover:text-primary transition-colors cursor-pointer"
                >
                  <div
                    className={`font-semibold truncate ${
                      item ? RARITY_TEXT[item.rarity] : "text-fg"
                    }`}
                  >
                    {item ? translateName(item.title) : label}
                  </div>
                  <div className="text-[0.6875rem] text-muted truncate">{label}</div>
                </button>
                <div className="flex items-center gap-3 tabular-nums">
                  <span>
                    {t("tradePage.contributionDps")}{" "}
                    <strong>
                      {contribution?.dpsPct !== null && contribution?.dpsPct !== undefined
                        ? formatPct(contribution.dpsPct)
                        : "—"}
                    </strong>
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => navigate("tree", { socket: socketId })}
                  >
                    {t("tradePage.openInTree")}
                  </Button>
                </div>
              </div>
            ))}
          </CardContent>
        </Card>
      )}
    </div>
  );
}

import { useMemo } from "react";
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
import {
  ALL_RESIST_METRICS,
  computeRemovalContribution,
  findWeakestSlotId,
  nearestNotableName,
  type CharacterGoals,
  type RemovalContribution,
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

  const weakestSlot = useMemo(() => {
    const scored = gearRows
      .filter((r): r is EquippedRow & { contribution: RemovalContribution } => !!r.contribution)
      .map((r) => ({ slot: r.slot.id, contribution: r.contribution }));
    return findWeakestSlotId(scored);
  }, [gearRows]);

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

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
        {ALL_RESIST_METRICS.map((res) => {
          const val = metrics[res];
          const goal = goals[res];
          const low = goal > 0 && val !== undefined && val < goal;
          return (
            <div
              key={res}
              className={`rounded-app-sm border px-3 py-2 text-xs ${
                low ? "border-warning/50 bg-warning-bg/30" : "border-border bg-surface"
              }`}
            >
              <div className="text-[0.6875rem] text-muted">{t(`metric.${res}`)}</div>
              <div className="mt-0.5 flex items-baseline justify-between gap-2 tabular-nums">
                <span className={`font-semibold ${low ? "text-warning" : "text-fg"}`}>
                  {formatMetricValue(res, val)}
                </span>
                {goal > 0 && (
                  <span className="text-[0.6875rem] text-muted">
                    {t("tradePage.localGoalBadge", { value: `${goal}%` })}
                  </span>
                )}
              </div>
            </div>
          );
        })}
      </div>

      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("tradePage.equippedHeading")}</CardTitle>
            <CardDescription>{t("tradePage.equippedHint")}</CardDescription>
          </div>
          {gearAnalysis.pending && (
            <LoaderCircleIcon className="size-4 text-primary motion-safe:animate-spin shrink-0" aria-hidden="true" />
          )}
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
            <div className="divide-y divide-border">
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
                const sub = baseId ? localizeBase(baseId) : item?.baseName;
                return (
                  <button
                    key={slot.id}
                    type="button"
                    onClick={() => onSelectSlot(slot.id)}
                    className="w-full py-2.5 px-2 -mx-2 rounded-app-sm flex flex-wrap sm:flex-nowrap items-center gap-3 text-left hover:bg-accent/60 transition-colors cursor-pointer"
                  >
                    <ArtSprite manifest={manifest} frame={sprite} size={32} className="shrink-0" />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge variant="outline">{t(slot.labelKey)}</Badge>
                        <span
                          className={`text-xs font-semibold truncate ${
                            item?.rarity === "UNIQUE" ? "text-[var(--rarity-unique)]" : "text-fg"
                          }`}
                        >
                          {title}
                        </span>
                        {isWeakest && <Badge variant="warning">{t("tradePage.weakest")}</Badge>}
                        {contribution && !contribution.complete && (
                          <Badge variant="warning">{t("plan.incomplete")}</Badge>
                        )}
                      </div>
                      {sub && sub !== title && (
                        <div className="text-[0.6875rem] text-muted truncate mt-0.5">{sub}</div>
                      )}
                    </div>
                    <div className="flex items-center gap-4 text-xs tabular-nums shrink-0 ml-auto">
                      <div className="text-right">
                        <div className="text-[0.6875rem] text-muted">{t("tradePage.contributionDps")}</div>
                        <div className="font-semibold text-fg">
                          {contribution?.dpsPct !== null && contribution?.dpsPct !== undefined
                            ? formatPct(contribution.dpsPct)
                            : "—"}
                        </div>
                      </div>
                      <div className="text-right">
                        <div className="text-[0.6875rem] text-muted">
                          {contribution?.ehpPct !== null && contribution?.ehpPct !== undefined
                            ? t("tradePage.contributionEhp")
                            : t("tradePage.contributionLife")}
                        </div>
                        <div className="font-semibold text-fg">
                          {contribution?.ehpPct !== null && contribution?.ehpPct !== undefined
                            ? formatPct(contribution.ehpPct)
                            : contribution
                              ? formatDelta(contribution.lifeDelta, "max_life")
                              : "—"}
                        </div>
                      </div>
                      <ArrowRightIcon className="size-3.5 text-muted" aria-hidden="true" />
                    </div>
                  </button>
                );
              })}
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
                  <div className="font-semibold text-fg truncate">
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

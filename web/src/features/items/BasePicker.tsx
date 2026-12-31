import { useMemo, useState } from "react";
import { LoaderCircleIcon, SearchIcon, SparklesIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, type PaperSlotId, isSquireSlot } from "../../engine/presets";
import type { MetricId } from "../../engine/types";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { useI18n, type TranslationKey } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { PlanReportTable } from "../shared/PlanReportTable";
import { baseAttributeReqs, filterCompatibleBases } from "./baseItemHelpers";

const ATTR_COLORS: Record<"str" | "dex" | "int", string> = {
  str: "var(--color-str)",
  dex: "var(--color-dex)",
  int: "var(--color-int)",
};

export function BasePicker({
  selectedSlot,
  bound,
  planner = false,
}: {
  selectedSlot: PaperSlotId;
  bound?: { baseId: string };
  planner?: boolean;
}) {
  const { t } = useI18n();
  const { catalog, localizeBase, localizeSkill, equipPaperSlotBase, runPlan, notify } = useBuild();
  const manifest = useArtManifest();
  const [baseSearch, setBaseSearch] = useState("");
  const [showHidden, setShowHidden] = useState(false);
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");
  const slotMeta = PAPER_SLOT_MAP.get(selectedSlot)!;
  const squireSelected = isSquireSlot(selectedSlot);
  // Filter catalog bases for selected slot (hidden bases excluded by default & always in planner).
  const compatibleBases = useMemo(
    () =>
      filterCompatibleBases(catalog?.raw.bases ?? [], {
        allowedGroups: slotMeta.allowedGroups,
        query: baseSearch,
        localizeBase,
        includeHidden: planner ? false : showHidden,
        limit: 60,
      }),
    [catalog, slotMeta.allowedGroups, baseSearch, localizeBase, planner, showHidden],
  );

  const hasHiddenInSlot = useMemo(() => {
    if (planner) return false;
    const allowed = new Set(slotMeta.allowedGroups);
    return (catalog?.raw.bases ?? []).some(
      (b) => b.hidden && !b.id.includes("Gamble") && allowed.has(b.slot_group),
    );
  }, [catalog, slotMeta.allowedGroups, planner]);

  const planRequest = useMemo(() => {
    if (!planner || squireSelected || !compatibleBases.length) return null;
    const candidates = compatibleBases.slice(0, 12).map((b) => b.id);
    return (signal: AbortSignal) =>
      runPlan(
        { kind: "bases", slot: slotMeta.engineSlot, candidates, metric: planMetric, top_k: 12 },
        signal,
      );
  }, [planner, squireSelected, compatibleBases, slotMeta, planMetric, runPlan]);
  const plan = useManualAnalysis(planRequest);

  if (planner)
    return !squireSelected ? (
      <div className="border-t border-border pt-4 flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-xs font-semibold text-fg flex items-center gap-1.5">
              <SparklesIcon className="size-3.5 text-primary" />
              {t("items.plannerTitle")}
            </h3>
            <p className="text-[0.6875rem] text-muted mt-0.5">{t("items.plannerDesc")}</p>
          </div>
          <div className="flex items-center gap-2">
            <NativeSelect
              size="sm"
              aria-label={t("items.targetMetric")}
              value={planMetric}
              onValueChange={(value) => setPlanMetric(value as MetricId)}
              className="bg-bg"
            >
              <option value="combined_dps">{t("metric.combined_dps")}</option>
              <option value="minion_dps">{t("metric.minion_dps")}</option>
              <option value="ehp">{t("metric.ehp")}</option>
              <option value="armour">{t("metric.armour")}</option>
              <option value="evasion">{t("metric.evasion")}</option>
              <option value="max_es">{t("metric.max_es")}</option>
            </NativeSelect>
            <Button
              size="sm"
              variant="secondary"
              disabled={plan.pending || !planRequest}
              onClick={() => void plan.run()}
            >
              {plan.pending ? <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" /> : null}
              {plan.pending ? t("items.ranking") : t("items.rankAction")}
            </Button>
          </div>
        </div>

        {plan.error ? <p className="text-xs text-negative">{plan.error}</p> : null}

        {plan.data ? (
          <PlanReportTable
            report={plan.data}
            applyLabel={t("plan.equip")}
            formatCandidate={(id) => localizeBase(id)}
            onApply={(baseId) => {
              equipPaperSlotBase(selectedSlot, baseId);
              notify(`${t("items.equipAction")}: ${localizeBase(baseId)}`, "positive");
            }}
          />
        ) : null}
      </div>
    ) : null;
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative flex-1 min-w-[12rem]">
          <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <Input
            value={baseSearch}
            onValueChange={setBaseSearch}
            placeholder={t("items.searchBase", {
              slot: t(slotMeta.labelKey),
            })}
            className="pl-8"
          />
        </div>
        {hasHiddenInSlot ? (
          <label className="inline-flex items-center gap-1.5 text-[0.6875rem] text-muted hover:text-fg cursor-pointer select-none whitespace-nowrap">
            <input
              type="checkbox"
              checked={showHidden}
              onChange={(e) => setShowHidden(e.currentTarget.checked)}
              className="accent-[var(--primary)]"
            />
            <span>{t("items.showHiddenBases")}</span>
          </label>
        ) : null}
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-[28rem] overflow-y-auto pr-1">
        {compatibleBases.map((b) => {
          const sprite = resolveItemSprite(manifest, b.id, b.name);
          const equipped = bound?.baseId === b.id;
          const attrReqs = baseAttributeReqs(b);
          const maxSockets = b.max_sockets ?? 0;
          const grantedSkills = b.granted_skills ?? [];
          const hasMetaRow = attrReqs.length > 0 || maxSockets > 0 || grantedSkills.length > 0;
          const fullSkillsTitle =
            grantedSkills.length > 0
              ? grantedSkills.map((id) => localizeSkill(id)).join(", ")
              : undefined;
          return (
            <button
              key={b.id}
              type="button"
              onClick={() => {
                equipPaperSlotBase(selectedSlot, b.id);
                notify(`${t("items.equipAction")}: ${localizeBase(b.id)}`, "positive");
              }}
              className={`flex items-start gap-2.5 rounded-app-sm border p-2 text-left cursor-pointer transition-colors ${
                equipped
                  ? "border-primary bg-accent/55"
                  : "border-border bg-bg/50 hover:border-border-strong"
              }`}
            >
              {sprite ? (
                <ArtSprite manifest={manifest} frame={sprite} size={34} className="shrink-0 mt-0.5" />
              ) : null}
              <div className="min-w-0 flex-1 space-y-1">
                <div className="flex items-center justify-between gap-1.5">
                  <div className="text-xs font-medium text-fg truncate">{localizeBase(b.id)}</div>
                  {maxSockets > 0 ? (
                    <Badge variant="outline" className="px-1.5 py-0 text-[0.625rem] tabular-nums shrink-0">
                      {t("items.maxSocketsBadge", { count: maxSockets })}
                    </Badge>
                  ) : null}
                </div>
                <div className="text-[0.6875rem] text-muted tabular-nums">
                  {t("items.levelReq")} {b.drop_level}
                  {b.weapon
                    ? ` · ${b.weapon[0]}–${b.weapon[1]} · ${(b.weapon[3] / 1000).toFixed(2)}s`
                    : ""}
                  {b.armour
                    ? ` · ${[
                        b.armour[0] ? `${t("metric.armour")} ${b.armour[0]}` : "",
                        b.armour[1] ? `${t("metric.evasion")} ${b.armour[1]}` : "",
                        b.armour[2] ? `${t("metric.max_es")} ${b.armour[2]}` : "",
                      ]
                        .filter(Boolean)
                        .join(" / ")}`
                    : ""}
                </div>
                {hasMetaRow ? (
                  <div className="flex flex-wrap items-center gap-1 pt-0.5">
                    {attrReqs.map(({ code, value }) => (
                      <span
                        key={code}
                        className="text-[0.625rem] font-medium tabular-nums"
                        style={{ color: ATTR_COLORS[code] }}
                      >
                        {t(`attr.${code}Short` as TranslationKey)} {value}
                      </span>
                    ))}
                    {grantedSkills.length > 0 ? (
                      <Badge
                        variant="primary"
                        title={fullSkillsTitle}
                        className="px-1.5 py-0 text-[0.625rem] max-w-full"
                      >
                        <span className="truncate">
                          {grantedSkills
                            .slice(0, 2)
                            .map((id) => localizeSkill(id))
                            .join(" / ")}
                          {grantedSkills.length > 2
                            ? ` ${t("items.moreSkillsCount", { count: grantedSkills.length - 2 })}`
                            : ""}
                        </span>
                      </Badge>
                    ) : null}
                    {grantedSkills.length > 0 && b.no_reservation_grants ? (
                      <Badge variant="positive" className="px-1.5 py-0 text-[0.625rem]">
                        {t("items.noReservationBadge")}
                      </Badge>
                    ) : null}
                  </div>
                ) : null}
              </div>
            </button>
          );
        })}
      </div>
    </div>
  );
}

import { useMemo, useState } from "react";
import { LoaderCircleIcon, SearchIcon, SparklesIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, type PaperSlotId, isSquireSlot } from "../../engine/presets";
import type { MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { PlanReportTable } from "../shared/PlanReportTable";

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
  const {
    catalog,
    evalReport,
    localizeBase,
    equipPaperSlotBase,
    planReports,
    planLoading,
    planErrors,
    runPlan,
    notify,
  } = useBuild();
  const manifest = useArtManifest();
  const [baseSearch, setBaseSearch] = useState("");
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");
  const slotMeta = PAPER_SLOT_MAP.get(selectedSlot)!;
  const squireSelected = isSquireSlot(selectedSlot);
  // Filter catalog bases for selected slot
  const compatibleBases = useMemo(() => {
    const all = catalog?.raw.bases ?? [];
    const allowed = new Set(slotMeta.allowedGroups);
    const q = baseSearch.trim().toLowerCase();
    return all
      .filter((b) => {
        if (b.id.includes("Gamble")) return false;
        if (!allowed.has(b.slot_group)) return false;
        if (!q) return true;
        const loc = localizeBase(b.id).toLowerCase();
        return loc.includes(q) || b.name.toLowerCase().includes(q);
      })
      .sort((a, b) => b.drop_level - a.drop_level)
      .slice(0, 60);
  }, [catalog, slotMeta.allowedGroups, baseSearch, localizeBase]);

  const handleRankSlotBases = () => {
    const top12 = compatibleBases.slice(0, 12).map((b) => b.id);
    if (top12.length === 0) return;
    void runPlan({
      kind: "bases",
      slot: slotMeta.engineSlot,
      candidates: top12,
      metric: planMetric,
      top_k: 12,
    });
  };

  const basePlanReport = planReports.bases;
  const basePlanLoading = Boolean(planLoading.bases);
  const basePlanErr = planErrors.bases;

  if (planner)
    return !squireSelected ? (
      <div className="border-t border-border pt-4 flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-xs font-semibold text-fg flex items-center gap-1.5">
              <SparklesIcon className="size-3.5 text-primary" />
              {t("items.plannerTitle")}
            </h3>
            <p className="text-[11px] text-muted mt-0.5">{t("items.plannerDesc")}</p>
          </div>
          <div className="flex items-center gap-2">
            <select
              aria-label={t("items.targetMetric")}
              value={planMetric}
              onChange={(e) => setPlanMetric(e.target.value as MetricId)}
              className="h-7 rounded-app-sm border border-border bg-bg px-2 text-xs text-fg outline-none"
            >
              <option value="combined_dps">{t("metric.combined_dps")}</option>
              <option value="minion_dps">{t("metric.minion_dps")}</option>
              <option value="ehp">{t("metric.ehp")}</option>
              <option value="armour">{t("metric.armour")}</option>
              <option value="evasion">{t("metric.evasion")}</option>
              <option value="max_es">{t("metric.max_es")}</option>
            </select>
            <Button
              size="sm"
              variant="secondary"
              disabled={basePlanLoading}
              onClick={handleRankSlotBases}
            >
              {basePlanLoading ? <LoaderCircleIcon className="size-3.5 animate-spin" /> : null}
              {basePlanLoading ? t("items.ranking") : t("items.rankAction")}
            </Button>
          </div>
        </div>

        {basePlanErr ? <p className="text-xs text-negative">{basePlanErr}</p> : null}

        {basePlanReport ? (
          <PlanReportTable
            report={basePlanReport}
            applyLabel={t("plan.equip")}
            formatCandidate={(id) => localizeBase(id)}
            baselineUnsupportedCount={evalReport?.coverage_gate.unsupported.length}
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
      <div className="relative">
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
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-[28rem] overflow-y-auto pr-1">
        {compatibleBases.map((b) => {
          const sprite = resolveItemSprite(manifest, b.id, b.name);
          const equipped = bound?.baseId === b.id;
          return (
            <button
              key={b.id}
              type="button"
              onClick={() => {
                equipPaperSlotBase(selectedSlot, b.id);
                notify(`${t("items.equipAction")}: ${localizeBase(b.id)}`, "positive");
              }}
              className={`flex items-center gap-2.5 rounded-app-sm border p-2 text-left cursor-pointer transition-colors ${
                equipped
                  ? "border-primary bg-accent/55"
                  : "border-border bg-bg/50 hover:border-border-strong"
              }`}
            >
              {sprite ? (
                <ArtSprite manifest={manifest} frame={sprite} size={34} className="shrink-0" />
              ) : null}
              <div className="min-w-0 flex-1">
                <div className="text-xs font-medium text-fg truncate">{localizeBase(b.id)}</div>
                <div className="text-[11px] text-muted tabular-nums">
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
              </div>
            </button>
          );
        })}
      </div>
    </div>
  );
}

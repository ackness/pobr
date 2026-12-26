import { useDeferredValue, useMemo, useState } from "react";
import {
  SearchIcon,
  ShieldIcon,
  SparklesIcon,
  Trash2Icon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import {
  PAPER_SLOT_MAP,
  assignBasesToPaperSlots,
  engineSlotForBase,
  type PaperSlotId,
} from "../../engine/presets";
import type { MetricId, UiBaseItem } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import { Field, FieldLabel, Input } from "../../components/ui/Field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import { Separator } from "../../components/ui/Separator";
import { PlanReportTable } from "../shared/PlanReportTable";
import { ItemPasteBox } from "./ItemPasteBox";
import { PaperDoll } from "./PaperDoll";

const PLAN_METRICS: readonly MetricId[] = [
  "combined_dps",
  "ehp",
  "max_life",
  "armour",
  "evasion",
  "max_es",
];

function formatBaseStats(base: UiBaseItem | undefined): string {
  if (!base) return "";
  if (base.weapon) {
    const [min, max, crit, timeMs] = base.weapon;
    const aps = timeMs > 0 ? (1000 / timeMs).toFixed(2) : "—";
    return `${min}–${max} Phys · ${(crit / 100).toFixed(1)}% Crit · ${aps} APS`;
  }
  if (base.armour) {
    const [ar, ev, es, blk] = base.armour;
    const parts: string[] = [];
    if (ar > 0) parts.push(`AR ${ar}`);
    if (ev > 0) parts.push(`EV ${ev}`);
    if (es > 0) parts.push(`ES ${es}`);
    if (blk > 0) parts.push(`Blk ${blk}%`);
    return parts.join(" · ");
  }
  return `Lv.${base.drop_level}`;
}

export function ItemsPanel({
  incomingPaste,
  onConsumePaste,
}: {
  incomingPaste?: string | null;
  onConsumePaste?: () => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    localizeBase,
    slotItemTexts,
    equipPaperSlotBase,
    removePaperSlotBase,
    setCondition,
    planReports,
    planLoading,
    planErrors,
    runPlan,
  } = useBuild();

  const [selectedSlot, setSelectedSlot] = useState<PaperSlotId>("weapon1");
  const [search, setSearch] = useState("");
  const deferredSearch = useDeferredValue(search);
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");

  const slotAssignments = useMemo(
    () => assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById),
    [build.equipped_bases, catalog?.baseById],
  );

  const selectedMeta = PAPER_SLOT_MAP.get(selectedSlot)!;
  const selectedBinding = slotAssignments.get(selectedSlot);
  const selectedBase = selectedBinding
    ? catalog?.baseById.get(selectedBinding.baseId)
    : undefined;
  const selectedPacket = (build.packets ?? []).find(
    (p) => p.instance_id === `ui_slot:${selectedSlot}`,
  );
  const selectedRawText = slotItemTexts[selectedSlot];

  const limbsInUse =
    slotAssignments.has("arm1") ||
    slotAssignments.has("arm2") ||
    slotAssignments.has("leg1") ||
    slotAssignments.has("leg2");

  const slotBases = useMemo(() => {
    if (!catalog) return [];
    const allowed = new Set(selectedMeta.allowedGroups);
    return catalog.raw.bases
      .filter((b) => allowed.has(b.slot_group) && !b.id.includes("Gamble"))
      .sort((a, b) => b.drop_level - a.drop_level);
  }, [catalog, selectedMeta]);

  const filteredBases = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    if (!q) return slotBases.slice(0, 48);
    return slotBases
      .filter(
        (b) =>
          b.name.toLowerCase().includes(q) ||
          localizeBase(b.id).toLowerCase().includes(q) ||
          b.id.toLowerCase().includes(q),
      )
      .slice(0, 48);
  }, [slotBases, deferredSearch, localizeBase]);

  const activeWeaponSet = build.scenario?.conditions?.includes("weapon_set_two")
    ? 2
    : 1;

  const setWeaponSet = (num: 1 | 2) => {
    setCondition("weapon_set_one", num === 1);
    setCondition("weapon_set_two", num === 2);
  };

  const handlePlanSlot = () => {
    const topCandidates = slotBases.slice(0, 12).map((b) => b.id);
    if (topCandidates.length === 0) return;
    const engSlot = engineSlotForBase(
      selectedSlot,
      topCandidates[0]!,
      catalog?.baseById,
    );
    void runPlan({
      kind: "bases",
      slot: engSlot,
      candidates: topCandidates,
      metric: planMetric,
      top_k: 10,
    });
  };

  const planReport = planReports.bases;
  const isPlanning = Boolean(planLoading.bases);
  const planError = planErrors.bases;

  const renderPaperSlot = (id: PaperSlotId) => {
    const meta = PAPER_SLOT_MAP.get(id)!;
    const binding = slotAssignments.get(id);
    const base = binding ? catalog?.baseById.get(binding.baseId) : undefined;
    const frame = binding
      ? resolveItemSprite(manifest, binding.baseId, base?.name)
      : null;
    const hasCustomMods = Boolean(
      (build.packets ?? []).some((p) => p.instance_id === `ui_slot:${id}`),
    );
    const selected = selectedSlot === id;
    const isSmall = id === "amulet" || id === "ring1" || id === "ring2";
    const isTall = id === "weapon1" || id === "weapon2" || id === "bodyarmour";
    const iconSize = isTall ? 56 : isSmall ? 26 : 38;

    return (
      <button
        type="button"
        onClick={() => setSelectedSlot(id)}
        aria-pressed={selected}
        title={
          binding
            ? `${t(meta.labelKey)}: ${localizeBase(binding.baseId)}`
            : t(meta.labelKey)
        }
        className={`relative w-full h-full rounded-app-sm border flex flex-col items-center justify-center p-1 overflow-hidden cursor-pointer transition-colors ${
          selected
            ? "border-primary bg-accent/45 shadow-[var(--shadow-sm)]"
            : binding
              ? "border-border-strong bg-surface-raised/85 hover:border-primary/60"
              : "border-border/80 bg-surface/50 hover:border-border-strong"
        }`}
      >
        {frame ? (
          <ArtSprite
            manifest={manifest}
            frame={frame}
            size={iconSize}
            className="max-w-full max-h-full object-contain pointer-events-none"
          />
        ) : (
          <span className="text-[10px] font-mono text-muted/80 uppercase tracking-wider">
            {meta.shortLabel}
          </span>
        )}
        {binding && !isSmall ? (
          <span className="w-full text-[10px] leading-tight text-fg/90 truncate text-center mt-0.5 px-0.5">
            {localizeBase(binding.baseId)}
          </span>
        ) : null}
        {hasCustomMods ? (
          <span
            aria-hidden="true"
            className="absolute top-1 right-1 size-1.5 rounded-full bg-primary"
          />
        ) : null}
      </button>
    );
  };

  return (
    <div className="space-y-[var(--space-gap)]">
      <div className="grid grid-cols-1 xl:grid-cols-[minmax(19rem,24rem)_minmax(0,1fr)] gap-[var(--space-gap)] items-start">
        {/* Left: PoE2 Proportional Paper Doll */}
        <Card>
          <CardHeader className="pb-2">
            <div>
              <CardTitle className="flex items-center gap-1.5">
                <ShieldIcon className="size-4 text-primary" aria-hidden="true" />
                {t("items.title")}
              </CardTitle>
              <CardDescription>{t("items.description")}</CardDescription>
            </div>
          </CardHeader>
          <CardContent>
            <PaperDoll
              renderSlot={renderPaperSlot}
              limbsInUse={limbsInUse}
              toolbar={
                <div className="flex items-center justify-between w-full gap-2 text-xs">
                  <span className="text-muted font-medium">
                    {t("items.weaponSet")}
                  </span>
                  <div className="inline-flex rounded-app-sm border border-border bg-bg p-0.5 gap-0.5">
                    {([1, 2] as const).map((ws) => (
                      <button
                        key={ws}
                        type="button"
                        onClick={() => setWeaponSet(ws)}
                        className={`px-2 py-0.5 text-[11px] font-mono rounded-app-sm border-0 cursor-pointer transition-colors ${
                          activeWeaponSet === ws
                            ? "bg-primary text-primary-fg font-semibold"
                            : "bg-transparent text-muted hover:text-fg"
                        }`}
                      >
                        I{ws === 2 ? "I" : ""}
                      </button>
                    ))}
                  </div>
                </div>
              }
            />
          </CardContent>
        </Card>

        {/* Right: Selected Slot Details, Base Picker & Clipboard Paste */}
        <div className="space-y-[var(--space-gap)] min-w-0">
          {/* Selected Slot Card */}
          <Card>
            <CardHeader>
              <div className="flex items-center gap-2.5 min-w-0">
                {selectedBinding ? (
                  <ArtSprite
                    manifest={manifest}
                    frame={resolveItemSprite(
                      manifest,
                      selectedBinding.baseId,
                      selectedBase?.name,
                    )}
                    size={40}
                    className="rounded-app-sm border border-border bg-bg shrink-0"
                  />
                ) : null}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <CardTitle>{t(selectedMeta.labelKey)}</CardTitle>
                    <Badge variant="neutral" className="font-mono">
                      {selectedBinding ? selectedBinding.slot : selectedMeta.engineSlot}
                    </Badge>
                  </div>
                  <CardDescription className="truncate">
                    {selectedBinding
                      ? `${localizeBase(selectedBinding.baseId)}${
                          formatBaseStats(selectedBase)
                            ? ` · ${formatBaseStats(selectedBase)}`
                            : ""
                        }`
                      : t("items.empty")}
                  </CardDescription>
                </div>
              </div>
              {selectedBinding || selectedPacket ? (
                <Button
                  variant="danger"
                  size="sm"
                  onClick={() => removePaperSlotBase(selectedSlot)}
                >
                  <Trash2Icon className="size-3.5" aria-hidden="true" />
                  {t("items.remove")}
                </Button>
              ) : null}
            </CardHeader>

            <CardContent className="space-y-4">
              {selectedPacket && selectedPacket.slots.length > 0 ? (
                <div className="rounded-app-sm border border-primary/35 bg-accent/25 p-2.5 space-y-1">
                  {selectedRawText ? (
                    <pre className="m-0 text-[11px] font-mono text-fg whitespace-pre-wrap leading-relaxed max-h-36 overflow-y-auto">
                      {selectedRawText}
                    </pre>
                  ) : (
                    <ul className="m-0 p-0 list-none space-y-0.5 text-[11px] font-mono text-fg">
                      {selectedPacket.slots.map((s, idx) => (
                        <li key={idx}>
                          {s.stat_id}: {s.value}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              ) : null}

              {/* Base Item Picker */}
              <div className="space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-semibold text-fg">
                    {t("items.addTitle")}
                  </span>
                  <span className="text-[11px] text-muted font-mono">
                    {slotBases.length} bases
                  </span>
                </div>
                <div className="relative">
                  <SearchIcon
                    className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                    aria-hidden="true"
                  />
                  <Input
                    value={search}
                    onValueChange={setSearch}
                    placeholder={t("items.searchBase", {
                      slot: t(selectedMeta.labelKey),
                    })}
                    className="pl-8"
                  />
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 max-h-56 overflow-y-auto pr-0.5">
                  {filteredBases.map((base) => {
                    const equipped = selectedBinding?.baseId === base.id;
                    const frame = resolveItemSprite(manifest, base.id, base.name);
                    return (
                      <button
                        key={base.id}
                        type="button"
                        onClick={() => equipPaperSlotBase(selectedSlot, base.id)}
                        className={`flex items-center gap-2 rounded-app-sm border px-2 py-1.5 text-left cursor-pointer transition-colors ${
                          equipped
                            ? "border-primary bg-accent/40"
                            : "border-border bg-bg hover:border-border-strong hover:bg-surface-raised/60"
                        }`}
                      >
                        {frame ? (
                          <ArtSprite
                            manifest={manifest}
                            frame={frame}
                            size={28}
                            className="shrink-0"
                          />
                        ) : null}
                        <div className="min-w-0 flex-1">
                          <div className="text-xs font-medium text-fg truncate">
                            {localizeBase(base.id)}
                          </div>
                          <div className="text-[10px] font-mono text-muted truncate">
                            {formatBaseStats(base)}
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              <Separator />

              {/* In-game Clipboard Item Paste */}
              <ItemPasteBox
                selectedSlot={selectedSlot}
                incomingPaste={incomingPaste}
                onConsumePaste={onConsumePaste}
              />
            </CardContent>
          </Card>

          {/* Slot Upgrade Planner */}
          <Card>
            <CardHeader>
              <div>
                <CardTitle className="flex items-center gap-1.5">
                  <SparklesIcon className="size-4 text-primary" aria-hidden="true" />
                  {t("items.plannerTitle")}
                </CardTitle>
                <CardDescription>{t("items.plannerDesc")}</CardDescription>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Field className="w-36">
                  <FieldLabel className="sr-only">
                    {t("items.targetMetric")}
                  </FieldLabel>
                  <Select
                    items={PLAN_METRICS.map((m) => ({
                      value: m,
                      label: t(`metric.${m}` as TranslationKey),
                    }))}
                    value={planMetric}
                    onValueChange={(v) => {
                      if (v) setPlanMetric(v as MetricId);
                    }}
                  >
                    <SelectTrigger>
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {PLAN_METRICS.map((m) => (
                        <SelectItem key={m} value={m}>
                          {t(`metric.${m}` as TranslationKey)}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </Field>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={isPlanning || slotBases.length === 0}
                  onClick={handlePlanSlot}
                >
                  {isPlanning ? t("items.ranking") : t("items.rankAction")}
                </Button>
              </div>
            </CardHeader>
            {planError || planReport ? (
              <CardContent className="space-y-3">
                {planError ? (
                  <p role="alert" className="text-xs text-negative m-0">
                    {t("items.planError")}: {planError}
                  </p>
                ) : null}
                {planReport ? (
                  <PlanReportTable
                    report={planReport}
                    applyLabel={t("plan.equip")}
                    onApply={(baseId) => equipPaperSlotBase(selectedSlot, baseId)}
                    formatCandidate={(baseId) => localizeBase(baseId)}
                  />
                ) : null}
              </CardContent>
            ) : null}
          </Card>
        </div>
      </div>
    </div>
  );
}

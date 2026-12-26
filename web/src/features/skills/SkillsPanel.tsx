import { useDeferredValue, useMemo, useState } from "react";
import {
  CheckIcon,
  PlusIcon,
  SearchIcon,
  ShieldPlusIcon,
  SkullIcon,
  SparklesIcon,
  Trash2Icon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { isSupportCompatibleWithSkill } from "../../engine/catalog";
import { buildSupportSpec } from "../../engine/presets";
import type { MetricId, SupportSpec } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";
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
import { Switch } from "../../components/ui/Switch";
import { PlanReportTable } from "../shared/PlanReportTable";

const SUPPORT_PLAN_METRICS: readonly MetricId[] = [
  "combined_dps",
  "main_hand_avg_hit",
  "ignite_dps",
  "bleed_dps",
  "poison_dps",
  "minion_dps",
];

/** Real 1.0.1.2.2 support gem candidates for 1-click Support Optimizer. */
const OPTIMIZER_SUPPORT_POOL: readonly SupportSpec[] = [
  buildSupportSpec("SupportMeleePhysicalDamagePlayer", [
    { stat_id: "support_melee_physical_damage_+%_final", value: 35 },
    { stat_id: "support_melee_physical_damage_attack_speed_+%_final", value: -10 },
  ]),
  buildSupportSpec("SupportHeftPlayer", [
    { stat_id: "support_heft_maximum_physical_damage_+%_final", value: 30 },
  ]),
  buildSupportSpec("SupportRapidAttacksPlayer", [
    { stat_id: "attack_speed_+%", value: 15 },
  ]),
  buildSupportSpec("SupportRapidCastingPlayer", [
    { stat_id: "base_cast_speed_+%", value: 15 },
  ]),
  buildSupportSpec("SupportConsideredCastingPlayer", [
    { stat_id: "support_slow_cast_cast_speed_+%_final", value: -15 },
    { stat_id: "support_slow_cast_spell_damage_+%_final", value: 35 },
  ]),
  buildSupportSpec("SupportControlledDestructionPlayer", [
    { stat_id: "support_controlled_destruction_spell_damage_+%_final", value: 30 },
    { stat_id: "global_cannot_crit", value: 1 },
  ]),
  buildSupportSpec("SupportConcentratedAreaPlayer", [
    { stat_id: "support_concentrated_effect_skill_area_of_effect_+%_final", value: -50 },
    { stat_id: "support_area_concentrate_area_damage_+%_final", value: 30 },
  ]),
  buildSupportSpec("SupportAddedChaosDamagePlayer", [
    { stat_id: "non_skill_base_all_damage_%_to_gain_as_chaos", value: 20 },
  ]),
  buildSupportSpec("SupportAddedFireDamagePlayer", [
    { stat_id: "non_skill_base_all_damage_%_to_gain_as_fire", value: 25 },
    { stat_id: "support_cold_and_lightning_damage_+%_final", value: -50 },
  ]),
  buildSupportSpec("SupportAddedColdDamagePlayer", [
    { stat_id: "non_skill_base_all_damage_%_to_gain_as_cold", value: 25 },
    { stat_id: "support_fire_and_lightning_damage_+%_final", value: -50 },
  ]),
  buildSupportSpec("SupportAddedLightningDamagePlayer", [
    { stat_id: "non_skill_base_all_damage_%_to_gain_as_lightning", value: 25 },
    { stat_id: "support_cold_and_fire_damage_+%_final", value: -50 },
  ]),
  buildSupportSpec("SupportBrutalityPlayer", [
    { stat_id: "non_skill_base_all_damage_%_to_gain_as_physical", value: 25 },
    { stat_id: "support_steel_infusion_elemental_damage_+%_final", value: -50 },
  ]),
  buildSupportSpec("SupportElementalFocusPlayer", [
    { stat_id: "support_gem_elemental_damage_+%_final", value: 25 },
    { stat_id: "cannot_inflict_elemental_ailments", value: 1 },
  ]),
  buildSupportSpec("SupportIncreasedCriticalDamagePlayer", [
    { stat_id: "base_critical_strike_multiplier_+", value: 75 },
    { stat_id: "support_critical_damage_critical_strike_chance_+%_final", value: -20 },
  ]),
  buildSupportSpec("SupportDeadlyPoisonPlayer", [
    { stat_id: "support_deadly_poison_hit_damage_+%_final", value: -25 },
    { stat_id: "support_deadly_poison_poison_effect_+%_final", value: 75 },
  ]),
];

function gemColorDot(color: number): string {
  if (color === 1) return "bg-[#ef4444]";
  if (color === 2) return "bg-[#22c55e]";
  if (color === 3) return "bg-[#3b82f6]";
  return "bg-muted";
}

function cleanSupportText(raw: string | undefined): string {
  if (!raw) return "";
  return raw.replace(/\[(?:[^|\]]+\|)?([^\]]+)\]/g, "$1").trim();
}

export function SkillsPanel() {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    localizeSkill,
    setMainSkill,
    setSkillQuality,
    setSkillSetIndex,
    toggleLinkedSupport,
    setLinkedSupportLevel,
    toggleActiveBuff,
    setActiveBuffLevel,
    setActiveBuffQuality,
    setActiveMinion,
    addSupport,
    removeSupport,
    planReports,
    planLoading,
    planErrors,
    runPlan,
  } = useBuild();

  const [skillSearch, setSkillSearch] = useState("");
  const deferredSkillSearch = useDeferredValue(skillSearch);
  const [supportSearch, setSupportSearch] = useState("");
  const deferredSupportSearch = useDeferredValue(supportSearch);
  const [onlyCompatible, setOnlyCompatible] = useState(true);
  const [buffSearch, setBuffSearch] = useState("");
  const deferredBuffSearch = useDeferredValue(buffSearch);
  const [minionSearch, setMinionSearch] = useState("");
  const deferredMinionSearch = useDeferredValue(minionSearch);
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");

  const mainSkillId = build.skill_level?.[0] ?? null;
  const mainSkillLevel = build.skill_level?.[1] ?? 20;
  const activeSkill = mainSkillId ? catalog?.skillById.get(mainSkillId) : undefined;
  const activeFrame = resolveSkillSprite(
    manifest,
    mainSkillId ?? undefined,
    activeSkill?.base_id,
  );

  const linkedSupports = build.linked_supports ?? [];
  const linkedSet = useMemo(() => new Set(linkedSupports), [linkedSupports]);
  const supportLevelMap = useMemo(
    () => new Map(build.linked_support_levels ?? []),
    [build.linked_support_levels],
  );
  const activeBuffs = build.active_buffs ?? [];
  const activeBuffSet = useMemo(
    () => new Set(activeBuffs.map(([id]) => id)),
    [activeBuffs],
  );
  const buffQualityMap = useMemo(
    () => new Map(build.active_buff_qualities ?? []),
    [build.active_buff_qualities],
  );

  const playableActiveSkills = useMemo(() => {
    if (!catalog) return [];
    const q = deferredSkillSearch.trim().toLowerCase();
    const list = catalog.activeSkills.filter(
      (s) => s.name && s.name !== "???" && !s.name.startsWith("[DNT") && Boolean(s.base_id),
    );
    const filtered = q
      ? list.filter(
          (s) =>
            s.name.toLowerCase().includes(q) ||
            localizeSkill(s.id).toLowerCase().includes(q) ||
            s.id.toLowerCase().includes(q),
        )
      : list;
    return filtered.slice(0, 48);
  }, [catalog, deferredSkillSearch, localizeSkill]);

  const filteredSupports = useMemo(() => {
    if (!catalog) return [];
    const q = deferredSupportSearch.trim().toLowerCase();
    return catalog.supportSkills
      .filter((sup) => {
        if (!sup.name || sup.name.startsWith("[DNT")) return false;
        if (onlyCompatible && activeSkill && !isSupportCompatibleWithSkill(sup, activeSkill)) {
          return false;
        }
        if (!q) return true;
        return (
          sup.name.toLowerCase().includes(q) ||
          localizeSkill(sup.id).toLowerCase().includes(q) ||
          sup.id.toLowerCase().includes(q) ||
          (sup.support_text?.toLowerCase().includes(q) ?? false)
        );
      })
      .slice(0, 60);
  }, [catalog, deferredSupportSearch, onlyCompatible, activeSkill, localizeSkill]);

  const filteredBuffs = useMemo(() => {
    if (!catalog) return [];
    const q = deferredBuffSearch.trim().toLowerCase();
    return catalog.buffSkills
      .filter((s) => s.name && !s.name.startsWith("[DNT") && Boolean(s.base_id))
      .filter((s) => {
        if (!q) return true;
        return (
          s.name.toLowerCase().includes(q) ||
          localizeSkill(s.id).toLowerCase().includes(q) ||
          s.id.toLowerCase().includes(q)
        );
      })
      .slice(0, 36);
  }, [catalog, deferredBuffSearch, localizeSkill]);

  const filteredMinions = useMemo(() => {
    if (!catalog) return [];
    const q = deferredMinionSearch.trim().toLowerCase();
    const list = q
      ? catalog.raw.minions.filter(
          (m) =>
            m.name.toLowerCase().includes(q) || m.id.toLowerCase().includes(q),
        )
      : catalog.raw.minions;
    return list.slice(0, 36);
  }, [catalog, deferredMinionSearch]);

  const handlePlanSupports = () => {
    const candidates = OPTIMIZER_SUPPORT_POOL.filter((cand) => {
      if (linkedSet.has(cand.id)) return false;
      if (!activeSkill) return true;
      const meta = catalog?.skillById.get(cand.id);
      return meta ? isSupportCompatibleWithSkill(meta, activeSkill) : true;
    });
    if (candidates.length === 0) return;
    void runPlan({
      kind: "supports",
      candidates,
      metric: planMetric,
      top_k: 10,
    });
  };

  const planReport = planReports.supports;
  const isPlanning = Boolean(planLoading.supports);
  const planError = planErrors.supports;

  return (
    <div className="space-y-[var(--space-gap)]">
      {/* Active Main Skill Selector */}
      <Card>
        <CardHeader className="flex-wrap gap-3">
          <div className="flex items-center gap-3 min-w-0">
            {activeFrame ? (
              <ArtSprite
                manifest={manifest}
                frame={activeFrame}
                size={44}
                className="rounded-app border border-border bg-bg shrink-0"
              />
            ) : null}
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <CardTitle>
                  {mainSkillId ? localizeSkill(mainSkillId) : t("skills.title")}
                </CardTitle>
                {activeSkill?.types?.slice(0, 6).map((tag) => (
                  <Badge key={tag} variant="neutral" className="text-[10px]">
                    {tag}
                  </Badge>
                ))}
              </div>
              <CardDescription className="mt-0.5">
                {t("skills.description")}
              </CardDescription>
            </div>
          </div>

          {mainSkillId ? (
            <div className="flex flex-wrap items-end gap-2">
              <Field className="w-20">
                <FieldLabel className="text-[11px]">{t("skills.level")}</FieldLabel>
                <Input
                  type="number"
                  min={1}
                  max={40}
                  value={String(mainSkillLevel)}
                  onValueChange={(v) => {
                    const n = Number(v);
                    if (Number.isFinite(n) && n >= 1) setMainSkill(mainSkillId, n);
                  }}
                />
              </Field>
              <Field className="w-20">
                <FieldLabel className="text-[11px]">{t("skills.quality")}</FieldLabel>
                <Input
                  type="number"
                  min={0}
                  max={30}
                  value={String(build.skill_quality ?? 0)}
                  onValueChange={(v) => {
                    const n = Number(v);
                    if (Number.isFinite(n) && n >= 0) setSkillQuality(n);
                  }}
                />
              </Field>
              <Field className="w-20">
                <FieldLabel className="text-[11px]">{t("skills.statSet")}</FieldLabel>
                <Input
                  type="number"
                  min={0}
                  max={5}
                  value={String(build.skill_set_index ?? 0)}
                  onValueChange={(v) => {
                    const n = Number(v);
                    if (Number.isFinite(n) && n >= 0) setSkillSetIndex(n);
                  }}
                />
              </Field>
            </div>
          ) : null}
        </CardHeader>

        <CardContent className="space-y-2.5">
          <div className="relative">
            <SearchIcon
              className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
              aria-hidden="true"
            />
            <Input
              value={skillSearch}
              onValueChange={setSkillSearch}
              placeholder={t("skills.searchActive")}
              className="pl-8"
            />
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-1.5 max-h-52 overflow-y-auto pr-0.5">
            {playableActiveSkills.map((sk) => {
              const selected = sk.id === mainSkillId;
              const frame = resolveSkillSprite(manifest, sk.id, sk.base_id);
              return (
                <button
                  key={sk.id}
                  type="button"
                  onClick={() => setMainSkill(sk.id, mainSkillLevel)}
                  className={`flex items-center gap-2 rounded-app-sm border px-2 py-1.5 text-left cursor-pointer transition-colors ${
                    selected
                      ? "border-primary bg-accent/45"
                      : "border-border bg-bg hover:border-border-strong"
                  }`}
                >
                  {frame ? (
                    <ArtSprite manifest={manifest} frame={frame} size={26} className="shrink-0" />
                  ) : null}
                  <span
                    aria-hidden="true"
                    className={`size-1.5 rounded-full shrink-0 ${gemColorDot(sk.color)}`}
                  />
                  <span className="text-xs font-medium text-fg truncate flex-1">
                    {localizeSkill(sk.id)}
                  </span>
                </button>
              );
            })}
          </div>
        </CardContent>
      </Card>

      {/* Linked Support Gems & Compatible Support Picker */}
      <Card>
        <CardHeader className="flex-wrap gap-2">
          <CardTitle className="flex items-center gap-1.5">
            <SparklesIcon className="size-4 text-primary" aria-hidden="true" />
            {t("skills.supportsTitle", {
              count: linkedSupports.length + (build.supports ?? []).length,
            })}
          </CardTitle>
          <label className="inline-flex items-center gap-2 text-xs text-fg-subtle cursor-pointer">
            <Switch checked={onlyCompatible} onCheckedChange={setOnlyCompatible} />
            <span>{t("skills.onlyCompatible")}</span>
          </label>
        </CardHeader>

        <CardContent className="space-y-4">
          {linkedSupports.length === 0 && (build.supports ?? []).length === 0 ? (
            <p className="text-xs text-muted m-0">{t("skills.supportsEmpty")}</p>
          ) : (
            <div className="space-y-1.5">
              {linkedSupports.map((supId) => {
                const meta = catalog?.skillById.get(supId);
                const frame = resolveSkillSprite(manifest, supId, meta?.base_id);
                const lv = supportLevelMap.get(supId) ?? 1;
                return (
                  <div
                    key={supId}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-app-sm border border-primary/40 bg-accent/25 px-2.5 py-1.5"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      {frame ? (
                        <ArtSprite manifest={manifest} frame={frame} size={26} className="shrink-0" />
                      ) : null}
                      <div className="min-w-0">
                        <div className="text-xs font-semibold text-fg truncate">
                          {localizeSkill(supId)}
                        </div>
                        {meta?.support_text ? (
                          <div className="text-[11px] text-muted truncate max-w-md">
                            {cleanSupportText(meta.support_text)}
                          </div>
                        ) : null}
                      </div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <label className="inline-flex items-center gap-1 text-[11px] text-muted">
                        Lv
                        <input
                          type="number"
                          min={1}
                          max={40}
                          value={lv}
                          onChange={(e) => {
                            const n = Number(e.target.value);
                            if (Number.isFinite(n) && n >= 1) {
                              setLinkedSupportLevel(supId, n);
                            }
                          }}
                          className="w-14 h-7 rounded-app-sm border border-border bg-bg px-1.5 text-xs font-mono text-fg"
                        />
                      </label>
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label={t("skills.remove")}
                        onClick={() => toggleLinkedSupport(supId)}
                      >
                        <Trash2Icon className="size-3.5 text-negative" aria-hidden="true" />
                      </Button>
                    </div>
                  </div>
                );
              })}

              {(build.supports ?? []).map((sup) => (
                <div
                  key={sup.id}
                  className="flex items-center justify-between gap-2 rounded-app-sm border border-border bg-bg px-2.5 py-1.5 text-xs"
                >
                  <div className="min-w-0">
                    <span className="font-semibold text-fg">
                      {localizeSkill(sup.id)}
                    </span>
                    <span className="text-[11px] font-mono text-muted ml-2">
                      {sup.packet.slots.map((s) => `${s.stat_id}=${s.value}`).join(", ")}
                    </span>
                  </div>
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={t("skills.remove")}
                    onClick={() => removeSupport(sup.id)}
                  >
                    <Trash2Icon className="size-3.5 text-negative" aria-hidden="true" />
                  </Button>
                </div>
              ))}
            </div>
          )}

          {/* Searchable Compatible Support Picker */}
          <div className="space-y-2">
            <div className="relative">
              <SearchIcon
                className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                aria-hidden="true"
              />
              <Input
                value={supportSearch}
                onValueChange={setSupportSearch}
                placeholder={t("skills.searchSupport")}
                className="pl-8"
              />
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-1.5 max-h-60 overflow-y-auto pr-0.5">
              {filteredSupports.map((sup) => {
                const linked = linkedSet.has(sup.id);
                const frame = resolveSkillSprite(manifest, sup.id, sup.base_id);
                return (
                  <button
                    key={sup.id}
                    type="button"
                    onClick={() => toggleLinkedSupport(sup.id)}
                    title={cleanSupportText(sup.support_text)}
                    className={`flex items-center gap-2 rounded-app-sm border px-2 py-1.5 text-left cursor-pointer transition-colors ${
                      linked
                        ? "border-primary bg-accent/40"
                        : "border-border bg-bg hover:border-border-strong"
                    }`}
                  >
                    {frame ? (
                      <ArtSprite manifest={manifest} frame={frame} size={24} className="shrink-0" />
                    ) : null}
                    <span
                      aria-hidden="true"
                      className={`size-1.5 rounded-full shrink-0 ${gemColorDot(sup.color)}`}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="text-xs font-medium text-fg truncate">
                        {localizeSkill(sup.id)}
                      </div>
                      {sup.support_text ? (
                        <div className="text-[10px] text-muted truncate">
                          {cleanSupportText(sup.support_text)}
                        </div>
                      ) : null}
                    </div>
                    {linked ? (
                      <CheckIcon className="size-3.5 text-primary shrink-0" aria-hidden="true" />
                    ) : (
                      <PlusIcon className="size-3.5 text-muted shrink-0" aria-hidden="true" />
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        </CardContent>
      </Card>

      {/* Support Optimizer */}
      <Card>
        <CardHeader className="flex-wrap gap-2">
          <div>
            <CardTitle>{t("skills.plannerTitle")}</CardTitle>
            <CardDescription>{t("skills.plannerDesc")}</CardDescription>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Field className="w-36">
              <FieldLabel className="sr-only">{t("items.targetMetric")}</FieldLabel>
              <Select
                items={SUPPORT_PLAN_METRICS.map((m) => ({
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
                  {SUPPORT_PLAN_METRICS.map((m) => (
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
              disabled={isPlanning}
              onClick={handlePlanSupports}
            >
              {isPlanning ? t("skills.ranking") : t("skills.rankAction")}
            </Button>
          </div>
        </CardHeader>
        {planError || planReport ? (
          <CardContent className="space-y-3">
            {planError ? (
              <p role="alert" className="text-xs text-negative m-0">
                {t("skills.planError")}: {planError}
              </p>
            ) : null}
            {planReport ? (
              <PlanReportTable
                report={planReport}
                applyLabel={t("skills.applySupport")}
                formatCandidate={(id) => localizeSkill(id)}
                onApply={(id) => {
                  if (catalog?.skillById.has(id)) {
                    if (!linkedSet.has(id)) toggleLinkedSupport(id);
                  } else {
                    const found = OPTIMIZER_SUPPORT_POOL.find((s) => s.id === id);
                    if (found) addSupport(found);
                  }
                }}
              />
            ) : null}
          </CardContent>
        ) : null}
      </Card>

      {/* Active Buffs, Auras & Curses + Active Minion */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-[var(--space-gap)]">
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1.5">
              <ShieldPlusIcon className="size-4 text-primary" aria-hidden="true" />
              {t("skills.buffsTitle", { count: activeBuffs.length })}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-3">
            {activeBuffs.length === 0 ? (
              <p className="text-xs text-muted m-0">{t("skills.buffsEmpty")}</p>
            ) : (
              <div className="space-y-1.5">
                {activeBuffs.map(([buffId, lv]) => {
                  const meta = catalog?.skillById.get(buffId);
                  const frame = resolveSkillSprite(manifest, buffId, meta?.base_id);
                  const q = buffQualityMap.get(buffId) ?? 0;
                  return (
                    <div
                      key={buffId}
                      className="flex items-center justify-between gap-2 rounded-app-sm border border-primary/40 bg-accent/25 px-2 py-1.5 text-xs"
                    >
                      <span className="flex items-center gap-2 min-w-0">
                        {frame ? (
                          <ArtSprite manifest={manifest} frame={frame} size={22} className="shrink-0" />
                        ) : null}
                        <span className="font-medium text-fg truncate">
                          {localizeSkill(buffId)}
                        </span>
                      </span>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <input
                          type="number"
                          aria-label={t("skills.level")}
                          min={1}
                          max={40}
                          value={lv}
                          onChange={(e) => {
                            const n = Number(e.target.value);
                            if (Number.isFinite(n) && n >= 1) setActiveBuffLevel(buffId, n);
                          }}
                          className="w-12 h-7 rounded-app-sm border border-border bg-bg px-1 text-xs font-mono text-fg"
                        />
                        <input
                          type="number"
                          aria-label={t("skills.quality")}
                          min={0}
                          max={30}
                          value={q}
                          title="Quality %"
                          onChange={(e) => {
                            const n = Number(e.target.value);
                            if (Number.isFinite(n) && n >= 0) setActiveBuffQuality(buffId, n);
                          }}
                          className="w-12 h-7 rounded-app-sm border border-border bg-bg px-1 text-xs font-mono text-fg"
                        />
                        <Button
                          variant="ghost"
                          size="icon"
                          aria-label={t("skills.remove")}
                          onClick={() => toggleActiveBuff(buffId)}
                        >
                          <Trash2Icon className="size-3.5 text-negative" aria-hidden="true" />
                        </Button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}

            <div className="relative">
              <SearchIcon
                className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                aria-hidden="true"
              />
              <Input
                value={buffSearch}
                onValueChange={setBuffSearch}
                placeholder={t("skills.searchBuff")}
                className="pl-8"
              />
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 max-h-48 overflow-y-auto">
              {filteredBuffs.map((bf) => {
                const enabled = activeBuffSet.has(bf.id);
                const frame = resolveSkillSprite(manifest, bf.id, bf.base_id);
                return (
                  <button
                    key={bf.id}
                    type="button"
                    onClick={() => toggleActiveBuff(bf.id, 20)}
                    className={`flex items-center gap-2 rounded-app-sm border px-2 py-1.5 text-left text-xs cursor-pointer transition-colors ${
                      enabled
                        ? "border-primary bg-accent/40"
                        : "border-border bg-bg hover:border-border-strong"
                    }`}
                  >
                    {frame ? (
                      <ArtSprite manifest={manifest} frame={frame} size={22} className="shrink-0" />
                    ) : null}
                    <span className="truncate flex-1 font-medium text-fg">
                      {localizeSkill(bf.id)}
                    </span>
                    {enabled ? (
                      <CheckIcon className="size-3 text-primary shrink-0" aria-hidden="true" />
                    ) : (
                      <PlusIcon className="size-3 text-muted shrink-0" aria-hidden="true" />
                    )}
                  </button>
                );
              })}
            </div>
          </CardContent>
        </Card>

        {/* Active Minion Selector */}
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1.5">
              <SkullIcon className="size-4 text-primary" aria-hidden="true" />
              {t("skills.minionsTitle")}
            </CardTitle>
            {build.active_minion ? (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setActiveMinion(null)}
              >
                {t("skills.remove")}
              </Button>
            ) : null}
          </CardHeader>
          <CardContent className="space-y-3">
            {build.active_minion ? (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-app-sm border border-primary/40 bg-accent/25 px-2.5 py-2 text-xs">
                <span className="font-semibold text-fg truncate">
                  {catalog?.minionById.get(build.active_minion[0])?.name ??
                    build.active_minion[0].split("/").pop()}
                </span>
                <div className="flex items-center gap-2">
                  <label className="inline-flex items-center gap-1 text-[11px] text-muted">
                    Lv
                    <input
                      type="number"
                      min={1}
                      max={40}
                      value={build.active_minion[1]}
                      onChange={(e) => {
                        const lv = Number(e.target.value);
                        if (Number.isFinite(lv) && lv >= 1 && build.active_minion) {
                          setActiveMinion([
                            build.active_minion[0],
                            Math.round(lv),
                            build.active_minion[2],
                          ]);
                        }
                      }}
                      className="w-14 h-7 rounded-app-sm border border-border bg-bg px-1.5 text-xs font-mono text-fg"
                    />
                  </label>
                  <label className="inline-flex items-center gap-1 text-[11px] text-muted">
                    {t("skills.minionSkillIndex")}
                    <input
                      type="number"
                      min={1}
                      max={
                        catalog?.minionById.get(build.active_minion[0])?.skill_count ??
                        10
                      }
                      value={build.active_minion[2]}
                      onChange={(e) => {
                        const idx = Number(e.target.value);
                        if (Number.isFinite(idx) && idx >= 1 && build.active_minion) {
                          setActiveMinion([
                            build.active_minion[0],
                            build.active_minion[1],
                            Math.round(idx),
                          ]);
                        }
                      }}
                      className="w-14 h-7 rounded-app-sm border border-border bg-bg px-1.5 text-xs font-mono text-fg"
                    />
                  </label>
                </div>
              </div>
            ) : (
              <p className="text-xs text-muted m-0">{t("skills.minionNone")}</p>
            )}

            <div className="relative">
              <SearchIcon
                className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                aria-hidden="true"
              />
              <Input
                value={minionSearch}
                onValueChange={setMinionSearch}
                placeholder={t("skills.searchMinion")}
                className="pl-8"
              />
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 max-h-48 overflow-y-auto">
              {filteredMinions.map((m) => {
                const active = build.active_minion?.[0] === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    onClick={() => setActiveMinion([m.id, 20, 1])}
                    className={`flex items-center justify-between gap-2 rounded-app-sm border px-2 py-1.5 text-left text-xs cursor-pointer transition-colors ${
                      active
                        ? "border-primary bg-accent/40"
                        : "border-border bg-bg hover:border-border-strong"
                    }`}
                  >
                    <span className="truncate font-medium text-fg">{m.name}</span>
                    <span className="text-[10px] font-mono text-muted shrink-0">
                      {m.skill_count} sk
                    </span>
                  </button>
                );
              })}
            </div>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}

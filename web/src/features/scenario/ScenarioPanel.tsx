import { useState } from "react";
import {
  CheckIcon,
  PlayIcon,
  PlusIcon,
  ShieldAlertIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import {
  SLOT_KINDS,
  type BuildPatch,
  type ConditionKey,
  type MetricId,
  type SlotKind,
} from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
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

const BOSS_PRESETS = [
  {
    id: "standard",
    labelKey: "scenario.bossStandard" as TranslationKey,
    patch: {
      enemy_level: 80,
      enemy_armour: 6000,
      enemy_evasion: 1200,
      enemy_accuracy: 1050,
      enemy_ailment_threshold: 50000,
      enemy_resists: [0, 0, 0, 0, 0] as [number, number, number, number, number],
      enemy_hit_damage: [1800, 0, 0, 0, 0] as [number, number, number, number, number],
    },
  },
  {
    id: "map",
    labelKey: "scenario.bossMap" as TranslationKey,
    patch: {
      enemy_level: 82,
      enemy_armour: 14000,
      enemy_evasion: 2400,
      enemy_accuracy: 1350,
      enemy_ailment_threshold: 180000,
      enemy_resists: [0, 40, 40, 40, 20] as [number, number, number, number, number],
      enemy_hit_damage: [2800, 0, 0, 0, 0] as [number, number, number, number, number],
    },
  },
  {
    id: "pinnacle",
    labelKey: "scenario.bossPinnacle" as TranslationKey,
    patch: {
      enemy_level: 84,
      enemy_armour: 24000,
      enemy_evasion: 3600,
      enemy_accuracy: 1650,
      enemy_ailment_threshold: 650000,
      enemy_resists: [0, 75, 75, 75, 30] as [number, number, number, number, number],
      enemy_hit_damage: [4200, 0, 0, 0, 0] as [number, number, number, number, number],
    },
  },
];

const CONDITION_GROUPS: ReadonlyArray<{
  titleKey: TranslationKey;
  keys: readonly ConditionKey[];
}> = [
  {
    titleKey: "scenario.condGroupPlayer",
    keys: [
      "on_full_life",
      "on_low_life",
      "on_low_mana",
      "during_flask",
      "during_mana_flask",
      "while_leeching",
      "while_moving",
      "while_surrounded",
      "weapon_set_one",
      "weapon_set_two",
      "while_frozen",
      "while_shocked",
      "on_elemental_ground",
    ],
  },
  {
    titleKey: "scenario.condGroupCombat",
    keys: [
      "not_hit_recently",
      "been_hit_recently",
      "blocked_recently",
      "melee_hit_recently",
      "crit_recently",
      "used_warcry_recently",
      "impaled_recently",
      "banner_planted",
      "arcane_surge",
      "has_rage",
      "have_momentum",
      "has_ice_bite",
      "buff_lifetap",
    ],
  },
  {
    titleKey: "scenario.condGroupEnemy",
    keys: [
      "enemy_rare_or_unique",
      "enemy_marked",
      "enemy_cursed",
      "enemy_frozen",
      "enemy_immobilised",
      "enemy_dazed",
      "enemy_bleeding",
      "enemy_low_life",
      "enemy_isolated",
    ],
  },
];

const SCENARIO_VAR_FIELDS: ReadonlyArray<{ key: string; label: string; max?: number }> = [
  { key: "power_charges", label: "Power Charges", max: 10 },
  { key: "frenzy_charges", label: "Frenzy Charges", max: 10 },
  { key: "endurance_charges", label: "Endurance Charges", max: 10 },
  { key: "rage", label: "Rage", max: 100 },
  { key: "withered_stacks", label: "Withered", max: 15 },
  { key: "critical_weakness_stacks", label: "Crit Weakness", max: 20 },
  { key: "poison_stacks_on_enemy", label: "Poison Stacks", max: 50 },
  { key: "curses_on_enemy", label: "Curses on Enemy", max: 5 },
  { key: "banner_valour", label: "Banner Valour", max: 100 },
  { key: "wind_dancer_stacks", label: "Wind Dancer", max: 4 },
  { key: "scavenged_plating_stacks", label: "Scavenged Plating", max: 10 },
  { key: "trinity_resonance", label: "Trinity Resonance", max: 150 },
  { key: "nearby_enemies", label: "Nearby Enemies", max: 30 },
  { key: "socketed_runes", label: "Socketed Runes", max: 20 },
];

type PatchOp =
  | "allocate_passive"
  | "deallocate_passive"
  | "equip_base"
  | "unequip_base"
  | "set_condition"
  | "set_scenario_var";

const PATCH_OPS: readonly PatchOp[] = [
  "allocate_passive",
  "deallocate_passive",
  "equip_base",
  "unequip_base",
  "set_condition",
  "set_scenario_var",
];

function summarizePatch(patch: BuildPatch): string {
  switch (patch.op) {
    case "allocate_passive":
      return `+passive #${patch.graph_id}`;
    case "deallocate_passive":
      return `-passive #${patch.graph_id}`;
    case "equip_base":
      return `equip ${patch.slot} = ${patch.base_id.split("/").pop()}`;
    case "unequip_base":
      return `unequip ${patch.slot}`;
    case "set_condition":
      return `cond ${patch.condition} = ${patch.active}`;
    case "set_scenario_var":
      return `var ${patch.var} = ${patch.value}`;
    default:
      return patch.op;
  }
}

export function ScenarioPanel() {
  const { t } = useI18n();
  const {
    build,
    catalog,
    localizeAscendancy,
    setClassName,
    updatePoolStats,
    updateScenario,
    setCondition,
    whatIfPatches,
    addWhatIfPatch,
    removeWhatIfPatch,
    clearWhatIfPatches,
    applyWhatIfToBaseline,
    whatIfReport,
    whatIfLoading,
    whatIfError,
    runWhatIf,
  } = useBuild();

  const [patchOp, setPatchOp] = useState<PatchOp>("allocate_passive");
  const [patchSlot, setPatchSlot] = useState<SlotKind>("weapon_main");
  const [patchValue, setPatchValue] = useState("");
  const [patchNumValue, setPatchNumValue] = useState("1");
  const [patchActive, setPatchActive] = useState(true);

  const sc = build.scenario ?? {};
  const activeConditions = new Set<ConditionKey>(sc.conditions ?? []);
  const vars = sc.vars ?? {};
  const enemyResists: [number, number, number, number, number] =
    sc.enemy_resists ?? [0, 0, 0, 0, 0];
  const enemyExposures: [number, number, number, number, number] =
    sc.enemy_exposures ?? [0, 0, 0, 0, 0];
  const enemyPhysHit = sc.enemy_hit_damage?.[0] ?? 0;

  const setVar = (key: string, num: number) => {
    const nextVars = { ...vars };
    if (!Number.isFinite(num) || num <= 0) {
      delete nextVars[key];
    } else {
      nextVars[key] = num;
    }
    updateScenario({ vars: nextVars });
  };

  const setEnemyResistIdx = (idx: number, val: number) => {
    const next: [number, number, number, number, number] = [...enemyResists];
    next[idx] = Number.isFinite(val) ? val : 0;
    updateScenario({ enemy_resists: next });
  };

  const setEnemyExposureIdx = (idx: number, val: number) => {
    const next: [number, number, number, number, number] = [...enemyExposures];
    next[idx] = Number.isFinite(val) ? val : 0;
    updateScenario({ enemy_exposures: next });
  };

  const handleStagePatch = () => {
    if (patchOp === "allocate_passive" || patchOp === "deallocate_passive") {
      const id = Number(patchValue.trim());
      if (!Number.isInteger(id) || id < 0) return;
      addWhatIfPatch({ op: patchOp, graph_id: id });
      setPatchValue("");
    } else if (patchOp === "equip_base") {
      if (!patchValue.trim()) return;
      addWhatIfPatch({ op: "equip_base", slot: patchSlot, base_id: patchValue.trim() });
      setPatchValue("");
    } else if (patchOp === "unequip_base") {
      addWhatIfPatch({ op: "unequip_base", slot: patchSlot });
    } else if (patchOp === "set_condition") {
      if (!patchValue.trim()) return;
      addWhatIfPatch({
        op: "set_condition",
        condition: patchValue.trim() as ConditionKey,
        active: patchActive,
      });
    } else if (patchOp === "set_scenario_var") {
      const num = Number(patchNumValue);
      if (!patchValue.trim() || !Number.isFinite(num)) return;
      addWhatIfPatch({
        op: "set_scenario_var",
        var: patchValue.trim(),
        value: num,
      });
    }
  };

  const nonzeroDeltas = (whatIfReport?.deltas ?? []).filter(
    (d) => Math.abs(d.delta) > 1e-6,
  );

  return (
    <div className="space-y-[var(--space-gap)]">
      {/* Character & Enemy Baseline */}
      <Card>
        <CardHeader className="flex-wrap gap-3">
          <div>
            <CardTitle className="flex items-center gap-1.5">
              <SlidersHorizontalIcon className="size-4 text-primary" aria-hidden="true" />
              {t("scenario.title")}
            </CardTitle>
            <CardDescription>{t("scenario.description")}</CardDescription>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            {BOSS_PRESETS.map((preset) => (
              <Button
                key={preset.id}
                variant="outline"
                size="sm"
                onClick={() => updateScenario(preset.patch)}
              >
                {t(preset.labelKey)}
              </Button>
            ))}
          </div>
        </CardHeader>

        <CardContent className="space-y-4">
          {/* Character Pools & Class */}
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5">
            <Field>
              <FieldLabel>{t("tree.classLabel")}</FieldLabel>
              <Select
                items={(catalog?.raw.classes ?? []).map((cl) => ({
                  value: cl.name,
                  label: localizeAscendancy(cl.name, cl.name),
                }))}
                value={build.class_name ?? "Warrior"}
                onValueChange={(val) => {
                  if (val) setClassName(val);
                }}
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {(catalog?.raw.classes ?? []).map((cl) => (
                    <SelectItem key={cl.name} value={cl.name}>
                      {localizeAscendancy(cl.name, cl.name)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel>{t("scenario.level")}</FieldLabel>
              <Input
                type="number"
                min={1}
                max={100}
                value={String(build.level)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n) && n >= 1) updatePoolStats({ level: Math.min(100, Math.round(n)) });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.baseLife")}</FieldLabel>
              <Input
                type="number"
                value={String(build.base_life)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n) && n >= 0) updatePoolStats({ base_life: n });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.baseMana")}</FieldLabel>
              <Input
                type="number"
                value={String(build.base_mana)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n) && n >= 0) updatePoolStats({ base_mana: n });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.baseEs")}</FieldLabel>
              <Input
                type="number"
                value={String(build.base_es)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n) && n >= 0) updatePoolStats({ base_es: n });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.resPenalty")}</FieldLabel>
              <Input
                type="number"
                value={String(sc.base_resistance_penalty ?? 0)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n)) updateScenario({ base_resistance_penalty: n });
                }}
              />
            </Field>
          </div>

          {/* Enemy Stats */}
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5 pt-2 border-t border-border">
            <Field>
              <FieldLabel>{t("scenario.enemyLevel")}</FieldLabel>
              <Input
                type="number"
                value={String(sc.enemy_level ?? build.level)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n) && n >= 1) updateScenario({ enemy_level: Math.round(n) });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.enemyArmour")}</FieldLabel>
              <Input
                type="number"
                value={String(sc.enemy_armour ?? 0)}
                onValueChange={(v) => {
                  const n = Number(v);
                  if (Number.isFinite(n) && n >= 0) updateScenario({ enemy_armour: n });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.enemyEvasion")}</FieldLabel>
              <Input
                type="number"
                value={sc.enemy_evasion != null ? String(sc.enemy_evasion) : ""}
                placeholder="—"
                onValueChange={(v) => {
                  const n = Number(v);
                  updateScenario({
                    enemy_evasion: v.trim() === "" || !Number.isFinite(n) ? null : n,
                  });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.enemyAccuracy")}</FieldLabel>
              <Input
                type="number"
                value={sc.enemy_accuracy != null ? String(sc.enemy_accuracy) : ""}
                placeholder="1200"
                onValueChange={(v) => {
                  const n = Number(v);
                  updateScenario({
                    enemy_accuracy: v.trim() === "" || !Number.isFinite(n) ? null : n,
                  });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.enemyAilmentThreshold")}</FieldLabel>
              <Input
                type="number"
                value={
                  sc.enemy_ailment_threshold != null
                    ? String(sc.enemy_ailment_threshold)
                    : ""
                }
                placeholder="Auto"
                onValueChange={(v) => {
                  const n = Number(v);
                  updateScenario({
                    enemy_ailment_threshold:
                      v.trim() === "" || !Number.isFinite(n) || n <= 0 ? null : n,
                  });
                }}
              />
            </Field>
            <Field>
              <FieldLabel>{t("scenario.enemyPhysHit")}</FieldLabel>
              <Input
                type="number"
                value={enemyPhysHit > 0 ? String(enemyPhysHit) : ""}
                placeholder="2200"
                onValueChange={(v) => {
                  const n = Number(v);
                  updateScenario({
                    enemy_hit_damage:
                      v.trim() === "" || !Number.isFinite(n) || n <= 0
                        ? null
                        : [n, 0, 0, 0, 0],
                  });
                }}
              />
            </Field>
          </div>

          {/* Enemy Resists & Exposures */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pt-2 border-t border-border">
            <div className="space-y-1.5">
              <div className="text-xs font-medium text-fg-subtle">
                {t("scenario.enemyResists")}
              </div>
              <div className="grid grid-cols-5 gap-1.5">
                {["Phys", "Fire", "Cold", "Light", "Chaos"].map((el, idx) => (
                  <Field key={el}>
                    <FieldLabel className="text-[10px]">{el}</FieldLabel>
                    <Input
                      type="number"
                      value={String(enemyResists[idx] ?? 0)}
                      onValueChange={(v) => setEnemyResistIdx(idx, Number(v))}
                    />
                  </Field>
                ))}
              </div>
            </div>

            <div className="space-y-1.5">
              <div className="text-xs font-medium text-fg-subtle">
                {t("scenario.enemyExposures")}
              </div>
              <div className="grid grid-cols-5 gap-1.5">
                {["Phys", "Fire", "Cold", "Light", "Chaos"].map((el, idx) => (
                  <Field key={el}>
                    <FieldLabel className="text-[10px]">{el}</FieldLabel>
                    <Input
                      type="number"
                      value={String(enemyExposures[idx] ?? 0)}
                      onValueChange={(v) => setEnemyExposureIdx(idx, Number(v))}
                    />
                  </Field>
                ))}
              </div>
            </div>
          </div>

          {/* Calculation Toggles */}
          <div className="flex flex-wrap items-center gap-6 pt-2 border-t border-border text-xs">
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <Switch
                checked={sc.apply_crit_average !== false}
                onCheckedChange={(checked) =>
                  updateScenario({ apply_crit_average: checked })
                }
              />
              <span>{t("scenario.applyCritAverage")}</span>
            </label>
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <Switch
                checked={Boolean(sc.armour_applies_to_elem)}
                onCheckedChange={(checked) =>
                  updateScenario({ armour_applies_to_elem: checked })
                }
              />
              <span>{t("scenario.armourElem")}</span>
            </label>
          </div>
        </CardContent>
      </Card>

      {/* Combat Conditions */}
      <Card>
        <CardHeader>
          <CardTitle>{t("scenario.conditions")}</CardTitle>
          <Badge variant="neutral">{activeConditions.size}</Badge>
        </CardHeader>
        <CardContent className="space-y-4">
          {CONDITION_GROUPS.map((group) => (
            <div key={group.titleKey} className="space-y-2">
              <div className="text-[11px] font-semibold text-fg-subtle">
                {t(group.titleKey)}
              </div>
              <div className="flex flex-wrap gap-1.5">
                {group.keys.map((cond) => {
                  const active = activeConditions.has(cond);
                  return (
                    <button
                      key={cond}
                      type="button"
                      aria-pressed={active}
                      onClick={() => setCondition(cond, !active)}
                      className={`inline-flex items-center gap-1 rounded-app-sm px-2.5 py-1 text-xs border cursor-pointer transition-colors ${
                        active
                          ? "border-primary bg-accent text-accent-fg font-medium"
                          : "border-border bg-bg text-fg-subtle hover:border-border-strong hover:text-fg"
                      }`}
                    >
                      {active ? (
                        <CheckIcon className="size-3 text-primary" aria-hidden="true" />
                      ) : null}
                      {t(`cond.${cond}` as TranslationKey)}
                    </button>
                  );
                })}
              </div>
            </div>
          ))}
        </CardContent>
      </Card>

      {/* Charges, Stacks & Counters */}
      <Card>
        <CardHeader>
          <CardTitle>{t("scenario.varsTitle")}</CardTitle>
        </CardHeader>
        <CardContent>
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-7 gap-2.5">
            {SCENARIO_VAR_FIELDS.map((field) => (
              <Field key={field.key}>
                <FieldLabel className="text-[11px] truncate" title={field.key}>
                  {field.label}
                </FieldLabel>
                <Input
                  type="number"
                  min={0}
                  max={field.max}
                  value={vars[field.key] ? String(vars[field.key]) : ""}
                  placeholder="0"
                  onValueChange={(v) => setVar(field.key, Number(v))}
                />
              </Field>
            ))}
          </div>
        </CardContent>
      </Card>

      {/* CoW What-If Simulator */}
      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("scenario.whatIfTitle")}</CardTitle>
            <CardDescription>{t("scenario.whatIfDesc")}</CardDescription>
          </div>
          <Badge variant="primary">
            {t("results.whatIfPatches", { count: whatIfPatches.length })}
          </Badge>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-1 sm:grid-cols-4 gap-2.5 items-end">
            <Field>
              <FieldLabel>{t("scenario.patchOp")}</FieldLabel>
              <Select
                items={PATCH_OPS.map((op) => ({
                  value: op,
                  label: t(`scenario.op.${op}` as TranslationKey),
                }))}
                value={patchOp}
                onValueChange={(v) => {
                  if (v) setPatchOp(v as PatchOp);
                }}
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {PATCH_OPS.map((op) => (
                    <SelectItem key={op} value={op}>
                      {t(`scenario.op.${op}` as TranslationKey)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>

            {patchOp === "equip_base" || patchOp === "unequip_base" ? (
              <Field>
                <FieldLabel>{t("items.slotLabel")}</FieldLabel>
                <Select
                  items={SLOT_KINDS.map((s) => ({
                    value: s,
                    label: t(`slot.${s}` as TranslationKey),
                  }))}
                  value={patchSlot}
                  onValueChange={(v) => {
                    if (v) setPatchSlot(v as SlotKind);
                  }}
                >
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {SLOT_KINDS.map((s) => (
                      <SelectItem key={s} value={s}>
                        {t(`slot.${s}` as TranslationKey)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
            ) : null}

            {patchOp !== "unequip_base" ? (
              <Field>
                <FieldLabel>{t("scenario.patchValue")}</FieldLabel>
                <Input
                  value={patchValue}
                  onValueChange={setPatchValue}
                  placeholder={
                    patchOp === "set_condition"
                      ? "on_full_life"
                      : patchOp === "set_scenario_var"
                        ? "rage"
                        : "16433"
                  }
                />
              </Field>
            ) : null}

            {patchOp === "set_scenario_var" ? (
              <Field>
                <FieldLabel>{t("scenario.patchVarValue")}</FieldLabel>
                <Input
                  type="number"
                  value={patchNumValue}
                  onValueChange={setPatchNumValue}
                />
              </Field>
            ) : patchOp === "set_condition" ? (
              <label className="inline-flex items-center gap-2 text-xs pb-2 cursor-pointer">
                <Switch
                  checked={patchActive}
                  onCheckedChange={setPatchActive}
                />
                <span>{t("scenario.patchActive")}</span>
              </label>
            ) : null}

            <Button variant="secondary" onClick={handleStagePatch}>
              <PlusIcon className="size-3.5" aria-hidden="true" />
              {t("scenario.stagePatch")}
            </Button>
          </div>

          {whatIfPatches.length === 0 ? (
            <p className="text-xs text-muted m-0">{t("scenario.noPatches")}</p>
          ) : (
            <div className="space-y-3">
              <div className="flex flex-wrap gap-1.5">
                {whatIfPatches.map((patch, idx) => (
                  <span
                    key={idx}
                    className="inline-flex items-center gap-1 rounded-app-sm border border-border bg-bg px-2 py-1 text-xs font-mono"
                  >
                    <span>{summarizePatch(patch)}</span>
                    <button
                      type="button"
                      aria-label={t("scenario.removePatchAria", { index: idx + 1 })}
                      onClick={() => removeWhatIfPatch(idx)}
                      className="bg-transparent border-0 p-0 text-muted hover:text-negative cursor-pointer"
                    >
                      <XIcon className="size-3" aria-hidden="true" />
                    </button>
                  </span>
                ))}
              </div>
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="primary"
                  size="sm"
                  disabled={whatIfLoading}
                  onClick={() => void runWhatIf()}
                >
                  <PlayIcon className="size-3.5" aria-hidden="true" />
                  {whatIfLoading ? t("scenario.simulating") : t("scenario.simulate")}
                </Button>
                <Button variant="outline" size="sm" onClick={applyWhatIfToBaseline}>
                  <CheckIcon className="size-3.5" aria-hidden="true" />
                  {t("scenario.applyToBaseline")}
                </Button>
                <Button variant="ghost" size="sm" onClick={clearWhatIfPatches}>
                  <Trash2Icon className="size-3.5" aria-hidden="true" />
                  {t("scenario.clearPatches")}
                </Button>
              </div>
            </div>
          )}

          {whatIfError ? (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs flex items-center gap-2"
            >
              <ShieldAlertIcon className="size-4 shrink-0" aria-hidden="true" />
              <span>{whatIfError}</span>
            </div>
          ) : null}

          {whatIfReport && nonzeroDeltas.length > 0 ? (
            <div className="overflow-x-auto rounded-app-sm border border-border">
              <table className="w-full border-collapse text-xs">
                <thead className="bg-surface-raised text-muted">
                  <tr className="border-b border-border text-left">
                    <th className="py-2 px-2.5 font-medium">{t("scenario.colMetric")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colBefore")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colAfter")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colDelta")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colPct")}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border bg-surface">
                  {nonzeroDeltas.map((row) => (
                    <tr key={row.metric} className="h-[var(--row-h)]">
                      <td className="px-2.5 text-fg">
                        {t(`metric.${row.metric as MetricId}` as TranslationKey)}
                      </td>
                      <td className="px-2.5 text-right font-mono tabular-nums text-muted">
                        {formatMetricValue(row.metric, row.before)}
                      </td>
                      <td className="px-2.5 text-right font-mono tabular-nums text-fg">
                        {formatMetricValue(row.metric, row.after)}
                      </td>
                      <td
                        className={`px-2.5 text-right font-mono tabular-nums font-medium ${
                          row.delta > 0 ? "text-positive" : "text-negative"
                        }`}
                      >
                        {formatDelta(row.delta, row.metric)}
                      </td>
                      <td
                        className={`px-2.5 text-right font-mono tabular-nums ${
                          row.delta > 0 ? "text-positive" : "text-negative"
                        }`}
                      >
                        {formatPct(row.pct_change)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}
        </CardContent>
      </Card>
    </div>
  );
}

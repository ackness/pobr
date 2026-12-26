import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ChevronDownIcon,
  ChevronRightIcon,
  LoaderCircleIcon,
  SearchIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, Textarea } from "../../components/ui/Field";
import { Switch } from "../../components/ui/Switch";
import {
  useBuild,
  type EnemyTierId,
} from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { useManualAnalysis } from "../../engine/useAnalysis";
import {
  CHARM_EVENTS,
  hasExplicitZero,
  CONDITION_KEYS,
  type ScenarioPatch,
  type ConditionKey,
} from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";

import { QuestRewards } from "./QuestRewards";

type ConfigTab = "options" | "rewards" | "custom" | "whatif";

const ENEMY_TIERS: readonly EnemyTierId[] = [
  "mapping",
  "boss",
  "pinnacle",
  "uber",
];

const PLAYER_CONDS: readonly ConditionKey[] = [
  "on_full_life",
  "on_low_life",
  "on_low_mana",
  "during_flask",
  "during_mana_flask",
  "while_leeching",
  "while_moving",
  "dodge_rolled_recently",
  "while_surrounded",
  "weapon_set_one",
  "weapon_set_two",
  "while_frozen",
  "while_shocked",
  "on_elemental_ground",
];

const COMBAT_CONDS: readonly ConditionKey[] = [
  "on_full_es",
  "charm_active",
  "guard_active",
  "not_hit_recently",
  "been_hit_recently",
  "blocked_recently",
  "killed_recently",
  "melee_hit_recently",
  "crit_recently",
  "banner_planted",
  "arcane_surge",
  "used_warcry_recently",
  "has_rage",
  "have_momentum",
  "has_ice_bite",
  "buff_lifetap",
  "impaled_recently",
  "shield_wall_slammed",
  "has_ally_in_presence",
  "companion_in_presence",
  "pack_commanded",
];

const ENEMY_CONDS: readonly ConditionKey[] = [
  "enemy_rare_or_unique",
  "enemy_cursed",
  "enemy_marked",
  "enemy_bleeding",
  "enemy_ignited",
  "enemy_intimidated",
  "enemy_blinded",
  "enemy_hindered",
  "enemy_armour_broken",
  "enemy_low_life",
  "enemy_full_life",
  "enemy_maimed",
  "enemy_frozen",
  "enemy_immobilised",
  "enemy_dazed",
  "enemy_isolated",
];

const SCENARIO_VARS: readonly string[] = [
  "power_charges",
  "frenzy_charges",
  "metres_moved_during_skill",
  "melee_attacks_used_recently",
  "prior_melee_attacks",
  "missing_companion_life_pct",
  "normal_kills_during_skill",
  "magic_kills_during_skill",
  "rare_or_unique_kills_during_skill",
  "seconds_since_shield_wall_placed",
  "shield_wall_segment_damage",
  "endurance_charges",
  "rage",
  "demon_flame_stacks",
  "withered_stacks",
  "critical_weakness_stacks",
  "poison_stacks_on_enemy",
  "curses_on_enemy",
  "banner_valour",
  "wind_dancer_stacks",
  "scavenged_plating_stacks",
  "trinity_resonance",
  "nearby_enemies",
  "socketed_runes",
  "different_warcries_used_recently",
  "warcries_used_recently",
  "attacks_used_recently",
  "enemies_killed_recently",
  "enemy_hits_taken_recently",
  "seconds_since_enemy_entered_presence",
  "seconds_since_enemy_hit_you",
  "seconds_since_life_flask_use",
  "seconds_since_mana_flask_use",
  "seconds_since_remnant_pickup",
  "purple_flames",
  "skill_life_cost",
  "khatal_stacks",
  "blinded_enemies_in_presence",
  "enemies_ignited_last_eight_seconds",
  "enemies_frozen_last_eight_seconds",
  "missing_life_pct",
  "seconds_since_low_life_recovery",
  "missing_mana_pct",
  "missing_energy_shield_pct",
  "seconds_since_runic_influx",
];

export function ScenarioPanel() {
  const { t, locale } = useI18n();
  const {
    build,
    enemyTier,
    setEnemyTier,
    updateScenario,
    setCondition,
    setScenarioVar,
    activeBuildId,
    activeStageId,
    customModsText,
    applyCustomMods,
    whatIfPatches,
    addWhatIfPatch,
    removeWhatIfPatch,
    clearWhatIfPatches,
    applyWhatIfToBaseline,
    whatIfReport,
    whatIfLoading,
    whatIfError,
    runWhatIf,
    notify,
  } = useBuild();

  const [tab, setTab] = useState<ConfigTab>("options");
  const [search, setSearch] = useState("");
  const [onlyActive, setOnlyActive] = useState(false);
  const [showEnemyDetails, setShowEnemyDetails] = useState(false);
  const [customDraft, setCustomDraft] = useState(customModsText);
  const custom = useManualAnalysis(useCallback(
    (signal: AbortSignal) => applyCustomMods(customDraft, locale, signal),
    [applyCustomMods, customDraft, locale],
  ));
  useEffect(custom.clear, [activeBuildId, activeStageId, custom.clear]);
  useEffect(() => setCustomDraft(customModsText), [activeBuildId, activeStageId, customModsText]);

  // What-If patch builder
  const [patchOp, setPatchOp] =
    useState<ScenarioPatch["op"]>("set_condition");
  const [patchKey, setPatchKey] = useState<string>("on_full_life");
  const [patchNum, setPatchNum] = useState("1");
  const [patchBool, setPatchBool] = useState(true);

  const sc = build.scenario ?? {};
  const activeConds = useMemo(
    () => new Set<ConditionKey>(sc.conditions ?? []),
    [sc.conditions],
  );
  const vars = sc.vars ?? {};
  const isSet = (k: string) => hasExplicitZero(k) ? vars[k] != null : !!vars[k];
  const activeVarCount = SCENARIO_VARS.filter(isSet).length;
  const totalActive = activeConds.size + activeVarCount;

  const q = search.trim().toLowerCase();
  const filterCond = (k: ConditionKey) => {
    if (onlyActive && !activeConds.has(k)) return false;
    if (!q) return true;
    const label = t(`cond.${k}` as TranslationKey).toLowerCase();
    return label.includes(q) || k.includes(q);
  };
  const filterVar = (k: string) => {
    if (onlyActive && !isSet(k)) return false;
    if (!q) return true;
    const label = t(`var.${k}` as TranslationKey).toLowerCase();
    return label.includes(q) || k.includes(q);
  };

  const handleApplyCustom = async () => {
    const result = await custom.run();
    if (result === undefined) return;
    if (result === null) return notify(t("scenario.customModsChanged"), "warning");
    if (!result.count && !result.skipped) return notify(t("scenario.customModsCleared"), "positive");
    if (!result.count) return notify(t("scenario.customModsUnmatched"), "negative");
    if (result.skipped) return notify(t("scenario.customModsPartial", result), "warning");
    notify(t("scenario.customModsApplied", result), "positive");
  };

  const handleStagePatch = () => {
    if (patchOp === "set_condition") {
      addWhatIfPatch({
        op: "set_condition",
        condition: patchKey as ConditionKey,
        active: patchBool,
      });
    } else if (patchOp === "set_scenario_var") {
      addWhatIfPatch({
        op: "set_scenario_var",
        var: patchKey,
        value: Number(patchNum) || 0,
      });
    } else {
      const id = Number(patchKey);
      if (Number.isInteger(id) && id > 0 && id <= 0xffff_ffff) {
        addWhatIfPatch({ op: patchOp, graph_id: id });
      }
    }
  };

  const resists = sc.enemy_resists ?? [0, 0, 0, 0, 0];
  const exposures = sc.enemy_exposures ?? [0, 0, 0, 0, 0];

  return (
    <div className="space-y-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">
            {t("scenario.title")}
          </h1>
          <p className="text-xs text-muted mt-1">
            {t("scenario.description")}
          </p>
        </div>

        {/* Enemy Tier Selector */}
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-xs text-muted mr-1">
            {t("enemyTier.label")}:
          </span>
          {ENEMY_TIERS.map((tier) => (
            <button
              key={tier}
              type="button"
              onClick={() => setEnemyTier(tier)}
              className={
                enemyTier === tier
                  ? "px-2.5 py-1 rounded-app-sm border border-primary bg-accent text-accent-fg text-xs font-semibold cursor-pointer"
                  : "px-2.5 py-1 rounded-app-sm border border-border bg-surface text-xs text-muted hover:text-fg cursor-pointer"
              }
            >
              {t(`enemyTier.${tier}` as TranslationKey)}
            </button>
          ))}
        </div>
      </div>

      {/* Collapsible Enemy Stat Parameters */}
      <section className="rounded-app border border-border bg-surface px-4 py-3 space-y-3">
        <button
          type="button"
          onClick={() => setShowEnemyDetails((v) => !v)}
          className="w-full flex items-center justify-between text-xs font-semibold text-fg cursor-pointer"
        >
          <span>
            {t("scenario.enemyDetailsToggle", {
              level: sc.enemy_level ?? 82,
            })}
          </span>
          {showEnemyDetails ? (
            <ChevronDownIcon className="size-4 text-muted" />
          ) : (
            <ChevronRightIcon className="size-4 text-muted" />
          )}
        </button>

        {showEnemyDetails ? (
          <div className="pt-2 border-t border-border space-y-4">
            <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-3">
              {(
                [
                  ["enemy_level", "scenario.enemyLevel", sc.enemy_level ?? 82],
                  ["enemy_armour", "scenario.enemyArmour", sc.enemy_armour ?? 0],
                  ["enemy_evasion", "scenario.enemyEvasion", sc.enemy_evasion ?? 0],
                  ["enemy_accuracy", "scenario.enemyAccuracy", sc.enemy_accuracy ?? 0],
                  [
                    "enemy_ailment_threshold",
                    "scenario.enemyAilmentThreshold",
                    sc.enemy_ailment_threshold ?? 0,
                  ],
                  [
                    "base_resistance_penalty",
                    "scenario.resPenalty",
                    sc.base_resistance_penalty ?? 0,
                  ],
                ] as const
              ).map(([field, labelKey, val]) => (
                <label
                  key={field}
                  className="flex flex-col gap-1 text-xs text-muted"
                >
                  <span>{t(labelKey)}</span>
                  <Input
                    type="number"
                    value={String(val)}
                    onValueChange={(v) =>
                      updateScenario({ [field]: Number(v) || 0 })
                    }
                  />
                </label>
              ))}
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-1.5">
                <div className="text-xs font-medium text-fg-subtle">
                  {t("scenario.enemyResists")}
                </div>
                <div className="grid grid-cols-5 gap-2">
                  {["Phys", "Fire", "Cold", "Light", "Chaos"].map((lbl, i) => (
                    <label
                      key={lbl}
                      className="flex flex-col gap-1 text-[11px] text-muted"
                    >
                      <span>{lbl}</span>
                      <Input
                        type="number"
                        value={String(resists[i] ?? 0)}
                        onValueChange={(v) => {
                          const next = [...resists] as [
                            number,
                            number,
                            number,
                            number,
                            number,
                          ];
                          next[i] = Number(v) || 0;
                          updateScenario({ enemy_resists: next });
                        }}
                      />
                    </label>
                  ))}
                </div>
              </div>

              <div className="space-y-1.5">
                <div className="text-xs font-medium text-fg-subtle">
                  {t("scenario.enemyExposures")}
                </div>
                <div className="grid grid-cols-5 gap-2">
                  {["Phys", "Fire", "Cold", "Light", "Chaos"].map((lbl, i) => (
                    <label
                      key={lbl}
                      className="flex flex-col gap-1 text-[11px] text-muted"
                    >
                      <span>{lbl}</span>
                      <Input
                        type="number"
                        value={String(exposures[i] ?? 0)}
                        onValueChange={(v) => {
                          const next = [...exposures] as [
                            number,
                            number,
                            number,
                            number,
                            number,
                          ];
                          next[i] = Number(v) || 0;
                          updateScenario({ enemy_exposures: next });
                        }}
                      />
                    </label>
                  ))}
                </div>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-6 pt-1">
              <label className="inline-flex items-center gap-2 text-xs text-fg cursor-pointer">
                <Switch
                  checked={sc.apply_crit_average !== false}
                  onCheckedChange={(checked) =>
                    updateScenario({ apply_crit_average: checked })
                  }
                />
                <span>{t("scenario.applyCritAverage")}</span>
              </label>
              <label className="inline-flex items-center gap-2 text-xs text-fg cursor-pointer">
                <Switch
                  checked={Boolean(sc.armour_applies_to_elem)}
                  onCheckedChange={(checked) =>
                    updateScenario({ armour_applies_to_elem: checked })
                  }
                />
                <span>{t("scenario.armourElem")}</span>
              </label>
            </div>
          </div>
        ) : null}
      </section>

      {tab === "options" && <EncounterEvents />}

      {/* Sub-Tabs */}
      <div className="flex flex-wrap items-center gap-1 border-b border-border pb-2">
        {(
          [
            ["options", "scenario.tabOptions"],
            ["rewards", "scenario.tabRewards"],
            ["custom", "scenario.tabCustom"],
            ["whatif", "scenario.tabWhatIf"],
          ] as const
        ).map(([id, key]) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id)}
            className={
              tab === id
                ? "px-3 py-1.5 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-semibold cursor-pointer"
                : "px-3 py-1.5 rounded-app-sm text-xs text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
            }
          >
            {t(key)}
          </button>
        ))}
      </div>

      {tab === "rewards" ? <QuestRewards /> : null}

      {/* TAB 1: Categorized Conditions & Scenario Vars */}
      {tab === "options" ? (
        <div className="space-y-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="relative w-full sm:w-72">
              <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <Input
                value={search}
                onValueChange={setSearch}
                placeholder={t("scenario.searchConfig")}
                className="pl-8"
              />
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setOnlyActive(false)}
                className={
                  !onlyActive
                    ? "px-2.5 py-1 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-medium cursor-pointer"
                    : "px-2.5 py-1 rounded-app-sm border border-border text-xs text-muted hover:text-fg cursor-pointer"
                }
              >
                {t("scenario.filterAll")}
              </button>
              <button
                type="button"
                onClick={() => setOnlyActive(true)}
                className={
                  onlyActive
                    ? "px-2.5 py-1 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-medium cursor-pointer"
                    : "px-2.5 py-1 rounded-app-sm border border-border text-xs text-muted hover:text-fg cursor-pointer"
                }
              >
                {t("scenario.filterActive", { count: totalActive })}
              </button>
            </div>
          </div>

          {/* Numeric Stacks & Charges */}
          <section className="rounded-app border border-border bg-surface p-4 space-y-3">
            <h2 className="text-sm font-semibold text-fg">
              {t("scenario.varsTitle")}
            </h2>
            <p className="text-xs text-muted">{t("scenario.clockHint")}</p>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4 gap-2">
              {SCENARIO_VARS.filter(filterVar).map((key) => {
                const optional = hasExplicitZero(key);
                const max = key.endsWith("_pct") ? 100 : key === "khatal_stacks" ? 8 : key === "purple_flames" ? 10 : undefined;
                return (
                  <label key={key} className={`rounded-app-sm border px-3 py-2 flex items-center justify-between gap-2 text-xs ${
                    isSet(key) ? "border-primary/45 bg-accent/40" : "border-border bg-bg/50"
                  }`}>
                    <span className="text-fg">{t(`var.${key}` as TranslationKey)}</span>
                    <input
                      type="number" min={0} max={max} step={optional || key.endsWith("_pct") ? "any" : 1}
                      placeholder={optional ? "—" : "0"}
                      value={vars[key] ?? ""}
                      onChange={({ currentTarget: input }) => {
                        const n = Math.max(0, input.valueAsNumber);
                        setScenarioVar(key, Number.isFinite(n) ? Math.min(n, max ?? n) : undefined);
                      }}
                      className="w-16 shrink-0 h-8 rounded border border-border bg-surface px-1.5 text-right text-xs font-mono tabular-nums text-fg"
                    />
                  </label>
                );
              })}
            </div>
          </section>

          {/* Condition Groups */}
          <div className="grid grid-cols-1 xl:grid-cols-3 gap-4">
            {(
              [
                ["scenario.condGroupPlayer", PLAYER_CONDS],
                ["scenario.condGroupCombat", COMBAT_CONDS],
                ["scenario.condGroupEnemy", ENEMY_CONDS],
              ] as const
            ).map(([headingKey, list]) => {
              const visible = list.filter(filterCond);
              if (visible.length === 0) return null;
              return (
                <section
                  key={headingKey}
                  className="rounded-app border border-border bg-surface p-4 space-y-2.5"
                >
                  <h2 className="text-sm font-semibold text-fg">
                    {t(headingKey)}
                  </h2>
                  <div className="divide-y divide-border/60">
                    {visible.map((cKey) => {
                      const on = activeConds.has(cKey);
                      return (
                        <label
                          key={cKey}
                          className="flex items-center justify-between gap-2 py-2 text-xs cursor-pointer"
                        >
                          <span className={on ? "text-fg font-medium" : "text-fg-subtle"}>
                            {t(`cond.${cKey}` as TranslationKey)}
                          </span>
                          <Switch
                            checked={on}
                            onCheckedChange={(checked) =>
                              setCondition(cKey, checked)
                            }
                          />
                        </label>
                      );
                    })}
                  </div>
                </section>
              );
            })}
          </div>
        </div>
      ) : null}

      {/* TAB 2: Custom Modifiers */}
      {tab === "custom" ? (
        <section className="rounded-app border border-border bg-surface p-4 space-y-3 max-w-2xl">
          <p className="text-xs text-muted leading-relaxed">
            {t("scenario.customModsDesc")}
          </p>
          <Textarea
            rows={7}
            aria-label={t("scenario.tabCustom")}
            value={customDraft}
            onValueChange={setCustomDraft}
            placeholder={
              "+100 to maximum Life\n+30% to Fire Resistance\n20% increased Spell Damage"
            }
          />
          {custom.error !== null && (
            <p role="alert" className="text-xs text-negative">{t("scenario.customModsFailed")}</p>
          )}
          <Button
            variant="primary"
            size="sm"
            disabled={custom.pending}
            onClick={() => void handleApplyCustom()}
          >
            {custom.pending ? (
              <LoaderCircleIcon className="size-3.5 animate-spin" />
            ) : null}
            {t("scenario.customModsApply")}
          </Button>
        </section>
      ) : null}

      {/* TAB 3: CoW What-If Patch Simulator */}
      {tab === "whatif" ? (
        <section className="rounded-app border border-border bg-surface p-4 space-y-4">
          <div>
            <h2 className="text-sm font-semibold text-fg">
              {t("scenario.whatIfTitle")}
            </h2>
            <p className="text-xs text-muted mt-0.5">
              {t("scenario.whatIfDesc")}
            </p>
          </div>

          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-col gap-1 text-xs text-muted">
              <span>{t("scenario.patchOp")}</span>
              <select
                value={patchOp}
                onChange={(e) => {
                  const op = e.target.value as ScenarioPatch["op"];
                  setPatchOp(op);
                  if (op === "set_condition") setPatchKey("on_full_life");
                  else if (op === "set_scenario_var") setPatchKey("power_charges");
                  else setPatchKey("");
                }}
                className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2.5 text-xs text-fg"
              >
                <option value="set_condition">
                  {t("scenario.op.set_condition")}
                </option>
                <option value="set_scenario_var">
                  {t("scenario.op.set_scenario_var")}
                </option>
                <option value="allocate_passive">
                  {t("scenario.op.allocate_passive")}
                </option>
                <option value="deallocate_passive">
                  {t("scenario.op.deallocate_passive")}
                </option>
              </select>
            </label>

            {patchOp === "set_condition" ? (
              <select
                value={patchKey}
                onChange={(e) => setPatchKey(e.target.value)}
                className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2.5 text-xs text-fg"
              >
                {CONDITION_KEYS.map((ck) => (
                  <option key={ck} value={ck}>
                    {t(`cond.${ck}` as TranslationKey)}
                  </option>
                ))}
              </select>
            ) : patchOp === "set_scenario_var" ? (
              <>
                <select
                  value={patchKey}
                  onChange={(e) => setPatchKey(e.target.value)}
                  className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2.5 text-xs text-fg"
                >
                  {SCENARIO_VARS.map((vk) => (
                    <option key={vk} value={vk}>
                      {t(`var.${vk}` as TranslationKey)}
                    </option>
                  ))}
                </select>
                <Input
                  type="number"
                  value={patchNum}
                  onValueChange={setPatchNum}
                  className="w-20"
                />
              </>
            ) : (
              <Input
                value={patchKey}
                onValueChange={setPatchKey}
                placeholder="Graph ID"
                className="w-32"
              />
            )}

            {patchOp === "set_condition" ? (
              <label className="inline-flex items-center gap-2 h-[var(--control-h)] px-2 text-xs text-fg">
                <Switch checked={patchBool} onCheckedChange={setPatchBool} />
                <span>{t("scenario.patchActive")}</span>
              </label>
            ) : null}

            <Button size="sm" variant="secondary" onClick={handleStagePatch}>
              {t("scenario.stagePatch")}
            </Button>
          </div>

          {whatIfPatches.length > 0 ? (
            <div className="space-y-3">
              <div className="flex flex-wrap gap-1.5">
                {whatIfPatches.map((p, i) => (
                  <Badge key={i} variant="outline" className="gap-1.5">
                    <span className="font-mono text-[11px]">
                      {JSON.stringify(p)}
                    </span>
                    <button
                      type="button"
                      onClick={() => removeWhatIfPatch(i)}
                      className="text-muted hover:text-negative cursor-pointer"
                    >
                      ×
                    </button>
                  </Badge>
                ))}
              </div>
              <div className="flex items-center gap-2">
                <Button
                  size="sm"
                  variant="primary"
                  disabled={whatIfLoading}
                  onClick={() => void runWhatIf()}
                >
                  {whatIfLoading
                    ? t("scenario.simulating")
                    : t("scenario.simulate")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={applyWhatIfToBaseline}
                >
                  {t("scenario.applyToBaseline")}
                </Button>
                <Button size="sm" variant="ghost" onClick={clearWhatIfPatches}>
                  {t("scenario.clearPatches")}
                </Button>
              </div>
            </div>
          ) : (
            <p className="text-xs text-muted">{t("scenario.noPatches")}</p>
          )}

          {whatIfError ? (
            <p className="text-xs text-negative">{whatIfError}</p>
          ) : null}

          {whatIfReport ? (
            <div className="overflow-x-auto rounded-app-sm border border-border">
              <table className="w-full border-collapse text-xs">
                {!whatIfReport.complete && (
                  <caption className="text-left text-warning px-3 py-2">{t("plan.incomplete")}</caption>
                )}
                <thead className="bg-surface-raised text-muted">
                  <tr className="border-b border-border text-left">
                    <th className="py-2 px-3">{t("scenario.colMetric")}</th>
                    <th className="py-2 px-3 text-right">
                      {t("scenario.colBefore")}
                    </th>
                    <th className="py-2 px-3 text-right">
                      {t("scenario.colAfter")}
                    </th>
                    <th className="py-2 px-3 text-right">
                      {t("scenario.colDelta")}
                    </th>
                    <th className="py-2 px-3 text-right">
                      {t("scenario.colPct")}
                    </th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border bg-surface tabular-nums">
                  {whatIfReport.deltas.map((d) => (
                    <tr key={d.metric} className="h-[var(--row-h)]">
                      <td className="px-3 text-fg">
                        {t(`metric.${d.metric}` as TranslationKey)}
                      </td>
                      <td className="px-3 text-right font-mono text-muted">
                        {formatMetricValue(d.metric, d.before)}
                      </td>
                      <td className="px-3 text-right font-mono text-fg">
                        {formatMetricValue(d.metric, d.after)}
                      </td>
                      <td
                        className={`px-3 text-right font-mono font-medium ${
                          d.delta > 0
                            ? "text-positive"
                            : d.delta < 0
                              ? "text-negative"
                              : "text-muted"
                        }`}
                      >
                        {formatDelta(d.delta, d.metric)}
                      </td>
                      <td className="px-3 text-right font-mono text-muted">
                        {formatPct(d.pct_change)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}
        </section>
      ) : null}
    </div>
  );
}

function EncounterEvents() {
  const { build, updateScenario, catalog, evalReport } = useBuild();
  const { t } = useI18n();
  const sc = build.scenario ?? {};
  const observed = sc.stolen_mods;
  const choices = catalog?.raw.stolen_mods ?? [];
  const name = (id: string) => id.replace(/^PlayerMonster/, "").replace(/1$/, "").replace(/([a-z])([A-Z])/g, "$1 $2");
  const save = (stolen_mods?: [string, number][]) => updateScenario({ stolen_mods });
  return <>
      {(sc.charm_event || build.equipped_bases?.some(([slot]) => slot === "charm")) && (
        <label className="flex items-center gap-3 text-xs text-fg">
          {t("scenario.charmEvent")}
          <select
            value={sc.charm_event ?? ""}
            onChange={(e) => updateScenario({
              charm_event: CHARM_EVENTS.find((id) => id === e.target.value) ?? null,
            })}
            className="h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2.5"
          >
            <option value="">{t("charm.none")}</option>
            {CHARM_EVENTS.map((id) => <option key={id} value={id}>{t(`charm.${id}`)}</option>)}
          </select>
        </label>
      )}

    {(observed || evalReport?.coverage_gate.unsupported.some((u) => u.reason === "missing_scenario_input:stolen_mods")) && (
      <section className="space-y-2 rounded-app border border-border p-3 text-xs">
        <label className="flex items-center gap-3 flex-wrap">
          <span className="font-semibold">{t("var.stolen_mods")}</span>
          <select value={observed?.length ? "add" : observed ? "none" : ""}
            className="max-w-full h-8 rounded-app-sm border border-border bg-surface px-2"
            onChange={(e) => {
              const id = e.currentTarget.value;
              save(!id ? undefined : id === "none" ? [] : [...(observed ?? []), [id, 0]]);
            }}>
            <option value="">{t("scenario.unknownDrops")}</option>
            <option value="none">{t("scenario.noDrops")}</option>
            <option value="add" disabled>{t("scenario.addDrop")}</option>
            {choices.map((id) => <option key={id} value={id} disabled={observed?.some(([k]) => k === id)}>{name(id)}</option>)}
          </select>
        </label>
        <p className="text-muted">{t("scenario.rareKillHint")}</p>
        {observed?.map(([id, age], i) => <div key={i} className="flex items-center gap-2">
          <label className="flex min-w-0 flex-1 items-center justify-between gap-2">
            <span className="truncate" title={id}>{name(id)}</span>
            <input type="number" min={0} step="any" value={age} className="h-8 w-20 border border-border rounded-app-sm px-2 text-right tabular-nums"
              onChange={(e) => save(observed.map((pair, j) => i === j ? [id, Math.max(0, +e.target.value)] : pair))} />
          </label>
          <Button size="sm" variant="ghost" onClick={() => save(observed.filter((_, j) => j !== i))}>{t("skills.remove")}</Button>
        </div>)}
      </section>
    )}
  </>;
}

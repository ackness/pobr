import { useCallback, useEffect, useMemo, useState } from "react";
import { ChevronRightIcon, LoaderCircleIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { PanelChoices, PanelHeader, PanelSearch } from "../../components/ui/Panel";
import { Switch } from "../../components/ui/Switch";
import { ENEMY_TIERS, useBuild } from "../../engine/BuildProvider";
import { CHARGE_VARS, selectedVariables } from "../../engine/presets";
import { useManualAnalysis } from "../../engine/useAnalysis";
import type { ConditionKey, ScenarioPatch } from "../../engine/types";
import {
  CONDITION_GROUPS, CONDITION_KEYS, SCENARIO_VARS, variableOptions,
} from "../../lib/scenarioFields";
import { useI18n, type TranslationKey } from "../../i18n";
import { WhatIfDeltaTable } from "../shared/WhatIfDeltaTable";

import {
  COMMON_CONDS,
  COMMON_SCENARIO_VARS,
  ENEMY_DAMAGE,
  ENEMY_FIELDS,
  scenarioFieldLabel,
} from "./fields";
import { EncounterEvents } from "./EncounterEvents";
import { QuestRewards } from "./QuestRewards";
import { ScenarioTrial, useScenarioTrial } from "./ScenarioTrial";

const patchOps = ["set_condition", "set_scenario_var", "allocate_passive", "deallocate_passive"] as const;

export function ScenarioPanel() {
  const { t, locale } = useI18n();
  const {
    routeIntent,
    consumeRouteIntent,
    configField,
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
    developerMode,
  } = useBuild();

  const trial = useScenarioTrial();
  const { build, evalReport, enemyTier, setEnemyTier, updateScenario, setCondition, setScenarioVar, setChargeMaximum } = trial.controls;
  const tabs: readonly (readonly ["options" | "rewards" | "custom" | "whatif", string])[] =
    developerMode
      ? [
          ["options", t("scenario.tabOptions")],
          ["rewards", t("scenario.tabRewards")],
          ["custom", t("scenario.tabCustom")],
          ["whatif", t("scenario.tabWhatIf")],
        ]
      : [
          ["options", t("scenario.tabOptions")],
          ["rewards", t("scenario.tabRewards")],
          ["custom", t("scenario.tabCustom")],
        ];
  const [rawTab, setTab] = useState<"options" | "rewards" | "custom" | "whatif">("options");
  const tab = rawTab === "whatif" && !developerMode ? "options" : rawTab;
  const [search, setSearch] = useState("");
  const [onlyActive, setOnlyActive] = useState(false);
  const [showEnemyDetails, setShowEnemyDetails] = useState(true);
  const [showMoreOptions, setShowMoreOptions] = useState(false);
  const [editingVar, setEditingVar] = useState<{
    key: string;
    bucket: "relevant" | "primary" | "extra";
  } | null>(null);
  const [focusField, setFocusField] = useState<string | null>(null);
  const showField = useCallback((field: string) => {
    setTab("options");
    setSearch("");
    setOnlyActive(false);
    if ([...ENEMY_FIELDS, ...ENEMY_DAMAGE].some(([key]) => key === field)) setShowEnemyDetails(true);
    setShowMoreOptions(true);
    setFocusField(field);
  }, []);
  useEffect(() => {
    if (routeIntent.route !== "config" || !consumeRouteIntent(routeIntent.seq)) return;
    if (configField && scenarioFieldLabel(configField)) showField(configField);
  }, [configField, routeIntent, consumeRouteIntent, showField]);

  function focusInput(input: HTMLElement | null) {
    if (!input) return;
    input.focus({ preventScroll: true });
    input.scrollIntoView({ block: "center" });
    setFocusField(null);
  }
  const focus = (field: string) => focusField === field ? focusInput : undefined;

  const [customDraft, setCustomDraft] = useState(customModsText);
  const custom = useManualAnalysis(useCallback(
    (signal: AbortSignal) => applyCustomMods(customDraft, locale, signal),
    [applyCustomMods, customDraft, locale],
  ));
  useEffect(custom.clear, [activeBuildId, activeStageId, custom.clear]);
  useEffect(() => setCustomDraft(customModsText), [activeBuildId, activeStageId, customModsText]);

  const [patchOp, setPatchOp] = useState<ScenarioPatch["op"]>("set_condition");
  const [patchKey, setPatchKey] = useState<string>(CONDITION_KEYS[0]);
  const [patchNum, setPatchNum] = useState("1");
  const [patchBool, setPatchBool] = useState(true);
  const isCondition = patchOp === "set_condition";
  const isVariable = patchOp === "set_scenario_var";

  function currentPatch(): ScenarioPatch | null {
    if (isCondition) return { op: patchOp, condition: patchKey as ConditionKey, active: patchBool };
    if (isVariable) return { op: patchOp, var: patchKey, value: Number(patchNum) || 0 };
    const id = Number(patchKey);
    if (!Number.isInteger(id) || id <= 0 || id > 0xffff_ffff) return null;
    return { op: patchOp, graph_id: id };
  }
  const patch = currentPatch();

  function changeOperation(value: string) {
    const op = value as ScenarioPatch["op"];
    setPatchOp(op);
    setPatchKey(op === "set_condition" ? CONDITION_KEYS[0] : op === "set_scenario_var" ? SCENARIO_VARS[0] : "");
  }

  const option = (value: string, label: TranslationKey) => (
    <option key={value} value={value}>{t(label)}</option>
  );

  const sc = build.scenario ?? {};
  const activeConds = useMemo(
    () => new Set<ConditionKey>(sc.conditions ?? []),
    [sc.conditions],
  );
  const derivedConds = useMemo(
    () =>
      new Set<ConditionKey>(
        (evalReport?.derived_conditions ?? []).filter((key): key is ConditionKey =>
          CONDITION_KEYS.includes(key as ConditionKey),
        ),
      ),
    [evalReport?.derived_conditions],
  );
  const relevantConds = useMemo(
    () =>
      new Set<ConditionKey>(
        (evalReport?.relevant_conditions ?? []).filter((key): key is ConditionKey =>
          CONDITION_KEYS.includes(key as ConditionKey),
        ),
      ),
    [evalReport?.relevant_conditions],
  );
  const relevantVars = useMemo(
    () =>
      new Set<(typeof SCENARIO_VARS)[number]>(
        (evalReport?.relevant_vars ?? []).filter((key): key is (typeof SCENARIO_VARS)[number] =>
          (SCENARIO_VARS as readonly string[]).includes(key),
        ),
      ),
    [evalReport?.relevant_vars],
  );
  const vars = sc.vars ?? {};
  const selected = selectedVariables(build);
  const isSet = (key: string) => selected.has(key);
  const manaDerived = (key: ConditionKey) => (key === "high_mana" || key === "on_low_mana") &&
    evalReport?.condition_sources?.[key] === "derived";
  const isCondActive = (key: ConditionKey) => derivedConds.has(key) || (!manaDerived(key) && activeConds.has(key));
  const activeVarCount = SCENARIO_VARS.filter(isSet).length;
  const activeCondCount = CONDITION_KEYS.filter(isCondActive).length;
  const totalActive = activeCondCount + activeVarCount;

  const hasRelevant = relevantConds.size > 0 || relevantVars.size > 0;
  const q = search.trim().toLowerCase();
  const matches = (key: string, label: TranslationKey, active: boolean) =>
    (!onlyActive || active) && (!q || key.includes(q) || t(label).toLowerCase().includes(q));
  const visibleVars = SCENARIO_VARS.filter((key) => matches(key, `var.${key}`, isSet(key)));
  // When the engine identifies build-relevant stats, tuck unreferenced common counters/conditions
  // into "More options" unless already set/active so players aren't overwhelmed by unused controls.
  const varBucket = (key: (typeof SCENARIO_VARS)[number]): "relevant" | "primary" | "extra" => {
    if (editingVar?.key === key) return editingVar.bucket;
    if (relevantVars.has(key)) return "relevant";
    if (isSet(key)) return "primary";
    return !hasRelevant && COMMON_SCENARIO_VARS.has(key) ? "primary" : "extra";
  };
  const isPrimaryCond = (key: ConditionKey) =>
    isCondActive(key) || (!hasRelevant && COMMON_CONDS.has(key));
  const relevantVisibleVars = visibleVars.filter((key) => varBucket(key) === "relevant");
  const primaryVars = visibleVars.filter((key) => varBucket(key) === "primary");
  const extraVars = visibleVars.filter((key) => varBucket(key) === "extra");
  const relevantVisibleConds = CONDITION_KEYS.filter(
    (key) => relevantConds.has(key) && matches(key, `cond.${key}`, isCondActive(key)),
  );
  const extraCondCount = CONDITION_GROUPS.reduce(
    (sum, [, list]) =>
      sum +
      list.filter(
        (key) =>
          !relevantConds.has(key) &&
          !isPrimaryCond(key) &&
          matches(key, `cond.${key}`, isCondActive(key)),
      ).length,
    0,
  );
  const extraTotal = extraVars.length + extraCondCount;
  const searching = Boolean(q);
  const moreExpanded = showMoreOptions || searching;

  const renderVarField = (
    key: (typeof SCENARIO_VARS)[number],
    bucket: "relevant" | "primary" | "extra",
  ) => {
    const { optional, max, step } = variableOptions(key);
    const charge = CHARGE_VARS.find((id) => id === key);
    const maximum = selected.get(key) === "maximum";
    const limit = charge && maximum ? evalReport?.metrics[`max_${charge}`] : undefined;
    const source = maximum ? (limit == null ? undefined : "derived") : evalReport?.scenario_sources?.[key];
    return (
      <div
        key={key}
        className={`flex items-center justify-between gap-3 min-h-[3.25rem] px-3 py-2 rounded-app-sm border text-xs transition-colors ${
          isSet(key)
            ? "border-primary/45 bg-accent/35"
            : "border-border/70 bg-transparent hover:border-border-strong/80"
        }`}
      >
        <label className="flex flex-1 items-center gap-2 min-w-0">
          <span className="flex-1 min-w-0 leading-snug">
            <span className="block text-fg line-clamp-2" title={t(`var.${key}`)}>
              {t(`var.${key}`)}
            </span>
            {source && (
              <span
                className={`block text-[0.6875rem] leading-tight mt-0.5 truncate ${
                  source === "missing" ? "text-warning font-medium" : "text-muted"
                }`}
              >
                {t(`scenario.source.${source}`)}
              </span>
            )}
          </span>
          <Input
            ref={focus(key)}
            type="number"
            min={0}
            max={max}
            step={step}
            aria-label={t(`var.${key}`)}
            placeholder={optional ? "—" : "0"}
            value={String((maximum ? limit : vars[key]) ?? "")}
            onFocus={(event) => {
              if (maximum) event.currentTarget.select();
              setEditingVar({ key, bucket });
            }}
            onBlur={() => setEditingVar((cur) => (cur?.key === key ? null : cur))}
            onValueChange={(value) => {
              setEditingVar((cur) => (cur?.key === key ? cur : { key, bucket }));
              const n = Math.max(0, Number(value));
              setScenarioVar(key, value !== "" && Number.isFinite(n) ? Math.min(n, max ?? n) : undefined);
            }}
            className="w-20 shrink-0 text-right font-mono tabular-nums"
          />
        </label>
        {charge && (
          <label className="inline-flex items-center gap-1.5 cursor-pointer text-fg-subtle">
            <Switch checked={maximum} aria-label={t("scenario.chargeMaximum", { charge: t(`var.${charge}`) })}
              onCheckedChange={(enabled) => setChargeMaximum(charge, enabled)} />
            {t("scenario.useMaximum")}
          </label>
        )}
      </div>
    );
  };

  const renderConditionRow = (key: ConditionKey, className?: string) => {
    const autoOnly = manaDerived(key) || (derivedConds.has(key) && !activeConds.has(key));
    const checked = isCondActive(key);
    const source = evalReport?.condition_sources?.[key];
    return (
      <div
        key={key}
        title={autoOnly ? t("scenario.autoActiveHint") : undefined}
        className={`flex items-center gap-3 min-h-[2.5rem] py-1.5 ${className ?? ""}`}
      >
        <label
          className={`contents text-xs ${
            autoOnly ? "cursor-default" : "cursor-pointer"
          } text-fg-subtle has-aria-checked:text-fg has-aria-checked:font-medium`}
        >
          <span className="order-1 flex-1 min-w-0 leading-snug wrap-anywhere">{t(`cond.${key}`)}</span>
          <Switch
            checked={checked}
            disabled={autoOnly}
            onCheckedChange={(next) => setCondition(key, next)}
            className="order-3 shrink-0"
          />
        </label>
        {autoOnly ? (
          <Badge variant="primary" className="order-2 shrink-0 text-[0.6875rem]">
            {t("scenario.autoActive")}
          </Badge>
        ) : source ? (
          <span className="order-2 shrink-0 text-[0.6875rem] text-muted whitespace-nowrap">
            {t(`scenario.source.${source}`)}
          </span>
        ) : null}
      </div>
    );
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

  return (
    <div className="space-y-5">
      <PanelHeader title={t("scenario.title")} description={t("scenario.description")}>
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-xs text-muted mr-1">
            {t("enemyTier.label")}:
          </span>
          <PanelChoices
            variant="filter"
            value={enemyTier}
            onValueChange={setEnemyTier}
            options={ENEMY_TIERS.map((tier) => [tier, t(`enemyTier.${tier}`)])}
          />
        </div>
      </PanelHeader>

      {tab === "options" && <ScenarioTrial trial={trial} focus={showField} />}

      <section className="surface-card px-[var(--space-panel)] py-3 space-y-3">
        <button
          type="button"
          aria-expanded={showEnemyDetails}
          onClick={() => setShowEnemyDetails((v) => !v)}
          className="group w-full flex items-center justify-between text-xs font-semibold text-fg cursor-pointer"
        >
          <span>
            {t("scenario.enemyDetailsToggle", {
              level: sc.enemy_level ?? "—",
            })}
          </span>
          <ChevronRightIcon className="size-4 text-muted group-aria-expanded:rotate-90" aria-hidden="true" />
        </button>

        {showEnemyDetails ? (
          <div className="pt-2 border-t border-border space-y-4">
            <div className="grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-3 items-end">
              {ENEMY_FIELDS.map(([field, label, scale = 1]) => (
                <label key={field} className="flex flex-col gap-1 min-w-0 text-xs text-muted">
                  <span className="leading-snug">{t(label)}</span>
                  <Input
                    ref={focus(field)}
                    type="number"
                    step={1 / scale}
                    value={sc[field] == null ? "" : String(sc[field] / scale)}
                    placeholder={field === "base_resistance_penalty" ? "0"
                      : field === "enemy_distance" ? t("scenario.inPresence")
                      : t(sc.enemy_level ? "scenario.byLevel" : "scenario.unknownDrops")}
                    className="text-right font-mono tabular-nums"
                    onValueChange={(v) => updateScenario({ [field]: v === "" ? undefined : Number(v) * scale })}
                  />
                </label>
              ))}
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
              {ENEMY_DAMAGE.map(([field, label]) => (
                <fieldset key={field} className="min-w-0 space-y-1.5">
                  <legend className="text-xs font-medium text-fg-subtle">{t(label)}</legend>
                  <div className="grid grid-cols-5 gap-2 items-end">
                    {(["phys", "fire", "cold", "light", "chaos"] as const).map((element, i) => (
                      <label key={element} className="flex flex-col gap-1 min-w-0 text-[0.6875rem] text-muted">
                        <span className="truncate">{t(`damage.${element}`)}</span>
                        <Input
                          ref={i === 0 ? focus(field) : undefined}
                          aria-label={`${t(`damage.${element}`)} · ${t(label)}`}
                          type="number"
                          min={field === "enemy_hit_damage" ? 0 : undefined}
                          value={String(sc[field]?.[i] ?? 0)}
                          className="!px-1.5 text-center font-mono tabular-nums"
                          onValueChange={(v) => {
                            const next = [...(sc[field] ?? [0, 0, 0, 0, 0])];
                            next[i] = field === "enemy_hit_damage" ? Math.max(0, Number(v) || 0) : Number(v) || 0;
                            updateScenario({ [field]: next });
                          }}
                        />
                      </label>
                    ))}
                  </div>
                </fieldset>
              ))}
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-x-6 border-t border-border/60 pt-2">
              {([
                ["apply_crit_average", "scenario.applyCritAverage", sc.apply_crit_average !== false],
                ["armour_applies_to_elem", "scenario.armourElem", !!sc.armour_applies_to_elem],
              ] as const).map(([field, label, checked]) => (
                <label key={field} className="flex items-center justify-between gap-3 min-h-[2.5rem] py-1.5 text-xs text-fg cursor-pointer">
                  <span className="flex-1 min-w-0 leading-snug">{t(label)}</span>
                  <Switch checked={checked} onCheckedChange={(value) => updateScenario({ [field]: value })} className="shrink-0" />
                </label>
              ))}
            </div>
          </div>
        ) : null}
      </section>

      {tab === "options" && <EncounterEvents focus={focus} trial={trial} />}

      <div className="flex flex-wrap items-center gap-1 border-b border-border pb-2">
        <PanelChoices options={tabs} value={tab} onValueChange={(next) => {
          if (next !== "options") trial.discard();
          setTab(next);
        }} />
      </div>

      {tab === "rewards" ? <QuestRewards /> : null}

      {tab === "options" ? (
        <div className="space-y-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <PanelSearch
              label={t("scenario.searchConfig")}
              value={search}
              onValueChange={setSearch}
              className="sm:w-72"
            />

            <div className="flex items-center gap-1.5">
              <PanelChoices
                variant="subtle"
                value={onlyActive}
                onValueChange={setOnlyActive}
                options={[
                  [false, t("scenario.filterAll")],
                  [true, t("scenario.filterActive", { count: totalActive })],
                ]}
              />
            </div>
          </div>

          {derivedConds.size > 0 ? (
            <div className="flex flex-wrap items-center gap-2 rounded-app-sm border border-primary/30 bg-accent/35 px-3 py-2 text-xs">
              <span className="font-medium text-fg">
                {t("scenario.derivedSummary", { count: derivedConds.size })}
              </span>
              <div className="flex flex-wrap items-center gap-1.5">
                {[...derivedConds].map((key) => (
                  <Badge key={key} variant="primary">
                    {t(`cond.${key}`)}
                  </Badge>
                ))}
              </div>
            </div>
          ) : null}

          {relevantVisibleVars.length > 0 || relevantVisibleConds.length > 0 ? (
            <section className="surface-card p-[var(--space-panel)] space-y-3 border-primary/25">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2 className="text-sm font-semibold text-fg">
                  {t("scenario.relevantTitle", {
                    count: relevantVisibleVars.length + relevantVisibleConds.length,
                  })}
                </h2>
                <p className="text-xs text-muted">{t("scenario.relevantHint")}</p>
              </div>
              {relevantVisibleVars.length > 0 ? (
                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4 gap-2.5">
                  {relevantVisibleVars.map((key) => renderVarField(key, "relevant"))}
                </div>
              ) : null}
              {relevantVisibleConds.length > 0 ? (
                <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-x-6">
                  {relevantVisibleConds.map((key) =>
                    renderConditionRow(key, "border-b border-border/50"),
                  )}
                </div>
              ) : null}
            </section>
          ) : null}

          {primaryVars.length > 0 ? (
            <section className="surface-card p-[var(--space-panel)] space-y-3">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2 className="text-sm font-semibold text-fg">
                  {t("scenario.commonVarsTitle")}
                </h2>
                <p className="text-xs text-muted">{t("scenario.clockHint")}</p>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4 gap-2.5">
                {primaryVars.map((key) => renderVarField(key, "primary"))}
              </div>
            </section>
          ) : null}

          <div className="grid grid-cols-1 xl:grid-cols-3 gap-4">
            {CONDITION_GROUPS.map(([headingKey, list]) => {
              const visible = list.filter(
                (key) =>
                  !relevantConds.has(key) &&
                  isPrimaryCond(key) &&
                  matches(key, `cond.${key}`, isCondActive(key)),
              );
              if (visible.length === 0) return null;
              return (
                <section
                  key={headingKey}
                  className="surface-card p-[var(--space-panel)] space-y-2.5"
                >
                  <h2 className="text-sm font-semibold text-fg">
                    {t(headingKey)}
                  </h2>
                  <div className="divide-y divide-border/60">
                    {visible.map((key) => renderConditionRow(key))}
                  </div>
                </section>
              );
            })}
          </div>

          {extraTotal > 0 ? (
            <section className="surface-card px-[var(--space-panel)] py-3 space-y-4">
              {searching ? (
                <div className="text-xs font-semibold text-fg">
                  {t("scenario.moreOptionsToggle", { count: extraTotal })}
                </div>
              ) : (
                <button
                  type="button"
                  aria-expanded={showMoreOptions}
                  onClick={() => setShowMoreOptions((v) => !v)}
                  className="group w-full flex items-center justify-between text-xs font-semibold text-fg cursor-pointer"
                >
                  <span>{t("scenario.moreOptionsToggle", { count: extraTotal })}</span>
                  <ChevronRightIcon
                    className="size-4 text-muted group-aria-expanded:rotate-90 transition-transform"
                    aria-hidden="true"
                  />
                </button>
              )}

              {moreExpanded ? (
                <div className="pt-3 border-t border-border space-y-4">
                  {extraVars.length > 0 ? (
                    <div className="space-y-2.5">
                      <h3 className="text-xs font-semibold text-fg-subtle">
                        {t("scenario.varsTitle")}
                      </h3>
                      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4 gap-2.5">
                        {extraVars.map((key) => renderVarField(key, "extra"))}
                      </div>
                    </div>
                  ) : null}

                  {extraCondCount > 0 ? (
                    <div className="grid grid-cols-1 xl:grid-cols-3 gap-4">
                      {CONDITION_GROUPS.map(([headingKey, list]) => {
                        const visible = list.filter(
                          (key) =>
                            !relevantConds.has(key) &&
                            !isPrimaryCond(key) &&
                            matches(key, `cond.${key}`, isCondActive(key)),
                        );
                        if (visible.length === 0) return null;
                        return (
                          <div key={headingKey} className="space-y-1.5">
                            <h3 className="text-xs font-semibold text-fg-subtle">
                              {t(headingKey)}
                            </h3>
                            <div className="divide-y divide-border/60">
                              {visible.map((key) => renderConditionRow(key))}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : null}
                </div>
              ) : null}
            </section>
          ) : null}
        </div>
      ) : null}

      {tab === "custom" ? (
        <section className="surface-card p-[var(--space-panel)] space-y-3 max-w-2xl">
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
            aria-busy={custom.pending}
            onClick={() => void handleApplyCustom()}
          >
            {custom.pending && <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />}
            {t("scenario.customModsApply")}
          </Button>
        </section>
      ) : null}

      {tab === "whatif" ? (
        <section className="surface-card p-[var(--space-panel)] space-y-4">
          <div>
            <h2 className="text-sm font-semibold text-fg">
              {t("scenario.whatIfTitle")}
            </h2>
            <p className="text-xs text-muted mt-0.5">
              {t("scenario.whatIfDesc")}
            </p>
          </div>

          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              if (patch) addWhatIfPatch(patch);
            }}
          >
            <label className="flex flex-col gap-1 text-xs text-muted">
              <span>{t("scenario.patchOp")}</span>
              <NativeSelect value={patchOp} onValueChange={changeOperation}>
                {patchOps.map((op) => option(op, `scenario.op.${op}`))}
              </NativeSelect>
            </label>

            {isCondition || isVariable ? (
              <NativeSelect
                aria-label={t(isCondition ? "scenario.conditions" : "scenario.varsTitle")}
                value={patchKey}
                onValueChange={setPatchKey}
              >
                {isCondition
                  ? CONDITION_KEYS.map((key) => option(key, `cond.${key}`))
                  : SCENARIO_VARS.map((key) => option(key, `var.${key}`))}
              </NativeSelect>
            ) : (
              <Input
                aria-label="Graph ID"
                placeholder="Graph ID"
                inputMode="numeric"
                aria-invalid={!!patchKey && !patch}
                value={patchKey}
                onValueChange={setPatchKey}
                className="max-w-32"
              />
            )}

            {isCondition && (
              <label className="inline-flex items-center gap-2.5 h-[var(--control-h)] px-2.5 rounded-app-sm border border-border/70 text-xs text-fg cursor-pointer">
                <span>{t("scenario.patchActive")}</span>
                <Switch checked={patchBool} onCheckedChange={setPatchBool} className="shrink-0" />
              </label>
            )}
            {isVariable && (
              <Input
                type="number"
                step="any"
                aria-label={t(`var.${patchKey}` as TranslationKey)}
                value={patchNum}
                onValueChange={setPatchNum}
                className="w-20 text-right font-mono tabular-nums"
              />
            )}

            <Button type="submit" disabled={!patch}>
              {t("scenario.stagePatch")}
            </Button>
          </form>

          {whatIfPatches.length > 0 ? (
            <div className="space-y-3">
              <div className="flex flex-wrap gap-1.5">
                {whatIfPatches.map((p, i) => (
                  <Badge key={i} variant="outline" className="max-w-full">
                    <span className="font-mono whitespace-normal wrap-anywhere">
                      {JSON.stringify(p)}
                    </span>
                    <button
                      type="button"
                      aria-label={`${t("skills.remove")} · ${i + 1}`}
                      onClick={() => removeWhatIfPatch(i)}
                      className="text-muted hover:text-negative cursor-pointer"
                    >
                      ×
                    </button>
                  </Badge>
                ))}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  size="sm"
                  variant="primary"
                  disabled={whatIfLoading}
                  aria-busy={whatIfLoading}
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
            <p role="alert" className="text-xs text-negative wrap-anywhere">{whatIfError}</p>
          ) : null}

          {whatIfReport ? <WhatIfDeltaTable report={whatIfReport} /> : null}
        </section>
      ) : null}
    </div>
  );
}

import { useCallback } from "react";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { Switch } from "../../components/ui/Switch";
import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { CHARM_EVENTS, type ProjectilePath, type ScenarioPatch } from "../../engine/types";
import { useI18n } from "../../i18n";
import { formatProjectile, projectileIssue } from "./fields";
import { evaluateRows } from "../calcs/fullDps";
import type { useScenarioTrial } from "./ScenarioTrial";

const comparisonMetrics = ["main_hand_avg_hit", "hit_dps", "combined_dps"] as const;
const elements = ["damage.light", "damage.cold", "damage.fire"] as const;
const conflux = "ElementalConfluxPlayer";
const freeze = "FreezingMarkPlayer";

function DamageComparison({ mana = false }: { mana?: boolean }) {
  const { t } = useI18n();
  const { evalBatch, evalReport, build, developerMode } = useBuild();
  const stats = evalReport?.buff_stats;
  const mark = stats?.[freeze];
  const duration = build.scenario?.active_mark === freeze && mark?.mark_activations === 1
    ? undefined : mark?.mark_buff_seconds;
  const delay = stats?.IntoTheBreachPlayer?.purple_flame_delay_seconds;
  const hasConflux = stats?.[conflux]?.conflux_more_pct != null;
  const { run, pending, data, error } = useManualAnalysis(useCallback(async (signal: AbortSignal) => {
    const labels: string[] = [];
    const patches: ScenarioPatch[][] = [];
    const add = (label: string, vars: Record<string, number>) => {
      labels.push(label);
      patches.push(Object.entries(vars).map(([key, value]) => ({ op: "set_scenario_var", var: key, value })));
    };
    const rolls: number[] = [];
    if (mana) {
      for (const pct of [0, 35, 50, 64, 65, 100]) add(`${pct}%`, { missing_mana_pct: 100 - pct });
    } else {
      add(t("compare.colCurrent"), {});
      if (duration != null) {
        for (const age of new Set([0, 4, duration])) {
          add(t("scenario.freezeAge", { age: +age.toFixed(3) }), { seconds_since_freezing_mark_activated: age });
        }
      }
      if (delay != null) {
        add(t("scenario.purpleCount", { count: 0 }), { purple_flames: 0 });
        const ready = { seconds_since_purple_flame_pickup: delay };
        for (const count of [1, 5, 10]) {
          add(t("scenario.purpleCount", { count }), { purple_flames: count, ...ready });
        }
        if (duration != null) {
          add(t("scenario.freezePurple"), { seconds_since_freezing_mark_activated: 0, purple_flames: 10, ...ready });
        }
      }
      if (hasConflux) {
        add(t("scenario.meanBonus"), { conflux_element: 1 });
        elements.forEach((element, index) => {
          rolls.push(patches.length);
          add(t(element), { conflux_element: index + 2 });
        });
      }
    }
    const rows = await evaluateRows(patches, evalBatch, signal, comparisonMetrics);
    if (!rows) throw new Error(t("calcs.noBatch"));
    const results = rows.map(({ values, complete }, i) => ({ label: labels[i], values, complete }));
    if (rolls.length) {
      // Average final outcomes separately from the engine's average modifier.
      const outcomes = rolls.map((i) => rows[i]);
      const values = comparisonMetrics.map((_, j) => {
        let total = 0;
        for (const row of outcomes) {
          const value = row.values[j];
          if (value === undefined) return undefined;
          total += value;
        }
        return total / outcomes.length;
      });
      results.push({ label: t("scenario.meanResult"), values, complete: outcomes.every((r) => r.complete) });
    }
    return results;
  }, [evalBatch, t, mana, duration, delay, hasConflux]));
  if (!mana && duration == null && delay == null && !hasConflux) return null;
  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3 text-xs">
      <div className="flex items-center flex-wrap gap-3">
        <Button size="sm" disabled={pending} onClick={() => void run()}>{t(mana ? "scenario.compareMana" : "scenario.compareBuffs")}</Button>
        <span className="text-muted">{t(mana ? "scenario.manaHint" : "scenario.buffHint")}</span>
      </div>
      {error && <p role="alert" className="text-negative">{error}</p>}
      {data && <div className="overflow-x-auto">
        <table className="w-full text-right tabular-nums whitespace-nowrap">
          <thead><tr className="text-muted">
            <th scope="col" className="text-left">{t(mana ? "scenario.manaLevel" : "scenario.effect")}</th>
            {comparisonMetrics.map((metric) => <th key={metric} scope="col" className="px-2">{t(`metric.${metric}`)}</th>)}
          </tr></thead>
          <tbody>{data.map((row, i) => (
            <tr key={`${i}:${row.label}`} className="border-t border-border/60">
              <th scope="row" className="text-left py-2">{row.label}
                {developerMode && !row.complete && <span className="ml-2 font-normal text-warning">{t("plan.incomplete")}</span>}
              </th>
              {row.values.map((v, j) => <td className="px-2" key={comparisonMetrics[j]}>{formatMetricValue(comparisonMetrics[j], v)}</td>)}
            </tr>
          ))}</tbody>
        </table>
      </div>}
    </section>
  );
}

export function EncounterEvents({ focus, trial }: {
  focus: (field: string) => React.Ref<HTMLSelectElement> | undefined;
  trial: ReturnType<typeof useScenarioTrial>;
}) {
  const { localizeSkill, catalog, configField } = useBuild();
  const { build, updateScenario, setScenarioVar, evalReport } = trial.controls;
  const { t } = useI18n();
  const sc = build.scenario ?? {};
  const issues = evalReport?.coverage_gate.unsupported;
  const needs = (field: string) => configField === field ||
    issues?.some((u) => u.reason === `missing_scenario_input:${field}`);
  const marks = new Set(build.active_buffs?.map(([id]) => catalog?.skillById.get(id)?.secondary_effect ?? id)
    .filter((id) => catalog?.skillById.get(id)?.types?.includes("Mark")));
  if (sc.active_mark) marks.add(sc.active_mark);
  const path = sc.projectile;
  const issue = projectileIssue(evalReport);
  const shot = (change: ProjectilePath) => updateScenario({ projectile: { ...path, ...change } });
  const showMark = marks.size > 0;
  const showRandomGain =
    needs("random_gain_element") ||
    sc.vars?.random_gain_element != null ||
    evalReport?.relevant_vars?.includes("random_gain_element");
  const showConflux =
    needs("conflux_element") ||
    sc.vars?.conflux_element != null ||
    build.active_buffs?.some(([id]) => id === conflux);
  const showCharm = Boolean(
    sc.charm_event || build.equipped_bases?.some(([slot]) => slot === "charm"),
  );
  const hasSelectors = showMark || showRandomGain || showConflux || showCharm;

  return <>
    {!trial.active && (evalReport?.skill_use?.pact_fire_gain_pct != null ||
      evalReport?.scenario_sources?.current_mana === "missing") && <DamageComparison mana />}
    {!trial.active && <DamageComparison />}
    {hasSelectors && (
      <section className="surface-card p-[var(--space-panel)]">
        <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-3 items-end">
          {showMark && (
            <label className="flex flex-col gap-1 min-w-0 text-xs text-fg">
              <span className="font-medium leading-snug">{t("scenario.activeMark")}</span>
              <NativeSelect value={sc.active_mark ?? ""}
                onValueChange={(value) => updateScenario({ active_mark: value || undefined })}>
                <option value="">{t("scenario.unknownDrops")}</option>
                {[...marks].map((id) => <option key={id} value={id}>{localizeSkill(id)}</option>)}
              </NativeSelect>
            </label>
          )}
          {showRandomGain && (
            <label className="flex flex-col gap-1 min-w-0 text-xs text-fg">
              <span className="font-medium leading-snug">{t("var.random_gain_element")}</span>
              <NativeSelect ref={focus("random_gain_element")} value={sc.vars?.random_gain_element ?? ""}
                onValueChange={(value) => setScenarioVar("random_gain_element", Number(value) || undefined)}>
                <option value="">{t("scenario.unknownDrops")}</option>
                {(["damage.fire", "damage.cold", "damage.light"] as const).map((label, index) =>
                  <option key={label} value={index + 1}>{t(label)}</option>)}
              </NativeSelect>
            </label>
          )}
          {showConflux && (
            <label className="flex flex-col gap-1 min-w-0 text-xs text-fg">
              <span className="font-medium leading-snug">{localizeSkill(conflux)} · {t("var.conflux_element")}</span>
              <NativeSelect ref={focus("conflux_element")} value={sc.vars?.conflux_element ?? ""}
                onValueChange={(value) => setScenarioVar("conflux_element", Number(value) || undefined)}>
                <option value="">{t("scenario.unknownDrops")}</option>
                {(["scenario.meanBonus", ...elements] as const).map((label, i) =>
                  <option key={label} value={i + 1}>{t(label)}</option>)}
              </NativeSelect>
            </label>
          )}
          {showCharm && (
            <label className="flex flex-col gap-1 min-w-0 text-xs text-fg">
              <span className="font-medium leading-snug">{t("scenario.charmEvent")}</span>
              <NativeSelect
                value={sc.charm_event ?? ""}
                onValueChange={(value) => updateScenario({
                  charm_event: CHARM_EVENTS.find((id) => id === value) ?? null,
                })}
              >
                <option value="">{t("charm.none")}</option>
                {CHARM_EVENTS.map((id) => <option key={id} value={id}>{t(`charm.${id}`)}</option>)}
              </NativeSelect>
            </label>
          )}
        </div>
      </section>
    )}

    {(path || needs("projectile")) && (
      <section className="surface-card space-y-2.5 p-[var(--space-panel)] text-xs">
        <label className="flex flex-wrap items-center gap-3 font-semibold">{t("shot.path")}
          <NativeSelect ref={focus("projectile")} value={path ? "set" : ""}
            onValueChange={(value) => updateScenario({ projectile: value ? {} : undefined })}>
            <option value="">{t("scenario.unknownDrops")}</option>
            <option value="set">{t("shot.specify")}</option>
          </NativeSelect>
        </label>
        {path && <>
          <p className="text-muted">{t("shot.help")}</p>
          <div className="flex flex-wrap items-center gap-4">
            {(["pierced", "chained"] as const).map((field) =>
              <label key={field} className="inline-flex items-center gap-2">{t(`shot.${field}`)}
                <Input type="number" min={0} max={65535} value={String(path[field] ?? 0)}
                  className="w-20 text-right font-mono tabular-nums"
                  onValueChange={(value) => shot({ [field]: Math.max(0, Math.min(65535, Math.trunc(+value))) })} />
              </label>)}
            {(["forked", "terrain_chain"] as const).map((field) =>
              <label key={field} className="inline-flex items-center gap-2.5 h-[var(--control-h)] cursor-pointer">
                <span>{t(`shot.${field}`)}</span>
                <Switch checked={!!path[field]} onCheckedChange={(active) => shot({ [field]: active })} className="shrink-0" />
              </label>)}
          </div>
          {!issue && <p className="text-fg-subtle">{t("scenario.source.explicit")} · {formatProjectile(path, t)}</p>}
        </>}
        {issue && <p role="alert" className="text-warning">{t(issue)}</p>}
      </section>
    )}
  </>;
}

import { Button } from "../../components/ui/Button";
import { Switch } from "../../components/ui/Switch";
import { useBuild } from "../../engine/BuildProvider";
import { ARROWS, CHARM_EVENTS, type ProjectilePath } from "../../engine/types";
import { useI18n } from "../../i18n";

const selectClass = "min-w-0 max-w-full h-8 rounded-app-sm border border-border bg-surface px-2 focus:border-primary";

export function EncounterEvents({ focus }: { focus: (field: string) => React.Ref<HTMLSelectElement> | undefined }) {
  const { build, updateScenario, setScenarioVar, localizeSkill, catalog, evalReport, configField } = useBuild();
  const { t } = useI18n();
  const sc = build.scenario ?? {};
  const issues = evalReport?.coverage_gate.unsupported;
  const needs = (field: string) => configField === field ||
    issues?.some((u) => u.reason === `missing_scenario_input:${field}`);
  const marks = new Set(build.active_buffs?.map(([id]) => catalog?.skillById.get(id)?.secondary_effect ?? id)
    .filter((id) => catalog?.skillById.get(id)?.types?.includes("Mark")));
  if (sc.active_mark) marks.add(sc.active_mark);
  const conflux = "ElementalConfluxPlayer";
  const observed = sc.stolen_mods;
  const path = sc.projectile;
  const showArrow = path?.arrow || needs("projectile.arrow");
  const invalid = issues?.some((u) => u.reason === "impossible_projectile_path");
  const shot = (change: ProjectilePath) => updateScenario({ projectile: { ...path, ...change } });
  const choices = catalog?.raw.stolen_mods ?? [];
  const name = (id: string) => id.replace(/^PlayerMonster/, "").replace(/1$/, "").replace(/([a-z])([A-Z])/g, "$1 $2");
  const save = (stolen_mods?: [string, number][]) => updateScenario({ stolen_mods });
  return <>
    {marks.size > 0 && (
      <label className="flex items-center gap-3 text-xs text-fg">
        {t("scenario.activeMark")}
        <select className={selectClass} value={sc.active_mark ?? ""}
          onChange={(e) => updateScenario({ active_mark: e.target.value || undefined })}>
          <option value="">{t("scenario.unknownDrops")}</option>
          {[...marks].map((id) => <option key={id} value={id}>{localizeSkill(id)}</option>)}
        </select>
      </label>
    )}
    {(sc.vars?.conflux_element != null || build.active_buffs?.some(([id]) => id === conflux)) && (
      <label className="flex items-center gap-3 text-xs text-fg">
        {localizeSkill(conflux)}
        <select className={selectClass} value={sc.vars?.conflux_element ?? ""}
          onChange={(e) => setScenarioVar("conflux_element", Number(e.target.value) || undefined)}>
          <option value="">{t("scenario.unknownDrops")}</option>
          {(["scenario.meanBonus", "damage.light", "damage.cold", "damage.fire"] as const).map((label, i) =>
            <option key={label} value={i + 1}>{t(label)}</option>)}
        </select>
      </label>
    )}
    {(sc.charm_event || build.equipped_bases?.some(([slot]) => slot === "charm")) && (
      <label className="flex items-center gap-3 text-xs text-fg">
        {t("scenario.charmEvent")}
        <select
          value={sc.charm_event ?? ""}
          onChange={(e) => updateScenario({
            charm_event: CHARM_EVENTS.find((id) => id === e.target.value) ?? null,
          })}
          className={selectClass}
        >
          <option value="">{t("charm.none")}</option>
          {CHARM_EVENTS.map((id) => <option key={id} value={id}>{t(`charm.${id}`)}</option>)}
        </select>
      </label>
    )}

    {(path || needs("projectile") || showArrow) && (
      <section className="space-y-2 rounded-app border border-border p-3 text-xs">
        <div className="flex flex-wrap gap-3">
          <label className="flex flex-wrap items-center gap-2 font-semibold">{t("shot.path")}
            <select ref={focus("projectile")} value={path ? "set" : ""} className={selectClass}
              onChange={(e) => updateScenario({ projectile: e.target.value ? {} : undefined })}>
              <option value="">{t("scenario.unknownDrops")}</option>
              <option value="set">{t("shot.specify")}</option>
            </select>
          </label>
          {showArrow && <label className="flex flex-wrap items-center gap-2">{t("shot.arrow")}
            <select ref={focus("projectile.arrow")} value={path?.arrow ?? ""} className={selectClass}
              onChange={(e) => shot({ arrow: ARROWS.find((x) => x === e.target.value) })}>
              <option value="">{t("scenario.unknownDrops")}</option>
              {ARROWS.map((arrow) => <option key={arrow} value={arrow}>{t(`shot.${arrow}`)}</option>)}
            </select>
          </label>}
        </div>
        {path && <>
          <p className="text-muted">{t("shot.help")}</p>
          <div className="flex flex-wrap items-center gap-3">
            {(["pierced", "chained"] as const).map((field) =>
              <label key={field} className="flex items-center gap-2">{t(`shot.${field}`)}
                <input type="number" min={0} max={65535} value={path[field] ?? 0}
                  className={selectClass + " w-16 tabular-nums"}
                  onChange={(e) => shot({ [field]: Math.max(0, Math.min(65535, Math.trunc(+e.target.value))) })} />
              </label>)}
            {(["forked", "terrain_chain"] as const).map((field) =>
              <label key={field} className="flex items-center gap-2">
                <Switch checked={!!path[field]} onCheckedChange={(active) => shot({ [field]: active })} />
                {t(`shot.${field}`)}
              </label>)}
          </div>
          {invalid && <p role="alert" className="text-warning">{t("shot.invalid")}</p>}
        </>}
      </section>
    )}
    {(observed || needs("stolen_mods")) && (
      <section className="space-y-2 rounded-app border border-border p-3 text-xs">
        <label className="flex items-center gap-3 flex-wrap">
          <span className="font-semibold">{t("var.stolen_mods")}</span>
          <select ref={focus("stolen_mods")} value={observed?.length ? "add" : observed ? "none" : ""}
            className={selectClass}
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

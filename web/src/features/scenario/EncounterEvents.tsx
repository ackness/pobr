import { Input, NativeSelect } from "../../components/ui/Field";
import { Switch } from "../../components/ui/Switch";
import { useBuild } from "../../engine/BuildProvider";
import { CHARM_EVENTS, type ProjectilePath } from "../../engine/types";
import { useI18n } from "../../i18n";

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
  const path = sc.projectile;
  const invalid = issues?.some((u) => u.reason === "impossible_projectile_path");
  const shot = (change: ProjectilePath) => updateScenario({ projectile: { ...path, ...change } });
  return <>
    {marks.size > 0 && (
      <label className="flex items-center gap-3 text-xs text-fg">
        {t("scenario.activeMark")}
        <NativeSelect size="sm" value={sc.active_mark ?? ""}
          onValueChange={(value) => updateScenario({ active_mark: value || undefined })}>
          <option value="">{t("scenario.unknownDrops")}</option>
          {[...marks].map((id) => <option key={id} value={id}>{localizeSkill(id)}</option>)}
        </NativeSelect>
      </label>
    )}
    {(needs("conflux_element") || sc.vars?.conflux_element != null || build.active_buffs?.some(([id]) => id === conflux)) && (
      <label className="flex items-center gap-3 text-xs text-fg">
        {localizeSkill(conflux)} · {t("var.conflux_element")}
        <NativeSelect size="sm" ref={focus("conflux_element")} value={sc.vars?.conflux_element ?? ""}
          onValueChange={(value) => setScenarioVar("conflux_element", Number(value) || undefined)}>
          <option value="">{t("scenario.unknownDrops")}</option>
          {(["scenario.meanBonus", "damage.light", "damage.cold", "damage.fire"] as const).map((label, i) =>
            <option key={label} value={i + 1}>{t(label)}</option>)}
        </NativeSelect>
      </label>
    )}
    {(sc.charm_event || build.equipped_bases?.some(([slot]) => slot === "charm")) && (
      <label className="flex items-center gap-3 text-xs text-fg">
        {t("scenario.charmEvent")}
        <NativeSelect
          size="sm"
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

    {(path || needs("projectile")) && (
      <section className="surface-card space-y-2 p-3 text-xs">
        <label className="flex flex-wrap items-center gap-2 font-semibold">{t("shot.path")}
          <NativeSelect size="sm" ref={focus("projectile")} value={path ? "set" : ""}
            onValueChange={(value) => updateScenario({ projectile: value ? {} : undefined })}>
            <option value="">{t("scenario.unknownDrops")}</option>
            <option value="set">{t("shot.specify")}</option>
          </NativeSelect>
        </label>
        {path && <>
          <p className="text-muted">{t("shot.help")}</p>
          <div className="flex flex-wrap items-center gap-3">
            {(["pierced", "chained"] as const).map((field) =>
              <label key={field} className="flex items-center gap-2">{t(`shot.${field}`)}
                <Input type="number" min={0} max={65535} value={String(path[field] ?? 0)}
                  className="w-16 tabular-nums"
                  onValueChange={(value) => shot({ [field]: Math.max(0, Math.min(65535, Math.trunc(+value))) })} />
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
  </>;
}

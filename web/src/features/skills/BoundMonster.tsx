import { useMemo, useState } from "react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { useAnalysis, useManualAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";
import { RemoveButton } from "./SkillControls";

export function BoundMonster({ groupId, skillId, monster, onChange }: {
  groupId: string;
  skillId: string;
  monster?: string;
  onChange: (id?: string) => void;
}) {
  const { adapter, catalog, evalReport, localizeMinion } = useBuild();
  const { t, locale } = useI18n();
  const [query, setQuery] = useState("");
  const key = query.trim();
  const budget = evalReport?.spirit_budget;
  const row = budget?.breakdown?.find((r) => r.group_id === groupId && r.skill_id === skillId);
  const issue = budget?.issues?.find((e) => e.group_id === groupId && e.skill_id === skillId);
  const bound = !!row?.monster || issue?.reason === "missing_monster" ||
    issue?.reason === "unknown_monster" || issue?.reason === "unknown_monster_cost";
  // A disabled, unpriced or waived socket may have no monster diagnostic.
  // Ask the native catalog before offering capture controls on an ordinary summon.
  const lookup = !bound && catalog?.skillById.get(skillId)?.types?.includes("CreatesMinion");
  const origin = useAnalysis(useMemo(() =>
    lookup && adapter.searchCatalog
      ? (signal: AbortSignal) => adapter.searchCatalog!("skills", { query: skillId, limit: 1 }, locale, signal)
      : null, [adapter, lookup, skillId, locale]));
  const skill = origin.data?.items.find((item) => item.id === skillId)?.detail;
  const search = useManualAnalysis(useMemo(() =>
    adapter.searchCatalog && key
      ? (signal: AbortSignal) => adapter.searchCatalog!("monsters", { query: key, limit: 12 }, locale, signal)
      : null, [adapter, key, locale]));
  if (!bound && !(skill?.kind === "skill" && skill.base_skill_effect)) return null;
  const label = monster && localizeMinion(monster, row?.monster_name ?? monster);
  const pick = (id?: string) => {
    search.clear();
    setQuery("");
    onChange(id);
  };
  return (
    <section className="space-y-2 text-xs" aria-label={t("reservation.bound")}>
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="font-medium text-fg">{t("reservation.bound")}</h3>
        {monster && <>
          <span className="min-w-0 [overflow-wrap:anywhere]" title={monster}>{label}</span>
          <RemoveButton name={label ?? monster} onRemove={() => pick()} />
        </>}
      </div>
      <p className="text-muted">{t("reservation.captureHint")}</p>
      <form className="flex gap-2" onSubmit={(event) => {
        event.preventDefault();
        if (!key || search.pending) return;
        if (adapter.searchCatalog) void search.run();
        else pick(key);
      }}>
        <Input aria-label={t("reservation.boundQuery")} value={query} onValueChange={setQuery}
          placeholder={t(adapter.searchCatalog ? "reservation.boundQuery" : "reservation.exactId")} />
        <Button type="submit" disabled={!key || search.pending}>
          {t(adapter.searchCatalog ? "reservation.search" : "reservation.useId")}
        </Button>
      </form>
      {search.error && <p role="alert" className="text-negative">{search.error}</p>}
      {search.data && (
        <>
          <p role="status" className="text-muted">
            {t("reservation.found", { count: search.data.items.length, total: search.data.total })}
          </p>
          <ul className="max-h-52 overflow-y-auto divide-y divide-border">
            {search.data.items.map((item) => (
              <li key={item.id}>
                <button className="w-full cursor-pointer py-1.5 px-2 text-start hover:bg-accent rounded-app-sm"
                  type="button" onClick={() => pick(item.id)}>
                  {localizeMinion(item.id, item.name)}
                  <span className="block text-muted [overflow-wrap:anywhere]">{item.id}</span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

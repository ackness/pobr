import { useMemo, useState } from "react";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue } from "../../engine/format";
import { detectEnemyTier } from "../../engine/presets";
import { scenarioEdits } from "../../engine/scenarioEdits";
import { scenarioRequirements, type BuildSpec, type EvalReport, type MetricId } from "../../engine/types";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";
import { useLocalStatFormat, useSelfEffectLabel } from "../calcs/LocalStats";
import { useSourceLabels } from "../calcs/sourceLabels";
import { projectileIssue, scenarioFieldLabel } from "./fields";

interface Trial {
  stage: string;
  baseline: BuildSpec;
  candidate: BuildSpec;
}

export function useScenarioTrial() {
  const live = useBuild();
  const { build, stageKey, evalReport, evalSpec, applyScenarioDraft } = live;
  const [draft, setDraft] = useState<Trial>();
  // An undo, stage switch or external edit invalidates both the draft and its result.
  const active = draft?.stage === stageKey && draft.baseline === build;
  if (draft && !active) setDraft(undefined);
  const candidate = active ? draft.candidate : build;
  const edits = useMemo(() => scenarioEdits((edit) =>
    setDraft((current) => current && { ...current, candidate: edit(current.candidate) })), []);
  const request = useMemo(() => candidate === build ? null :
    (signal: AbortSignal) => evalSpec(candidate, signal), [build, candidate, evalSpec]);
  const comparison = useManualAnalysis(request);
  const result = active ? comparison.data : null;
  const canApply = !!result && projectileIssue(result) !== "shot.invalid";
  return {
    active,
    baseline: evalReport,
    comparison,
    changed: candidate !== build,
    canApply,
    start: () => setDraft({ stage: stageKey, baseline: build, candidate: build }),
    discard: () => setDraft(undefined),
    apply: () => {
      if (!canApply) return;
      applyScenarioDraft(candidate);
      setDraft(undefined);
    },
    controls: active ? {
      ...edits, build: candidate, enemyTier: detectEnemyTier(candidate.scenario), evalReport: result ?? evalReport,
    } : live,
  };
}

type Session = ReturnType<typeof useScenarioTrial>;

function ChangedMetrics({ before, after }: { before: EvalReport; after: EvalReport }) {
  const { t } = useI18n();
  const { localizeSkill, skillGroups } = useBuild();
  const describe = useLocalStatFormat();
  const selfLabel = useSelfEffectLabel();
  const rows: { id: string; label: string; before: string; after: string; delta: string }[] = [];
  function add(id: string, label: string, a: number | undefined, b: number | undefined,
    format: (value: number) => string, delta = (value: number) => (value > 0 ? "+" : "") + format(value)) {
    if (a === b) return;
    rows.push({ id, label, before: a == null ? "—" : format(a), after: b == null ? "—" : format(b),
      delta: a == null || b == null ? "—" : delta(b - a) });
  }
  const ids = new Set([...Object.keys(before.metrics), ...Object.keys(after.metrics)] as MetricId[]);
  for (const id of ids) {
    add(id, t(`metric.${id}`), before.metrics[id], after.metrics[id],
      (n) => formatMetricValue(id, n), (n) => formatDelta(n, id));
  }
  add("reserved", t("skills.spiritTitle"), before.spirit_budget?.reserved ?? undefined,
    after.spirit_budget?.reserved ?? undefined, String);
  // Converted costs can change with maximum Life while reserved Spirit stays constant.
  const converted = (report: EvalReport) => new Map(report.spirit_budget?.breakdown
    ?.filter((row) => row.resource === "life").map((row) => [row.group_id, row]));
  const prev = converted(before);
  const next = converted(after);
  for (const [id, row] of new Map([...prev, ...next])) {
    const a = prev.get(id), b = next.get(id);
    if (a?.fixed === b?.fixed) continue;
    const index = skillGroups.findIndex((group) => group.id === id);
    const skill = localizeSkill(row.skill_id);
    const label = `${index >= 0 ? `#${index + 1} · ` : ""}${skill} · ${t("reservation.reservedLife")}`;
    add(`life:${id}`, label, a?.fixed, b?.fixed, String);
  }
  function details(id: string, name: string, a?: Record<string, number>, b?: Record<string, number>) {
    for (const key of new Set([...Object.keys(a ?? {}), ...Object.keys(b ?? {})])) {
      if (a?.[key] === b?.[key]) continue;
      const { label, format } = describe(key);
      add(`${id}:${key}`, `${name} · ${label}`, a?.[key], b?.[key], format);
    }
  }
  details("skill", t("local.skill_use"), before.skill_use, after.skill_use);
  for (const field of ["buff_stats", "self_effects"] as const) {
    const a = before[field], b = after[field];
    for (const id of new Set([...Object.keys(a ?? {}), ...Object.keys(b ?? {})])) {
      details(`${field}:${id}`, field === "buff_stats" ? localizeSkill(id) : selfLabel(id), a?.[id], b?.[id]);
    }
  }
  const missing = scenarioRequirements(after);
  return (
    <div className="space-y-2" aria-live="polite">
      <p className={after.complete ? "text-muted" : "text-warning"}>
        {t("scenario.trialRemaining", { count: missing.length })}
        {!after.complete && <> · {t("plan.incomplete")}</>}
      </p>
      {projectileIssue(after) === "shot.invalid" && <p className="text-warning">{t("shot.invalid")}</p>}
      {!rows.length ? <p>{t("scenario.trialUnchanged")}</p> : (
        <div className="max-h-64 overflow-auto">
          <table className="w-full text-right tabular-nums whitespace-nowrap">
            <thead className="text-muted">
              <tr>
                <th scope="col" className="text-left">{t("scenario.colMetric")}</th>
                <th scope="col">{t("scenario.colBefore")}</th>
                <th scope="col">{t("scenario.colAfter")}</th>
                <th scope="col">{t("scenario.colDelta")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.id} className="border-t border-border">
                  <th scope="row" className="font-normal text-left py-1 pe-3">{row.label}</th>
                  <td className="px-1 text-muted">{row.before}</td>
                  <td className="px-1">{row.after}</td>
                  <td>{row.delta}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

export function ScenarioTrial({ trial, focus }: { trial: Session; focus: (field: string) => void }) {
  const { t } = useI18n();
  const { baseline, active, changed, comparison } = trial;
  const needs = useMemo(() => baseline && scenarioRequirements(baseline), [baseline]);
  const labels = useSourceLabels(!!needs?.length);
  if (!baseline || !needs?.length) return null;
  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3 text-xs" aria-label={t("scenario.trialTitle")}>
      <div className="flex flex-wrap gap-2 items-center justify-between">
        <h2 className="text-sm font-semibold text-fg">
          {t("scenario.trialTitle")} · {needs.length}
        </h2>
        {active ? (
          <div className="flex flex-wrap gap-2">
            <Button size="sm" onClick={trial.discard}>{t("scenario.trialDiscard")}</Button>
            <Button size="sm" disabled={!changed || comparison.pending} onClick={() => void comparison.run()}>
              {t("scenario.trialCompare")}
            </Button>
            <Button size="sm" variant="primary" disabled={!trial.canApply} onClick={trial.apply}>
              {t("scenario.trialApply")}
            </Button>
          </div>
        ) : (
          <Button size="sm" onClick={trial.start}>{t("scenario.trialStart")}</Button>
        )}
      </div>
      <p className={active ? "text-primary" : "text-muted"}>
        {t(active ? "scenario.trialHint" : "scenario.requirementsHint")}
      </p>
      <ul className="divide-y divide-border">
        {needs.map(({ field, sources, blocked }) => {
          const key = scenarioFieldLabel(field);
          return (
            <li key={field} className="grid gap-1 py-1.5 sm:grid-cols-[minmax(9rem,1fr)_2fr]">
              <div>
                {key ? <button type="button" className="text-start underline underline-offset-2 cursor-pointer text-fg"
                  onClick={() => focus(field)}>{t(key)}</button> : field}
                {!!blocked.length && (
                  <p className="mt-1 text-warning">{t("scenario.trialBlocked")} · {blocked.map((id) => t(`metric.${id}`)).join(", ")}</p>
                )}
              </div>
              <div className="space-y-1 text-muted [overflow-wrap:anywhere]">
                {sources.map((s, i) => (
                  <p key={i}>
                    <span className="font-medium text-fg-subtle">{labels.instanceLabel(s.instance_id)}</span>
                    {" · "}{labels.formatStat(s.stat_id, s.value, s.reason, labels.skillScope(s.instance_id)) || s.stat_id}
                  </p>
                ))}
              </div>
            </li>
          );
        })}
      </ul>
      {comparison.error && <p role="alert" className="text-negative">{comparison.error}</p>}
      {comparison.data && <ChangedMetrics before={baseline} after={comparison.data} />}
    </section>
  );
}

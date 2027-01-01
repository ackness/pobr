import { useMemo } from "react";
import { useBuild } from "../../engine/BuildProvider";
import { coverageTone, formatCoverageLabel } from "../../engine/coverage";
import { formatMetricValue } from "../../engine/format";
import { useI18n } from "../../i18n";
import { damageGroups, DPS_COLUMNS, fullDps } from "./fullDps";
import { useAnalysis } from "../../engine/useAnalysis";

export function FullDpsView() {
  const { t } = useI18n();
  const { skillGroups, activeWeaponSet, build, catalog, evalBatch, localizeSkill, setIncludeInFullDps } =
    useBuild();
  const groups = useMemo(() => damageGroups(skillGroups, catalog, activeWeaponSet), [skillGroups, catalog, activeWeaponSet]);
  const run = useMemo(
    () =>
      groups.some(({ group }) => group.includeInFullDps)
        ? (signal: AbortSignal) => fullDps(build, groups, evalBatch, signal)
        : null,
    [build, groups, evalBatch],
  );
  const { data, pending, error } = useAnalysis(run);
  return (
    <section className="space-y-3">
      <p className="text-xs text-muted">{t("calcs.fullHint")}</p>
      <div className="surface-card overflow-x-auto">
        <table className="w-full text-xs text-right whitespace-nowrap tabular-nums [&_td]:p-3 [&_th]:p-3">
          <thead className="text-muted bg-surface-raised">
            <tr>
              <th className="text-left">{t("results.calcSkillLabel")}</th>
              {DPS_COLUMNS.map((m) => (
                <th key={m}>{t(`metric.${m}`)}</th>
              ))}
              <th>{t("calcs.tabCoverage")}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {groups.map(({ group, gem, index }) => {
              const row = data?.rows.find((r) => r.id === group.id);
              return (
                <tr key={group.id} className={row ? "text-fg" : "text-muted"}>
                  <th className="text-left">
                    <label className="flex items-center gap-2 cursor-pointer">
                      <input
                        type="checkbox"
                        className="accent-primary"
                        checked={!!group.includeInFullDps}
                        onChange={(e) => setIncludeInFullDps(group.id, e.currentTarget.checked)}
                      />
                      #{index + 1} · {localizeSkill(gem.skillId)}{" "}
                      {group.label && group.label !== gem.nameSpec ? ` · ${group.label}` : ""}
                    </label>
                  </th>
                  {DPS_COLUMNS.map((m, i) => (
                    <td key={m} className="font-mono">
                      {formatMetricValue(m, row?.values[i])}
                    </td>
                  ))}
                  <td
                    className={
                      row && !row.complete
                        ? coverageTone(row.complete, row.unsupported, row.excluded) === "neutral"
                          ? "text-fg-subtle"
                          : "text-warning"
                        : ""
                    }
                  >
                    {!row
                      ? "—"
                      : formatCoverageLabel(t, row.complete, row.unsupported, row.excluded)}
                    {row && row.inactive > 0 && (
                      <span className="block text-fg-subtle">{t("results.inactiveHeading", { count: row.inactive })}</span>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
          {data && (
            <tfoot className="border-t border-border text-sm font-semibold bg-surface-raised">
              <tr>
                <th className="text-left" colSpan={DPS_COLUMNS.length}>
                  {t("calcs.independentSum")} ({data.rows.length})
                </th>
                <td className="text-primary font-mono">
                  {formatMetricValue("combined_dps", data.total)}
                </td>
                <td className={data.complete ? "text-positive" : "text-warning"}>
                  {t(data.complete ? "topbar.coverageComplete" : "plan.incomplete")}
                </td>
              </tr>
            </tfoot>
          )}
        </table>
      </div>
      {!data && (
        <p role="status" className="text-xs text-muted">
          {!run
            ? t("calcs.selectGroups")
            : pending
              ? t("overview.loadingSample")
              : error || t("calcs.noBatch")}
        </p>
      )}
    </section>
  );
}

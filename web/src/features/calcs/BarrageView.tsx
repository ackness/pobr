import { Badge } from "../../components/ui/Badge";
import { useBuild } from "../../engine/BuildProvider";
import type { EvalReport } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";

const costs = ["mana_cost", "life_cost", "es_cost", "ward_cost", "rage_cost"] as const;
type Detail = [TranslationKey, number | undefined];

export function BarrageView({ report }: { report: EvalReport }) {
  const { localizeSkill, build } = useBuild();
  const { t, locale } = useI18n();
  const pair = report.barrage_comparison;
  if (!pair) return null;
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 3 });
  const skill = localizeSkill(pair.buff_id);
  const activation = report.buff_stats?.[pair.buff_id];
  const attack = build.skill_level?.[0];
  const rows = [
    [t("calcs.withoutBarrage", { skill }), pair.without_barrage],
    [t("calcs.withBarrage", { skill }), pair.with_barrage],
  ] as const;

  function details(label: string, stats: Record<string, number> | undefined, extra: Detail[] = []) {
    const fields = [...extra, ...costs.map<Detail>((key) => [`local.${key}`, stats?.[key]])];
    if (!fields.some(([, value]) => value !== undefined)) return null;
    return (
      <div className="flex flex-wrap gap-x-4 gap-y-1">
        <h4 className="font-medium">{label}</h4>
        <dl className="flex flex-wrap gap-x-4 gap-y-1">
          {fields.map(([key, value]) => value !== undefined && (
            <div className="flex gap-1" key={key}>
              <dt className="text-muted">{t(key)}</dt>
              <dd className="font-mono tabular-nums">{number.format(value)}</dd>
            </div>
          ))}
        </dl>
      </div>
    );
  }

  return (
    <section aria-label={t("calcs.attackComparison")} className="surface-card space-y-3 p-3 text-xs">
      <div className="overflow-x-auto">
        <table className="w-full whitespace-nowrap text-right tabular-nums [&_td]:p-2 [&_th]:p-2">
          <thead className="bg-surface-raised text-muted">
            <tr>
              <th className="text-left">{t("calcs.attackComparison")}</th>
              <th>{t("calcs.firstHit")}</th>
              <th>{t("calcs.repeats")}</th>
              <th>{t("calcs.perUse")}</th>
              <th>{t("calcs.useRate")}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {rows.map(([label, sample]) => (
              <tr key={label}>
                <th scope="row" className="text-left">
                  {label} {sample.empowered && <Badge variant="neutral">{t("calcs.empowered")}</Badge>}
                </th>
                <td>{number.format(sample.first_hit)}</td>
                <td>{number.format(sample.expected_repeats)}</td>
                <td className="text-primary">{number.format(sample.damage_per_use)}</td>
                <td>{number.format(sample.uses_per_second)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {details(attack ? localizeSkill(attack) : t("results.calcSkillLabel"), report.skill_use)}
      {details(skill, activation, [
        ["local.cast_time_seconds", activation?.cast_time_seconds],
        ["local.cooldown_seconds", pair.cooldown_seconds],
        ["local.cooldown_uses", pair.stored_uses],
        ["calcs.rechargeRate", pair.recharge_per_second],
      ])}
      <p className="text-muted">
        {!report.complete && <Badge variant="warning">{t("plan.incomplete")}</Badge>} {t("calcs.barrageHint")}
      </p>
    </section>
  );
}

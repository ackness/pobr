import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import type { EvalReport } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";

type Group = [string, string, Record<string, number | string>];

export function useSelfEffectLabel() {
  const { t } = useI18n();
  return (id: string) => t(`charm.${id}` as TranslationKey) ?? t(`metric.${id}` as TranslationKey) ?? t(`local.${id}` as TranslationKey) ?? id;
}

export function useLocalStatFormat() {
  const { t, locale } = useI18n();
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 2 });

  return (key: string) => {
    const base = key.replace(/^(ally_|unresisted_)/, "");
    const source = base === "off_hand_avg_hit" ? null : /^(off_hand|thorns)_(.+)$/.exec(base);
    const field = source?.[2] ?? base;
    const damage = /^(physical|fire|cold|lightning|chaos)_(taken_pct|prevented_pct|dot_dps|gain_pct)$/.exec(field);
    const local = damage
      ? t(`local.${damage[2]}` as TranslationKey, { type: t(`damage.${damage[1]}` as TranslationKey) })
      : t(`local.${field}` as TranslationKey);
    let label = local ?? t(`metric.${field}` as TranslationKey) ?? key;
    if (source) label = t(source[1] === "thorns" ? "local.thorns" : "local.offHand", { stat: label });
    if (base !== key) label = t(key.startsWith("ally_") ? "local.toAlly" : "local.unresisted", { stat: label });
    const format = (value: number) => local
      ? number.format(value) + (/_(pct|mult)$/.test(key) ? "%" : "")
      : formatMetricValue(field, value);
    return { label, format };
  };
}

export function LocalStats({ report, query }: { report: EvalReport; query: string }) {
  const { build, localizeSkill, localizeBase } = useBuild();
  const { t } = useI18n();
  const describe = useLocalStatFormat();
  const selfLabel = useSelfEffectLabel();

  function section(title: string, groups: Group[]) {
    const rows = groups.flatMap(([id, name, stats]) => {
      const entries = Object.entries(stats).flatMap(([key, value]) => {
        const { label, format } = describe(key);
        const text = typeof value === "string" ? value : format(value);
        if (query && ![id, name, label, key, text].some((s) => s.toLowerCase().includes(query)))
          return [];
        return (
          <div className="flex items-center justify-between gap-2 py-1" key={key}>
            <dt className="text-fg-subtle" title={key}>{label}</dt>
            <dd className="font-mono text-fg tabular-nums">{text}</dd>
          </div>
        );
      });
      return entries.length ? (
        <div key={id} className="py-2">
          <h3 className="text-primary font-semibold">{name}</h3>
          <dl>{entries}</dl>
        </div>
      ) : [];
    });
    return rows.length ? (
      <section className="surface-card p-[var(--space-panel)] space-y-2">
        <h2 className="text-sm font-semibold text-fg">{title}</h2>
        <div className="max-h-80 overflow-y-auto divide-y divide-border/60 text-xs">{rows}</div>
      </section>
    ) : null;
  }

  const selected = build.skill_level?.[0];
  return <>
    {report.skill_use && section(t("local.skill_use"), [
      [selected ?? "player", selected ? localizeSkill(selected) : t("results.primaryMetrics"), report.skill_use],
    ])}
    {section(t("local.flasks"), (report.flasks ?? []).flatMap<Group>(
      ({ base_index, base_id, charm_slot, trigger, triggered, life, mana, instant_pct, on_use, continuous, kill_charges, ...stats }) => {
        const key = `${base_index}:${base_id}`;
        const label = charm_slot ? `${t(`paper.charm${charm_slot}` as TranslationKey)} · ${localizeBase(base_id)}` : localizeBase(base_id);
        const groups: Group[] = [[key, label, {
          ...stats,
          ...on_use,
          ...continuous,
          ...(life ? { life } : {}),
          ...(mana ? { mana } : {}),
          ...(instant_pct ? { instant_pct } : {}),
          ...(trigger ? { trigger: t(`charm.${trigger}`) + (triggered ? ` · ${t("local.triggered")}` : "") } : {}),
        }]];
        for (const [skill, [now, later]] of Object.entries(kill_charges ?? {})) {
          groups.push([`${key}:${skill}`, `${label} · ${localizeSkill(skill)}`, { charges_on_kill: now, charges_after_4s: later }]);
        }
        return groups;
      },
    ))}
    {section(t("local.self_effects"), Object.entries(report.self_effects ?? {}).map(
      ([id, stats]) => [
        id,
        selfLabel(id),
        stats,
      ],
    ))}
    {section(t("local.buffs"), Object.entries(report.buff_stats ?? {}).map(
      ([id, stats]) => [id, localizeSkill(id), stats],
    ))}
  </>;
}

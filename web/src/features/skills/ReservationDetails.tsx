import { useBuild } from "../../engine/BuildProvider";
import type { ReservationBreakdown, ReservationIssue, SpiritBudget } from "../../engine/types";
import { useI18n } from "../../i18n";
import { formatSkillTypeRpn } from "./skillTags";

function Issue({ issue }: { issue: ReservationIssue }) {
  const { t, locale } = useI18n();
  const { catalog, localizeSkill, skillGroups } = useBuild();
  const index = skillGroups.findIndex((g) => g.id === issue.group_id);
  const link = "link_id" in issue ? issue.link_id : undefined;
  const entry = link && issue.reason === "inapplicable_support" ? catalog?.skillById.get(link) : undefined;
  const other = issue.reason === "conflicting_support" ? issue.other_id : undefined;
  const allowed = formatSkillTypeRpn(entry?.allowed ?? [], locale);
  const excluded = formatSkillTypeRpn(entry?.excluded ?? [], locale);
  return (
    <li className="flex flex-wrap gap-x-3 gap-y-1">
      <span className="font-medium text-fg">
        {index >= 0 && `#${index + 1} · `}{localizeSkill(issue.skill_id) || issue.group_id}
      </span>
      <span className="text-warning">
        {link && <>{localizeSkill(link)}{other && <> / {localizeSkill(other)}</>} · </>}
        {t(`reservation.issue.${issue.reason}`)}
      </span>
      {allowed && <span>{t("skills.detailsAllowed")} · {allowed}</span>}
      {excluded && <span>{t("skills.detailsExcluded")} · {excluded}</span>}
    </li>
  );
}

function GroupCharge({ row, format }: { row: ReservationBreakdown; format: (n: number) => string }) {
  const { t } = useI18n();
  const { localizeSkill, localizeMinion, skillGroups } = useBuild();
  const index = skillGroups.findIndex((g) => g.id === row.group_id);
  const sets = row.sets?.flatMap((enabled, index) => enabled ? [index + 1] : []).join(", ");
  const amount = (fixed: number, percent: number) =>
    [fixed || !percent ? format(fixed) : null, percent ? `${format(percent)}%` : null].filter(Boolean).join(" + ");
  return (
    <li className="space-y-1.5 py-2.5">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3">
        <span className="text-fg font-medium">
          {index >= 0 && `#${index + 1} · `}{localizeSkill(row.skill_id)} · {t("skills.level")} {row.level} · {t("skills.quality")} {row.quality}%
        </span>
        <span className="text-fg tabular-nums">
          {t(`reservation.payer.${row.resource}`)} · {amount(row.fixed, row.percent)}
        </span>
      </div>
      <div className="flex flex-wrap gap-x-3 gap-y-0.5">
        {sets && <span>{t("reservation.sets", { sets })}</span>}
        {row.all_weapon_sets && <span>{t("reservation.allSets")}</span>}
        {row.monster && <span title={row.monster}>{localizeMinion(row.monster, row.monster_name ?? row.monster)}</span>}
        <span>{t("reservation.paid", { count: row.count, paid: row.paid_count })}</span>
        {row.waiver && <span>{t(`reservation.waiver.${row.waiver}`)}</span>}
      </div>
      <div className="grid gap-x-4 gap-y-1 sm:grid-cols-2 lg:grid-cols-3">
        <div>{t("reservation.base")} · {amount(row.base_spirit, row.base_percent)}</div>
        <div>{t("reservation.extra")} · {format(row.added_spirit)}</div>
        <div>{t("reservation.support")} · ×{format(row.support_multiplier)}</div>
        <div>{t("reservation.amount")} · ×{format(row.amount_multiplier)}</div>
        <div>{t("reservation.efficiency")} · ÷{format(row.efficiency_multiplier)}</div>
        {row.life_percent_per_spirit > 0 && <div>{t("reservation.conversion", { amount: format(row.life_percent_per_spirit) })}</div>}
        {row.paid_count > 0 && <div>{t("reservation.raw")} · {format(row.unrounded_per_paid)}</div>}
        {row.paid_count < row.count && <div>{t("reservation.rawWaived")} · {format(row.unrounded_per_free)}</div>}
        {row.unrounded_percent > 0 && <div>{t("reservation.rawShare")} · {format(row.unrounded_percent)}% → {format(row.percent)}%</div>}
      </div>
      {row.links.length > 0 && (
        <ul className="space-y-1 border-s-2 border-border ps-2">
          {row.links.map((link) => (
            <li className="flex flex-wrap items-baseline gap-x-2" key={link.skill_id}>
              <span className="text-fg-subtle">{localizeSkill(link.skill_id)}</span>
              {link.kind === "active" && link.executor && <span>{t(`reservation.actor.${link.executor}`)}</span>}
              {link.kind === "support" && <>
                <span>→ {link.claims.map((id) => localizeSkill(id)).join(", ")}</span>
                {!link.owner_eligible && <span>{t("reservation.childOnly")}</span>}
                {link.multiplier !== 1 && <span>×{format(link.multiplier)}</span>}
              </>}
              {link.added_spirit > 0 && <span>+{format(link.added_spirit)} {t("metric.spirit")}</span>}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

export function ReservationDetails({ budget }: { budget: SpiritBudget }) {
  const { t, locale } = useI18n();
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 4 });
  const format = (n: number) => number.format(n === 0 ? 0 : n);
  const sets = budget.weapon_sets;
  return (
    <div className="space-y-2 text-muted tabular-nums [overflow-wrap:anywhere]">
      <div className="flex flex-wrap gap-x-4 gap-y-1 empty:hidden">
        {sets && (
          <span className={sets.saved !== sets.effective ? "text-warning" : undefined}>
            {t("reservation.weaponSets", { saved: sets.saved, effective: sets.effective })}
          </span>
        )}
        {budget.reserved == null && budget.known_reserved != null &&
          <span>{t("reservation.known", { amount: format(budget.known_reserved) })}</span>}
        {budget.remaining == null && budget.minimum_shortfall != null && (
          <strong className="text-negative">{t("reservation.shortfall", { amount: format(budget.minimum_shortfall) })}</strong>
        )}
        {!!budget.known_percent && (
          <span>{t("reservation.pool", {
            fixed: budget.known_fixed ?? "—", percent: format(budget.known_percent), cost: budget.percent_cost ?? "—",
          })}</span>
        )}
      </div>
      {!!budget.issues?.length && (
        <ul className="space-y-1" aria-label={t("reservation.problems")}>
          {budget.issues.map((issue, i) => <Issue key={i} issue={issue} />)}
        </ul>
      )}
      {!!budget.breakdown?.length && (
        <details className="border-t border-border pt-2">
          <summary className="cursor-pointer text-fg-subtle font-medium">
            {t("reservation.details", { count: budget.breakdown.length })}
          </summary>
          <p className="pt-2">{t("reservation.rounding")}</p>
          {budget.breakdown.some((row) => row.monster) &&
            <p className="pt-1">{t("reservation.estimate")}</p>}
          <ul className="divide-y divide-border">
            {budget.breakdown.map((row) => <GroupCharge key={row.group_id} row={row} format={format} />)}
          </ul>
        </details>
      )}
    </div>
  );
}

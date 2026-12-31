import { ArrowUpRightIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { useBuild } from "../../engine/BuildProvider";
import type { ProjectilePath } from "../../engine/types";
import { MESSAGES, useI18n, type TranslationKey } from "../../i18n";
import { ItemPreview, RARITY_TEXT } from "../items/ItemPreview";
import type {
  JewelDiffStatus,
  JewelSocketDiff,
  PassiveDiffKind,
  PassiveDiffResult,
  ScenarioDiffRow,
  SkillGroupDiff,
  SkillGroupDiffStatus,
} from "./compareDiff";

const SCENARIO_LABELS: Record<
  | "enemy_level"
  | "enemy_armour"
  | "enemy_evasion"
  | "enemy_accuracy"
  | "enemy_ailment_threshold"
  | "enemy_distance"
  | "enemy_resists"
  | "enemy_exposures"
  | "enemy_hit_damage",
  TranslationKey
> = {
  enemy_level: "scenario.enemyLevel",
  enemy_armour: "scenario.enemyArmour",
  enemy_evasion: "scenario.enemyEvasion",
  enemy_accuracy: "scenario.enemyAccuracy",
  enemy_ailment_threshold: "scenario.enemyAilmentThreshold",
  enemy_distance: "scenario.enemyDistance",
  enemy_resists: "scenario.enemyResists",
  enemy_exposures: "scenario.enemyExposures",
  enemy_hit_damage: "scenario.enemyHit",
};

const PASSIVE_KIND_KEYS: Record<PassiveDiffKind, TranslationKey> = {
  keystone: "compare.kindKeystone",
  notable: "compare.kindNotable",
  jewel_socket: "compare.kindJewel",
  small: "compare.kindSmall",
};

const PASSIVE_KIND_VARIANT: Record<PassiveDiffKind, "primary" | "warning" | "outline"> = {
  keystone: "warning",
  notable: "primary",
  jewel_socket: "outline",
  small: "outline",
};

const JEWEL_STATUS_VARIANT: Record<JewelDiffStatus, "positive" | "negative" | "warning"> = {
  added: "positive",
  removed: "negative",
  changed: "warning",
};

const JEWEL_STATUS_KEY: Record<JewelDiffStatus, TranslationKey> = {
  added: "compare.jewelAdded",
  removed: "compare.jewelRemoved",
  changed: "compare.jewelChanged",
};

const SKILL_STATUS_VARIANT: Record<SkillGroupDiffStatus, "positive" | "negative" | "warning"> = {
  added: "positive",
  removed: "negative",
  changed: "warning",
};

const SKILL_STATUS_KEY: Record<SkillGroupDiffStatus, TranslationKey> = {
  added: "compare.skillAdded",
  removed: "compare.skillRemoved",
  changed: "compare.skillChanged",
};

function formatProjectile(path: ProjectilePath | null, t: (key: TranslationKey) => string): string {
  if (!path) return "—";
  const parts: string[] = [];
  if (path.pierced) parts.push(`${t("shot.pierced")}: ${path.pierced}`);
  if (path.chained) parts.push(`${t("shot.chained")}: ${path.chained}`);
  if (path.forked) parts.push(t("shot.forked"));
  if (path.terrain_chain) parts.push(t("shot.terrain_chain"));
  return parts.length ? parts.join(" · ") : t("shot.specify");
}

function formatWeaponSets(
  sets: [boolean, boolean, boolean] | null,
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string,
): string {
  if (!sets) return "—";
  const active = [1, 2, 3].filter((n) => sets[n - 1]);
  if (!active.length) return "—";
  return active.map((set) => t("compare.skillSetShort", { set })).join("/");
}

export function CompareSkillsSection({ skillDiffs }: { skillDiffs: readonly SkillGroupDiff[] }) {
  const { t } = useI18n();
  const { navigate, localizeSkill } = useBuild();

  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{t("compare.skillsDiff")}</h2>
        {skillDiffs.length > 0 && (
          <Badge variant="outline" className="tabular-nums">
            {skillDiffs.length}
          </Badge>
        )}
      </div>

      {skillDiffs.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="divide-y divide-border/70 max-h-72 overflow-y-auto text-xs">
          {skillDiffs.map((diff) => {
            const title = diff.activeSkillId ? localizeSkill(diff.activeSkillId) : diff.label;
            const levelChanged = diff.status === "changed" && diff.curLevel !== diff.refLevel;
            const qualityChanged = diff.status === "changed" && diff.curQuality !== diff.refQuality;
            return (
              <div key={diff.key} className="py-2 first:pt-0.5 last:pb-0.5 space-y-1">
                <div className="flex items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => navigate("skills")}
                    className="inline-flex items-center gap-1.5 min-w-0 text-left font-medium text-fg hover:text-primary cursor-pointer"
                  >
                    <span className="truncate">{title}</span>
                    {!diff.curEnabled && diff.status !== "removed" && (
                      <Badge variant="outline">{t("compare.skillDisabled")}</Badge>
                    )}
                    <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                  </button>
                  <Badge variant={SKILL_STATUS_VARIANT[diff.status]} className="shrink-0">
                    {t(SKILL_STATUS_KEY[diff.status])}
                  </Badge>
                </div>

                <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[0.6875rem] tabular-nums text-fg-subtle">
                  {diff.status === "added" && diff.curLevel !== null && (
                    <span className="text-positive font-mono">
                      Lv.{diff.curLevel}
                      {diff.curQuality ? ` / ${diff.curQuality}%` : ""}
                    </span>
                  )}
                  {diff.status === "removed" && diff.refLevel !== null && (
                    <span className="text-negative font-mono">
                      Lv.{diff.refLevel}
                      {diff.refQuality ? ` / ${diff.refQuality}%` : ""}
                    </span>
                  )}
                  {levelChanged && (
                    <span className="font-mono">
                      Lv.{diff.refLevel ?? "—"} → <strong className="text-fg">Lv.{diff.curLevel ?? "—"}</strong>
                    </span>
                  )}
                  {qualityChanged && (
                    <span className="font-mono">
                      Q {diff.refQuality ?? 0}% → <strong className="text-fg">{diff.curQuality ?? 0}%</strong>
                    </span>
                  )}
                  {diff.weaponSetsChanged && (
                    <span className="font-mono text-warning">
                      {t("compare.skillWeaponSets")}: {formatWeaponSets(diff.refWeaponSets, t)} →{" "}
                      {formatWeaponSets(diff.curWeaponSets, t)}
                    </span>
                  )}
                </div>

                {(diff.addedSupports.length > 0 ||
                  diff.removedSupports.length > 0 ||
                  diff.changedSupports.length > 0) && (
                  <div className="flex flex-wrap gap-1 pt-0.5">
                    {diff.addedSupports.map((sup) => (
                      <Badge key={`+${sup.skillId}`} variant="positive" className="font-normal">
                        + {localizeSkill(sup.skillId)} (Lv.{sup.level}
                        {sup.quality ? `/${sup.quality}%` : ""})
                      </Badge>
                    ))}
                    {diff.removedSupports.map((sup) => (
                      <Badge key={`-${sup.skillId}`} variant="negative" className="font-normal">
                        - {localizeSkill(sup.skillId)} (Lv.{sup.level}
                        {sup.quality ? `/${sup.quality}%` : ""})
                      </Badge>
                    ))}
                    {diff.changedSupports.map((sup) => (
                      <Badge key={`~${sup.skillId}`} variant="warning" className="font-normal tabular-nums">
                        {localizeSkill(sup.skillId)} Lv.{sup.refLevel}→{sup.curLevel}
                        {sup.refQuality !== sup.curQuality ? ` (${sup.refQuality}%→${sup.curQuality}%)` : ""}
                      </Badge>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}

export function CompareJewelsSection({ jewelDiffs }: { jewelDiffs: readonly JewelSocketDiff[] }) {
  const { t } = useI18n();
  const { navigate, translateName } = useBuild();

  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{t("compare.jewelsDiff")}</h2>
        {jewelDiffs.length > 0 && (
          <Badge variant="outline" className="tabular-nums">
            {jewelDiffs.length}
          </Badge>
        )}
      </div>

      {jewelDiffs.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="divide-y divide-border/70 max-h-64 overflow-y-auto text-xs">
          {jewelDiffs.map((row) => {
            const curName = row.curItem
              ? translateName(row.curItem.title || row.curItem.baseName)
              : row.curPacketCount > 0
                ? t("compare.jewelPacketSummary", { count: row.curPacketCount })
                : t("compare.gearEmpty");
            const refName = row.refItem
              ? translateName(row.refItem.title || row.refItem.baseName)
              : row.refPacketCount > 0
                ? t("compare.jewelPacketSummary", { count: row.refPacketCount })
                : t("compare.gearEmpty");

            return (
              <div key={row.socketId} className="py-2 first:pt-0.5 last:pb-0.5 space-y-0.5">
                <div className="flex items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => navigate("tree", { node: row.socketId })}
                    className="inline-flex items-center gap-1 text-[0.6875rem] font-medium text-muted hover:text-primary cursor-pointer truncate"
                  >
                    <span className="truncate">{row.socketLabel}</span>
                    <ArrowUpRightIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                  </button>
                  <Badge variant={JEWEL_STATUS_VARIANT[row.status]} className="shrink-0">
                    {t(JEWEL_STATUS_KEY[row.status])}
                  </Badge>
                </div>

                <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs">
                  {row.curItem ? (
                    <ItemPreview
                      render={<span />}
                      item={row.curItem}
                      side="left"
                      className={`font-medium cursor-help ${RARITY_TEXT[row.curItem.rarity]}`}
                    >
                      {curName}
                    </ItemPreview>
                  ) : (
                    <span className="text-muted">{curName}</span>
                  )}
                  <span className="text-muted">←</span>
                  {row.refItem ? (
                    <ItemPreview
                      render={<span />}
                      item={row.refItem}
                      side="left"
                      className={`cursor-help ${RARITY_TEXT[row.refItem.rarity]}`}
                    >
                      {refName}
                    </ItemPreview>
                  ) : (
                    <span className="text-muted">{refName}</span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}

export function ComparePassivesSection({ passiveDiff }: { passiveDiff: PassiveDiffResult }) {
  const { t } = useI18n();
  const { navigate, localizePassive } = useBuild();

  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{t("compare.passivesDiff")}</h2>
        <div className="flex flex-wrap items-center gap-1.5 tabular-nums">
          <Badge variant="positive">
            {t("compare.passivesAdded", { count: passiveDiff.added.length })}
          </Badge>
          <Badge variant="negative">
            {t("compare.passivesRemoved", { count: passiveDiff.removed.length })}
          </Badge>
          <Badge variant="outline">
            {t("compare.passivesShared", { count: passiveDiff.sharedCount })}
          </Badge>
        </div>
      </div>

      {passiveDiff.added.length === 0 && passiveDiff.removed.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="divide-y divide-border/70 max-h-64 overflow-y-auto text-xs">
          {passiveDiff.added.map(({ id, kind }) => (
            <button
              key={`+${id}`}
              type="button"
              onClick={() => navigate("tree", { node: id })}
              className="flex w-full items-center justify-between gap-2 px-1.5 py-1.5 text-left text-positive hover:bg-surface-raised cursor-pointer"
            >
              <span className="truncate min-w-0">+ {localizePassive(id)}</span>
              <span className="inline-flex items-center gap-1.5 shrink-0">
                <Badge variant={PASSIVE_KIND_VARIANT[kind]}>{t(PASSIVE_KIND_KEYS[kind])}</Badge>
                <ArrowUpRightIcon className="size-3 opacity-70" aria-hidden="true" />
              </span>
            </button>
          ))}
          {passiveDiff.removed.map(({ id, kind }) => (
            <button
              key={`-${id}`}
              type="button"
              onClick={() => navigate("tree", { node: id })}
              className="flex w-full items-center justify-between gap-2 px-1.5 py-1.5 text-left text-negative hover:bg-surface-raised cursor-pointer"
            >
              <span className="truncate min-w-0">- {localizePassive(id)}</span>
              <span className="inline-flex items-center gap-1.5 shrink-0">
                <Badge variant={PASSIVE_KIND_VARIANT[kind]}>{t(PASSIVE_KIND_KEYS[kind])}</Badge>
                <ArrowUpRightIcon className="size-3 opacity-70" aria-hidden="true" />
              </span>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

export function CompareScenarioSection({ scenarioRows }: { scenarioRows: readonly ScenarioDiffRow[] }) {
  const { t } = useI18n();
  const { localizeSkill } = useBuild();

  const scenarioRowLabel = (row: ScenarioDiffRow): string => {
    if (row.kind === "scalar" || row.kind === "tuple") return t(SCENARIO_LABELS[row.field]);
    if (row.kind === "mark") return t("scenario.activeMark");
    if (row.kind === "charm") return t("scenario.charmEvent");
    if (row.kind === "projectile") return t("shot.path");
    if (row.kind === "condition") return t(`cond.${row.field}` as TranslationKey);
    const varKey = `var.${row.field}`;
    return varKey in MESSAGES.en ? t(varKey as TranslationKey) : row.field;
  };

  const formatScenarioValue = (row: ScenarioDiffRow, side: "current" | "target"): string => {
    if (row.kind === "scalar" || row.kind === "var") {
      const val = row[side];
      return val != null ? String(val) : "—";
    }
    if (row.kind === "tuple") {
      const val = row[side];
      return val ? val.join(" / ") : "—";
    }
    if (row.kind === "mark") {
      const val = row[side];
      return val ? localizeSkill(val) : "—";
    }
    if (row.kind === "charm") {
      const val = row[side];
      return val ? t(`charm.${val}` as TranslationKey) : t("charm.none");
    }
    if (row.kind === "projectile") {
      return formatProjectile(row[side], t);
    }
    return t(row[side] ? "compare.condOn" : "compare.condOff");
  };

  return (
    <section className="surface-card p-[var(--space-panel)] space-y-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">{t("compare.scenarioDiff")}</h2>
        {scenarioRows.length > 0 && (
          <Badge variant="outline" className="tabular-nums">
            {scenarioRows.length}
          </Badge>
        )}
      </div>
      {scenarioRows.length === 0 ? (
        <p className="text-xs text-muted">{t("compare.noDiff")}</p>
      ) : (
        <div className="overflow-x-auto max-h-64 overflow-y-auto border-t border-border">
          <table className="w-full border-collapse text-xs">
            <thead className="bg-surface-raised text-muted">
              <tr className="border-b border-border text-left">
                <th className="py-1.5 pr-2 font-medium">{t("compare.scenarioColField")}</th>
                <th className="py-1.5 px-2 font-medium text-right">{t("compare.colCurrent")}</th>
                <th className="py-1.5 pl-2 font-medium text-right">{t("compare.colTarget")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border/70 tabular-nums">
              {scenarioRows.map((row) => (
                <tr key={`${row.kind}:${row.field}`}>
                  <td className="py-1.5 pr-2 text-fg">{scenarioRowLabel(row)}</td>
                  <td className="py-1.5 px-2 text-right font-mono text-fg">
                    {formatScenarioValue(row, "current")}
                  </td>
                  <td className="py-1.5 pl-2 text-right font-mono text-muted">
                    {formatScenarioValue(row, "target")}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

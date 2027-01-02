import { useMemo, useState } from "react";
import { AlertTriangleIcon, ArrowUpRightIcon, ChevronDownIcon, InfoIcon, LoaderCircleIcon, SparklesIcon, StarIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { Switch } from "../../components/ui/Switch";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import type { RouteTarget } from "../../engine/routes";
import { GemDetailCard } from "./GemDetailCard";
import { BoundMonster } from "./BoundMonster";
import {
  isSupportCompatibleWithSkill,
  type CatalogIndex,
} from "../../engine/catalog";
import { formatMetricValue } from "../../engine/format";
import type { ParsedGemMeta, ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { heroDamageMetric } from "../../engine/presets";
import {
  applySkillGroupToBuild,
  enabledActiveGem,
  isGroupActiveInSet,
  isBuffLikeSkill,
} from "../../engine/skillGroups";
import type { BuildSpec, MetricId, UiSkillEntry } from "../../engine/types";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { useI18n, type TranslationKey } from "../../i18n";
import { PlanReportTable } from "../shared/PlanReportTable";
import {
  GemInput,
  RemoveButton,
  SkillPicker,
  StatSetSelect,
  useSkillIcon,
} from "./SkillControls";
import { skillTags } from "./skillTags";
import {
  conflictingSupportFamilies,
  duplicateLineageSupports,
} from "./supportConstraints";

const SUPPORT_RANK_METRICS = [
  "combined_dps",
  "minion_dps",
  "ehp",
  "max_life",
  "max_es",
  "life_regen",
] as const satisfies readonly MetricId[];

function gemRoleKey(entry: UiSkillEntry | undefined): TranslationKey {
  const types = entry?.types ?? [];
  if (types.includes("Banner")) return "skills.roleBanner";
  if (types.includes("AppliesCurse") || types.includes("Curse"))
    return "skills.roleCurse";
  if (types.includes("Aura") || types.includes("Herald"))
    return "skills.roleAura";
  return "skills.roleActive";
}

function newGem(
  skillId: string,
  nameSpec: string,
  isSupport: boolean,
  level = isSupport ? 1 : 20,
): ParsedGemMeta {
  return {
    skillId,
    nameSpec,
    isSupport,
    level,
    quality: 0,
    enabled: true,
    statSetIndex: 0,
  };
}

function inspectGroup(
  group: ParsedSkillGroup | undefined,
  build: BuildSpec,
  catalog: CatalogIndex | null,
) {
  const levels = new Map(build.linked_support_levels);
  const selected = group && enabledActiveGem(group, catalog);
  const gems = (
    group?.gems ??
    (build.linked_supports ?? []).map((id) =>
      newGem(id, id, true, levels.get(id)),
    )
  ).map((gem, index) => ({ ...gem, index, selected: gem === selected }));
  const active = gems.filter((gem) => !gem.isSupport);
  // The editor shows the container even when another gem supplies the calculated skill.
  const [primary, ...socketed] = active;
  const supports = gems.filter((gem) => gem.isSupport && gem.skillId);
  const displayed = primary ?? group?.gems[0];
  const id = displayed?.skillId || build.skill_level?.[0];
  const entry = id ? catalog?.skillById.get(id) : undefined;

  // A disabled gem can still accept a link, but only enabled buffs are ranked.
  const buffs = new Set<string>();
  const targets: UiSkillEntry[] = [];
  if (!group && entry) targets.push(entry);
  for (const { skillId, enabled } of active) {
    if (!skillId) continue;
    const direct = catalog?.skillById.get(skillId);
    if (direct) targets.push(direct);
    for (const id of direct?.additional_granted_effects ?? []) {
      const effect = catalog?.skillById.get(id);
      if (effect) targets.push(effect);
    }
    if (enabled && isBuffLikeSkill(skillId, catalog)) buffs.add(skillId);
  }
  const compatible =
    catalog?.supportSkills.filter(
      (support) =>
        !targets.length ||
        targets.some((target) => isSupportCompatibleWithSkill(support, target)),
    ) ?? [];
  return {
    id,
    entry,
    displayed,
    primary,
    socketed,
    supports,
    compatible,
    buffs: [...buffs],
    linked: new Set(supports.map((gem) => gem.skillId)),
    socketedIds: new Set(gems.map((gem) => gem.skillId)),
  };
}

export function SkillEditor({
  group,
  source,
  sourceRoute,
}: {
  group?: ParsedSkillGroup;
  source?: string;
  sourceRoute?: RouteTarget | null;
}) {
  const { t, locale } = useI18n();
  const icon = useSkillIcon();
  const {
    navigate,
    build,
    catalog,
    evalReport,
    localizeSkill,
    translateSupport,
    skillGroups,
    activeSkillGroupId,
    activeWeaponSet,
    selectSkillGroup,
    updateSkillGroup,
    setMainSkill,
    setSkillQuality,
    setSkillSetIndex,
    toggleLinkedSupport,
    setLinkedSupportLevel,
    runPlan,
    notify,
  } = useBuild();
  const [onlyCompatible, setOnlyCompatible] = useState(true);
  const [rankMetric, setRankMetric] = useState<MetricId | null>(null);
  const [showMainDetails, setShowMainDetails] = useState(true);
  const [expandedGemKey, setExpandedGemKey] = useState<string | null>(null);
  const view = useMemo(
    () => inspectGroup(group, build, catalog),
    [group, build, catalog],
  );
  const familyConflicts = useMemo(
    () => conflictingSupportFamilies(group?.gems ?? view.supports, catalog),
    [group?.gems, view.supports, catalog],
  );
  const duplicateLineage = useMemo(
    () => duplicateLineageSupports(skillGroups, catalog),
    [skillGroups, catalog],
  );
  const groupDuplicateLineageIds = useMemo(() => {
    if (!duplicateLineage.size) return [];
    const seen = new Set<string>();
    const out: string[] = [];
    for (const gem of view.supports) {
      if (!gem.enabled || !gem.skillId || seen.has(gem.skillId)) continue;
      const groups = duplicateLineage.get(gem.skillId);
      if (groups && (!group || groups.includes(group.id))) {
        seen.add(gem.skillId);
        out.push(gem.skillId);
      }
    }
    return out;
  }, [duplicateLineage, view.supports, group]);
  const { id, entry, displayed, primary, socketed, supports } = view;
  // A disabled or suppressed leading gem can make a later socket the payer.
  const projected = group && build.reservation_groups?.find((g) => g.id === group.id);
  const enabledOwner = (projected ?? group)?.gems.findIndex((g) => !g.isSupport && g.enabled) ?? -1;
  const payerIndex = enabledOwner >= 0 ? enabledOwner : primary?.index ?? -1;
  const payer = group?.gems[payerIndex];
  const multiple = payer && catalog?.skillById.get(payer.skillId)?.types?.includes("MultipleReservation");
  const main = !group || group.id === activeSkillGroupId;
  const activeId = build.skill_level?.[0];
  const metrics = evalReport?.metrics;
  const dps = heroDamageMetric(evalReport);
  const metric = rankMetric ?? dps;
  const targetBuffs = !main && view.buffs.length ? view.buffs : undefined;
  const otherGroupLineageIds = useMemo(() => {
    const used = new Set<string>();
    if (!catalog) return used;
    for (const g of skillGroups) {
      if (!g.enabled || (group && g.id === group.id)) continue;
      for (const gem of g.gems) {
        if (!gem.enabled || !gem.isSupport || !gem.skillId) continue;
        if (catalog.skillById.get(gem.skillId)?.is_lineage) used.add(gem.skillId);
      }
    }
    return used;
  }, [skillGroups, group, catalog]);
  const request = useMemo(() => {
    if (!view.id || !catalog) return null;
    return (signal: AbortSignal) => {
      const target =
        group && !main && !targetBuffs
          ? applySkillGroupToBuild(build, group, catalog)
          : build;
      const candidates = view.compatible
        .filter(
          (s) =>
            s.base_id &&
            !view.linked.has(s.id) &&
            !familyConflicts.blockedBySupport.has(s.id) &&
            !otherGroupLineageIds.has(s.id),
        )
        .map((s) => ({ gem: s.id, buffs: targetBuffs }));
      return runPlan(
        { kind: "supports", candidates, metric, top_k: 15 },
        signal,
        target,
      );
    };
  }, [catalog, group, main, targetBuffs, build, view, familyConflicts.blockedBySupport, otherGroupLineageIds, metric, runPlan]);
  const ranking = useManualAnalysis(request);

  function addGem(skillId: string, isSupport: boolean) {
    const name = localizeSkill(skillId);
    if (group) {
      updateSkillGroup(group.id, (prev) => {
        if (prev.gems.some((gem) => gem.skillId === skillId)) return prev;
        return {
          ...prev,
          gems: [...prev.gems, newGem(skillId, name, isSupport)],
        };
      });
    } else {
      toggleLinkedSupport(skillId);
    }
    notify(
      `${t(isSupport ? "skills.applySupport" : "skills.addAction")}: ${name}`,
      "positive",
    );
  }
  const linkSupport = (skillId: string) => addGem(skillId, true);

  // Support levels and removal follow the support ID. Switches target individual sockets.
  function editGem(key: number | string, patch: Partial<ParsedGemMeta> | null) {
    if (!group) return;
    updateSkillGroup(group.id, (prev) => ({
      ...prev,
      gems: prev.gems.flatMap((gem, index) => {
        if ((typeof key === "string" ? gem.skillId : index) !== key) return gem;
        return patch ? { ...gem, ...patch } : [];
      }),
    }));
  }

  const fields = [
    [
      "level",
      build.skill_level?.[1] ?? 20,
      (level: number) => activeId && setMainSkill(activeId, level),
    ],
    ["quality", build.skill_quality ?? 0, setSkillQuality],
  ] as const;

  function statSetInput(gem: typeof primary | undefined, skill?: UiSkillEntry) {
    if (group && !gem?.selected) return null;
    return (
      <StatSetSelect
        sets={skill?.stat_sets}
        value={gem?.statSetIndex ?? build.skill_set_index ?? 0}
        onChange={(statSetIndex) =>
          gem ? editGem(gem.index, { statSetIndex }) : setSkillSetIndex(statSetIndex)
        }
      />
    );
  }

  function gemRows(rows: typeof supports) {
    return (
      <div className="grid gap-2 grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))]">
        {rows.map((gem) => {
          const { skillId, index, isSupport } = gem;
          const info = catalog?.skillById.get(skillId);
          const name = skillId ? localizeSkill(skillId) : gem.nameSpec;
          const key = isSupport ? skillId : index;
          const detail = isSupport
            ? info?.support_text && translateSupport(skillId, info.support_text)
            : `Lv.${gem.level}${gem.quality > 0 ? ` · Q${gem.quality}%` : ""}`;
          const rowKey = `${skillId}-${index}`;
          const expanded = expandedGemKey === rowKey;
          return (
            <div
              key={rowKey}
              className={cn(
                "rounded-app-sm border px-2.5 py-2 space-y-2",
                !gem.enabled
                  ? "bg-bg/40 opacity-60"
                  : isSupport
                    ? "bg-bg/60"
                    : "border-primary/35 bg-accent/25",
              )}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 min-w-0 flex-1 basis-32">
                  {icon(skillId, info?.base_id)}
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span
                        className="text-xs font-medium text-fg truncate"
                        title={name}
                      >
                        {name}
                      </span>
                      {!isSupport && (
                        <Badge
                          variant={
                            isBuffLikeSkill(skillId, catalog)
                              ? "primary"
                              : "neutral"
                          }
                        >
                          {t(gemRoleKey(info))}
                        </Badge>
                      )}
                      {!isSupport && info?.uncraftable_gem ? (
                        <Badge variant="outline" className="px-1.5 py-0 text-[0.625rem]">
                          {t("skills.uncraftableBadge")}
                        </Badge>
                      ) : null}
                      {isSupport && info?.is_lineage ? (
                        <Badge variant="primary" className="px-1.5 py-0 text-[0.625rem]">
                          {t("skills.lineageBadge")}
                        </Badge>
                      ) : null}
                      {isSupport &&
                      gem.enabled &&
                      familyConflicts.conflictingGroupSupportIds.has(skillId) ? (
                        <Badge variant="warning" className="px-1.5 py-0 text-[0.625rem]">
                          {t("skills.sameFamilyBadge")}
                        </Badge>
                      ) : null}
                    </div>
                    <div
                      className="text-[0.6875rem] text-muted truncate tabular-nums"
                      title={detail}
                    >
                      {detail}
                    </div>
                  </div>
                </div>
                <div className="flex max-w-full flex-wrap items-center gap-1.5 ml-auto">
                  {!isSupport && statSetInput(gem, info)}
                  <GemInput
                    field="level"
                    owner={name}
                    value={gem.level}
                    onChange={(level) =>
                      group
                        ? editGem(key, { level })
                        : setLinkedSupportLevel(skillId, level)
                    }
                  />
                  {!isSupport && (
                    <GemInput
                      field="quality"
                      owner={name}
                      value={gem.quality}
                      onChange={(quality) => editGem(index, { quality })}
                    />
                  )}
                  {group && !isSupport && (
                    <Button size="sm" variant={gem.corrupted ? "danger" : "ghost"}
                      aria-pressed={!!gem.corrupted} aria-label={`${name} · ${t("items.corrupted")}`}
                      onClick={() => editGem(index, { corrupted: !gem.corrupted })}>
                      {t("items.corrupted")}
                    </Button>
                  )}
                  <button
                    type="button"
                    aria-expanded={expanded}
                    aria-label={`${t("skills.detailsToggle")} · ${name}`}
                    title={t("skills.detailsToggle")}
                    onClick={() => setExpandedGemKey(expanded ? null : rowKey)}
                    className={cn(
                      "shrink-0 p-1.5 rounded-app-sm cursor-pointer transition-colors",
                      expanded
                        ? "bg-accent text-primary"
                        : "text-muted hover:text-fg hover:bg-surface-raised",
                    )}
                  >
                    <InfoIcon className="size-3.5" aria-hidden="true" />
                  </button>
                  {group && (
                    <Switch
                      aria-label={name}
                      checked={gem.enabled}
                      onCheckedChange={(enabled) => editGem(index, { enabled })}
                    />
                  )}
                  <RemoveButton
                    name={name}
                    onRemove={() =>
                      group ? editGem(key, null) : toggleLinkedSupport(skillId)
                    }
                  />
                </div>
              </div>
              {expanded && skillId && (
                <GemDetailCard
                  effectId={skillId}
                  currentLevel={gem.level}
                  currentQuality={gem.quality}
                  setIndex={gem.statSetIndex}
                  isSupport={isSupport}
                  compact
                />
              )}
            </div>
          );
        })}
      </div>
    );
  }

  return (
    <div className="space-y-5 min-w-0">
      <section className="surface-card p-[var(--space-panel)] space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            {icon(id, entry?.base_id, 40)}
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-base font-semibold text-fg truncate">
                  {id ? localizeSkill(id) : t("overview.diagNoSkill")}
                </h2>
                {main ? (
                  <Badge variant="primary">{t("skills.activeBadge")}</Badge>
                ) : (
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={!isGroupActiveInSet(group, activeWeaponSet)}
                    onClick={() => selectSkillGroup(group.id)}
                  >
                    <StarIcon className="size-3" />
                    {t(group.enabled && !isGroupActiveInSet(group, activeWeaponSet) ? "skills.offSet" : "skills.setAsMain")}
                  </Button>
                )}
                {source &&
                  (sourceRoute ? (
                    <button
                      type="button"
                      onClick={() => navigate(sourceRoute.route, sourceRoute.params)}
                      title={source}
                      className="inline-flex items-center gap-1 rounded-app-sm border border-border bg-surface-raised px-2 py-0.5 text-[0.6875rem] font-medium text-fg-subtle hover:border-primary/60 hover:text-primary cursor-pointer transition-colors max-w-full"
                    >
                      <span className="truncate">{source}</span>
                      <ArrowUpRightIcon className="size-3 shrink-0" aria-hidden="true" />
                    </button>
                  ) : (
                    <Badge className="max-w-full">
                      <span className="truncate" title={source}>
                        {source}
                      </span>
                    </Badge>
                  ))}
              </div>
              {entry?.types && (
                <div className="text-[0.6875rem] text-muted mt-0.5 truncate">
                  {skillTags(entry.types, locale)}
                </div>
              )}
            </div>
          </div>
          <div className="text-right min-w-0 tabular-nums">
            <div className="text-[0.6875rem] text-muted truncate">
              {activeId && !main && `${localizeSkill(activeId)} · `}
              {t(`metric.${dps}`)}
            </div>
            <div className="text-xl font-semibold text-primary leading-tight">
              {formatMetricValue(dps, metrics?.[dps])}
            </div>
          </div>
        </div>

        {id && (
          <div className="space-y-3 pt-2 border-t border-border">
            <div className="flex flex-wrap items-end justify-between gap-3">
              <div className="grid grid-cols-2 sm:grid-cols-[6rem_6rem_minmax(0,1fr)] gap-3 max-w-md flex-1">
                {fields.map(([field, fallback, setValue]) => (
                  <GemInput
                    key={field}
                    field={field}
                    value={displayed?.[field] ?? fallback}
                    onChange={(next) =>
                      primary
                        ? editGem(primary.index, { [field]: next })
                        : setValue(next)
                    }
                  />
                ))}
                {statSetInput(primary, entry)}
                {payer && multiple && (
                  <label className="flex flex-col gap-1 text-xs text-muted">
                    {t("skills.reservationCount")}
                    <Input
                      type="number" min={0} max={65535} step={1}
                      value={payer.count == null ? "" : String(payer.count)}
                      placeholder="—"
                      onValueChange={(raw) => {
                        const count = Number(raw);
                        if (Number.isInteger(count) && count >= 0 && count <= 65535)
                          editGem(payerIndex, { count: raw === "" ? undefined : count });
                      }}
                    />
                  </label>
                )}
              </div>
              <Button
                size="sm"
                variant={showMainDetails ? "secondary" : "outline"}
                aria-expanded={showMainDetails}
                onClick={() => setShowMainDetails((v) => !v)}
              >
                <InfoIcon className="size-3.5" aria-hidden="true" />
                {t(showMainDetails ? "skills.detailsClose" : "skills.detailsToggle")}
                <ChevronDownIcon
                  className={cn("size-3.5 transition-transform", showMainDetails && "rotate-180")}
                  aria-hidden="true"
                />
              </Button>
            </div>
            {group && payer && (
              <BoundMonster key={`${group.id}:${payerIndex}:${payer.skillId}`}
                groupId={group.id} skillId={payer.skillId} monster={payer.skillMinion}
                onChange={(skillMinion) => {
                  if (skillMinion === payer.skillMinion) return;
                  editGem(payerIndex, {
                    skillMinion, skillMinionSkill: skillMinion ? 1 : undefined, pobMinionKey: undefined,
                  });
                }} />
            )}
            {showMainDetails && (
              <GemDetailCard
                effectId={id}
                currentLevel={displayed?.level ?? build.skill_level?.[1] ?? 20}
                currentQuality={displayed?.quality ?? build.skill_quality ?? 0}
                setIndex={displayed?.statSetIndex ?? build.skill_set_index ?? 0}
              />
            )}
          </div>
        )}

        {group && (entry?.types?.includes("Meta") || socketed.length > 0) && (
          <div className="pt-3 border-t border-border space-y-2.5">
            <h3 className="text-xs font-semibold text-fg">
              {t("skills.socketedSkillsTitle", { count: socketed.length })}
            </h3>
            {socketed.length > 0 && gemRows(socketed)}
            <SkillPicker
              kind="socket"
              items={catalog?.activeSkills}
              selected={view.socketedIds}
              onPick={(skillId) => addGem(skillId, false)}
            />
          </div>
        )}

        <div className="pt-3 border-t border-border space-y-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-xs font-semibold text-fg">
              {t("skills.supportsTitle", { count: supports.length })}
            </h3>
            <label className="inline-flex items-center gap-1.5 text-xs text-muted cursor-pointer">
              <input
                type="checkbox"
                checked={onlyCompatible}
                onChange={(event) =>
                  setOnlyCompatible(event.currentTarget.checked)
                }
                className="accent-primary"
              />
              {t("skills.onlyCompatible")}
            </label>
          </div>
          {supports.length ? (
            gemRows(supports)
          ) : (
            <p className="text-xs text-muted">{t("skills.supportsEmpty")}</p>
          )}
          {(familyConflicts.groupConflicts.length > 0 || groupDuplicateLineageIds.length > 0) && (
            <div
              role="status"
              className="flex items-start gap-2 rounded-app-sm border border-warning/35 bg-warning-bg/45 px-2.5 py-2 text-xs text-warning"
            >
              <AlertTriangleIcon className="size-3.5 shrink-0 mt-0.5" aria-hidden="true" />
              <div className="space-y-1 min-w-0">
                {familyConflicts.groupConflicts.map(({ family, supportIds }) => (
                  <p key={family} className="leading-snug">
                    {t("skills.sameFamilyConflictWarning", {
                      names: supportIds.map((sid) => localizeSkill(sid)).join(" / "),
                    })}
                  </p>
                ))}
                {groupDuplicateLineageIds.length > 0 && (
                  <p className="leading-snug">
                    {t("skills.duplicateLineageWarning", {
                      names: groupDuplicateLineageIds.map((sid) => localizeSkill(sid)).join(", "),
                    })}
                  </p>
                )}
              </div>
            </div>
          )}
          <SkillPicker
            kind="support"
            items={onlyCompatible ? view.compatible : catalog?.supportSkills}
            selected={view.linked}
            conflictingSupports={familyConflicts.blockedBySupport}
            onPick={linkSupport}
          />
        </div>
      </section>

      <section className="surface-card p-[var(--space-panel)] space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0 flex-1 basis-56">
            <h2 className="text-sm font-semibold text-fg flex items-center gap-1.5">
              <SparklesIcon
                className="size-4 text-primary shrink-0"
                aria-hidden="true"
              />
              {t("skills.plannerTitle")}
            </h2>
            <p className="text-xs text-muted mt-0.5">
              {t(
                targetBuffs
                  ? "skills.plannerAuraHint"
                  : "skills.plannerMainHint",
              )}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2 min-w-0">
            <NativeSelect
              aria-label={t("items.targetMetric")}
              value={metric}
              onValueChange={(value) =>
                setRankMetric(value as MetricId)
              }
              className="bg-bg"
            >
              {SUPPORT_RANK_METRICS.map((m) => (
                <option key={m} value={m}>
                  {t(`metric.${m}`)}
                </option>
              ))}
            </NativeSelect>
            <Button
              variant="primary"
              size="sm"
              disabled={ranking.pending || !request}
              focusableWhenDisabled={ranking.pending}
              aria-busy={ranking.pending}
              onClick={() => void ranking.run()}
            >
              {ranking.pending && (
                <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
              )}
              {t(ranking.pending ? "skills.ranking" : "skills.rankAction")}
            </Button>
          </div>
        </div>
        {ranking.error && (
          <p role="alert" className="text-xs text-negative">
            {ranking.error}
          </p>
        )}
        {ranking.data && (
          <PlanReportTable
            report={ranking.data}
            applyLabel={t("skills.applySupport")}
            onApply={linkSupport}
            formatCandidate={localizeSkill}
          />
        )}
      </section>
    </div>
  );
}

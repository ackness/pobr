import { useEffect, useState } from "react";
import { StarIcon } from "lucide-react";
import { NativeSelect } from "../../components/ui/Field";
import { Switch } from "../../components/ui/Switch";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import type { RouteTarget } from "../../engine/routes";
import {
  SLOT_NAME_TO_PAPER,
  type ParsedSkillGroup,
} from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP } from "../../engine/presets";
import { useI18n } from "../../i18n";
import {
  GemInput,
  RemoveButton,
  SkillPicker,
  useSkillIcon,
} from "./SkillControls";
import { SkillEditor } from "./SkillEditor";

function BuffsAndMinion() {
  const { t } = useI18n();
  const {
    build,
    catalog,
    localizeSkill,
    localizeMinion,
    toggleActiveBuff,
    setActiveBuffLevel,
    setActiveMinion,
  } = useBuild();
  const buffs = build.active_buffs ?? [];
  const minion = build.active_minion;
  const attacks = minion ? catalog?.minionById.get(minion[0])?.skill_count ?? 0 : 0;
  const name =
    minion &&
    localizeMinion(
      minion[0],
      catalog?.minionById.get(minion[0])?.name ?? minion[0],
    );
  return (
    <>
      <section className="surface-card p-3 space-y-2.5">
        <h2 className="text-xs font-semibold text-fg">
          {t("skills.buffsTitle", { count: buffs.length })}
        </h2>
        <SkillPicker
          kind="buff"
          items={catalog?.buffSkills}
          selected={new Set(buffs.map(([id]) => id))}
          onPick={toggleActiveBuff}
        />
        {buffs.map(([id, level]) => {
          const label = localizeSkill(id);
          return (
            <div
              key={id}
              className="flex items-center gap-2 rounded-app-sm border border-primary/35 bg-accent/40 px-2 py-1.5 text-xs"
            >
              <span
                className="truncate flex-1 font-medium text-fg"
                title={label}
              >
                {label}
              </span>
              <GemInput
                field="level"
                owner={label}
                value={level}
                fallback={20}
                onChange={(value) => setActiveBuffLevel(id, value)}
              />
              <RemoveButton
                name={label}
                onRemove={() => toggleActiveBuff(id)}
              />
            </div>
          );
        })}
      </section>
      <section className="surface-card p-3 space-y-2.5">
        <h2 className="text-xs font-semibold text-fg">
          {t("skills.minionsTitle")}
        </h2>
        {minion ? (
          <div className="flex items-center justify-between gap-2 rounded-app-sm border border-primary/35 bg-accent/40 px-2.5 py-2 text-xs">
            <div className="min-w-0">
              <div className="font-medium text-fg truncate">{name}</div>
              <div className="text-[0.6875rem] text-muted tabular-nums">
                Lv.{minion[1]} · #{minion[2]}
              </div>
            </div>
            {attacks > 1 && (
              <NativeSelect
                aria-label={t("skills.minionAttack")}
                size="sm"
                value={minion[2]}
                onValueChange={(index) => setActiveMinion([minion[0], minion[1], Number(index)])}
              >
                {(minion[2] < 1 || minion[2] > attacks) && <option disabled value={minion[2]}>#{minion[2]}</option>}
                {Array.from({ length: attacks }, (_, i) => <option key={i} value={i + 1}>#{i + 1}</option>)}
              </NativeSelect>
            )}
            <RemoveButton
              name={name ?? minion[0]}
              onRemove={() => setActiveMinion(null)}
            />
          </div>
        ) : (
          <p className="text-[0.6875rem] text-muted">{t("skills.minionNone")}</p>
        )}
        <SkillPicker
          kind="minion"
          items={catalog?.raw.minions}
          onPick={(id) =>
            setActiveMinion([id, build.skill_level?.[1] ?? 20, 1])
          }
        />
      </section>
    </>
  );
}

export function SkillsPanel() {
  const { t, locale } = useI18n();
  const icon = useSkillIcon();
  const {
    routeIntent,
    consumeRouteIntent,
    build,
    catalog,
    localizeSkill,
    skillGroups,
    activeSkillGroupId,
    selectSkillGroup,
    addSkillGroup,
    removeSkillGroup,
    toggleSkillGroupEnabled,
  } = useBuild();
  const [inspection, inspect] = useState<{ main: string | null; id: string }>();
  if (inspection && inspection.main !== activeSkillGroupId) inspect(undefined);

  // Deep-link arrival updates local inspection once per navigation — never mutates activeSkillGroupId.
  useEffect(() => {
    if (routeIntent.route !== "skills") return;
    if (!consumeRouteIntent(routeIntent.seq)) return;
    const { group: targetGroup, gem: targetGem } = routeIntent.params;
    if (!targetGroup && !targetGem) return;
    const match =
      (targetGroup ? skillGroups.find((g) => g.id === targetGroup) : undefined) ??
      (targetGem
        ? skillGroups.find((g) => g.gems.some((gem) => gem.skillId === targetGem))
        : undefined);
    if (match) inspect({ main: activeSkillGroupId, id: match.id });
  }, [routeIntent, consumeRouteIntent, skillGroups, activeSkillGroupId]);
  const inspected =
    skillGroups.find((group) => group.id === inspection?.id) ??
    skillGroups.find((group) => group.id === activeSkillGroupId) ??
    skillGroups[0];
  const activeId = build.skill_level?.[0];
  const empty = !activeId && !skillGroups.length;

  function source(group?: ParsedSkillGroup) {
    if (group?.slot) {
      const slot = PAPER_SLOT_MAP.get(SLOT_NAME_TO_PAPER[group.slot]);
      return t("skills.grantedBy", {
        slot: slot ? t(slot.labelKey) : group.slot,
      });
    }
    if (group?.source?.startsWith("Tree:")) return t("skills.grantedByTree");
  }

  function sourceRoute(group?: ParsedSkillGroup): RouteTarget | null {
    if (group?.slot) {
      const paper = SLOT_NAME_TO_PAPER[group.slot];
      if (paper && PAPER_SLOT_MAP.has(paper)) {
        return { route: "items", params: { slot: paper, tab: "details" } };
      }
      return { route: "items", params: {} };
    }
    if (group?.source?.startsWith("Tree:")) {
      const m = /^Tree:(\d+)/.exec(group.source);
      const node = m ? Number(m[1]) : undefined;
      return {
        route: "tree",
        params: node && Number.isSafeInteger(node) && node > 0 ? { node } : {},
      };
    }
    return null;
  }

  function groupRow(group: ParsedSkillGroup) {
    const active = group.gems.filter((gem) => !gem.isSupport);
    const primary = active[0] ?? group.gems[0];
    const extra = active.filter((gem) => gem.enabled).length - 1;
    const supports = group.gems.filter(
      (gem) => gem.isSupport && gem.enabled,
    ).length;
    const main = group.id === activeSkillGroupId;
    const selected = group === inspected;
    const id = primary?.skillId;
    const name = id
      ? localizeSkill(id)
      : primary?.nameSpec || group.label || group.id;
    const description = [
      `Lv.${primary?.level ?? 20}`,
      extra > 0 && `${extra} ${locale === "en" ? "gem" : "技"}`,
      `${supports} ${locale === "en" ? "sup" : locale === "zh-TW" ? "輔" : "辅"}`,
      source(group),
    ]
      .filter(Boolean)
      .join(" · ");
    const action = t(main ? "skills.activeBadge" : "skills.setAsMain");
    return (
      <div
        key={group.id}
        className={cn(
          "py-2 px-2 -mx-2 rounded-app-sm flex items-center gap-1.5 transition-colors",
          selected
            ? "bg-accent/65 border border-primary/40"
            : "hover:bg-surface-raised/60",
        )}
      >
        <button
          type="button"
          disabled={!group.enabled}
          onClick={() => selectSkillGroup(group.id)}
          title={action}
          aria-label={`${action} · ${name}`}
          aria-pressed={main}
          className="shrink-0 p-1.5 rounded-app-sm text-muted hover:text-primary aria-pressed:text-primary cursor-pointer disabled:cursor-default disabled:opacity-50"
        >
          <StarIcon
            className="size-3.5"
            fill={main ? "currentColor" : "none"}
          />
        </button>
        <button
          type="button"
          onClick={() => inspect({ main: activeSkillGroupId, id: group.id })}
          aria-current={selected}
          className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer"
        >
          {icon(id, id ? catalog?.skillById.get(id)?.base_id : undefined)}
          <span className="min-w-0 flex-1">
            <span
              className="block text-xs font-semibold text-fg truncate"
              title={name}
            >
              {name}
            </span>
            <span
              className="block text-[0.6875rem] text-muted truncate tabular-nums"
              title={description}
            >
              {description}
            </span>
          </span>
        </button>
        <Switch
          aria-label={name}
          checked={group.enabled}
          onCheckedChange={() => toggleSkillGroupEnabled(group.id)}
        />
        <RemoveButton name={name} onRemove={() => removeSkillGroup(group.id)} />
      </div>
    );
  }

  return (
    <div className={cn("space-y-5", empty && "max-w-3xl mx-auto py-8")}>
      <div
        className={
          empty ? "space-y-1" : "border-b border-border pb-3.5 space-y-1"
        }
      >
        <h1 className="text-xl font-semibold text-fg tracking-tight">
          {t(empty ? "skills.emptyTitle" : "skills.title")}
        </h1>
        <p className="text-xs text-muted">
          {t(empty ? "skills.emptyDesc" : "skills.description")}
        </p>
      </div>
      <div
        className={
          empty
            ? undefined
            : "grid grid-cols-1 xl:grid-cols-[20rem_minmax(0,1fr)] 2xl:grid-cols-[22rem_minmax(0,1fr)] gap-5 items-start"
        }
      >
        <div className="space-y-4 min-w-0">
          <div className="surface-card p-3 space-y-2">
            <SkillPicker
              kind={empty ? "first" : "group"}
              items={catalog?.activeSkills}
              onPick={(id) => addSkillGroup(id, localizeSkill(id))}
            />
            {skillGroups.length > 0 ? (
              <div className="divide-y divide-border">
                {skillGroups.map(groupRow)}
              </div>
            ) : activeId ? (
              <div className="py-2 flex items-center gap-2 text-xs">
                <StarIcon
                  className="size-3.5 text-primary shrink-0"
                  fill="currentColor"
                />
                {icon(activeId, catalog?.skillById.get(activeId)?.base_id, 22)}
                <span className="font-semibold text-fg truncate">
                  {localizeSkill(activeId)}
                </span>
              </div>
            ) : null}
          </div>
          {!empty && <BuffsAndMinion />}
        </div>
        {!empty && (
          <SkillEditor
            group={inspected}
            source={source(inspected)}
            sourceRoute={sourceRoute(inspected)}
          />
        )}
      </div>
    </div>
  );
}

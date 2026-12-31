import { useCallback, useEffect, useMemo, useState } from "react";
import { StarIcon, StickyNoteIcon } from "lucide-react";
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
import { useAnalysis } from "../../engine/useAnalysis";
import { useI18n } from "../../i18n";
import { annotationKey } from "../notes/annotations";
import {
  AnnotationEditorDialog,
  AnnotationEditorPopover,
  ElementNoteBanner,
  useQuickNoteShortcut,
  type AnnotationEditorTarget,
} from "../notes/AnnotationEditorPopover";
import {
  GemInput,
  RemoveButton,
  SkillPicker,
  useSkillIcon,
} from "./SkillControls";
import { SkillEditor } from "./SkillEditor";
import {
  collectSpiritQueries,
  summarizeSpiritBudget,
  type GemSpiritDetail,
  type SpiritDetailQuery,
} from "./spiritSummary";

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
    adapter,
    build,
    catalog,
    evalReport,
    localizeSkill,
    skillGroups,
    activeSkillGroupId,
    activeWeaponSet,
    stageAnnotations,
    setElementAnnotation,
    notify,
    selectSkillGroup,
    addSkillGroup,
    removeSkillGroup,
    toggleSkillGroupEnabled,
  } = useBuild();
  const [inspection, inspect] = useState<{ main: string | null; id: string }>();
  const [quickNoteTarget, setQuickNoteTarget] = useState<AnnotationEditorTarget | null>(null);
  if (inspection && inspection.main !== activeSkillGroupId) inspect(undefined);

  const reservesLifeIds = useMemo(() => {
    const ids = new Set<string>();
    for (const s of catalog?.supportSkills ?? []) {
      if (s.reserves_life) ids.add(s.id);
    }
    return ids;
  }, [catalog]);

  const spiritQueryJson = useMemo(
    () => JSON.stringify(collectSpiritQueries(skillGroups, activeWeaponSet, reservesLifeIds)),
    [skillGroups, activeWeaponSet, reservesLifeIds],
  );
  const hasSpiritQueries = spiritQueryJson !== "[]";
  const spiritRequest = useMemo(() => {
    if (!adapter.skillDetail || !hasSpiritQueries) return null;
    const queries = JSON.parse(spiritQueryJson) as SpiritDetailQuery[];
    return async (signal: AbortSignal) => {
      // Yield one macrotask so the visible GemDetailCard enters the single-threaded WASM queue first.
      await new Promise<void>((resolve) => setTimeout(resolve, 0));
      if (signal.aborted) throw new DOMException("Aborted", "AbortError");
      const details = new Map<string, GemSpiritDetail>();
      // Batch in small chunks so interactive GemDetailCard clicks never queue behind 20+ background lookups.
      for (let i = 0; i < queries.length; i += 4) {
        if (signal.aborted) throw new DOMException("Aborted", "AbortError");
        const chunk = queries.slice(i, i + 4);
        const entries = await Promise.all(
          chunk.map(async (q) => {
            try {
              const report = await adapter.skillDetail!(q.skillId, q.setIndex, [q.level], "en", signal);
              const row = report.levels.find((l) => l.level === q.level) ?? report.levels[0];
              return row ? ([q.key, row] as const) : null;
            } catch {
              if (signal.aborted) throw new DOMException("Aborted", "AbortError");
              return null;
            }
          }),
        );
        for (const item of entries) {
          if (item) details.set(item[0], item[1]);
        }
      }
      if (signal.aborted) throw new DOMException("Aborted", "AbortError");
      return details;
    };
  }, [adapter, hasSpiritQueries, spiritQueryJson]);
  const spiritAnalysis = useAnalysis(spiritRequest);
  const spiritKnown = !hasSpiritQueries || (!!adapter.skillDetail && spiritAnalysis.data !== null);
  const spiritSummary = useMemo(
    () =>
      summarizeSpiritBudget(
        skillGroups,
        activeWeaponSet,
        spiritAnalysis.data ?? new Map(),
        evalReport?.metrics?.spirit,
        reservesLifeIds,
      ),
    [skillGroups, activeWeaponSet, spiritAnalysis.data, evalReport?.metrics?.spirit, reservesLifeIds],
  );
  const showSpiritBar =
    (!hasSpiritQueries || !!adapter.skillDetail) &&
    ((spiritSummary.total !== null && spiritSummary.total > 0) || spiritSummary.groups.length > 0);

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
  const inspectedPrimary = inspected
    ? (inspected.gems.find((gem) => !gem.isSupport) ?? inspected.gems[0])
    : undefined;
  const inspectedName = inspected
    ? inspectedPrimary?.skillId
      ? localizeSkill(inspectedPrimary.skillId)
      : inspectedPrimary?.nameSpec || inspected.label || inspected.id
    : "";
  const inspectedNoteKey = inspected ? annotationKey("skill", inspected.id) : null;
  const inspectedNote = inspectedNoteKey ? stageAnnotations[inspectedNoteKey] : undefined;
  const activeId = build.skill_level?.[0];
  const empty = !activeId && !skillGroups.length;

  const groupDisplayName = useCallback(
    (group: ParsedSkillGroup) => {
      const primary = group.gems.find((gem) => !gem.isSupport) ?? group.gems[0];
      return primary?.skillId
        ? localizeSkill(primary.skillId)
        : primary?.nameSpec || group.label || group.id;
    },
    [localizeSkill],
  );

  const openSkillAnnotation = useCallback(
    (group: ParsedSkillGroup) => {
      setQuickNoteTarget({
        targetKey: annotationKey("skill", group.id),
        targetLabel: groupDisplayName(group),
        targetKindLabel: t("notes.kindSkill"),
      });
    },
    [groupDisplayName, t],
  );

  useQuickNoteShortcut(
    () => {
      if (!inspected) return false;
      openSkillAnnotation(inspected);
      return true;
    },
    Boolean(inspected) && !quickNoteTarget,
  );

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
    const hasGroupNote = Boolean(stageAnnotations[annotationKey("skill", group.id)]);
    return (
      <div
        key={group.id}
        onContextMenu={(e) => {
          e.preventDefault();
          openSkillAnnotation(group);
        }}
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
            <span className="flex items-center gap-1 min-w-0">
              <span
                className="text-xs font-semibold text-fg truncate"
                title={name}
              >
                {name}
              </span>
              {hasGroupNote ? (
                <StickyNoteIcon
                  className="size-3 shrink-0 text-amber-400"
                  aria-label={t("notes.noteIndicator")}
                />
              ) : null}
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
      {!empty && showSpiritBar && (
        <section
          aria-label={t("skills.spiritTitle")}
          className="surface-card px-3.5 py-2.5 space-y-2 text-xs"
        >
          <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
            <div className="flex items-baseline gap-2">
              <span className="font-semibold text-fg">{t("skills.spiritTitle")}</span>
              <span className="font-mono text-fg tabular-nums">
                {spiritKnown ? spiritSummary.reserved : "…"}
                <span className="text-muted">
                  {" / "}
                  {spiritSummary.total !== null ? spiritSummary.total : "—"}
                </span>
              </span>
            </div>
            {spiritKnown && spiritSummary.remaining !== null && (
              <span
                className={cn(
                  "tabular-nums font-mono",
                  spiritSummary.overBudget ? "text-negative font-semibold" : "text-muted",
                )}
              >
                {spiritSummary.overBudget
                  ? t("skills.spiritOverBudget", { amount: Math.abs(spiritSummary.remaining) })
                  : t("skills.spiritRemaining", { amount: spiritSummary.remaining })}
              </span>
            )}
          </div>
          <div
            role="progressbar"
            aria-valuenow={spiritSummary.reserved}
            aria-valuemin={0}
            aria-valuemax={spiritSummary.total ?? Math.max(spiritSummary.reserved, 1)}
            aria-label={t("skills.spiritTitle")}
            className="h-1.5 w-full rounded-full bg-surface-raised overflow-hidden"
          >
            <div
              className={cn(
                "h-full rounded-full transition-[width] duration-150 ease-out",
                spiritSummary.overBudget ? "bg-negative" : "bg-primary",
              )}
              style={{ width: `${spiritSummary.usagePct}%` }}
            />
          </div>
          {spiritSummary.groups.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5">
              {spiritSummary.groups.map((item) => {
                const label = item.skillId ? localizeSkill(item.skillId) : item.fallbackName;
                const active = inspected?.id === item.groupId;
                return (
                  <button
                    key={item.groupId}
                    type="button"
                    onClick={() => inspect({ main: activeSkillGroupId, id: item.groupId })}
                    className={cn(
                      "inline-flex items-center gap-1 rounded-app-sm border px-2 py-0.5 text-[0.6875rem] tabular-nums cursor-pointer transition-colors",
                      active
                        ? "border-primary/50 bg-accent text-accent-fg font-semibold"
                        : "border-border bg-bg/60 text-fg-subtle hover:bg-surface-raised hover:text-fg",
                    )}
                  >
                    <span className="truncate max-w-[12rem]">{label}</span>
                    <span className="font-mono text-muted">· {item.spirit}</span>
                  </button>
                );
              })}
            </div>
          )}
        </section>
      )}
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
          <div className="space-y-3 min-w-0">
            {inspected && inspectedNoteKey ? (
              <div className="surface-card px-3.5 py-2.5 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-semibold text-fg truncate">
                    {inspectedName}
                  </span>
                  <AnnotationEditorPopover
                    targetKey={inspectedNoteKey}
                    targetLabel={inspectedName}
                    targetKindLabel={t("notes.kindSkill")}
                    size="sm"
                    showLabel
                  />
                </div>
                <ElementNoteBanner
                  note={inspectedNote}
                  onEdit={() => openSkillAnnotation(inspected)}
                  onDelete={() => {
                    setElementAnnotation(inspectedNoteKey, "");
                    notify(t("notes.deletedToast", { name: inspectedName }), "info");
                  }}
                />
              </div>
            ) : null}
            <SkillEditor
              group={inspected}
              source={source(inspected)}
              sourceRoute={sourceRoute(inspected)}
            />
          </div>
        )}
      </div>

      <AnnotationEditorDialog
        target={quickNoteTarget}
        onClose={() => setQuickNoteTarget(null)}
      />
    </div>
  );
}

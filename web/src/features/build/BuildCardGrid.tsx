import { useMemo, useState, type ReactNode } from "react";
import { Button as Action } from "@ui-sdk/react/button";
import {
  AlertTriangleIcon,
  ArrowLeftRightIcon,
  CheckCircle2Icon,
  CopyIcon,
  PencilIcon,
  RefreshCwIcon,
  StickyNoteIcon,
  Trash2Icon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { PanelSearch } from "../../components/ui/Panel";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import {
  useCardSummaries,
  type CardSummaryState,
} from "../../engine/cardSummaryCache";
import { characterFor } from "../../engine/catalog";
import { coverageTone, formatCoverageLabel } from "../../engine/coverage";
import { formatMetricValue } from "../../engine/format";
import type { ItemRarity } from "../../engine/pobXmlMeta";
import { assignBasesToPaperSlots, heroDamageMetric, type PaperSlotId } from "../../engine/presets";
import { isReward } from "../../engine/questRewards";
import type { BuildStageEntry, SavedBuildEntry } from "../../engine/workspaceStore";
import { useI18n } from "../../i18n";
import { countAnnotations } from "../notes/annotations";
import {
  resolveAscBackgroundFrame,
  resolveItemSprite,
  resolveSkillSprite,
  useArtManifest,
} from "../../lib/artAtlas";

type SortMode = "updated" | "name" | "level" | "dps";

const PREVIEW_SLOTS: readonly PaperSlotId[] = [
  "weapon1",
  "weapon2",
  "bodyarmour",
  "helmet",
  "amulet",
  "ring1",
  "belt",
];

const THUMB_RARITY_BORDER: Record<ItemRarity, string> = {
  UNIQUE: "border-[var(--rarity-unique)]/55",
  RARE: "border-[var(--rarity-rare)]/45",
  MAGIC: "border-[var(--rarity-magic)]/45",
  NORMAL: "border-[var(--rarity-normal)]/35",
};

function gearThumbnails(
  stage: BuildStageEntry,
  catalog: ReturnType<typeof useBuild>["catalog"],
  manifest: ReturnType<typeof useArtManifest>,
  localizeBase: (id: string) => string,
  translateName: (name: string) => string,
) {
  if (!manifest) return [];
  const bindings = assignBasesToPaperSlots(stage.build.equipped_bases, catalog?.baseById, {
    slotItemIds: stage.slotItemIds,
    slotItemTexts: stage.slotItemTexts,
  });
  const vault = new Map((stage.vaultItems ?? []).map((item) => [item.id, item]));
  const thumbs: Array<{
    key: string;
    frame: NonNullable<ReturnType<typeof resolveItemSprite>>;
    label: string;
    rarity?: ItemRarity;
  }> = [];
  for (const slot of PREVIEW_SLOTS) {
    if (thumbs.length >= 5) break;
    const bound = bindings.get(slot);
    const vaultId = stage.slotItemIds?.[slot];
    const item = vaultId ? vault.get(vaultId) : undefined;
    const baseId = bound?.baseId;
    if (!baseId && !item) continue;
    const frame = resolveItemSprite(manifest, baseId, item?.title, item?.baseName);
    if (!frame) continue;
    const label = item?.title ? translateName(item.title) : baseId ? localizeBase(baseId) : slot;
    thumbs.push({ key: slot, frame, label, rarity: item?.rarity ?? "NORMAL" });
  }
  return thumbs;
}

function MetricStrip({
  state,
  engineMode,
  developerMode,
  onCalculate,
}: {
  state: CardSummaryState;
  engineMode: "wasm" | "http";
  developerMode: boolean;
  onCalculate: () => void;
}) {
  const { t } = useI18n();
  if (state.status === "empty") {
    return (
      <div className="border-t border-border/70 pt-2.5 text-xs text-muted">
        {t("library.summaryEmpty")}
      </div>
    );
  }
  if (state.status === "loading") {
    return (
      <div className="border-t border-border/70 pt-2.5 grid grid-cols-4 gap-2" aria-busy="true">
        {[0, 1, 2, 3].map((idx) => (
          <div key={idx} className="space-y-1">
            <span className="block h-2.5 w-10 rounded bg-surface-raised motion-safe:animate-pulse" />
            <span className="block h-4 w-14 rounded bg-surface-raised motion-safe:animate-pulse" />
          </div>
        ))}
      </div>
    );
  }
  if (state.status === "error") {
    return (
      <div className="border-t border-border/70 pt-2.5 flex items-center justify-between gap-2 text-xs">
        <span className="text-negative truncate" title={state.error}>
          {t("results.errorTitle")}
        </span>
        <Button size="sm" variant="ghost" onClick={onCalculate}>
          <RefreshCwIcon className="size-3" aria-hidden="true" />
          {t("results.retry")}
        </Button>
      </div>
    );
  }
  if (state.status === "idle") {
    return (
      <div className="border-t border-border/70 pt-2.5 flex items-center justify-between gap-2 text-xs text-muted">
        <span>{engineMode === "http" ? t("library.summaryHttpHint") : t("library.summaryPending")}</span>
        <Button size="sm" variant="outline" onClick={onCalculate}>
          <RefreshCwIcon className="size-3" aria-hidden="true" />
          {t("library.calcSummary")}
        </Button>
      </div>
    );
  }

  const { metrics, complete, issues, excluded } = state.data;
  const tone = coverageTone(complete, issues, excluded);
  const hero = heroDamageMetric(state.data);
  const resValues = [
    ["F", metrics.fire_res, "text-[#f97316]"],
    ["C", metrics.cold_res, "text-[#38bdf8]"],
    ["L", metrics.lightning_res, "text-[#eab308]"],
    ["Ch", metrics.chaos_res, "text-[#c084fc]"],
  ] as const;

  return (
    <div className="border-t border-border/70 pt-2.5 space-y-2">
      <div className="grid grid-cols-3 gap-2 tabular-nums">
        <div className="min-w-0">
          <div className="text-[0.6875rem] text-muted truncate">{t(`metric.${hero}`)}</div>
          <div className="text-sm font-semibold text-primary truncate">
            {formatMetricValue(hero, metrics[hero])}
          </div>
        </div>
        <div className="min-w-0">
          <div className="text-[0.6875rem] text-muted truncate">{t("metric.ehp")}</div>
          <div className="text-sm font-semibold text-fg truncate">
            {formatMetricValue("ehp", metrics.ehp)}
          </div>
        </div>
        <div className="min-w-0">
          <div className="text-[0.6875rem] text-muted truncate">
            {t("metric.max_life")} / {t("metric.max_es")}
          </div>
          <div className="text-sm font-semibold truncate">
            <span className="text-[var(--color-life)]">
              {formatMetricValue("max_life", metrics.max_life)}
            </span>
            <span className="text-muted"> / </span>
            <span className="text-[var(--color-es)]">
              {formatMetricValue("max_es", metrics.max_es)}
            </span>
          </div>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 text-[0.6875rem] tabular-nums">
        <div className="flex items-center gap-2 font-mono">
          {resValues.map(([code, val, color]) => (
            <span key={code} className={val !== undefined ? color : "text-muted"}>
              {val !== undefined ? Math.round(val) : "—"}
            </span>
          ))}
        </div>
        {developerMode && (
          <span
            className={cn(
              "inline-flex items-center gap-1 font-medium",
              tone === "positive"
                ? "text-positive"
                : tone === "neutral"
                  ? "text-fg-subtle"
                  : "text-warning",
            )}
          >
            {tone === "positive" ? (
              <CheckCircle2Icon className="size-3 shrink-0" aria-hidden="true" />
            ) : (
              <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
            )}
            {formatCoverageLabel(t, complete, issues, excluded)}
          </span>
        )}
      </div>
    </div>
  );
}

interface DecoratedBuildRow {
  entry: SavedBuildEntry;
  stage: BuildStageEntry;
  activeClass: ReturnType<typeof characterFor>["activeClass"];
  activeAsc: ReturnType<typeof characterFor>["activeAsc"];
  classLabel: string;
  skillId: string | undefined;
  skillName: string;
  state: CardSummaryState;
  heroDps: number;
  passiveCount: number;
  gearCount: number;
}

function BuildCard({
  row,
  isActive,
  isRenaming,
  activeStageId,
  nameEditor,
  manifest,
  onStartRename,
  onRequestDelete,
  onCalculate,
}: {
  row: DecoratedBuildRow;
  isActive: boolean;
  isRenaming: boolean;
  activeStageId: string;
  nameEditor: ReactNode;
  manifest: ReturnType<typeof useArtManifest>;
  onStartRename: (entry: SavedBuildEntry, trigger: HTMLElement) => void;
  onRequestDelete: (entry: SavedBuildEntry) => void;
  onCalculate: () => void;
}) {
  const { t } = useI18n();
  const {
    catalog,
    engineMode,
    developerMode,
    selectBuild,
    duplicateBuild,
    navigate,
    localizeBase,
    translateName,
  } = useBuild();

  const {
    entry,
    stage,
    activeClass,
    activeAsc,
    classLabel,
    skillId,
    skillName,
    state,
    passiveCount,
    gearCount,
  } = row;
  const skillEntry = skillId ? catalog?.skillById.get(skillId) : undefined;
  const skillFrame = resolveSkillSprite(manifest, skillId, skillEntry?.base_id);
  const ascFrame = resolveAscBackgroundFrame(
    manifest,
    activeClass?.name ?? stage.build.class_name,
    activeAsc?.id,
    true,
  );
  const thumbs = gearThumbnails(stage, catalog, manifest, localizeBase, translateName);
  const compareTarget = `${entry.id}:${stage.id}`;
  const canCompare = !(isActive && stage.id === activeStageId);
  const notePreview = entry.overviewNotes?.trim() || stage.notes?.trim() || "";
  const annotationCount = countAnnotations(stage.annotations);

  return (
    <article
      className={cn(
        "surface-card relative overflow-hidden p-4 flex flex-col gap-3 transition-colors",
        isActive ? "border-primary/60 bg-accent/25" : "hover:border-border-strong",
      )}
    >
      {ascFrame && (
        <div
          aria-hidden="true"
          className="pointer-events-none select-none absolute -top-3 -right-3 w-44 h-44 overflow-hidden opacity-[0.36] [mask-image:radial-gradient(ellipse_at_80%_30%,black_42%,transparent_84%)]"
        >
          <ArtSprite manifest={manifest} frame={ascFrame} size={176} />
        </div>
      )}

      <div className="relative flex items-start justify-between gap-2 min-w-0">
        <div className="min-w-0 flex-1">
          {isRenaming ? (
            nameEditor
          ) : (
            <Action
              aria-pressed={isActive}
              onClick={() => selectBuild(entry.id)}
              className="text-left w-full cursor-pointer group"
            >
              <div className="flex items-center gap-2 min-w-0">
                <h3 className="text-sm font-semibold text-fg group-hover:text-primary transition-colors truncate">
                  {translateName(entry.name)}
                </h3>
                {isActive && (
                  <Badge variant="primary" className="shrink-0">
                    {t("library.activeBadge")}
                  </Badge>
                )}
              </div>
              <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted tabular-nums">
                {classLabel && <span>{classLabel}</span>}
                <span>Lv.{stage.build.level}</span>
                <span>{t("library.stagesCount", { count: entry.stages.length })}</span>
              </div>
            </Action>
          )}
        </div>
      </div>

      <div className="relative flex items-center gap-2 min-w-0 text-xs">
        {skillFrame && (
          <ArtSprite
            manifest={manifest}
            frame={skillFrame}
            size={22}
            className="shrink-0 rounded-app-sm"
          />
        )}
        <span className="font-medium text-fg truncate">
          {skillName || t("overview.diagNoSkill")}
        </span>
        <span className="ml-auto shrink-0 text-[0.6875rem] text-muted tabular-nums">
          {t("library.gearShort", { count: gearCount })} ·{" "}
          {t("library.passivesShort", { count: passiveCount })}
        </span>
      </div>

      <div className="relative">
        <MetricStrip
          state={state}
          engineMode={engineMode}
          developerMode={developerMode}
          onCalculate={onCalculate}
        />
      </div>

      {thumbs.length > 0 && (
        <div className="relative flex items-center gap-1.5 pt-0.5">
          {thumbs.map(({ key, frame, label, rarity }) => (
            <span
              key={key}
              title={label}
              className={cn(
                "inline-flex items-center justify-center size-9 rounded-app-sm border bg-bg/75 overflow-hidden shrink-0",
                rarity ? THUMB_RARITY_BORDER[rarity] : "border-border/80",
              )}
            >
              <ArtSprite manifest={manifest} frame={frame} size={30} />
            </span>
          ))}
        </div>
      )}

      {(notePreview || annotationCount > 0) && (
        <Action
          onClick={() => {
            selectBuild(entry.id);
            navigate("notes");
          }}
          title={notePreview || t("notes.openNotesAction")}
          aria-label={`${t("notes.openNotesAction")}: ${translateName(entry.name)}`}
          className="relative flex items-center gap-2 rounded-app-sm border border-border/70 bg-bg/45 px-2.5 py-1.5 text-left text-[0.6875rem] text-muted hover:border-amber-500/40 hover:text-fg transition-colors cursor-pointer min-w-0"
        >
          <StickyNoteIcon className="size-3 shrink-0 text-amber-400" aria-hidden="true" />
          <span className="truncate flex-1 min-w-0">
            {notePreview || t("notes.openNotesAction")}
          </span>
          {annotationCount > 0 ? (
            <Badge
              variant="outline"
              className="shrink-0 border-amber-500/40 bg-amber-500/10 text-amber-300 tabular-nums"
            >
              {t("notes.annotationCountBadge", { count: annotationCount })}
            </Badge>
          ) : null}
        </Action>
      )}

      <div className="relative mt-auto pt-2.5 border-t border-border/70 flex flex-wrap items-center gap-1">
        {!isActive && (
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              selectBuild(entry.id);
              navigate("overview");
            }}
          >
            {t("library.openAction")}
          </Button>
        )}
        {canCompare && (
          <Button
            size="sm"
            variant="outline"
            onClick={() => navigate("compare", { target: compareTarget })}
          >
            <ArrowLeftRightIcon className="size-3.5" aria-hidden="true" />
            {t("library.compareAction")}
          </Button>
        )}
        <div className="ml-auto flex items-center gap-0.5">
          <Action
            onClick={(event) => onStartRename(entry, event.currentTarget)}
            title={t("library.rename")}
            aria-label={t("library.rename")}
            className="size-7 inline-flex items-center justify-center rounded-app-sm cursor-pointer text-muted hover:text-fg hover:bg-surface-raised"
          >
            <PencilIcon className="size-3.5" aria-hidden="true" />
          </Action>
          <Action
            onClick={() => duplicateBuild(entry.id)}
            title={t("library.duplicate")}
            aria-label={t("library.duplicate")}
            className="size-7 inline-flex items-center justify-center rounded-app-sm cursor-pointer text-muted hover:text-fg hover:bg-surface-raised"
          >
            <CopyIcon className="size-3.5" aria-hidden="true" />
          </Action>
          <Action
            onClick={() => onRequestDelete(entry)}
            title={t("library.delete")}
            aria-label={t("library.delete")}
            className="size-7 inline-flex items-center justify-center rounded-app-sm cursor-pointer text-muted hover:text-negative hover:bg-negative-bg"
          >
            <Trash2Icon className="size-3.5" aria-hidden="true" />
          </Action>
        </div>
      </div>
    </article>
  );
}

export function BuildCardGrid({
  renamingBuildId,
  nameEditor,
  onStartRename,
  onRequestDelete,
}: {
  renamingBuildId: string | null;
  nameEditor: ReactNode;
  onStartRename: (entry: SavedBuildEntry, trigger: HTMLElement) => void;
  onRequestDelete: (entry: SavedBuildEntry) => void;
}) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    builds,
    activeBuildId,
    activeStageId,
    catalog,
    healthState,
    engineMode,
    evalReport,
    evalLoading,
    evalError,
    evalSpec,
    localizeAscendancy,
    localizeSkill,
    translateName,
  } = useBuild();

  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SortMode>("updated");
  const packPatch = healthState.status === "online" ? (healthState.info.pack ?? "") : "";

  const { states, computeCard } = useCardSummaries({
    builds,
    activeBuildId,
    activeStageId,
    catalog,
    packPatch,
    engineMode,
    evalReport,
    evalLoading,
    evalError,
    evalSpec,
  });

  const rows = useMemo<DecoratedBuildRow[]>(() => {
    const q = query.trim().toLowerCase();
    const decorated = builds.map((entry) => {
      const stage = entry.stages.find((s) => s.id === entry.activeStageId) ?? entry.stages[0]!;
      const ascRaw = stage.ascendancyName || stage.importSummary?.ascendancy_name || "";
      const clsRaw = stage.build.class_name || "";
      const { activeClass, activeAsc } = characterFor(catalog?.raw.classes, clsRaw, ascRaw);
      const classLabel = activeAsc
        ? localizeAscendancy(activeAsc.id, activeAsc.name)
        : activeClass
          ? localizeAscendancy(activeClass.name, activeClass.name)
          : ascRaw || clsRaw;
      const skillId = stage.build.skill_level?.[0];
      const skillName = skillId ? localizeSkill(skillId) : "";
      const state = states.get(entry.id) ?? { status: "idle" as const };
      const heroDps =
        state.status === "ready"
          ? (state.data.metrics[heroDamageMetric(state.data)] ?? -1)
          : -1;
      const passiveCount =
        stage.build.allocated_passives?.filter((id) => !isReward(id)).length ?? 0;
      const gearCount = stage.build.equipped_bases?.length ?? 0;
      return {
        entry,
        stage,
        activeClass,
        activeAsc,
        classLabel,
        skillId,
        skillName,
        state,
        heroDps,
        passiveCount,
        gearCount,
      };
    });

    const filtered = !q
      ? decorated
      : decorated.filter(({ entry, stage, classLabel, skillName }) =>
          [
            entry.name,
            translateName(entry.name),
            classLabel,
            skillName,
            entry.overviewNotes ?? "",
            stage.notes ?? "",
          ].some((text) => text.toLowerCase().includes(q)),
        );

    return filtered.sort((a, b) => {
      if (sort === "name") {
        return translateName(a.entry.name).localeCompare(translateName(b.entry.name));
      }
      if (sort === "level") {
        return b.stage.build.level - a.stage.build.level || b.entry.updatedAt - a.entry.updatedAt;
      }
      if (sort === "dps") {
        return b.heroDps - a.heroDps || b.entry.updatedAt - a.entry.updatedAt;
      }
      return b.entry.updatedAt - a.entry.updatedAt;
    });
  }, [builds, catalog, query, sort, states, localizeAscendancy, localizeSkill, translateName]);

  return (
    <div className="space-y-3.5">
      <div className="flex flex-wrap items-center gap-2">
        <PanelSearch
          label={t("library.searchPlaceholder")}
          value={query}
          onValueChange={setQuery}
          className="flex-1 min-w-[13rem]"
        />
        <label className="inline-flex items-center gap-1.5 text-xs text-muted">
          <span>{t("library.sortLabel")}</span>
          <NativeSelect
            size="sm"
            aria-label={t("library.sortLabel")}
            value={sort}
            onValueChange={(v) => setSort(v as SortMode)}
          >
            <option value="updated">{t("library.sortUpdated")}</option>
            <option value="dps">{t("library.sortDps")}</option>
            <option value="level">{t("library.sortLevel")}</option>
            <option value="name">{t("library.sortName")}</option>
          </NativeSelect>
        </label>
      </div>

      {rows.length === 0 ? (
        <p className="text-xs text-muted py-6 text-center">{t("library.noMatches")}</p>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 2xl:grid-cols-3 gap-4">
          {rows.map((row) => (
            <BuildCard
              key={row.entry.id}
              row={row}
              isActive={row.entry.id === activeBuildId}
              isRenaming={renamingBuildId === row.entry.id}
              activeStageId={activeStageId}
              nameEditor={nameEditor}
              manifest={manifest}
              onStartRename={onStartRename}
              onRequestDelete={onRequestDelete}
              onCalculate={() => void computeCard(row.entry.id)}
            />
          ))}
        </div>
      )}
    </div>
  );
}

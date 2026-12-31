import { useMemo, useState } from "react";
import {
  BookmarkIcon,
  CheckIcon,
  ChevronDownIcon,
  FileTextIcon,
  GitBranchIcon,
  SearchIcon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { characterFor, localizeStageName } from "../../engine/catalog";
import { isReward } from "../../engine/questRewards";
import type { BuildStageEntry, SavedBuildEntry } from "../../engine/workspaceStore";
import { useI18n } from "../../i18n";
import { resolveAscBackgroundFrame, resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";

export interface ComparePickerSelection {
  id: string;
  label: string;
}

interface CompareTargetPickerProps {
  selected: ComparePickerSelection;
  onSelect: (id: string) => void;
}

interface IndexedStage {
  stage: BuildStageEntry;
  stageIndex: number;
  stageName: string;
  snippet: string | null;
  classLabel: string;
  activeClassName?: string;
  activeAscId?: string;
  skillId?: string;
  skillLabel: string | null;
  level: number;
  passiveCount: number;
  gearCount: number;
  searchText: string;
}

function noteSnippet(notes?: string): string | null {
  const line = notes
    ?.split(/\r?\n/)
    .map((l) => l.replace(/^#+\s*/, "").trim())
    .find(Boolean);
  if (!line) return null;
  return line.length > 72 ? `${line.slice(0, 72)}…` : line;
}

function indexStages(
  build: SavedBuildEntry,
  catalog: ReturnType<typeof useBuild>["catalog"],
  localizeAscendancy: (id: string, fallback: string) => string,
  localizeSkill: (id: string) => string,
  translateName: (text: string) => string,
  formatStageIndex: (index: string) => string,
): IndexedStage[] {
  const buildSearch = `${build.name} ${translateName(build.name)}`;
  return build.stages.map((stage, idx) => {
    const stageName = localizeStageName(stage.name, formatStageIndex);
    const ascKey = stage.ascendancyName ?? stage.importSummary?.ascendancy_name;
    const { activeClass, activeAsc } = characterFor(
      catalog?.raw.classes,
      stage.build.class_name,
      ascKey,
    );
    const classLabel = activeAsc
      ? localizeAscendancy(activeAsc.id, activeAsc.name)
      : activeClass?.name || stage.build.class_name || "—";
    const skillId = stage.build.skill_level?.[0];
    const skillLabel = skillId ? localizeSkill(skillId) : null;
    const passiveCount = (stage.build.allocated_passives ?? []).filter((id) => !isReward(id)).length;
    const gearCount = stage.build.equipped_bases?.length ?? 0;
    return {
      stage,
      stageIndex: idx + 1,
      stageName,
      snippet: noteSnippet(stage.notes),
      classLabel,
      activeClassName: activeClass?.name ?? stage.build.class_name,
      activeAscId: activeAsc?.id,
      skillId,
      skillLabel,
      level: stage.build.level ?? 1,
      passiveCount,
      gearCount,
      searchText: `${buildSearch} ${stageName} ${classLabel} ${skillLabel ?? ""} ${stage.notes ?? ""}`.toLowerCase(),
    };
  });
}

export function CompareTargetPicker({ selected, onSelect }: CompareTargetPickerProps) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const {
    builds,
    baseline,
    catalog,
    activeBuildId,
    activeStageId,
    localizeAscendancy,
    localizeSkill,
    translateName,
  } = useBuild();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");

  const indexedBuilds = useMemo(
    () =>
      builds.map((entry) => ({
        build: entry,
        stages: indexStages(
          entry,
          catalog,
          localizeAscendancy,
          localizeSkill,
          translateName,
          (index) => t("library.stageIndex", { index }),
        ),
      })),
    [builds, catalog, localizeAscendancy, localizeSkill, translateName, t],
  );

  const needle = query.trim().toLowerCase();
  const showBaseline = Boolean(
    baseline && (!needle || baseline.label.toLowerCase().includes(needle)),
  );

  const activeIndexed = useMemo(
    () => indexedBuilds.find((b) => b.build.id === activeBuildId),
    [indexedBuilds, activeBuildId],
  );

  const sameBuildStages = useMemo(() => {
    if (!activeIndexed || activeIndexed.stages.length < 2) return [];
    const matching = needle
      ? activeIndexed.stages.filter((item) => item.searchText.includes(needle))
      : activeIndexed.stages;
    // Only render the section if at least one selectable (non-current) stage matches.
    return matching.some((item) => item.stage.id !== activeStageId) ? matching : [];
  }, [activeIndexed, activeStageId, needle]);

  const filteredOtherBuilds = useMemo(
    () =>
      indexedBuilds
        .filter((b) => b.build.id !== activeBuildId)
        .map((entry) => ({
          build: entry.build,
          stages: needle
            ? entry.stages.filter((item) => item.searchText.includes(needle))
            : entry.stages,
        }))
        .filter((entry) => entry.stages.length > 0),
    [indexedBuilds, activeBuildId, needle],
  );

  const handleOpenChange = (nextOpen: boolean) => {
    setOpen(nextOpen);
    if (!nextOpen) setQuery("");
  };

  const pick = (id: string) => {
    onSelect(id);
    handleOpenChange(false);
  };

  const totalMatches =
    (showBaseline ? 1 : 0) +
    sameBuildStages.filter((s) => s.stage.id !== activeStageId).length +
    filteredOtherBuilds.reduce((acc, item) => acc + item.stages.length, 0);

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <Button
        size="sm"
        variant="outline"
        aria-label={t("compare.targetLabel")}
        onClick={() => handleOpenChange(true)}
        className="max-w-[16rem] justify-between gap-2 bg-surface font-medium"
      >
        <span className="truncate">{selected.label}</span>
        <ChevronDownIcon className="size-3.5 shrink-0 text-muted" aria-hidden="true" />
      </Button>
      <DialogBackdrop />
      <DialogContent className="w-[min(42rem,calc(100vw-1.5rem))] max-h-[82dvh] flex flex-col gap-3 p-4">
        <div className="flex items-center justify-between gap-2">
          <DialogTitle className="text-sm font-semibold text-fg">
            {t("compare.pickerTitle")}
          </DialogTitle>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="relative">
          <SearchIcon
            className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            aria-hidden="true"
          />
          <Input
            value={query}
            onValueChange={setQuery}
            aria-label={t("compare.pickerSearchPlaceholder")}
            placeholder={t("compare.pickerSearchPlaceholder")}
            className="pl-8 h-8 text-xs"
          />
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto space-y-4 pr-1 text-xs">
          {showBaseline && baseline ? (
            <section className="space-y-1.5">
              <div className="text-[0.6875rem] font-medium text-muted">
                {t("compare.pickerBaselineSection")}
              </div>
              <button
                type="button"
                data-compare-option="__baseline__"
                onClick={() => pick("__baseline__")}
                className={`w-full rounded-app-sm border p-2.5 flex items-center justify-between gap-2 text-left cursor-pointer transition-colors ${
                  selected.id === "__baseline__"
                    ? "border-primary bg-accent/60"
                    : "border-border bg-surface-raised/45 hover:border-border-strong"
                }`}
              >
                <span className="inline-flex items-center gap-2 min-w-0">
                  <BookmarkIcon className="size-3.5 shrink-0 text-primary" aria-hidden="true" />
                  <span className="font-medium text-fg truncate">
                    {t("compare.targetBaseline", { label: baseline.label })}
                  </span>
                </span>
                {selected.id === "__baseline__" && (
                  <Badge variant="primary" className="shrink-0">
                    <CheckIcon className="size-3" aria-hidden="true" />
                    {t("compare.pickerSelectedBadge")}
                  </Badge>
                )}
              </button>
            </section>
          ) : null}

          {activeIndexed && sameBuildStages.length > 0 ? (
            <section className="space-y-2">
              <div className="flex items-center gap-1.5 text-[0.6875rem] font-medium text-muted">
                <GitBranchIcon className="size-3 text-primary" aria-hidden="true" />
                <span>
                  {t("compare.pickerSameBuildSection")} · {translateName(activeIndexed.build.name)}
                </span>
              </div>
              <div className="space-y-1.5">
                {sameBuildStages.map((item) => {
                  const id = `${activeIndexed.build.id}:${item.stage.id}`;
                  const isCurrent = item.stage.id === activeStageId;
                  const isSelected = selected.id === id;
                  return (
                    <button
                      key={item.stage.id}
                      type="button"
                      data-compare-option={isCurrent ? undefined : id}
                      disabled={isCurrent}
                      onClick={() => pick(id)}
                      className={`w-full rounded-app-sm border p-2.5 text-left transition-colors ${
                        isCurrent
                          ? "border-border/70 bg-bg/40 opacity-75 cursor-default"
                          : isSelected
                            ? "border-primary bg-accent/60 cursor-pointer"
                            : "border-border bg-surface-raised/45 hover:border-border-strong cursor-pointer"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0">
                          <span className="inline-flex size-5 shrink-0 items-center justify-center rounded-full border border-border bg-bg text-[0.625rem] font-mono text-muted">
                            {item.stageIndex}
                          </span>
                          <span className="font-semibold text-fg truncate">{item.stageName}</span>
                          <span className="text-[0.6875rem] text-muted shrink-0">
                            Lv.{item.level} · {item.passiveCount}P / {item.gearCount}G
                          </span>
                        </div>
                        <div className="flex items-center gap-1 shrink-0">
                          {isCurrent ? (
                            <Badge variant="outline">{t("compare.pickerCurrentBadge")}</Badge>
                          ) : isSelected ? (
                            <Badge variant="primary">{t("compare.pickerSelectedBadge")}</Badge>
                          ) : null}
                        </div>
                      </div>
                      {item.snippet ? (
                        <div className="mt-1.5 flex items-center gap-1.5 text-[0.6875rem] text-muted pl-7 truncate">
                          <FileTextIcon className="size-3 shrink-0 opacity-70" aria-hidden="true" />
                          <span className="truncate">{item.snippet}</span>
                        </div>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            </section>
          ) : null}

          {filteredOtherBuilds.length > 0 ? (
            <section className="space-y-2">
              <div className="text-[0.6875rem] font-medium text-muted">
                {t("compare.pickerOtherBuildsSection")}
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                {filteredOtherBuilds.map(({ build: entry, stages }) => {
                  const head = stages[0]!;
                  const ascFrame = resolveAscBackgroundFrame(
                    manifest,
                    head.activeClassName,
                    head.activeAscId,
                    true,
                  );
                  const skillFrame = head.skillId ? resolveSkillSprite(manifest, head.skillId) : null;
                  const singleStage = stages.length === 1;
                  const singleId = `${entry.id}:${head.stage.id}`;
                  const singleSelected = selected.id === singleId;
                  return (
                    <div
                      key={entry.id}
                      className={`relative overflow-hidden rounded-app-sm border p-3 space-y-2 transition-colors ${
                        singleSelected
                          ? "border-primary bg-accent/50"
                          : "border-border bg-surface-raised/45 hover:border-border-strong"
                      }`}
                    >
                      {ascFrame ? (
                        <div
                          aria-hidden="true"
                          className="pointer-events-none absolute -right-4 -top-4 size-24 opacity-25 [mask-image:radial-gradient(ellipse_at_center,black_35%,transparent_75%)]"
                        >
                          <ArtSprite manifest={manifest} frame={ascFrame} size={96} />
                        </div>
                      ) : null}

                      <div className="relative flex items-start gap-2 min-w-0">
                        {skillFrame ? (
                          <span className="size-8 shrink-0 rounded-app-sm border border-border bg-bg/80 flex items-center justify-center">
                            <ArtSprite manifest={manifest} frame={skillFrame} size={24} />
                          </span>
                        ) : null}
                        <div className="min-w-0 flex-1">
                          <div className="font-semibold text-fg truncate">
                            {translateName(entry.name)}
                          </div>
                          <div className="text-[0.6875rem] text-muted truncate">
                            {head.classLabel} · Lv.{head.level}
                            {head.skillLabel ? ` · ${head.skillLabel}` : ""}
                          </div>
                        </div>
                      </div>

                      {singleStage ? (
                        <div className="relative flex items-center justify-between gap-2 pt-1">
                          <span className="text-[0.6875rem] text-muted truncate">
                            {head.stageName} · {head.passiveCount}P / {head.gearCount}G
                          </span>
                          <Button
                            size="sm"
                            data-compare-option={singleId}
                            variant={singleSelected ? "primary" : "outline"}
                            onClick={() => pick(singleId)}
                          >
                            {t(singleSelected ? "compare.pickerSelectedBadge" : "compare.title")}
                          </Button>
                        </div>
                      ) : (
                        <div className="relative space-y-1 pt-1 border-t border-border/60">
                          <div className="text-[0.625rem] text-muted">
                            {t("compare.pickerStageCount", { count: stages.length })}
                          </div>
                          <div className="flex flex-wrap gap-1">
                            {stages.map((item) => {
                              const id = `${entry.id}:${item.stage.id}`;
                              const isSel = selected.id === id;
                              return (
                                <button
                                  key={item.stage.id}
                                  type="button"
                                  data-compare-option={id}
                                  onClick={() => pick(id)}
                                  className={`px-2 py-1 rounded-app-sm border text-[0.6875rem] cursor-pointer transition-colors ${
                                    isSel
                                      ? "border-primary bg-primary text-primary-fg font-medium"
                                      : "border-border bg-bg/70 text-fg-subtle hover:border-primary/60 hover:text-fg"
                                  }`}
                                >
                                  {item.stageName}
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </section>
          ) : null}

          {totalMatches === 0 ? (
            <p className="py-6 text-center text-muted">
              {t("compare.pickerEmpty", { query: query.trim() })}
            </p>
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  );
}

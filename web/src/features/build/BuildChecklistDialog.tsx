import { useEffect, useMemo, useRef, useState } from "react";
import {
  CheckIcon,
  ClipboardListIcon,
  CopyIcon,
  DownloadIcon,
  ExternalLinkIcon,
  FileUpIcon,
  LayersIcon,
  ShieldIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { boundedNumberProps, Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { MAX_BUILD_BYTES } from "../../engine/buildExchange";
import { localizeStageName } from "../../engine/catalog";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import type { BuildStageEntry } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";
import { useTransientFlag } from "../../lib/useTransientFlag";
import {
  generateUpgradeChecklistMarkdown,
  parsePlannerJsonForPreview,
  previewCurrentStageAtLevel,
  previewPlannerAtLevel,
  type MissingLiveValueKind,
} from "./plannerPreview";

const MISSING_VALUE_KEYS: Record<MissingLiveValueKind, TranslationKey> = {
  rolled_mods: "planner.missingRolledMods",
  jewels: "planner.missingJewels",
  encounter: "planner.missingEncounter",
  gem_levels: "planner.missingGemLevels",
  ascendancy: "planner.missingAscendancy",
};

function downloadMarkdown(content: string, filename: string) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([content], { type: "text/markdown;charset=utf-8" }));
  link.download = filename;
  link.click();
  URL.revokeObjectURL(link.href);
}

export function BuildChecklistDialog({
  open,
  initialTab,
  filename,
  onOpenChange,
}: {
  open: boolean;
  initialTab: "preview" | "checklist";
  filename: string;
  onOpenChange: (next: boolean) => void;
}) {
  const { t, locale } = useI18n();
  const {
    builds,
    activeBuildId,
    activeBuildName,
    stages,
    activeStageId,
    activeMarket,
    catalog,
    localizeBase,
    localizePassive,
    localizeSkill,
    localizeAscendancy,
    translateName,
    notify,
  } = useBuild();

  const [tab, setTab] = useState<"preview" | "checklist">(initialTab);
  const currentStage = stages.find((s) => s.id === activeStageId) ?? stages[0]!;

  // .build level preview state
  const [previewSource, setPreviewSource] = useState<"current" | "external">("current");
  const [externalJson, setExternalJson] = useState("");
  const [previewLevel, setPreviewLevel] = useState(currentStage.build.level);
  const filePicker = useRef<HTMLInputElement>(null);

  // Upgrade checklist state (privacy-safe default: private info OFF)
  const [targetKey, setTargetKey] = useState<string>("standalone");
  const [includePrivate, setIncludePrivate] = useState(false);
  const [copied, triggerCopied, clearCopied] = useTransientFlag(1800);

  useEffect(() => {
    if (open) {
      setTab(initialTab);
      setPreviewLevel(currentStage.build.level);
      clearCopied();
    }
  }, [open, initialTab, currentStage.build.level, clearCopied]);

  const targetOptions = useMemo(() => {
    const list: Array<{ key: string; label: string; stage: BuildStageEntry; name: string }> = [];
    for (const b of builds) {
      for (const s of b.stages) {
        if (b.id === activeBuildId && s.id === activeStageId) continue;
        const stageName = localizeStageName(s.name, (i) => t("library.stageIndex", { index: i }));
        const fullName = `${translateName(b.name)} / ${stageName}`;
        list.push({ key: `${b.id}:${s.id}`, label: fullName, stage: s, name: fullName });
      }
    }
    return list;
  }, [builds, activeBuildId, activeStageId, translateName, t]);

  const parsedExternal = useMemo(() => {
    if (previewSource !== "external" || !externalJson.trim()) return { planner: null, error: "" };
    try {
      return { planner: parsePlannerJsonForPreview(externalJson), error: "" };
    } catch (err) {
      return { planner: null, error: err instanceof Error ? err.message : String(err) };
    }
  }, [previewSource, externalJson]);

  const previewReport = useMemo(() => {
    if (previewSource === "external") {
      if (!parsedExternal.planner) return null;
      return previewPlannerAtLevel(parsedExternal.planner, previewLevel, {
        catalog,
        localizePassive,
      });
    }
    return previewCurrentStageAtLevel(currentStage, translateName(activeBuildName), previewLevel, {
      catalog,
      localizePassive,
      localizeSkill,
      localizeBase,
    });
  }, [
    previewSource,
    parsedExternal.planner,
    previewLevel,
    currentStage,
    activeBuildName,
    catalog,
    localizePassive,
    localizeSkill,
    localizeBase,
    translateName,
  ]);

  const selectedTarget = targetOptions.find((opt) => opt.key === targetKey);
  const checklistResult = useMemo(
    () =>
      generateUpgradeChecklistMarkdown({
        locale,
        currentName: translateName(activeBuildName),
        currentStage,
        targetName: selectedTarget?.name,
        targetStage: selectedTarget?.stage ?? null,
        activeMarket,
        includePrivateInfo: includePrivate,
        catalog,
        slotLabel: (slot: PaperSlotId) => {
          const meta = PAPER_SLOT_MAP.get(slot);
          return meta ? t(meta.labelKey) : slot;
        },
        localizeBase,
        localizePassive,
        localizeSkill,
        localizeAscendancy,
        formatSocketNear: (name) => t("tradePage.jewelSocketNear", { name }),
      }),
    [
      locale,
      activeBuildName,
      currentStage,
      selectedTarget,
      activeMarket,
      includePrivate,
      catalog,
      localizeBase,
      localizePassive,
      localizeSkill,
      localizeAscendancy,
      translateName,
      t,
    ],
  );

  async function handleFileLoad(file: File) {
    if (file.size > MAX_BUILD_BYTES) {
      notify(t("library.fileTooLarge"), "negative");
      return;
    }
    const text = await file.text();
    setExternalJson(text);
    setPreviewSource("external");
  }

  async function handleCopyMarkdown() {
    try {
      await navigator.clipboard.writeText(checklistResult.markdown);
      triggerCopied();
      notify(t("checklist.copiedToast"), "positive");
    } catch {
      notify(t("cli.manual"), "info");
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="flex max-h-[88vh] max-w-3xl flex-col space-y-4">
        <div className="flex items-start justify-between gap-3 shrink-0">
          <div className="min-w-0">
            <DialogTitle className="flex items-center gap-2">
              <ClipboardListIcon className="size-4 shrink-0 text-primary" aria-hidden="true" />
              <span>{t("planner.dialogTitle")}</span>
            </DialogTitle>
            <DialogDescription>{t("planner.dialogDesc")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        {/* Mode Tabs */}
        <div className="flex flex-wrap gap-1.5 border-b border-border pb-2 shrink-0" role="tablist">
          {(["preview", "checklist"] as const).map((id) => (
            <Button
              key={id}
              role="tab"
              size="sm"
              aria-selected={tab === id}
              variant={tab === id ? "primary" : "ghost"}
              onClick={() => setTab(id)}
            >
              {id === "preview" ? (
                <LayersIcon className="size-3.5" aria-hidden="true" />
              ) : (
                <ClipboardListIcon className="size-3.5" aria-hidden="true" />
              )}
              {t(id === "preview" ? "planner.tabPreview" : "planner.tabChecklist")}
            </Button>
          ))}
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto space-y-4 pr-0.5 text-xs">
          {tab === "preview" ? (
            <>
              {/* Source & Level controls */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap gap-1" role="group">
                  <Button
                    size="sm"
                    variant={previewSource === "current" ? "secondary" : "ghost"}
                    onClick={() => setPreviewSource("current")}
                  >
                    {t("planner.sourceCurrent")}
                  </Button>
                  <Button
                    size="sm"
                    variant={previewSource === "external" ? "secondary" : "ghost"}
                    onClick={() => setPreviewSource("external")}
                  >
                    {t("planner.sourceExternal")}
                  </Button>
                </div>

                {previewSource === "external" && (
                  <>
                    <input
                      ref={filePicker}
                      type="file"
                      accept=".build,.json,application/json"
                      hidden
                      onChange={({ currentTarget: input }) => {
                        if (input.files?.[0]) void handleFileLoad(input.files[0]);
                        input.value = "";
                      }}
                    />
                    <Button size="sm" variant="outline" onClick={() => filePicker.current?.click()}>
                      <FileUpIcon className="size-3.5" aria-hidden="true" />
                      {t("planner.uploadFile")}
                    </Button>
                  </>
                )}
              </div>

              {previewSource === "external" && (
                <div className="space-y-1.5">
                  <Textarea
                    rows={4}
                    spellCheck={false}
                    value={externalJson}
                    onValueChange={setExternalJson}
                    placeholder={t("planner.pastePlaceholder")}
                  />
                  {parsedExternal.error && (
                    <p role="alert" className="text-negative wrap-anywhere">
                      {t("planner.parseError", { error: parsedExternal.error })}
                    </p>
                  )}
                </div>
              )}

              {/* Level Slider */}
              <div className="rounded-app-sm border border-border bg-surface-raised/40 p-3 space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-fg">{t("planner.previewLevel")}</span>
                  <div className="w-24">
                    <Input {...boundedNumberProps([1, 100], previewLevel, setPreviewLevel)} />
                  </div>
                </div>
                <input
                  type="range"
                  min={1}
                  max={100}
                  value={previewLevel}
                  aria-label={t("planner.previewLevel")}
                  onChange={(e) => setPreviewLevel(Number(e.currentTarget.value))}
                  className="w-full accent-[var(--color-primary)] cursor-pointer"
                />
              </div>

              {previewReport && (
                <div className="space-y-3">
                  {/* Budget & Passive Summary */}
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 tabular-nums">
                    <div className="rounded-app-sm border border-border bg-surface p-3 space-y-1">
                      <div className="text-[0.6875rem] text-muted">{t("planner.pointBudget")}</div>
                      <div className="font-semibold text-fg">
                        {t("planner.pointBudgetValue", { base: previewReport.levelingPointBudget })}
                      </div>
                    </div>
                    <div className="rounded-app-sm border border-border bg-surface p-3 space-y-1">
                      <div className="text-[0.6875rem] text-muted">
                        {t("planner.passivesAtLevel", { level: previewReport.level })}
                      </div>
                      <div className="flex flex-wrap items-center gap-2">
                        <strong className="text-sm font-mono text-fg">
                          {t("planner.passivesCount", {
                            active: previewReport.activePassiveCount,
                            total: previewReport.totalPassiveCount,
                          })}
                        </strong>
                        <Badge
                          variant={previewReport.excessOverLevelingBudget > 0 ? "warning" : "positive"}
                        >
                          {previewReport.excessOverLevelingBudget > 0
                            ? t("planner.passivesOverBudget", {
                                excess: previewReport.excessOverLevelingBudget,
                              })
                            : t("planner.passivesWithinBudget")}
                        </Badge>
                      </div>
                    </div>
                  </div>

                  {/* Skills at Level */}
                  <div className="rounded-app-sm border border-border bg-surface p-3 space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-semibold text-fg">
                        {t("planner.skillsAtLevel", { level: previewReport.level })}
                      </span>
                      {previewReport.gatedSkillCount > 0 && (
                        <Badge variant="outline">
                          {t("planner.skillsGated", { gated: previewReport.gatedSkillCount })}
                        </Badge>
                      )}
                    </div>
                    <ul className="m-0 list-none space-y-1.5 p-0">
                      {previewReport.skills.map((skill, idx) => (
                        <li
                          key={`${skill.id}:${skill.weaponSet}:${idx}`}
                          className="flex flex-wrap items-baseline justify-between gap-2 rounded-app-sm bg-surface-raised/40 px-2.5 py-1.5"
                        >
                          <span className={skill.activeAtLevel ? "font-medium text-fg" : "text-muted line-through"}>
                            {skill.label}
                            {skill.supports.length > 0 && (
                              <span className="font-normal text-muted"> — {skill.supports.join(", ")}</span>
                            )}
                          </span>
                          {skill.levelLabel && (
                            <Badge variant={skill.activeAtLevel ? "positive" : "outline"}>
                              {skill.levelLabel}
                            </Badge>
                          )}
                        </li>
                      ))}
                    </ul>
                  </div>

                  {/* Gear Suggestions Only */}
                  <div className="rounded-app-sm border border-border bg-surface p-3 space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-semibold text-fg">
                        {t("planner.gearSuggestionsTitle", { count: previewReport.gearSuggestions.length })}
                      </span>
                      {previewReport.sourceKind === "planner" && (
                        <Badge variant="warning">{t("planner.gearSuggestionBadge")}</Badge>
                      )}
                    </div>
                    {previewReport.gearSuggestions.length === 0 ? (
                      <p className="text-muted">{t("planner.gearNoSuggestions")}</p>
                    ) : (
                      <ul className="m-0 list-none space-y-1 p-0">
                        {previewReport.gearSuggestions.map((item, idx) => (
                          <li
                            key={`${item.slotId}:${idx}`}
                            className="flex flex-wrap items-center justify-between gap-2 py-1"
                          >
                            <span className="min-w-0 truncate">
                              <strong className="text-fg-subtle">{item.slotId}</strong>
                              <span className="text-muted"> · {item.summary}</span>
                            </span>
                            <div className="flex items-center gap-1 shrink-0">
                              {item.suggestionOnly && (
                                <Badge variant="outline">{t("planner.gearSuggestionBadge")}</Badge>
                              )}
                              {!item.activeAtLevel && item.requiredLevel !== undefined && (
                                <Badge variant="warning">
                                  {t("planner.gearLiveGated", {
                                    req: item.requiredLevel,
                                    level: previewReport.level,
                                  })}
                                </Badge>
                              )}
                              {item.levelLabel && (
                                <Badge variant={item.activeAtLevel ? "positive" : "outline"}>
                                  {item.levelLabel}
                                </Badge>
                              )}
                            </div>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>

                  {/* Missing Live Simulation Values */}
                  {previewReport.missingLiveValues.length > 0 && (
                    <div className="rounded-app-sm border border-warning/35 bg-warning-bg/20 p-3 space-y-1.5">
                      <div className="font-semibold text-fg">{t("planner.missingLiveTitle")}</div>
                      <ul className="m-0 list-disc pl-4 space-y-1 text-fg-subtle">
                        {previewReport.missingLiveValues.map((kind) => (
                          <li key={kind}>{t(MISSING_VALUE_KEYS[kind])}</li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              )}
            </>
          ) : (
            <>
              {/* Upgrade Checklist Controls */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-fg-subtle">
                  <span>{t("checklist.compareTarget")}</span>
                  <NativeSelect value={targetKey} onValueChange={setTargetKey}>
                    <option value="standalone">{t("checklist.standaloneTarget")}</option>
                    {targetOptions.map((opt) => (
                      <option key={opt.key} value={opt.key}>
                        {opt.label}
                      </option>
                    ))}
                  </NativeSelect>
                </label>

                <label className="flex items-start gap-2 rounded-app-sm border border-border bg-surface-raised/50 px-3 py-2 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={includePrivate}
                    onChange={(e) => setIncludePrivate(e.currentTarget.checked)}
                    className="mt-0.5 accent-[var(--color-primary)] cursor-pointer"
                  />
                  <span className="space-y-0.5">
                    <span className="block font-medium text-fg">{t("checklist.includePrivate")}</span>
                    <span className="block text-[0.6875rem] text-muted">
                      {t("checklist.privacyProtected")}
                    </span>
                  </span>
                </label>
              </div>

              {!includePrivate && checklistResult.strippedPrivateLinks > 0 && (
                <div className="flex items-center gap-2 rounded-app-sm border border-positive/30 bg-positive-bg/20 px-3 py-1.5 text-fg-subtle">
                  <ShieldIcon className="size-3.5 text-positive shrink-0" aria-hidden="true" />
                  <span>
                    {t("checklist.privacyStrippedCount", {
                      count: checklistResult.strippedPrivateLinks,
                    })}
                  </span>
                </div>
              )}

              {/* Live Markdown Preview */}
              <div className="space-y-1.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-semibold text-fg">{t("checklist.previewLabel")}</span>
                  <a
                    href={checklistResult.tradeUrl}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="inline-flex items-center gap-1 text-primary hover:underline"
                  >
                    {t("checklist.openTrade")}
                    <ExternalLinkIcon className="size-3" aria-hidden="true" />
                  </a>
                </div>
                <Textarea
                  rows={14}
                  readOnly
                  spellCheck={false}
                  aria-label={t("checklist.previewLabel")}
                  value={checklistResult.markdown}
                  className="font-mono text-[0.6875rem] leading-relaxed"
                />
              </div>

              <div className="flex flex-wrap items-center justify-end gap-2">
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => downloadMarkdown(checklistResult.markdown, `${filename}-checklist.md`)}
                >
                  <DownloadIcon className="size-3.5" aria-hidden="true" />
                  {t("checklist.downloadMarkdown")}
                </Button>
                <Button size="sm" variant="primary" onClick={() => void handleCopyMarkdown()}>
                  {copied ? (
                    <CheckIcon className="size-3.5" aria-hidden="true" />
                  ) : (
                    <CopyIcon className="size-3.5" aria-hidden="true" />
                  )}
                  {t("checklist.copyMarkdown")}
                </Button>
              </div>
            </>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

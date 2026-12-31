import { useEffect, useMemo, useRef, useState } from "react";
import { Button as Action } from "@ui-sdk/react/button";
import {
  AlertTriangleIcon,
  ArrowUpRightIcon,
  CheckCircle2Icon,
  ChevronDownIcon,
  ChevronRightIcon,
  LoaderCircleIcon,
  RefreshCwIcon,
  ScaleIcon,
  ShieldCheckIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP } from "../../engine/presets";
import { isRawLineReason } from "../../engine/statDescriptions";
import { useI18n, type TranslationKey } from "../../i18n";
import { useSourceLabels } from "../calcs/sourceLabels";
import {
  buildWeGameReviewSummary,
  collectUnresolvedCnMods,
  isWeGameImportStage,
  recheckUnresolvedItemsLocally,
  type CnModDiagnosisCategory,
  type LocalRecheckSummary,
} from "./wegameDiagnostics";
import { WeGamePanelChecker } from "./WeGamePanelChecker";

const CATEGORY_BADGE: Record<
  CnModDiagnosisCategory,
  { key: TranslationKey; variant: "warning" | "negative" | "outline" }
> = {
  translation: { key: "wegame.catTranslation", variant: "warning" },
  parsing: { key: "wegame.catParsing", variant: "negative" },
  unsupported_mechanic: { key: "wegame.catUnsupported", variant: "outline" },
};

export function WeGameReviewCard() {
  const { t, locale } = useI18n();
  const {
    build,
    evalReport,
    catalog,
    skillGroups,
    activeSkillGroupId,
    selectSkillGroup,
    activeWeaponSet,
    switchWeaponSet,
    weaponSetSlotIds,
    jewelSocketItemIds,
    slotItemIds,
    slotItemTexts,
    vaultItems,
    importSummary,
    activeMarket,
    stageKey,
    decodeItemText,
    localizeBase,
    localizePassive,
    localizeSkill,
    translateMod,
    translateName,
    formatStat,
    developerMode,
    navigate,
  } = useBuild();

  const isWeGame = useMemo(
    () =>
      isWeGameImportStage({
        sourceRealm: activeMarket.sourceRealm,
        importSummary,
        build,
        vaultItems,
      }),
    [activeMarket.sourceRealm, importSummary, build, vaultItems],
  );

  const review = useMemo(() => {
    if (!isWeGame) return null;
    return buildWeGameReviewSummary({
      build,
      evalReport,
      catalog,
      skillGroups,
      activeSkillGroupId,
      activeWeaponSet,
      weaponSetSlotIds,
      jewelSocketItemIds,
      vaultItems,
      localizePassive,
      formatSocketNear: (name) => t("tradePage.jewelSocketNear", { name }),
    });
  }, [
    isWeGame,
    build,
    evalReport,
    catalog,
    skillGroups,
    activeSkillGroupId,
    activeWeaponSet,
    weaponSetSlotIds,
    jewelSocketItemIds,
    vaultItems,
    localizePassive,
    t,
  ]);

  const unresolved = useMemo(() => {
    if (!isWeGame) return [];
    return collectUnresolvedCnMods({
      build,
      evalReport,
      slotItemIds,
      jewelSocketItemIds,
      vaultItems,
      catalog,
      localizePassive,
      formatSocketNear: (name) => t("tradePage.jewelSocketNear", { name }),
    });
  }, [
    isWeGame,
    build,
    evalReport,
    slotItemIds,
    jewelSocketItemIds,
    vaultItems,
    catalog,
    localizePassive,
    t,
  ]);

  const visibleUnresolved = useMemo(
    () =>
      developerMode
        ? unresolved
        : unresolved.filter((entry) => entry.category !== "unsupported_mechanic"),
    [developerMode, unresolved],
  );

  const [expanded, setExpanded] = useState(false);
  const [checkerOpen, setCheckerOpen] = useState(false);
  const [switchingSet, setSwitchingSet] = useState(false);
  const [rechecking, setRechecking] = useState(false);
  const [recheckSummary, setRecheckSummary] = useState<LocalRecheckSummary | null>(null);
  const [recheckError, setRecheckError] = useState("");
  const abortRef = useRef<AbortController | null>(null);
  const stageKeyRef = useRef(stageKey);
  stageKeyRef.current = stageKey;
  const labels = useSourceLabels(expanded);

  useEffect(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setRechecking(false);
    setRecheckSummary(null);
    setRecheckError("");
    setExpanded(visibleUnresolved.length > 0);
  }, [stageKey]);

  useEffect(() => {
    return () => {
      abortRef.current?.abort();
    };
  }, []);

  if (!isWeGame || !review) return null;

  const { verified, inferred } = review;
  const mainSkillLabel = verified.mainSkillId ? localizeSkill(verified.mainSkillId) : "—";
  const resistTuple = inferred.enemyResists.slice(1).map((r) => `${r}%`).join(" / ");

  async function handleWeaponSetSwitch(set: 1 | 2 | 3) {
    if (set === activeWeaponSet || switchingSet) return;
    setSwitchingSet(true);
    try {
      await switchWeaponSet(set);
    } finally {
      setSwitchingSet(false);
    }
  }

  async function handleLocalRecheck() {
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    const originKey = stageKeyRef.current;
    setRechecking(true);
    setRecheckError("");
    try {
      const summary = await recheckUnresolvedItemsLocally({
        build,
        catalog,
        decodeItemText,
        localizeBase,
        localizePassive,
        slotItemIds,
        slotItemTexts,
        jewelSocketItemIds,
        vaultItems,
        unresolvedEntries: unresolved,
        locale,
        signal: controller.signal,
      });
      if (controller.signal.aborted || originKey !== stageKeyRef.current) return;
      setRecheckSummary(summary);
    } catch (err) {
      if (controller.signal.aborted || originKey !== stageKeyRef.current) return;
      setRecheckError(err instanceof Error ? err.message : String(err));
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      if (originKey === stageKeyRef.current) setRechecking(false);
    }
  }

  return (
    <>
      <section className="surface-card min-w-0 space-y-3 p-[var(--space-panel)] text-xs">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2 min-w-0">
            <ShieldCheckIcon className="size-4 shrink-0 text-primary" aria-hidden="true" />
            <h2 className="text-sm font-semibold text-fg">{t("wegame.reviewTitle")}</h2>
            <Badge variant="positive">{t("wegame.badgeVerified")}</Badge>
            <Badge variant="warning">{t("wegame.badgeInferred")}</Badge>
            {visibleUnresolved.length > 0 && (
              <Badge variant="warning" className="tabular-nums">
                {visibleUnresolved.length}
              </Badge>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <Button size="sm" variant="outline" onClick={() => setCheckerOpen(true)}>
              <ScaleIcon className="size-3.5" aria-hidden="true" />
              {t("wegame.openPanelChecker")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              aria-expanded={expanded}
              onClick={() => setExpanded((prev) => !prev)}
            >
              {expanded ? (
                <ChevronDownIcon className="size-3.5" aria-hidden="true" />
              ) : (
                <ChevronRightIcon className="size-3.5" aria-hidden="true" />
              )}
              {t(expanded ? "wegame.collapse" : "wegame.expand")}
            </Button>
          </div>
        </div>

        {!expanded ? (
          <p className="text-muted">
            {mainSkillLabel} · {t("wegame.weaponSetOption", { set: verified.activeWeaponSet })}
            {" · "}
            {t(`enemyTier.${inferred.enemyTier}` as TranslationKey)} ({t("wegame.badgeInferred")})
            {visibleUnresolved.length > 0 && (
              <span className="text-warning">
                {" · "}
                {t("wegame.unresolvedHeading", { count: visibleUnresolved.length })}
              </span>
            )}
          </p>
        ) : (
          <div className="space-y-4">
            <p className="text-muted">{t("wegame.reviewSubtitle")}</p>

            <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
              {/* Verified facts */}
              <div className="rounded-app-sm border border-positive/30 bg-positive-bg/20 p-3 space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold text-fg">{t("wegame.verifiedHeading")}</span>
                  <Badge variant="positive">{t("wegame.badgeVerified")}</Badge>
                </div>

                {/* Main skill + quick selector */}
                <div className="space-y-1.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1.5 text-muted">
                      <span>{t("wegame.mainSkill")}</span>
                      {verified.mainSkillProvenance === "inferred" && (
                        <Badge variant="warning">{t("wegame.badgeInferred")}</Badge>
                      )}
                    </span>
                    <strong className="text-fg">{mainSkillLabel}</strong>
                  </div>
                  <p className="text-[0.6875rem] text-muted tabular-nums">
                    {t("wegame.skillMeta", {
                      level: verified.effectiveSkillLevel ?? verified.mainSkillLevel,
                      quality: verified.mainSkillQuality,
                      supports: verified.supportCount,
                    })}
                    {verified.effectiveSkillLevel !== null &&
                      verified.effectiveSkillLevel !== verified.mainSkillLevel && (
                        <span> (Base Lv.{verified.mainSkillLevel})</span>
                      )}
                  </p>
                  {verified.skillChoices.length > 1 && (
                    <NativeSelect
                      aria-label={t("wegame.switchSkillGroup")}
                      value={verified.activeGroupId ?? ""}
                      onValueChange={(id) => id && selectSkillGroup(id)}
                    >
                      {verified.skillChoices.map((choice, idx) => (
                        <option key={choice.groupId} value={choice.groupId}>
                          #{idx + 1} · {localizeSkill(choice.skillId)} (Lv.{choice.level}, {choice.supportCount}s)
                        </option>
                      ))}
                    </NativeSelect>
                  )}
                </div>

                {/* Active weapon set quick switch */}
                <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-border/60">
                  <span className="inline-flex items-center gap-1.5 text-muted">
                    <span>{t("wegame.weaponSet")}</span>
                    {verified.weaponSetProvenance === "inferred" && (
                      <Badge variant="warning">{t("wegame.badgeInferred")}</Badge>
                    )}
                  </span>
                  <div className="flex items-center gap-1" role="group" aria-label={t("wegame.weaponSet")}>
                    {([1, 2, 3] as const).map((set) => (
                      <Button
                        key={set}
                        size="sm"
                        disabled={switchingSet}
                        aria-pressed={verified.activeWeaponSet === set}
                        variant={verified.activeWeaponSet === set ? "primary" : "outline"}
                        onClick={() => void handleWeaponSetSwitch(set)}
                      >
                        {t("wegame.weaponSetOption", { set })}
                      </Button>
                    ))}
                  </div>
                </div>

                {/* Socketed jewel bindings */}
                <div className="space-y-1.5 pt-1 border-t border-border/60">
                  <div className="font-medium text-fg-subtle">
                    {t("wegame.jewelBindings", { count: verified.jewelBindings.length })}
                  </div>
                  {verified.jewelBindings.length === 0 ? (
                    <p className="text-[0.6875rem] text-muted">{t("wegame.noJewels")}</p>
                  ) : (
                    <ul className="m-0 list-none space-y-1 p-0">
                      {verified.jewelBindings.map((j) => (
                        <li
                          key={j.socketId}
                          className="flex flex-wrap items-center justify-between gap-2 rounded-app-sm bg-surface/70 px-2 py-1"
                        >
                          <span className="min-w-0 truncate">
                            <span className="font-medium text-fg">{j.label}</span>
                            <span className="text-muted"> · {translateName(j.jewelTitle)}</span>
                          </span>
                          <Action
                            onClick={() => navigate(j.route.route, j.route.params)}
                            className="inline-flex items-center gap-0.5 text-primary hover:underline cursor-pointer shrink-0"
                          >
                            {t("wegame.jumpToTree")}
                            <ArrowUpRightIcon className="size-3" aria-hidden="true" />
                          </Action>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </div>

              {/* Inferred encounter assumptions */}
              <div className="rounded-app-sm border border-warning/35 bg-warning-bg/20 p-3 flex flex-col justify-between gap-3">
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold text-fg">{t("wegame.inferredHeading")}</span>
                    <Badge variant="warning">{t("wegame.badgeInferred")}</Badge>
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge variant="primary">
                      {t(`enemyTier.${inferred.enemyTier}` as TranslationKey)}
                    </Badge>
                    <Badge variant="outline">
                      {inferred.activeConditions.length > 0
                        ? t("wegame.inferredConditions", { count: inferred.activeConditions.length })
                        : t("wegame.inferredNoConditions")}
                    </Badge>
                  </div>
                  <p className="text-[0.6875rem] text-fg-subtle tabular-nums">
                    {t("wegame.inferredResists", { values: resistTuple })}
                  </p>
                </div>

                <div className="pt-2 border-t border-border/60 flex justify-end">
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => navigate(inferred.configRoute.route, inferred.configRoute.params)}
                  >
                    {t("wegame.jumpToConfig")}
                    <ArrowUpRightIcon className="size-3.5" aria-hidden="true" />
                  </Button>
                </div>
              </div>
            </div>

            {/* Unresolved CN modifier diagnostics */}
            {(developerMode || visibleUnresolved.length > 0 || recheckSummary !== null) && (
            <div className="rounded-app-sm border border-border bg-surface p-3 space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 font-semibold text-fg">
                  {visibleUnresolved.length > 0 ? (
                    <AlertTriangleIcon className="size-3.5 text-warning" aria-hidden="true" />
                  ) : (
                    <CheckCircle2Icon className="size-3.5 text-positive" aria-hidden="true" />
                  )}
                  <span>{t("wegame.unresolvedHeading", { count: visibleUnresolved.length })}</span>
                </div>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={rechecking}
                  onClick={() => void handleLocalRecheck()}
                >
                  {rechecking ? (
                    <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
                  ) : (
                    <RefreshCwIcon className="size-3.5" aria-hidden="true" />
                  )}
                  {t(rechecking ? "wegame.rechecking" : "wegame.recheckBtn")}
                </Button>
              </div>

              {visibleUnresolved.length === 0 ? (
                <p className="text-muted">{t("wegame.unresolvedNone")}</p>
              ) : (
                <ul className="m-0 max-h-56 divide-y divide-border overflow-y-auto p-0 list-none">
                  {visibleUnresolved.map((entry) => {
                    const cat = CATEGORY_BADGE[entry.category];
                    const slotLabel = entry.slot
                      ? t(PAPER_SLOT_MAP.get(entry.slot)!.labelKey)
                      : entry.jewelSocketId !== undefined
                        ? entry.jewelTitle
                          ? `${entry.jewelSocketLabel ?? `#${entry.jewelSocketId}`} · ${translateName(entry.jewelTitle)}`
                          : (entry.jewelSocketLabel ?? `#${entry.jewelSocketId}`)
                        : labels.instanceLabel(entry.instanceId);
                    const csdText = isRawLineReason(entry.reason)
                      ? null
                      : formatStat(
                          entry.statId,
                          entry.value ?? 1,
                          entry.reason,
                          labels.skillScope(entry.instanceId),
                        );
                    const primaryText = csdText ?? translateMod(entry.rawLine);
                    return (
                      <li key={entry.key} className="py-2 flex flex-wrap items-start gap-2">
                        <Badge variant={cat.variant} className="shrink-0">
                          {t(cat.key)}
                        </Badge>
                        <div className="min-w-0 flex-1 space-y-0.5">
                          <div className="text-[0.6875rem] text-fg whitespace-pre-line wrap-anywhere">
                            {primaryText}
                          </div>
                          {developerMode && csdText && entry.statId !== csdText && (
                            <code className="block font-mono text-[0.625rem] text-muted break-all">
                              {entry.statId}
                            </code>
                          )}
                          <div className="text-[0.6875rem] text-muted">
                            {slotLabel} · {labels.reason(entry.reason)}
                          </div>
                        </div>
                        <Action
                          onClick={() => navigate(entry.route.route, entry.route.params)}
                          className="inline-flex items-center gap-0.5 text-primary hover:underline cursor-pointer shrink-0"
                        >
                          {entry.jewelSocketId !== undefined
                            ? t("wegame.jumpToTree")
                            : t("wegame.jumpToSlot")}
                          <ArrowUpRightIcon className="size-3" aria-hidden="true" />
                        </Action>
                      </li>
                    );
                  })}
                </ul>
              )}

              {recheckError && (
                <p role="alert" className="text-negative wrap-anywhere">
                  {t("wegame.recheckError", { error: recheckError })}
                </p>
              )}

              {recheckSummary && (
                <div className="rounded-app-sm border border-border/80 bg-surface-raised/50 p-2.5 space-y-1.5">
                  <p className="font-medium text-fg">
                    {recheckSummary.checkedCount === 0
                      ? t("wegame.recheckEmpty")
                      : t("wegame.recheckSummary", {
                          slots: recheckSummary.checkedCount,
                          resolved: recheckSummary.totalResolved,
                          remaining: recheckSummary.totalRemaining,
                        })}
                  </p>
                  {recheckSummary.results.length > 0 && (
                    <ul className="m-0 list-none space-y-1 p-0 text-[0.6875rem] text-fg-subtle">
                      {recheckSummary.results.map((r) => (
                        <li key={r.key} className="flex flex-wrap items-center justify-between gap-2">
                          <span className="truncate font-medium">
                            {r.slot ? t(PAPER_SLOT_MAP.get(r.slot)!.labelKey) : r.label}
                          </span>
                          <span className="tabular-nums text-muted">
                            {t("wegame.recheckSlotResult", {
                              resolved: r.resolvedCount,
                              total: r.totalLines,
                              remaining: r.unmatchedLines.length + r.ambiguousLines.length,
                            })}
                          </span>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              )}
            </div>
            )}
          </div>
        )}
      </section>

      <WeGamePanelChecker open={checkerOpen} onOpenChange={setCheckerOpen} />
    </>
  );
}

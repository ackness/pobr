import { useMemo, type RefObject } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import {
  GemIcon,
  ListTreeIcon,
  MinusIcon,
  PanelRightCloseIcon,
  PlusIcon,
  RouteIcon,
  ShieldIcon,
  SparklesIcon,
} from "lucide-react";
import { ResizeHandle } from "../../components/shared/ResizeHandle";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { NativeSelect } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { coverageCounts, coverageTone, formatCoverageLabel } from "../../engine/coverage";
import type { JewelCircle, RefundJewelImpactEntry } from "../../engine/jewelRadius";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { isReward } from "../../engine/questRewards";
import type { MetricId, TreeRow, TreeScope, UiPassiveNode } from "../../engine/types";
import { useI18n } from "../../i18n";
import { ItemPreview, RARITY_TEXT } from "../items/ItemPreview";
import { annotationKey } from "../notes/annotations";
import {
  AnnotationEditorPopover,
  ElementNoteBanner,
  type AnnotationEditorTarget,
} from "../notes/AnnotationEditorPopover";
import {
  allAttrCounts,
  countTravelAttrs,
  distributeTravelAttrs,
  evenAttrCounts,
  stepTravelAttr,
  type AttrCounts,
} from "./attrRedistribute";
import { JewelCoverage, type RadiusHighlight } from "./JewelCoverage";
import { JewelEditor } from "./JewelEditor";
import { NodePowerPanel, type PowerScanMode } from "./NodePowerPanel";
import { AnointRecipe, PassiveNodeFlags } from "./TreeHoverTooltip";
import { TreeOptimizer, type TreePreview } from "./TreeOptimizer";

export const SIDEBAR_TABS = [
  ["route", "tree.tabRoute", RouteIcon],
  ["power", "tree.tabPower", SparklesIcon],
  ["attr", "tree.tabJewels", GemIcon],
  ["summary", "tree.tabSummary", ListTreeIcon],
] as const;

export type SidebarTab = (typeof SIDEBAR_TABS)[number][0];

const selectStyle = "cursor-pointer [--control-h:1.75rem]";
const toggleStyle =
  "inline-flex items-center gap-1.5 rounded-app-sm cursor-pointer text-muted hover:text-fg hover:bg-surface-raised aria-pressed:bg-accent aria-pressed:text-accent-fg aria-pressed:border aria-pressed:border-primary/40 aria-pressed:font-semibold";

export interface TreeAttributeInfo {
  code: "str" | "dex" | "int";
  color: string;
  cssColor: string;
  label: string;
  short: string;
  count: number;
}

interface TreeSidebarProps {
  sideWidth: number;
  sideMin: number;
  sideLimit: number;
  sideDefault: number;
  onSideWidthChange: (next: number) => void;
  onCollapse?: () => void;
  sidebarTab: SidebarTab;
  onTabChange: (tab: SidebarTab) => void;
  metric: MetricId;
  onMetricChange: (metric: MetricId) => void;
  issues: number;
  scope: TreeScope;
  preview: TreePreview | null;
  setPreview: (next: TreePreview | null) => void;
  applyNodes: (diff: Partial<TreePreview>) => void;
  focusNode: (nodeId: number, radius?: number) => void;
  includeSmall: boolean;
  setIncludeSmall: (next: boolean) => void;
  powerMode: PowerScanMode;
  onPowerModeChange: (mode: PowerScanMode) => void;
  maxPowerPoints: number | null;
  onMaxPowerPointsChange: (maxPoints: number | null) => void;
  autoRunPower: boolean;
  onAutoRunPowerChange: (next: boolean) => void;
  powerLoading: boolean;
  powerScan: readonly TreeRow[] | null;
  filteredPowerScan: readonly TreeRow[];
  scanNodes: () => void;
  heatmapRanks: ReadonlyMap<number, number>;
  bridges: ReadonlySet<number>;
  sockets: readonly UiPassiveNode[];
  socketId: number | undefined;
  filledSockets: ReadonlyMap<number, ParsedItemMeta | null>;
  socketLabels: ReadonlyMap<number, string>;
  focusSocket: (id: number, area?: JewelCircle) => void;
  onPreviewCircle: (area: JewelCircle) => void;
  onRadiusHighlight: (highlight: RadiusHighlight | null) => void;
  knownPaths?: Record<number, number[]>;
  startNode?: number;
  allocated: ReadonlySet<number>;
  selectedSocketPath: number[] | null;
  graphReady: boolean;
  refundNode: (id: number) => void;
  jewel: ParsedItemMeta | null | undefined;
  rawJewel: string;
  draftText: string | undefined;
  onDraftChange: (text: string) => void;
  attributes: readonly TreeAttributeInfo[];
  attrNodes: ReadonlyMap<number, string>;
  jewelSection: RefObject<HTMLDivElement | null>;
  attributeSection: RefObject<HTMLDivElement | null>;
  protectedNodes: ReadonlySet<number>;
  toggleProtectedNode: (id: number) => void;
  clearProtectedNodes: () => void;
  getRefundJewelImpact: (removedIds: readonly number[]) => RefundJewelImpactEntry[];
  onEditNote?: (target: AnnotationEditorTarget) => void;
}

function AllocatedSummary({
  allocated,
  socketLabels,
  focusNode,
  protectedNodes,
  toggleProtectedNode,
}: {
  allocated: ReadonlySet<number>;
  socketLabels: ReadonlyMap<number, string>;
  focusNode: (nodeId: number) => void;
  protectedNodes: ReadonlySet<number>;
  toggleProtectedNode: (id: number) => void;
}) {
  const { t } = useI18n();
  const { catalog, activeAsc, localizePassive, translateMod, stageAnnotations } = useBuild();

  const groups = useMemo(() => {
    const keystones: UiPassiveNode[] = [];
    const ascendancy: UiPassiveNode[] = [];
    const notables: UiPassiveNode[] = [];
    const jewels: UiPassiveNode[] = [];
    let smallCount = 0;

    for (const id of allocated) {
      if (isReward(id)) continue;
      const node = catalog?.passiveById.get(id);
      if (!node || node.kind === "class_start" || node.kind === "ascendancy_start") continue;
      if (node.kind === "keystone") keystones.push(node);
      else if (node.asc) ascendancy.push(node);
      else if (node.kind === "notable") notables.push(node);
      else if (node.kind === "jewel_socket") jewels.push(node);
      else smallCount += 1;
    }

    const byName = (a: UiPassiveNode, b: UiPassiveNode) =>
      localizePassive(a.id).localeCompare(localizePassive(b.id));
    keystones.sort(byName);
    ascendancy.sort(byName);
    notables.sort(byName);
    jewels.sort((a, b) => a.id - b.id);

    return { keystones, ascendancy, notables, jewels, smallCount };
  }, [allocated, catalog, localizePassive]);

  const total =
    groups.keystones.length +
    groups.ascendancy.length +
    groups.notables.length +
    groups.jewels.length +
    groups.smallCount;

  if (total === 0) {
    return <p className="text-xs text-muted">{t("tree.summaryEmpty")}</p>;
  }

  const sections = [
    ["tree.summaryKeystones", groups.keystones, true],
    ["tree.summaryAscendancy", groups.ascendancy, true],
    ["tree.summaryNotables", groups.notables, true],
    ["tree.summaryJewels", groups.jewels, false],
  ] as const;

  return (
    <div className="space-y-4 text-xs">
      {sections.map(([titleKey, nodes, showStats]) =>
        nodes.length > 0 ? (
          <section key={titleKey} className="space-y-1.5">
            <h3 className="font-semibold text-fg">
              {t(titleKey, { count: nodes.length })}
            </h3>
            <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
              {nodes.map((node) => {
                const isProtected = protectedNodes.has(node.id);
                const isJewel = node.kind === "jewel_socket";
                const label = isJewel
                  ? (socketLabels.get(node.id) ?? localizePassive(node.id))
                  : localizePassive(node.id);
                const noteKey = annotationKey(isJewel ? "jewel" : "passive", node.id);
                const nodeNote = stageAnnotations[noteKey];
                return (
                  <div
                    key={node.id}
                    className="flex items-start gap-1.5 px-2.5 py-2 hover:bg-surface-raised/60"
                  >
                    <PlainButton
                      onClick={() => focusNode(node.id)}
                      className="min-w-0 flex-1 text-left cursor-pointer space-y-1"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium text-fg truncate">
                          {label}
                        </span>
                        <Badge variant="outline" className="font-mono shrink-0">
                          #{node.id}
                        </Badge>
                      </div>
                      <PassiveNodeFlags node={node} activeAscId={activeAsc?.id} allocated={allocated} />
                      <AnointRecipe node={node} className="text-[0.625rem]" />
                      {showStats && node.stats?.length ? (
                        <ul className="p-0 list-none space-y-0.5 text-[0.6875rem] text-muted">
                          {node.stats.slice(0, 4).map((line) => (
                            <li key={line}>{translateMod(line)}</li>
                          ))}
                        </ul>
                      ) : null}
                      {nodeNote ? (
                        <p className="text-[0.6875rem] text-amber-300/90 truncate">
                          {nodeNote}
                        </p>
                      ) : null}
                    </PlainButton>
                    <AnnotationEditorPopover
                      targetKey={noteKey}
                      targetLabel={label}
                      targetKindLabel={t(isJewel ? "notes.kindJewel" : "notes.kindPassive")}
                      size="xs"
                      className="mt-0.5"
                    />
                    <Button
                      size="icon"
                      variant={isProtected ? "primary" : "ghost"}
                      className="size-6! shrink-0 mt-0.5"
                      aria-pressed={isProtected}
                      title={t(isProtected ? "tree.protectedToggleUnprotect" : "tree.protectedToggleProtect")}
                      aria-label={`${t(isProtected ? "tree.protectedToggleUnprotect" : "tree.protectedToggleProtect")} ${label}`}
                      onClick={() => toggleProtectedNode(node.id)}
                    >
                      <ShieldIcon className="size-3" aria-hidden="true" />
                    </Button>
                  </div>
                );
              })}
            </div>
          </section>
        ) : null,
      )}

      {groups.smallCount > 0 && (
        <p className="text-muted tabular-nums">
          {t("tree.summarySmallCount", { count: groups.smallCount })}
        </p>
      )}
    </div>
  );
}

export function TreeSidebar({
  sideWidth,
  sideMin,
  sideLimit,
  sideDefault,
  onSideWidthChange,
  onCollapse,
  sidebarTab,
  onTabChange,
  metric,
  onMetricChange,
  issues,
  scope,
  preview,
  setPreview,
  applyNodes,
  focusNode,
  includeSmall,
  setIncludeSmall,
  powerMode,
  onPowerModeChange,
  maxPowerPoints,
  onMaxPowerPointsChange,
  autoRunPower,
  onAutoRunPowerChange,
  powerLoading,
  powerScan,
  filteredPowerScan,
  scanNodes,
  heatmapRanks,
  bridges,
  sockets,
  socketId,
  filledSockets,
  socketLabels,
  focusSocket,
  onPreviewCircle,
  onRadiusHighlight,
  knownPaths,
  startNode,
  allocated,
  selectedSocketPath,
  graphReady,
  refundNode,
  jewel,
  rawJewel,
  draftText,
  onDraftChange,
  attributes,
  attrNodes,
  jewelSection,
  attributeSection,
  protectedNodes,
  toggleProtectedNode,
  clearProtectedNodes,
  getRefundJewelImpact,
  onEditNote,
}: TreeSidebarProps) {
  const { t } = useI18n();
  const {
    evalReport,
    localizePassive,
    translateName,
    setAttributeChoice,
    setAttributeChoices,
    setJewelSocket,
    stageAnnotations,
    setElementAnnotation,
    notify,
    developerMode,
  } = useBuild();

  const attrCounts = useMemo(() => countTravelAttrs(attrNodes), [attrNodes]);
  const applyAttrCounts = (nextCounts: AttrCounts) => {
    setAttributeChoices(distributeTravelAttrs([...attrNodes.keys()], attrNodes, nextCounts));
  };

  const needsMetric = sidebarTab === "route" || sidebarTab === "power";
  const { unsupported, excluded, total: coverageIssues } = coverageCounts(evalReport?.coverage_gate);
  const totalIssues = Math.max(issues, coverageIssues);
  const treeTone = coverageTone(evalReport?.complete, unsupported, excluded);

  return (
    <>
      <ResizeHandle
        side="right"
        width={sideWidth}
        min={sideMin}
        max={sideLimit}
        defaultWidth={Math.min(sideDefault, sideLimit)}
        label={t("layout.resizeRightSidebar")}
        onChange={onSideWidthChange}
      />
      <aside
        style={{ "--tree-side-w": `${sideWidth}px` } as React.CSSProperties}
        className="@container max-[35rem]:max-h-[45%] max-[35rem]:border-t min-[35rem]:w-[var(--tree-side-w)] min-[35rem]:border-l shrink-0 border-border bg-surface flex flex-col overflow-hidden z-10"
      >
        <div className="shrink-0 flex items-center gap-1 p-2 border-b border-border bg-bg/40">
          {SIDEBAR_TABS.map(([tab, key, Icon]) => (
            <PlainButton
              key={tab}
              aria-pressed={sidebarTab === tab}
              title={t(key)}
              onClick={() => onTabChange(tab)}
              className={cn(toggleStyle, "min-w-0 flex-1 justify-center h-8 px-1.5 text-xs")}
            >
              <Icon className="size-3.5 shrink-0 @max-xs:hidden" />
              <span className="truncate">{t(key)}</span>
            </PlainButton>
          ))}
          {onCollapse ? (
            <PlainButton
              title={t("layout.collapseRightSidebar")}
              aria-label={t("layout.collapseRightSidebar")}
              onClick={onCollapse}
              className="hidden min-[35rem]:inline-flex items-center justify-center shrink-0 size-8 rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised cursor-pointer transition-colors"
            >
              <PanelRightCloseIcon className="size-3.5" aria-hidden="true" />
            </PlainButton>
          ) : null}
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto p-3.5 space-y-4">
          {needsMetric ? (
            <label className="flex items-center justify-between gap-2 text-xs text-muted">
              {t("items.targetMetric")}
              <NativeSelect
                aria-label={t("items.targetMetric")}
                className={selectStyle}
                value={metric}
                onValueChange={(value) => onMetricChange(value as MetricId)}
              >
                {(["combined_dps", "minion_dps", "ehp", "max_life", "max_es"] as const).map((id) => (
                  <option key={id} value={id}>{t(`metric.${id}`)}</option>
                ))}
              </NativeSelect>
            </label>
          ) : null}

          {developerMode && needsMetric && totalIssues > 0 ? (
            <p
              className={`text-[0.6875rem] rounded-app-sm px-2.5 py-2 leading-relaxed ${
                treeTone === "neutral"
                  ? "text-fg-subtle bg-surface-raised border border-border"
                  : "text-warning bg-warning-bg/45 border border-warning/30"
              }`}
            >
              {excluded > 0
                ? t("tree.baselineCoverageHint", {
                    status: formatCoverageLabel(t, evalReport?.complete, unsupported, excluded),
                  })
                : t("tree.baselineUnmodeledHint", { count: unsupported || totalIssues })}
            </p>
          ) : null}

          {sidebarTab === "route" ? (
            <TreeOptimizer
              onApply={applyNodes}
              metric={metric}
              scope={scope}
              filledSockets={filledSockets}
              focus={focusNode}
              preview={preview}
              setPreview={setPreview}
              protectedNodes={protectedNodes}
              onToggleProtected={toggleProtectedNode}
              onClearProtected={clearProtectedNodes}
              getRefundJewelImpact={getRefundJewelImpact}
            />
          ) : null}

          {sidebarTab === "power" ? (
            <NodePowerPanel
              mode={powerMode}
              onModeChange={onPowerModeChange}
              maxPoints={maxPowerPoints}
              onMaxPointsChange={onMaxPowerPointsChange}
              includeSmall={includeSmall}
              onIncludeSmallChange={setIncludeSmall}
              autoRun={autoRunPower}
              onAutoRunChange={onAutoRunPowerChange}
              loading={powerLoading}
              rows={powerScan}
              filteredRows={filteredPowerScan}
              scanNodes={scanNodes}
              heatmapRanks={heatmapRanks}
              bridges={bridges}
              metric={metric}
              focusNode={focusNode}
              allocate={(added) => applyNodes({ added })}
              refundNode={refundNode}
              graphReady={graphReady}
              protectedNodes={protectedNodes}
              onToggleProtected={toggleProtectedNode}
              getRefundJewelImpact={getRefundJewelImpact}
            />
          ) : null}

          {sidebarTab === "attr" ? (
            <div className="space-y-4">
              <div ref={jewelSection} className="space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-semibold text-fg">
                    {t("tree.jewelSelect")} ({sockets.length})
                  </span>
                  <span className="text-[0.6875rem] text-muted tabular-nums">
                    {sockets.filter((s) => filledSockets.has(s.id)).length}/{sockets.length}
                  </span>
                </div>
                {socketId == null ? (
                  <p className="text-xs text-muted">{t("passives.empty")}</p>
                ) : (
                  <>
                    <div className="flex flex-wrap gap-1.5">
                      {sockets.map(({ id }) => {
                        const item = filledSockets.get(id);
                        const hasJewel = filledSockets.has(id);
                        const label = socketLabels.get(id) ?? t("tree.socketFallback", { id });
                        const chipNote = stageAnnotations[annotationKey("jewel", id)];
                        return (
                          <ItemPreview
                            key={id}
                            item={item ?? undefined}
                            baseId={item?.baseTypeId}
                            note={chipNote}
                            side="left"
                            title={label}
                            aria-pressed={socketId === id}
                            onClick={() => focusSocket(id)}
                            className={cn(
                              toggleStyle,
                              "px-2.5 py-1 border border-border bg-bg text-xs max-w-full truncate gap-1.5",
                            )}
                          >
                            <span
                              className={cn(
                                "size-1.5 rounded-full shrink-0",
                                hasJewel ? "bg-primary" : "border border-muted/70",
                              )}
                              aria-hidden="true"
                            />
                            <span className={cn("truncate", item ? RARITY_TEXT[item.rarity] : undefined)}>
                              {item ? translateName(item.title) : label}
                            </span>
                            {chipNote ? (
                              <span
                                className="size-1.5 rounded-full bg-amber-400 shrink-0"
                                title={t("notes.noteIndicator")}
                                aria-hidden="true"
                              />
                            ) : null}
                          </ItemPreview>
                        );
                      })}
                    </div>
                    <div className="flex items-center justify-between gap-2 pt-1 border-t border-border/60 text-xs font-medium text-fg-subtle">
                      <span className="truncate" title={socketLabels.get(socketId) ?? `#${socketId}`}>
                        {socketLabels.get(socketId) ?? t("tree.jewelSocketTitle", { id: socketId })}
                      </span>
                      <div className="flex items-center gap-1 shrink-0">
                        <AnnotationEditorPopover
                          targetKey={annotationKey("jewel", socketId)}
                          targetLabel={socketLabels.get(socketId) ?? t("tree.jewelSocketTitle", { id: socketId })}
                          targetKindLabel={t("notes.kindJewel")}
                          size="xs"
                        />
                        {!allocated.has(socketId) && selectedSocketPath?.length ? (
                          <Button size="sm" variant="ghost" onClick={() => applyNodes({ added: selectedSocketPath })}>
                            {t("passives.allocate")}
                          </Button>
                        ) : null}
                        {jewel === undefined ? (
                          <Button size="sm" variant="ghost" disabled={!graphReady} onClick={() => refundNode(socketId)}>
                            {t("tree.mode.refund")}
                          </Button>
                        ) : (
                          <Button size="sm" variant="ghost" onClick={() => setJewelSocket(socketId)}>
                            {t("items.remove")}
                          </Button>
                        )}
                      </div>
                    </div>
                    <ElementNoteBanner
                      note={stageAnnotations[annotationKey("jewel", socketId)]}
                      compact
                      onEdit={
                        onEditNote
                          ? () =>
                              onEditNote({
                                targetKey: annotationKey("jewel", socketId),
                                targetLabel:
                                  socketLabels.get(socketId) ??
                                  t("tree.jewelSocketTitle", { id: socketId }),
                                targetKindLabel: t("notes.kindJewel"),
                              })
                          : undefined
                      }
                      onDelete={() => {
                        const label =
                          socketLabels.get(socketId) ??
                          t("tree.jewelSocketTitle", { id: socketId });
                        setElementAnnotation(annotationKey("jewel", socketId), "");
                        notify(t("notes.deletedToast", { name: label }), "info");
                      }}
                    />
                    <JewelEditor
                      key={socketId}
                      socketId={socketId}
                      jewel={jewel}
                      filledSockets={filledSockets}
                      draft={draftText ?? rawJewel}
                      setDraft={onDraftChange}
                      socketLabels={socketLabels}
                    />
                  </>
                )}
                <details className="rounded-app-sm border border-border/80 bg-bg/35">
                  <summary className="px-3 py-2 text-xs font-semibold text-fg-subtle cursor-pointer select-none hover:text-fg">
                    {t("tree.radiusFinderTitle")}
                  </summary>
                  <div className="px-3 pb-3 pt-1">
                    <JewelCoverage
                      activeSocketId={socketId}
                      activeJewel={jewel}
                      allocated={allocated}
                      filledSockets={filledSockets}
                      socketLabels={socketLabels}
                      metric={metric}
                      knownPaths={knownPaths}
                      startNode={startNode}
                      onFocusCircle={onPreviewCircle}
                      onHighlight={onRadiusHighlight}
                      onFocusPassive={focusNode}
                    />
                  </div>
                </details>
              </div>

              {attrNodes.size > 0 ? (
                <div ref={attributeSection} className="space-y-2.5 border-t border-border pt-4">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-semibold text-fg">
                      {t("tree.attrSummary", { count: attrNodes.size })}
                    </span>
                  </div>

                  <div className="grid grid-cols-3 gap-1.5 text-center">
                    {attributes.map(({ code, label, cssColor, count }) => (
                      <div key={code} className="flex flex-col gap-1.5 rounded-app-sm border border-border/80 bg-surface-raised/50 py-2 px-1.5">
                        <div className="text-[0.6875rem] font-semibold" style={{ color: cssColor }}>{label}</div>
                        <div className="text-xs font-semibold text-fg tabular-nums">
                          {count} <span className="text-muted font-normal">(+{count * 5})</span>
                        </div>
                        <div className="flex items-center justify-center gap-1">
                          <Button
                            size="icon"
                            variant="outline"
                            className="size-6!"
                            disabled={count <= 0}
                            aria-label={`${t("tree.attrDec")} ${label}`}
                            onClick={() => applyAttrCounts(stepTravelAttr(attrCounts, code, -1))}
                          >
                            <MinusIcon className="size-3" aria-hidden="true" />
                          </Button>
                          <Button
                            size="icon"
                            variant="outline"
                            className="size-6!"
                            disabled={count >= attrNodes.size}
                            aria-label={`${t("tree.attrInc")} ${label}`}
                            onClick={() => applyAttrCounts(stepTravelAttr(attrCounts, code, 1))}
                          >
                            <PlusIcon className="size-3" aria-hidden="true" />
                          </Button>
                        </div>
                      </div>
                    ))}
                  </div>

                  <div className="flex flex-wrap items-center gap-1">
                    <Button
                      size="sm"
                      variant="outline"
                      className="flex-1 min-w-fit text-[0.6875rem]! px-2!"
                      onClick={() => applyAttrCounts(evenAttrCounts(attrNodes.size))}
                    >
                      {t("tree.attrEven")}
                    </Button>
                    {attributes.map(({ code, label }) => (
                      <Button
                        key={code}
                        size="sm"
                        variant="ghost"
                        className="flex-1 min-w-fit text-[0.6875rem]! px-2!"
                        onClick={() => applyAttrCounts(allAttrCounts(attrNodes.size, code))}
                      >
                        {t("tree.attrSetAll", { attr: label })}
                      </Button>
                    ))}
                  </div>

                  <details className="text-xs">
                    <summary className="cursor-pointer select-none text-[0.6875rem] text-muted hover:text-fg py-0.5">
                      {t("tree.attrNodesToggle", { count: attrNodes.size })}
                    </summary>
                    <div className="mt-1.5 max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                      {[...attrNodes].map(([id, selected]) => (
                        <div key={id} className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs">
                          <PlainButton onClick={() => focusNode(id)} className="text-muted hover:text-fg truncate cursor-pointer text-left">
                            {localizePassive(id)} <span className="font-mono text-[0.6875rem] opacity-70">#{id}</span>
                          </PlainButton>
                          <div className="flex items-center gap-1 shrink-0">
                            {attributes.map(({ code, short, label }) => (
                              <Button
                                key={code}
                                size="icon"
                                variant={selected === code ? "primary" : "outline"}
                                aria-label={`${label} #${id}`}
                                aria-pressed={selected === code}
                                onClick={() => setAttributeChoice(id, code)}
                              >
                                {short}
                              </Button>
                            ))}
                          </div>
                        </div>
                      ))}
                    </div>
                  </details>
                </div>
              ) : null}
            </div>
          ) : null}

          {sidebarTab === "summary" ? (
            <AllocatedSummary
              allocated={allocated}
              socketLabels={socketLabels}
              focusNode={focusNode}
              protectedNodes={protectedNodes}
              toggleProtectedNode={toggleProtectedNode}
            />
          ) : null}
        </div>
      </aside>
    </>
  );
}

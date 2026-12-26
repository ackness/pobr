import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  GemIcon,
  LoaderCircleIcon,
  PanelRightCloseIcon,
  PanelRightOpenIcon,
  RotateCcwIcon,
  RouteIcon,
  SearchIcon,
  SparklesIcon,
  Trash2Icon,
} from "lucide-react";
import { clampWidth, ResizeHandle } from "../../components/shared/ResizeHandle";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { cleanPoeMarkup, formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import {
  isVisibleTreeNode,
  planMultiPointRoute,
  scanNodePower,
  type MultiPointRoutePlan,
  type NodePowerScanResult,
} from "../../engine/passivePlanner";
import type { MetricId, UiPassiveNode } from "../../engine/types";
import { useI18n } from "../../i18n";
import {
  TreeCanvas,
  type TreeCameraCommand,
  type TreeHoverState,
} from "./TreeCanvas";

type SidebarTab = "power" | "route" | "attr";

const BUDGET_PRESETS = [5, 10, 15, 20] as const;
const TREE_SIDE_STORAGE_KEY = "pobr.treeSideWidth.v1";
const TREE_SIDE_DEFAULT = 396;
const TREE_SIDE_MIN = 280;
const TREE_SIDE_MAX = 640;

function readStoredTreeSideWidth(): number {
  if (typeof window === "undefined") return TREE_SIDE_DEFAULT;
  try {
    const raw = Number(window.localStorage.getItem(TREE_SIDE_STORAGE_KEY));
    return Number.isFinite(raw) && raw > 0
      ? clampWidth(raw, TREE_SIDE_MIN, TREE_SIDE_MAX)
      : TREE_SIDE_DEFAULT;
  } catch {
    return TREE_SIDE_DEFAULT;
  }
}

export function TreePanel() {
  const { t, locale } = useI18n();
  const {
    build,
    catalog,
    evalReport,
    ascendancyName,
    setAscendancyName,
    setClassName,
    localizePassive,
    localizeAscendancy,
    setPassiveNodes,
    setAttributeChoice,
    setJewelSocketPackets,
    decodeItemText,
    evalBatch,
    notify,
  } = useBuild();

  const [search, setSearch] = useState("");
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [sideWidth, setSideWidth] = useState<number>(readStoredTreeSideWidth);
  const [sidebarTab, setSidebarTab] = useState<SidebarTab>("route");

  const handleSideWidth = (next: number) => {
    setSideWidth(next);
    try {
      window.localStorage.setItem(TREE_SIDE_STORAGE_KEY, String(next));
    } catch {
      // ignore storage quota errors
    }
  };
  const [heatmapOn, setHeatmapOn] = useState(true);
  const [includeSmall, setIncludeSmall] = useState(false);
  const [metric, setMetric] = useState<MetricId>("combined_dps");
  const [pointBudget, setPointBudget] = useState(10);

  const [cameraCmd, setCameraCmd] = useState<TreeCameraCommand>({
    seq: 1,
    kind: "fitBuild",
  });
  const [hover, setHover] = useState<TreeHoverState | null>(null);
  const [hoverDelta, setHoverDelta] = useState<{
    nodeId: number;
    dps: number;
    life: number;
    ehp: number;
  } | null>(null);

  const [powerScan, setPowerScan] = useState<NodePowerScanResult | null>(null);
  const [powerLoading, setPowerLoading] = useState(false);

  const [routePlan, setRoutePlan] = useState<MultiPointRoutePlan | null>(null);
  const [routeLoading, setRouteLoading] = useState(false);

  const [selectedJewelSocket, setSelectedJewelSocket] = useState<number | null>(
    null,
  );
  const [jewelDraft, setJewelDraft] = useState("");
  const hoverAbort = useRef<AbortController | null>(null);

  const allocated = useMemo(
    () => new Set(build.allocated_passives ?? []),
    [build.allocated_passives],
  );
  const attrChoiceMap = useMemo(
    () => new Map(build.passive_attribute_choices ?? []),
    [build.passive_attribute_choices],
  );

  const classes = catalog?.raw.classes ?? [];
  const activeClass = useMemo(
    () =>
      classes.find(
        (c) => c.name.toLowerCase() === (build.class_name ?? "").toLowerCase(),
      ) ?? classes[0],
    [classes, build.class_name],
  );

  // Match ascendancyName -> exact `UiAscendancy` ID (e.g. "Oracle" -> "Druid2")
  const activeAscObj = useMemo(() => {
    if (!ascendancyName || !activeClass) return null;
    const low = ascendancyName.toLowerCase();
    return (
      activeClass.ascendancies.find(
        (a) => a.name.toLowerCase() === low || a.id.toLowerCase() === low,
      ) ?? null
    );
  }, [activeClass, ascendancyName]);

  const activeAscId = activeAscObj?.id ?? null;

  // Search matches restricted to visible tree nodes
  const searchMatches = useMemo(() => {
    const q = search.trim().toLowerCase();
    const set = new Set<number>();
    if (!q || !catalog) return set;
    for (const n of catalog.raw.passives) {
      if (!isVisibleTreeNode(n, activeAscId)) continue;
      const loc = localizePassive(n.id).toLowerCase();
      if (
        loc.includes(q) ||
        n.name.toLowerCase().includes(q) ||
        (n.stats ?? []).some((s) => s.toLowerCase().includes(q))
      ) {
        set.add(n.id);
      }
    }
    return set;
  }, [search, catalog, activeAscId, localizePassive]);

  // Live hover path delta preview via WASM evalBatch
  useEffect(() => {
    hoverAbort.current?.abort();
    if (!hover || !evalReport || hover.path.length === 0) {
      setHoverDelta(null);
      return;
    }
    const ctrl = new AbortController();
    hoverAbort.current = ctrl;
    const timer = window.setTimeout(() => {
      const patches = hover.path.map((graph_id) => ({
        op: "allocate_passive" as const,
        graph_id,
      }));
      void evalBatch([patches], ["combined_dps", "max_life", "ehp"], ctrl.signal)
        .then((res) => {
          if (!res || ctrl.signal.aborted) return;
          setHoverDelta({
            nodeId: hover.node.id,
            dps:
              (res.values[0] ?? 0) - (evalReport.metrics.combined_dps ?? 0),
            life: (res.values[1] ?? 0) - (evalReport.metrics.max_life ?? 0),
            ehp: (res.values[2] ?? 0) - (evalReport.metrics.ehp ?? 0),
          });
        })
        .catch(() => {});
    }, 65);
    return () => {
      window.clearTimeout(timer);
      ctrl.abort();
    };
  }, [hover, evalReport, evalBatch]);

  const handleToggleNode = (node: UiPassiveNode, path: number[]) => {
    const next = new Set(allocated);
    if (next.has(node.id)) {
      next.delete(node.id);
    } else {
      for (const id of path) next.add(id);
    }
    setPassiveNodes([...next].sort((a, b) => a - b));
    setRoutePlan(null);
  };

  const handleScanNodePower = async () => {
    if (!catalog || !evalReport) return;
    setPowerLoading(true);
    try {
      const result = await scanNodePower({
        passiveById: catalog.passiveById,
        allocated,
        activeAscId,
        startNode: activeClass?.start_node,
        metric,
        baselineValue: evalReport.metrics[metric] ?? 0,
        baselineComplete: evalReport.complete,
        baselineUnsupported: evalReport.coverage_gate.unsupported.length,
        includeSmall,
        evalBatch,
      });
      setPowerScan(result);
      setHeatmapOn(true);
    } finally {
      setPowerLoading(false);
    }
  };

  const handlePlanMultiPointRoute = async () => {
    if (!catalog || !evalReport) return;
    setRouteLoading(true);
    try {
      const plan = await planMultiPointRoute({
        passiveById: catalog.passiveById,
        allocated,
        activeAscId,
        startNode: activeClass?.start_node,
        metric,
        budget: pointBudget,
        baselineValue: evalReport.metrics[metric] ?? 0,
        baselineUnsupported: evalReport.coverage_gate.unsupported.length,
        evalBatch,
      });
      setRoutePlan(plan);
      if (plan.steps[0]) {
        setCameraCmd((c) => ({
          seq: c.seq + 1,
          kind: "focusNode",
          nodeId: plan.steps[0]!.targetNode.id,
        }));
      }
    } finally {
      setRouteLoading(false);
    }
  };

  const handleApplyRoute = () => {
    if (!routePlan || routePlan.allNodes.length === 0) return;
    const next = new Set(allocated);
    for (const id of routePlan.allNodes) next.add(id);
    setPassiveNodes([...next].sort((a, b) => a - b));
    notify(
      t("tree.routeApply", { count: routePlan.pointsUsed }),
      "positive",
    );
    setRoutePlan(null);
  };

  // Allocated Attribute Travel Nodes & Jewel Sockets
  const allocatedAttrNodes = useMemo(() => {
    if (!catalog) return [];
    const out: UiPassiveNode[] = [];
    for (const id of allocated) {
      const n = catalog.passiveById.get(id);
      if (n?.is_attr) out.push(n);
    }
    return out;
  }, [catalog, allocated]);

  const attrCounts = useMemo(() => {
    let str = 0;
    let dex = 0;
    let int = 0;
    for (const n of allocatedAttrNodes) {
      const ch = (attrChoiceMap.get(n.id) ?? "str").toLowerCase();
      if (ch === "dex") dex++;
      else if (ch === "int") int++;
      else str++;
    }
    return { str, dex, int };
  }, [allocatedAttrNodes, attrChoiceMap]);

  const setAllAttrNodes = (attr: "str" | "dex" | "int") => {
    const nextChoices: Array<[number, string]> = [
      ...(build.passive_attribute_choices ?? []).filter(
        ([id]) => !allocatedAttrNodes.some((n) => n.id === id),
      ),
      ...allocatedAttrNodes.map((n): [number, string] => [n.id, attr]),
    ];
    setPassiveNodes(build.allocated_passives ?? [], nextChoices);
  };

  const allocatedJewelSockets = useMemo(() => {
    if (!catalog) return [];
    const out: UiPassiveNode[] = [];
    for (const id of allocated) {
      const n = catalog.passiveById.get(id);
      if (n?.kind === "jewel_socket") out.push(n);
    }
    return out;
  }, [catalog, allocated]);

  const handleApplyJewel = async () => {
    if (selectedJewelSocket === null || !jewelDraft.trim()) return;
    const modLocale = /[\u4e00-\u9fff]/.test(jewelDraft)
      ? locale === "zh-TW"
        ? "zh-TW"
        : "zh-CN"
      : "en";
    const decoded = await decodeItemText(jewelDraft.trim(), modLocale, "jewel");
    const slots = decoded.flatMap((d) =>
      d.status === "resolved" ? d.slots : [],
    );
    setJewelSocketPackets(selectedJewelSocket, [
      {
        instance_id: `ui_jewel:${selectedJewelSocket}`,
        domain: { kind: "clipboard", slot: "jewel", locale: modLocale },
        slots,
        provenance: {
          entity_id: `jewel_${selectedJewelSocket}`,
          origin: "authored",
          raw_text: jewelDraft.trim(),
        },
      },
    ]);
    notify(
      t("items.pasteResolved", { count: slots.length }),
      "positive",
    );
  };

  // Heatmap scores map (positive per-point gains only)
  const powerScores = useMemo(() => {
    const map = new Map<number, number>();
    if (!heatmapOn || !powerScan) return map;
    for (const row of powerScan.rows) {
      if (row.perPoint > 0) map.set(row.node.id, row.perPoint);
    }
    return map;
  }, [heatmapOn, powerScan]);

  return (
    <div className="h-full w-full flex flex-col lg:flex-row relative overflow-hidden">
      {/* Main Full-Bleed Passive Tree Canvas Viewport */}
      <div className="flex-1 min-w-0 min-h-0 relative h-full">
        {catalog ? (
          <TreeCanvas
            nodes={catalog.raw.passives}
            passiveById={catalog.passiveById}
            allocated={allocated}
            attrChoiceMap={attrChoiceMap}
            searchMatches={searchMatches}
            powerScores={powerScores}
            plannedRoute={routePlan?.allNodes ?? []}
            className={activeClass?.name}
            activeAscId={activeAscId}
            startNode={activeClass?.start_node}
            cameraCmd={cameraCmd}
            onToggleNode={handleToggleNode}
            onSelectSpecial={(node) => {
              setSidebarOpen(true);
              setSidebarTab("attr");
              if (node.kind === "jewel_socket") {
                setSelectedJewelSocket(node.id);
              }
            }}
            onHoverChange={setHover}
          />
        ) : null}

        {/* Floating Top Overlay: Search + Heatmap + Sidebar Toggle */}
        <div className="absolute top-3 left-3 right-3 pointer-events-none flex flex-wrap items-center justify-between gap-2 z-10">
          <div className="pointer-events-auto flex items-center gap-2 bg-surface/92 backdrop-blur border border-border rounded-app px-2.5 py-1.5 shadow-[var(--shadow-md)]">
            <SearchIcon className="size-3.5 text-muted shrink-0" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t("tree.searchPlaceholder")}
              className="w-48 sm:w-64 bg-transparent text-xs text-fg placeholder:text-muted outline-none"
            />
            {searchMatches.size > 0 ? (
              <Badge variant="primary">{searchMatches.size}</Badge>
            ) : null}
          </div>

          <div className="pointer-events-auto flex items-center gap-1.5 bg-surface/92 backdrop-blur border border-border rounded-app p-1 shadow-[var(--shadow-md)]">
            <Button
              size="sm"
              variant={heatmapOn && powerScores.size > 0 ? "primary" : "ghost"}
              onClick={() => setHeatmapOn((v) => !v)}
            >
              <FlameIcon className="size-3.5" />
              {t("tree.heatmapLabel")}
            </Button>
            <Button
              size="sm"
              variant={sidebarOpen ? "secondary" : "ghost"}
              onClick={() => setSidebarOpen((v) => !v)}
            >
              {sidebarOpen ? (
                <PanelRightCloseIcon className="size-3.5" />
              ) : (
                <PanelRightOpenIcon className="size-3.5" />
              )}
              {t("tree.sidebarToggle")}
            </Button>
          </div>
        </div>

        {/* Floating Hover Node Tooltip */}
        {hover ? (
          <div
            className="pointer-events-none absolute z-20 max-w-xs rounded-app border border-primary/45 bg-surface-overlay/96 backdrop-blur p-3 shadow-[var(--shadow-lg)] space-y-1.5"
            style={{
              left: Math.min(hover.x + 16, 460),
              top: Math.max(56, hover.y - 10),
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold text-primary">
                {localizePassive(hover.node.id)}
              </span>
              {hover.path.length > 0 ? (
                <Badge variant="outline">
                  {t("tree.pathPoints", { count: hover.path.length })}
                </Badge>
              ) : null}
            </div>
            {(hover.node.stats ?? []).length > 0 ? (
              <ul className="m-0 p-0 list-none space-y-0.5 text-[11px] text-fg-subtle">
                {hover.node.stats!.slice(0, 6).map((s, i) => (
                  <li key={i}>{cleanPoeMarkup(s)}</li>
                ))}
              </ul>
            ) : null}
            {hoverDelta && hoverDelta.nodeId === hover.node.id ? (
              <div className="pt-1.5 border-t border-border flex flex-wrap gap-2.5 text-[11px] tabular-nums">
                {Math.abs(hoverDelta.dps) > 0.1 ? (
                  <span
                    className={
                      hoverDelta.dps > 0 ? "text-positive" : "text-negative"
                    }
                  >
                    DPS {formatDelta(hoverDelta.dps, "combined_dps")}
                  </span>
                ) : null}
                {Math.abs(hoverDelta.life) > 0.5 ? (
                  <span
                    className={
                      hoverDelta.life > 0 ? "text-positive" : "text-negative"
                    }
                  >
                    {t("metric.max_life")} {formatDelta(hoverDelta.life, "max_life")}
                  </span>
                ) : null}
                {Math.abs(hoverDelta.ehp) > 0.5 ? (
                  <span
                    className={
                      hoverDelta.ehp > 0 ? "text-positive" : "text-negative"
                    }
                  >
                    EHP {formatDelta(hoverDelta.ehp, "ehp")}
                  </span>
                ) : null}
              </div>
            ) : null}
          </div>
        ) : null}

        {/* Floating Bottom Toolbar: Points + Class/Ascendancy + Camera Controls */}
        <div className="absolute bottom-3 left-3 right-3 pointer-events-none flex flex-wrap items-center justify-between gap-2 z-10">
          <div className="pointer-events-auto flex flex-wrap items-center gap-2 bg-surface/92 backdrop-blur border border-border rounded-app px-3 py-1.5 shadow-[var(--shadow-md)] text-xs">
            <Badge variant="primary">
              {t("tree.allocatedCount", { count: allocated.size })}
            </Badge>

            <select
              aria-label={t("tree.classLabel")}
              value={activeClass?.name ?? "Warrior"}
              onChange={(e) => {
                setClassName(e.target.value);
                setAscendancyName("");
                setCameraCmd((c) => ({ seq: c.seq + 1, kind: "fitBuild" }));
              }}
              className="h-7 rounded-app-sm border border-border bg-bg px-2 text-xs text-fg outline-none cursor-pointer"
            >
              {classes.map((c) => (
                <option key={c.name} value={c.name}>
                  {localizeAscendancy(c.name, c.name)}
                </option>
              ))}
            </select>

            <select
              aria-label={t("tree.ascLabel")}
              value={ascendancyName}
              onChange={(e) => {
                setAscendancyName(e.target.value);
                setCameraCmd((c) => ({
                  seq: c.seq + 1,
                  kind: e.target.value ? "focusAsc" : "fitBuild",
                }));
              }}
              className="h-7 rounded-app-sm border border-border bg-bg px-2 text-xs text-fg outline-none cursor-pointer"
            >
              <option value="">{t("library.ascendancyNone")}</option>
              {(activeClass?.ascendancies ?? []).map((a) => (
                <option key={a.id} value={a.name}>
                  {localizeAscendancy(a.id, a.name)}
                </option>
              ))}
            </select>

            {activeAscId ? (
              <Button
                size="sm"
                variant="outline"
                onClick={() =>
                  setCameraCmd((c) => ({ seq: c.seq + 1, kind: "focusAsc" }))
                }
              >
                <CompassIcon className="size-3.5" />
                {t("tree.focusAsc")}
              </Button>
            ) : null}
          </div>

          <div className="pointer-events-auto flex items-center gap-1.5 bg-surface/92 backdrop-blur border border-border rounded-app p-1 shadow-[var(--shadow-md)]">
            <Button
              size="sm"
              variant="ghost"
              onClick={() =>
                setCameraCmd((c) => ({ seq: c.seq + 1, kind: "fitBuild" }))
              }
            >
              <CrosshairIcon className="size-3.5" />
              {t("tree.fitBuild")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() =>
                setCameraCmd((c) => ({ seq: c.seq + 1, kind: "reset" }))
              }
            >
              <RotateCcwIcon className="size-3.5" />
              {t("tree.resetView")}
            </Button>
            {allocated.size > 0 ? (
              <Button
                size="sm"
                variant="danger"
                onClick={() => {
                  setPassiveNodes([]);
                  setRoutePlan(null);
                  setPowerScan(null);
                }}
              >
                <Trash2Icon className="size-3.5" />
                {t("tree.clearAll")}
              </Button>
            ) : null}
          </div>
        </div>
      </div>

      {/* Draggable Resizer + Collapsible Right Docked Inspector: N-Point Route | Node Power | Attributes & Jewels */}
      {sidebarOpen ? (
        <>
          <ResizeHandle
            side="right"
            width={sideWidth}
            min={TREE_SIDE_MIN}
            max={TREE_SIDE_MAX}
            defaultWidth={TREE_SIDE_DEFAULT}
            label={t("layout.resizeRightSidebar")}
            onChange={handleSideWidth}
          />
          <aside
            style={{ "--tree-side-w": `${sideWidth}px` } as React.CSSProperties}
            className="w-full lg:w-[var(--tree-side-w)] shrink-0 border-t lg:border-t-0 lg:border-l border-border bg-surface flex flex-col max-h-[52dvh] lg:max-h-full lg:h-full overflow-hidden z-10"
          >
          {/* Inspector Sub-Tabs */}
          <div className="shrink-0 flex items-center gap-1 p-2 border-b border-border bg-bg/40">
            {(
              [
                ["route", "tree.tabRoute", RouteIcon],
                ["power", "tree.tabPower", SparklesIcon],
                ["attr", "tree.jewelSelect", GemIcon],
              ] as const
            ).map(([tab, key, Icon]) => (
              <button
                key={tab}
                type="button"
                onClick={() => setSidebarTab(tab)}
                className={
                  sidebarTab === tab
                    ? "flex-1 inline-flex items-center justify-center gap-1.5 h-8 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-semibold cursor-pointer"
                    : "flex-1 inline-flex items-center justify-center gap-1.5 h-8 rounded-app-sm text-xs text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
                }
              >
                <Icon className="size-3.5 shrink-0" />
                <span className="truncate">{t(key)}</span>
              </button>
            ))}
          </div>

          <div className="flex-1 min-h-0 overflow-y-auto p-3.5 space-y-4">
            {/* Shared Metric Selector for Route & Power Tabs */}
            {sidebarTab !== "attr" ? (
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs text-muted">
                  {t("items.targetMetric")}
                </span>
                <select
                  aria-label={t("items.targetMetric")}
                  value={metric}
                  onChange={(e) => setMetric(e.target.value as MetricId)}
                  className="h-7 rounded-app-sm border border-border bg-bg px-2 text-xs text-fg outline-none cursor-pointer"
                >
                  <option value="combined_dps">
                    {t("metric.combined_dps")}
                  </option>
                  <option value="ehp">{t("metric.ehp")}</option>
                  <option value="max_life">{t("metric.max_life")}</option>
                  <option value="max_es">{t("metric.max_es")}</option>
                </select>
              </div>
            ) : null}

            {/* Honest notice if build baseline already has unmodeled stats elsewhere */}
            {sidebarTab !== "attr" &&
            evalReport &&
            !evalReport.complete &&
            evalReport.coverage_gate.unsupported.length > 0 ? (
              <p className="text-[11px] text-warning bg-warning-bg/45 border border-warning/30 rounded-app-sm px-2.5 py-2 m-0 leading-relaxed">
                {t("tree.baselineUnmodeledHint", {
                  count: evalReport.coverage_gate.unsupported.length,
                })}
              </p>
            ) : null}

            {/* TAB 1: Real Multi-Point Budget Route Planner (e.g. Optimal 10 Points!) */}
            {sidebarTab === "route" ? (
              <div className="space-y-3.5">
                <div className="space-y-2">
                  <div className="flex items-center justify-between text-xs">
                    <span className="text-fg-subtle font-medium">
                      {t("tree.budgetLabel")}
                    </span>
                    <div className="flex items-center gap-1">
                      {BUDGET_PRESETS.map((b) => (
                        <button
                          key={b}
                          type="button"
                          onClick={() => setPointBudget(b)}
                          className={
                            pointBudget === b
                              ? "px-2 py-0.5 rounded bg-accent text-accent-fg border border-primary/40 text-xs font-semibold cursor-pointer"
                              : "px-2 py-0.5 rounded border border-border text-xs text-muted hover:text-fg cursor-pointer"
                          }
                        >
                          {b}
                        </button>
                      ))}
                      <input
                        type="number"
                        min={1}
                        max={30}
                        aria-label={t("tree.budgetLabel")}
                        value={pointBudget}
                        onChange={(e) =>
                          setPointBudget(
                            Math.max(1, Math.min(30, Number(e.target.value) || 1)),
                          )
                        }
                        className="w-12 h-6 rounded border border-border bg-bg px-1.5 text-center text-xs tabular-nums"
                      />
                    </div>
                  </div>

                  <Button
                    variant="primary"
                    className="w-full"
                    disabled={routeLoading || !evalReport}
                    onClick={() => void handlePlanMultiPointRoute()}
                  >
                    {routeLoading ? (
                      <LoaderCircleIcon className="size-3.5 animate-spin" />
                    ) : (
                      <RouteIcon className="size-3.5" />
                    )}
                    {routeLoading
                      ? t("tree.routeRunning")
                      : t("tree.routeRun", { count: pointBudget })}
                  </Button>
                </div>

                {!routePlan ? (
                  <p className="text-xs text-muted m-0 leading-relaxed">
                    {t("tree.routeEmpty")}
                  </p>
                ) : (
                  <div className="space-y-3">
                    {/* Projected Gain Summary */}
                    <div className="rounded-app-sm border border-primary/40 bg-accent/45 p-3 space-y-2">
                      <div className="flex items-center justify-between text-xs">
                        <span className="text-fg-subtle">
                          {t("tree.routeTotalGain")} ({routePlan.pointsUsed}/
                          {routePlan.budget})
                        </span>
                        {routePlan.addedUnsupported === 0 ? (
                          <Badge variant="positive">
                            <CheckCircle2Icon className="size-3" />
                            {t("tree.deltaClean")}
                          </Badge>
                        ) : (
                          <Badge variant="warning">
                            <AlertTriangleIcon className="size-3" />
                            {t("tree.addsUnsupported", {
                              count: routePlan.addedUnsupported,
                            })}
                          </Badge>
                        )}
                      </div>
                      <div className="flex items-baseline justify-between tabular-nums">
                        <span className="text-lg font-bold text-primary">
                          {formatDelta(routePlan.totalDelta, routePlan.metric)}
                        </span>
                        <span className="text-xs font-semibold text-positive">
                          {formatPct(routePlan.totalPct)} →{" "}
                          {formatMetricValue(
                            routePlan.metric,
                            routePlan.projectedValue,
                          )}
                        </span>
                      </div>

                      <div className="flex items-center gap-2 pt-1">
                        <Button
                          size="sm"
                          variant="primary"
                          className="flex-1"
                          disabled={routePlan.pointsUsed === 0}
                          onClick={handleApplyRoute}
                        >
                          {t("tree.routeApply", { count: routePlan.pointsUsed })}
                        </Button>
                        <Button
                          size="sm"
                          variant="ghost"
                          onClick={() => setRoutePlan(null)}
                        >
                          {t("tree.routeClear")}
                        </Button>
                      </div>
                    </div>

                    {/* Step-by-Step Route Breakdown */}
                    <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                      {routePlan.steps.map((st, idx) => (
                        <button
                          key={`${st.targetNode.id}-${idx}`}
                          type="button"
                          onClick={() =>
                            setCameraCmd((c) => ({
                              seq: c.seq + 1,
                              kind: "focusNode",
                              nodeId: st.targetNode.id,
                            }))
                          }
                          className="w-full px-3 py-2.5 text-left hover:bg-surface-raised/60 cursor-pointer transition-colors"
                        >
                          <div className="flex items-center justify-between gap-2 text-xs">
                            <span className="font-semibold text-fg truncate">
                              {idx + 1}. {localizePassive(st.targetNode.id)}
                            </span>
                            <Badge variant="outline">
                              {t("tree.pathPoints", { count: st.cost })}
                            </Badge>
                          </div>
                          <div className="mt-1 flex items-center justify-between text-[11px] tabular-nums">
                            <span className="text-positive font-medium">
                              {formatDelta(st.stepDelta, routePlan.metric)}
                            </span>
                            <span className="text-muted">
                              {t("tree.perPoint", {
                                value: formatDelta(st.perPoint, routePlan.metric),
                              })}
                            </span>
                          </div>
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            ) : null}

            {/* TAB 2: Full-Path Node Power Scanner */}
            {sidebarTab === "power" ? (
              <div className="space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <label className="inline-flex items-center gap-1.5 text-xs text-muted cursor-pointer">
                    <input
                      type="checkbox"
                      checked={includeSmall}
                      onChange={(e) => setIncludeSmall(e.target.checked)}
                      className="accent-[var(--primary)]"
                    />
                    <span>{t("tree.includeSmall")}</span>
                  </label>
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={powerLoading || !evalReport}
                    onClick={() => void handleScanNodePower()}
                  >
                    {powerLoading ? (
                      <LoaderCircleIcon className="size-3.5 animate-spin" />
                    ) : (
                      <SparklesIcon className="size-3.5" />
                    )}
                    {powerLoading
                      ? t("tree.powerScanning")
                      : t("tree.powerRun")}
                  </Button>
                </div>

                {powerScan && powerScan.rows.length > 0 ? (
                  <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                    {powerScan.rows.slice(0, 30).map((row) => (
                      <div
                        key={row.node.id}
                        className="p-2.5 space-y-1.5 hover:bg-surface-raised/50 transition-colors"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <button
                            type="button"
                            onClick={() =>
                              setCameraCmd((c) => ({
                                seq: c.seq + 1,
                                kind: "focusNode",
                                nodeId: row.node.id,
                              }))
                            }
                            className="text-xs font-semibold text-fg hover:text-primary truncate text-left cursor-pointer"
                          >
                            {localizePassive(row.node.id)}
                          </button>
                          <div className="flex items-center gap-1.5 shrink-0">
                            <Badge variant="outline">
                              {t("tree.pathPoints", { count: row.cost })}
                            </Badge>
                            <Button
                              size="sm"
                              variant="outline"
                              onClick={() => {
                                const next = new Set(allocated);
                                for (const id of row.path) next.add(id);
                                setPassiveNodes([...next].sort((a, b) => a - b));
                              }}
                            >
                              {t("passives.allocate")}
                            </Button>
                          </div>
                        </div>

                        <div className="flex items-center justify-between gap-2 text-[11px] tabular-nums">
                          <div className="flex items-center gap-2">
                            <span
                              className={
                                row.delta > 0
                                  ? "font-semibold text-positive"
                                  : row.delta < 0
                                    ? "font-semibold text-negative"
                                    : "text-muted"
                              }
                            >
                              {formatDelta(row.delta, powerScan.metric)} (
                              {formatPct(row.pctChange)})
                            </span>
                            <span className="text-muted">
                              {t("tree.perPoint", {
                                value: formatDelta(row.perPoint, powerScan.metric),
                              })}
                            </span>
                          </div>

                          {row.complete ? (
                            <span className="text-positive font-medium">
                              {t("plan.complete")}
                            </span>
                          ) : row.addedUnsupported === 0 ? (
                            <span className="text-positive font-medium">
                              {t("tree.deltaClean")}
                            </span>
                          ) : (
                            <span className="text-warning font-medium">
                              {t("tree.addsUnsupported", {
                                count: row.addedUnsupported,
                              })}
                            </span>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                ) : (
                  <p className="text-xs text-muted m-0">{t("tree.powerDesc")}</p>
                )}
              </div>
            ) : null}

            {/* TAB 3: Batch Attribute Travel Nodes & Allocated Jewel Sockets */}
            {sidebarTab === "attr" ? (
              <div className="space-y-5">
                {/* Batch Attribute Nodes */}
                <div className="space-y-2.5">
                  <div className="text-xs font-semibold text-fg">
                    {t("tree.attrSummary", { count: allocatedAttrNodes.length })}
                  </div>
                  <div className="grid grid-cols-3 gap-2 text-center">
                    {(
                      [
                        ["str", "STR", attrCounts.str, "#ef7a68"],
                        ["dex", "DEX", attrCounts.dex, "#6bc482"],
                        ["int", "INT", attrCounts.int, "#75b9ef"],
                      ] as const
                    ).map(([code, label, count, color]) => (
                      <div
                        key={code}
                        className="rounded-app-sm border border-border bg-bg/60 p-2 space-y-1"
                      >
                        <div
                          className="text-[11px] font-bold"
                          style={{ color }}
                        >
                          {label}
                        </div>
                        <div className="text-sm font-bold text-fg tabular-nums">
                          {count} (+{count * 5})
                        </div>
                        <button
                          type="button"
                          disabled={allocatedAttrNodes.length === 0}
                          onClick={() => setAllAttrNodes(code)}
                          className="w-full py-0.5 rounded bg-surface-raised hover:bg-accent text-[10px] text-fg-subtle hover:text-accent-fg cursor-pointer disabled:opacity-40"
                        >
                          {t("tree.attrSetAll", { attr: label })}
                        </button>
                      </div>
                    ))}
                  </div>

                  {allocatedAttrNodes.length > 0 ? (
                    <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                      {allocatedAttrNodes.map((n) => {
                        const cur = (
                          attrChoiceMap.get(n.id) ?? "str"
                        ).toLowerCase();
                        return (
                          <div
                            key={n.id}
                            className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs"
                          >
                            <button
                              type="button"
                              onClick={() =>
                                setCameraCmd((c) => ({
                                  seq: c.seq + 1,
                                  kind: "focusNode",
                                  nodeId: n.id,
                                }))
                              }
                              className="text-muted hover:text-fg font-mono cursor-pointer"
                            >
                              #{n.id}
                            </button>
                            <div className="flex items-center gap-1">
                              {(["str", "dex", "int"] as const).map((ch) => (
                                <button
                                  key={ch}
                                  type="button"
                                  onClick={() => setAttributeChoice(n.id, ch)}
                                  className={
                                    cur === ch
                                      ? "px-1.5 py-0.5 rounded bg-primary text-primary-fg text-[10px] font-bold uppercase cursor-pointer"
                                      : "px-1.5 py-0.5 rounded border border-border text-[10px] text-muted uppercase hover:text-fg cursor-pointer"
                                  }
                                >
                                  {ch}
                                </button>
                              ))}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : null}
                </div>

                {/* Jewel Sockets */}
                <div className="space-y-2.5 border-t border-border pt-4">
                  <div className="text-xs font-semibold text-fg">
                    {t("tree.jewelSelect")} ({allocatedJewelSockets.length})
                  </div>
                  {allocatedJewelSockets.length === 0 ? (
                    <p className="text-xs text-muted m-0">
                      {t("passives.empty")}
                    </p>
                  ) : (
                    <>
                      <div className="flex flex-wrap gap-1.5">
                        {allocatedJewelSockets.map((sock) => (
                          <button
                            key={sock.id}
                            type="button"
                            onClick={() => {
                              setSelectedJewelSocket(sock.id);
                              setCameraCmd((c) => ({
                                seq: c.seq + 1,
                                kind: "focusNode",
                                nodeId: sock.id,
                              }));
                            }}
                            className={
                              selectedJewelSocket === sock.id
                                ? "px-2.5 py-1 rounded-app-sm border border-primary bg-accent text-accent-fg text-xs font-medium cursor-pointer"
                                : "px-2.5 py-1 rounded-app-sm border border-border bg-bg text-xs text-muted hover:text-fg cursor-pointer"
                            }
                          >
                            #{sock.id}
                          </button>
                        ))}
                      </div>

                      {selectedJewelSocket !== null ? (
                        <div className="space-y-2">
                          <div className="text-xs font-medium text-fg-subtle">
                            {t("tree.jewelSocketTitle", {
                              id: selectedJewelSocket,
                            })}
                          </div>
                          <Textarea
                            rows={4}
                            value={jewelDraft}
                            onValueChange={setJewelDraft}
                            placeholder={t("tree.jewelPasteHint")}
                          />
                          <div className="flex items-center gap-2">
                            <Button
                              size="sm"
                              variant="primary"
                              disabled={!jewelDraft.trim()}
                              onClick={() => void handleApplyJewel()}
                            >
                              {t("items.saveChanges")}
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => {
                                setJewelSocketPackets(selectedJewelSocket, []);
                                setJewelDraft("");
                              }}
                            >
                              {t("items.remove")}
                            </Button>
                          </div>
                        </div>
                      ) : null}
                    </>
                  )}
                </div>
              </div>
            ) : null}
          </div>
        </aside>
        </>
      ) : null}
    </div>
  );
}

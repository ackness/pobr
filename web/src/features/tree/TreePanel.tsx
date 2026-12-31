import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import {
  Columns2Icon,
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  LayersIcon,
  LoaderCircleIcon,
  Maximize2Icon,
  Minimize2Icon,
  PanelRightCloseIcon,
  PanelRightOpenIcon,
  RotateCcwIcon,
  SearchIcon,
  ShieldIcon,
  SigmaIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { clampWidth } from "../../components/shared/ResizeHandle";
import { Badge } from "../../components/ui/Badge";
import { NativeSelect } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import {
  buildSocketLabelMap,
  computeRefundJewelImpact,
  jewelCircle,
  mergeProtectedNodeIds,
  type EquippedRadiusJewelInfo,
  type JewelCircle,
} from "../../engine/jewelRadius";
import { isReward } from "../../engine/questRewards";
import { useBuild } from "../../engine/BuildProvider";
import { coverageCounts } from "../../engine/coverage";
import { isAllocatablePlannerNode, isVisibleTreeNode } from "../../engine/passiveGraph";
import { heroDamageMetric } from "../../engine/presets";
import { useAnalysis, useManualAnalysis } from "../../engine/useAnalysis";
import { CanvasItemPreview } from "../items/ItemPreview";
import { annotatedNodeIds, annotationKey } from "../notes/annotations";
import {
  AnnotationEditorDialog,
  useQuickNoteShortcut,
  type AnnotationEditorTarget,
} from "../notes/AnnotationEditorPopover";
import type { MetricId, TreeRow, TreeScope, UiPassiveNode } from "../../engine/types";
import { useI18n } from "../../i18n";
import { useArtLoadingState } from "../../lib/artAtlas";
import { AllocatedStatsModal } from "./AllocatedStatsModal";
import type { RadiusHighlight } from "./JewelCoverage";
import { useSocketedJewels } from "./JewelEditor";
import type { PowerScanMode } from "./NodePowerPanel";
import { summarizePassivePoints } from "./nodeConstraints";
import { TreeHoverTooltip } from "./TreeHoverTooltip";
import { TreeButton, type TreePreview } from "./TreeOptimizer";
import {
  observeSize,
  TreeCanvas,
  WEAPON_SETS,
  type TreeCameraCommand,
  type TreeCompareOverlaySets,
  type TreeHoverState,
  type TreeWeaponViewMode,
} from "./TreeCanvas";
import { TreeSidebar, type SidebarTab } from "./TreeSidebar";
import {
  clearTreeCompareOverlay,
  consumeTreeSidebarIntent,
  loadSplitLayout,
  readTreeCompareOverlay,
  updateSplitLayout,
  type TreeCompareOverlay,
} from "../compare/compareSnapshot";

const cameraActions = [
  ["fitBuild", "tree.fitBuild", CrosshairIcon],
  ["reset", "tree.resetView", RotateCcwIcon],
  ["focusAsc", "tree.focusAsc", CompassIcon],
] as const;
const emptyPath: number[] = [];
const HOVER_METRICS: MetricId[] = [
  "combined_dps", "minion_dps", "max_life", "max_es", "max_mana",
  "ehp", "mana_regen", "crit_chance", "crit_mult", "ignite_dps",
];

const toolbar = "absolute inset-x-2 pointer-events-none flex flex-wrap items-center justify-between gap-1 z-10";
const controls = "surface-overlay pointer-events-auto flex items-center bg-surface/92 backdrop-blur";
const selectStyle = "cursor-pointer [--control-h:1.75rem]";
const toggleStyle = "inline-flex items-center gap-1.5 rounded-app-sm cursor-pointer text-muted hover:text-fg hover:bg-surface-raised aria-pressed:bg-accent aria-pressed:text-accent-fg aria-pressed:border aria-pressed:border-primary/40 aria-pressed:font-semibold";

const TREE_SIDE_STORAGE_KEY = "pobr.treeSideWidth.v1";
const TREE_SIDE_COLLAPSED_STORAGE_KEY = "pobr.treeSideCollapsed.v1";
const TREE_PROTECTED_NODES_KEY = "pobr.treeProtectedNodes.v1";
const TREE_SIDE_DEFAULT = 396;
const TREE_JEWEL_SPLIT_WIDTH = 460;
const TREE_SIDE_MIN = 280;
const TREE_SIDE_MAX = 640;

function readProtectedNodesMap(): Record<string, number[]> {
  try {
    const raw = window.localStorage.getItem(TREE_PROTECTED_NODES_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const out: Record<string, number[]> = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (!Array.isArray(value)) continue;
      const clean = mergeProtectedNodeIds(
        value.filter((v): v is number => typeof v === "number"),
      );
      if (clean.length) out[key] = clean;
    }
    return out;
  } catch {
    return {};
  }
}

function readStoredProtectedNodes(stageKey: string): number[] {
  return readProtectedNodesMap()[stageKey] ?? [];
}

function writeStoredProtectedNodes(stageKey: string, ids: readonly number[]): void {
  try {
    const map = readProtectedNodesMap();
    const clean = mergeProtectedNodeIds(ids);
    if (clean.length) map[stageKey] = clean;
    else delete map[stageKey];
    window.localStorage.setItem(TREE_PROTECTED_NODES_KEY, JSON.stringify(map));
  } catch {
    // Storage may be disabled.
  }
}

const KIND_PRIORITY: Record<UiPassiveNode["kind"], number> = {
  keystone: 0,
  notable: 1,
  jewel_socket: 2,
  ascendancy_start: 3,
  class_start: 4,
  normal: 5,
};

function readStoredTreeSideWidth(): number {
  try {
    const raw = Number(window.localStorage.getItem(TREE_SIDE_STORAGE_KEY));
    if (Number.isFinite(raw) && raw > 0) return clampWidth(raw, TREE_SIDE_MIN, TREE_SIDE_MAX);
  } catch {
    // Storage may be disabled.
  }
  return TREE_SIDE_DEFAULT;
}

function readStoredTreeSideCollapsed(): boolean {
  try {
    return window.localStorage.getItem(TREE_SIDE_COLLAPSED_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

export function TreePanel() {
  const { t } = useI18n();
  const {
    routeIntent,
    consumeRouteIntent,
    treeFullscreen,
    setTreeFullscreen,
    build, catalog, evalReport, activeClass: selectedClass, activeAsc, setAscendancyName, setClassName,
    localizePassive, localizeAscendancy, translateMod, translateName, displayPacks,
    stageKey, stageAnnotations, weaponSetNodes, activeWeaponSet, setPassiveNodes,
    evalBatch, planTree, previewWhatIf, notify,
  } = useBuild();

  const [search, setSearch] = useState("");
  const [searchListOpen, setSearchListOpen] = useState(true);
  const [treeJewelSplit, setTreeJewelSplit] = useState(() => loadSplitLayout().treeJewelSplit);
  const [mobileSplitPane, setMobileSplitPane] = useState<"tree" | "jewels">("tree");
  const [compareOverlay, setCompareOverlay] = useState<TreeCompareOverlay | null>(() =>
    readTreeCompareOverlay(),
  );
  const [sidebarOpen, setSidebarOpen] = useState(() => {
    if (loadSplitLayout().treeJewelSplit) return true;
    const desktop = window.matchMedia?.("(min-width: 64rem)").matches ?? true;
    return desktop ? !readStoredTreeSideCollapsed() : false;
  });
  const [preferredWidth, setPreferredWidth] = useState(readStoredTreeSideWidth);
  const handleSidebarOpen = useCallback((next: boolean) => {
    setSidebarOpen(next);
    if (!next) {
      setTreeJewelSplit(false);
      updateSplitLayout({ treeJewelSplit: false });
    }
    try {
      window.localStorage.setItem(TREE_SIDE_COLLAPSED_STORAGE_KEY, String(!next));
    } catch {
      // Storage may be disabled.
    }
  }, []);
  const [sidebarTab, setSidebarTab] = useState<SidebarTab>(() =>
    loadSplitLayout().treeJewelSplit ? "attr" : "route",
  );
  const handleSidebarTabChange = useCallback((next: SidebarTab) => {
    setSidebarTab(next);
    if (next !== "attr") {
      setTreeJewelSplit(false);
      updateSplitLayout({ treeJewelSplit: false });
    }
  }, []);
  const toggleTreeJewelSplit = useCallback(() => {
    setTreeJewelSplit((prev) => {
      const next = !prev;
      updateSplitLayout({ treeJewelSplit: next });
      if (next) {
        setSidebarOpen(true);
        setSidebarTab("attr");
        setMobileSplitPane("jewels");
      }
      return next;
    });
  }, []);
  const [sideLimit, setSideLimit] = useState(TREE_SIDE_MAX);
  const effectiveSideWidth = treeJewelSplit
    ? Math.min(Math.max(preferredWidth, TREE_JEWEL_SPLIT_WIDTH), sideLimit)
    : Math.min(preferredWidth, sideLimit);
  const sideWidth = effectiveSideWidth;
  const measurePanel = useCallback((panel: HTMLDivElement | null) => observeSize(panel, ({ width }) => {
    setSideLimit(clampWidth(width - 320, TREE_SIDE_MIN, TREE_SIDE_MAX));
  }), []);

  const sidebarBeforeFullscreen = useRef<boolean | null>(null);
  const toggleTreeFullscreen = useCallback(() => {
    setTreeFullscreen((prev) => {
      const next = !prev;
      if (next) {
        sidebarBeforeFullscreen.current = sidebarOpen;
        setSidebarOpen(false);
      } else if (sidebarBeforeFullscreen.current !== null) {
        setSidebarOpen(sidebarBeforeFullscreen.current);
        sidebarBeforeFullscreen.current = null;
      }
      return next;
    });
  }, [setTreeFullscreen, sidebarOpen]);

  useEffect(() => {
    if (!treeFullscreen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [role="dialog"]')) return;
      setTreeFullscreen(false);
      if (sidebarBeforeFullscreen.current !== null) {
        setSidebarOpen(sidebarBeforeFullscreen.current);
        sidebarBeforeFullscreen.current = null;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [treeFullscreen, setTreeFullscreen]);

  const handleSideWidth = (next: number) => {
    setPreferredWidth(next);
    try {
      window.localStorage.setItem(TREE_SIDE_STORAGE_KEY, String(next));
    } catch {
      // Resizing still works when storage is disabled.
    }
  };

  const [heatmapOn, setHeatmapOn] = useState(true);
  const [weaponView, setWeaponView] = useState<TreeWeaponViewMode>("all");
  const [exclusiveOnly, setExclusiveOnly] = useState(false);
  const [includeSmall, setIncludeSmall] = useState(false);
  const [powerMode, setPowerMode] = useState<PowerScanMode>("untaken");
  const [maxPowerPoints, setMaxPowerPoints] = useState<number | null>(null);
  const [autoRunPower, setAutoRunPower] = useState(false);
  const [statsModalOpen, setStatsModalOpen] = useState(false);
  const [radiusHighlight, setRadiusHighlight] = useState<RadiusHighlight | null>(null);
  const [selectedMetric, setMetric] = useState<MetricId>();
  const gate = evalReport?.coverage_gate;
  const { total: issues } = coverageCounts(gate);
  const metric = selectedMetric ?? heroDamageMetric(evalReport);

  const [cameraCmd, setCameraCmd] = useState<TreeCameraCommand>({ kind: "fitBuild" });
  const [hover, setHover] = useState<TreeHoverState | null>(null);
  const [preview, setPreview] = useState<TreePreview | null>(null);
  const [quickNoteTarget, setQuickNoteTarget] = useState<AnnotationEditorTarget | null>(null);
  const focusNode = useCallback((nodeId: number, radius?: number) => {
    setCameraCmd({ kind: "focusNode", nodeId, radius });
  }, []);

  const allocated = useMemo(() => new Set(build.allocated_passives), [build.allocated_passives]);
  const [protectedState, setProtectedState] = useState<{ key: string; ids: number[] }>(() => ({
    key: stageKey,
    ids: readStoredProtectedNodes(stageKey),
  }));
  const storedProtectedIds =
    protectedState.key === stageKey ? protectedState.ids : readStoredProtectedNodes(stageKey);
  if (protectedState.key !== stageKey) {
    setProtectedState({ key: stageKey, ids: storedProtectedIds });
  }
  const activeProtectedSet = useMemo(() => {
    const set = new Set<number>();
    for (const id of storedProtectedIds) {
      if (allocated.has(id)) set.add(id);
    }
    return set;
  }, [storedProtectedIds, allocated]);

  const toggleProtectedNode = useCallback((id: number) => {
    const wasProtected = activeProtectedSet.has(id);
    const next = wasProtected
      ? storedProtectedIds.filter((entry) => entry !== id)
      : mergeProtectedNodeIds(storedProtectedIds, [id]);
    setProtectedState({ key: stageKey, ids: next });
    writeStoredProtectedNodes(stageKey, next);
    notify(
      t(wasProtected ? "tree.protectedRemoved" : "tree.protectedAdded", {
        name: localizePassive(id),
      }),
      "info",
    );
  }, [activeProtectedSet, storedProtectedIds, stageKey, notify, t, localizePassive]);

  const clearProtectedNodes = useCallback(() => {
    setProtectedState({ key: stageKey, ids: [] });
    writeStoredProtectedNodes(stageKey, []);
  }, [stageKey]);

  const altKeyRef = useRef(false);
  const filledSockets = useSocketedJewels();
  const annotatedNodes = useMemo(() => annotatedNodeIds(stageAnnotations), [stageAnnotations]);
  const hoveredJewel = hover?.node.kind === "jewel_socket" ? filledSockets.get(hover.node.id) : undefined;
  const hoveredAnnotation = hover
    ? hover.node.kind === "jewel_socket"
      ? (stageAnnotations[annotationKey("jewel", hover.node.id)] ??
        stageAnnotations[annotationKey("passive", hover.node.id)])
      : stageAnnotations[annotationKey("passive", hover.node.id)]
    : undefined;
  const selection = useMemo(() => {
    const attributes = ([
      ["str", "#ef7a68", "var(--color-str)"],
      ["dex", "#6bc482", "var(--color-dex)"],
      ["int", "#75b9ef", "var(--color-int)"],
    ] as const).map(([code, color, cssColor]) => ({
      code, color, cssColor, label: t(`attr.${code}`), short: t(`attr.${code}Short`), count: 0,
    }));
    const choices = new Map(build.passive_attribute_choices);
    const attributeFor = (id: number) => {
      const code = choices.get(id)?.toLowerCase();
      return attributes.find((attr) => attr.code === code) ?? attributes[0];
    };
    const rewards: number[] = [];
    const attrNodes = new Map<number, string>();
    const sockets: UiPassiveNode[] = [];
    for (const id of allocated) {
      const node = catalog?.passiveById.get(id);
      if (isReward(id)) rewards.push(id);
      if (node?.kind === "jewel_socket") sockets.push(node);
      if (node?.is_attr) {
        const attr = attributeFor(id);
        attr.count++;
        attrNodes.set(id, attr.code);
      }
    }
    for (const id of filledSockets.keys()) {
      if (allocated.has(id)) continue;
      const node = catalog?.passiveById.get(id);
      if (node?.kind === "jewel_socket") sockets.push(node);
    }
    return { rewards, attrNodes, attributes, attributeFor, sockets };
  }, [allocated, catalog, build.passive_attribute_choices, filledSockets, t]);
  const { rewards, attrNodes, attributes, attributeFor, sockets } = selection;
  const pointSummary = useMemo(
    () => summarizePassivePoints(allocated, catalog),
    [allocated, catalog],
  );
  const treeCount = pointSummary.totalSpent;
  const hasAllocatedNodes = allocated.size - rewards.length > 0;
  const hasPointBonuses =
    pointSummary.freeNodes > 0 ||
    pointSummary.grantedPassivePoints > 0 ||
    pointSummary.weaponPassivePoints > 0;
  const socketLabels = useMemo(
    () =>
      catalog
        ? buildSocketLabelMap(catalog.raw.passives, localizePassive, (name) => t("tree.socketNear", { name }))
        : new Map<number, string>(),
    [catalog, localizePassive, t],
  );

  const openNodeAnnotation = useCallback(
    (node: UiPassiveNode) => {
      if (node.kind === "class_start" || node.kind === "ascendancy_start") return false;
      const isJewel = node.kind === "jewel_socket";
      setHover(null);
      setQuickNoteTarget({
        targetKey: annotationKey(isJewel ? "jewel" : "passive", node.id),
        targetLabel: isJewel
          ? (socketLabels.get(node.id) ?? t("tree.socketFallback", { id: node.id }))
          : localizePassive(node.id),
        targetKindLabel: t(isJewel ? "notes.kindJewel" : "notes.kindPassive"),
      });
      return true;
    },
    [socketLabels, localizePassive, t],
  );

  useQuickNoteShortcut(
    () => {
      if (!hover) return false;
      return openNodeAnnotation(hover.node);
    },
    Boolean(hover) && !quickNoteTarget,
  );

  const classes = catalog?.raw.classes ?? [];
  const activeClass = selectedClass ?? classes[0];
  const activeAscId = activeAsc?.id;
  const classOption = ({ name, id = name }: { name: string; id?: string }) => (
    <option key={id} value={name}>{localizeAscendancy(id, name)}</option>
  );

  const visibleNodes = useMemo(
    () => catalog?.raw.passives.filter((node) => isVisibleTreeNode(node, activeAscId)) ?? [],
    [catalog, activeAscId],
  );
  const searchLabel = t("tree.searchPlaceholder");
  const { searchMatches, searchHits } = useMemo(() => {
    const q = search.trim().toLowerCase();
    const set = new Set<number>();
    const hits: UiPassiveNode[] = [];
    if (!q) return { searchMatches: set, searchHits: hits };
    const matches = (text: string) => text.toLowerCase().includes(q);
    for (const node of visibleNodes) {
      if (
        matches(localizePassive(node.id)) ||
        matches(node.name) ||
        node.stats?.some((s) => matches(s) || matches(translateMod(s)))
      ) {
        set.add(node.id);
        hits.push(node);
      }
    }
    hits.sort(
      (a, b) =>
        KIND_PRIORITY[a.kind] - KIND_PRIORITY[b.kind] ||
        Number(allocated.has(b.id)) - Number(allocated.has(a.id)) ||
        localizePassive(a.id).localeCompare(localizePassive(b.id)),
    );
    return { searchMatches: set, searchHits: hits };
  }, [search, visibleNodes, localizePassive, translateMod, allocated]);

  const focusedId = cameraCmd.kind === "focusNode" ? cameraCmd.nodeId : undefined;
  const focusMatch = (backwards: boolean) => {
    const ids = searchHits.map((n) => n.id);
    if (!ids.length) return;
    const index = focusedId == null ? -1 : ids.indexOf(focusedId);
    const next = backwards ? (index <= 0 ? ids.length - 1 : index - 1) : (index + 1) % ids.length;
    focusNode(ids[next]!);
  };

  const scope = useMemo<TreeScope>(() => ({
    class_starts: visibleNodes.filter((n) => n.kind === "class_start").map((n) => n.id),
    start_node: activeClass?.start_node,
    ascendancy_start: activeAscId
      ? visibleNodes.find((n) => n.asc === activeAscId && n.kind === "ascendancy_start")?.id
      : undefined,
    weapon_sets: weaponSetNodes,
    protected_ids: mergeProtectedNodeIds(filledSockets.keys(), activeProtectedSet),
  }), [visibleNodes, activeClass, activeAscId, weaponSetNodes, filledSockets, activeProtectedSet]);

  const loadPaths = useMemo(() => catalog
    ? (signal: AbortSignal) => planTree({ mode: "paths", scope }, signal)
    : null, [catalog, planTree, scope]);
  const { data: result, error: pathError } = useAnalysis(loadPaths);
  const graph = result?.mode === "paths" ? result : null;
  const bridgesSet = useMemo(() => new Set(graph?.bridges ?? []), [graph]);

  const untakenPowerQuery = useMemo(() => {
    if (!catalog) return null;
    return async (signal: AbortSignal): Promise<TreeRow[]> => {
      const res = await planTree({ mode: "power", scope, metric, include_small: includeSmall }, signal);
      return res.mode === "power" ? res.rows : [];
    };
  }, [catalog, scope, planTree, metric, includeSmall]);

  // Keep taken-notable scans independent of `activeProtectedSet` so toggling protection
  // updates the row's Protected badge in place instead of wiping the active scan.
  const takenPowerQuery = useMemo(() => {
    if (!catalog) return null;
    const base = evalReport?.metrics[metric];
    if (base == null) return null;
    const takenNotables = visibleNodes.filter(
      (n) => allocated.has(n.id) && !isReward(n.id) && n.kind === "notable",
    );
    return async (signal: AbortSignal): Promise<TreeRow[]> => {
      if (!takenNotables.length) return [];
      const patches = takenNotables.map((n) => [{ op: "deallocate_passive" as const, graph_id: n.id }]);
      const batch = await evalBatch(patches, [metric], signal);
      if (batch) {
        return takenNotables.map((node, idx) => {
          const after = batch.values[idx] ?? base;
          const delta = after - base;
          const pct_change = Math.abs(base) > 1e-6 ? (delta / Math.abs(base)) * 100 : 0;
          return {
            ids: [node.id],
            delta,
            per_point: delta,
            pct_change,
            complete: batch.complete[idx] ?? true,
            added_unsupported: batch.added_unsupported_counts[idx] ?? 0,
          };
        });
      }
      const rows: TreeRow[] = [];
      for (const node of takenNotables) {
        if (signal.aborted) break;
        const report = await previewWhatIf([{ op: "deallocate_passive", graph_id: node.id }], [metric], signal);
        const delta = report.deltas.find((d) => d.metric === metric)?.delta ?? 0;
        const pct_change = Math.abs(base) > 1e-6 ? (delta / Math.abs(base)) * 100 : 0;
        rows.push({
          ids: [node.id],
          delta,
          per_point: delta,
          pct_change,
          complete: report.complete,
          added_unsupported: 0,
        });
      }
      return rows;
    };
  }, [catalog, evalReport, metric, visibleNodes, allocated, evalBatch, previewWhatIf]);

  const powerQuery = powerMode === "untaken" ? untakenPowerQuery : takenPowerQuery;

  const { data: powerScan, run: scanPower, pending: powerLoading, error: powerError } = useManualAnalysis(powerQuery);
  const scanNodes = useCallback(() => {
    setHeatmapOn(true);
    void scanPower();
  }, [scanPower]);

  useEffect(() => {
    if (!autoRunPower || !powerQuery || !evalReport) return;
    const timer = window.setTimeout(() => {
      setHeatmapOn(true);
      void scanPower();
    }, 120);
    return () => window.clearTimeout(timer);
  }, [autoRunPower, powerQuery, evalReport, scanPower]);

  const filteredPowerScan = useMemo(() => {
    if (!powerScan) return [];
    if (powerMode !== "untaken" || maxPowerPoints == null) return powerScan;
    return powerScan.filter((row) => row.ids.length <= maxPowerPoints);
  }, [powerScan, powerMode, maxPowerPoints]);

  const heatmap = useMemo(() => {
    const scores = new Map<number, number>();
    const ranks = new Map<number, number>();
    const pcts = new Map<number, number>();
    const ordered = powerMode === "taken_notables"
      ? [...filteredPowerScan].sort((a, b) => Math.abs(b.delta) - Math.abs(a.delta))
      : filteredPowerScan;
    for (const row of ordered) {
      const id = row.ids.at(-1)!;
      const magnitude = powerMode === "taken_notables" ? Math.abs(row.delta) : row.per_point;
      if (magnitude <= 0) continue;
      scores.set(id, magnitude);
      pcts.set(id, row.pct_change);
      if (ranks.size < 15) ranks.set(id, ranks.size + 1);
    }
    return { scores, ranks, pcts };
  }, [filteredPowerScan, powerMode]);
  const showHeatmap = heatmapOn && heatmap.scores.size > 0;

  const pathFor = (node?: UiPassiveNode) => {
    if (!node || !graph || allocated.has(node.id) || !isAllocatablePlannerNode(node, activeAscId)) return null;
    return graph.paths[node.id] ?? emptyPath;
  };
  const hoverPath = pathFor(hover?.node) ?? emptyPath;
  const hoverDeltaMode: "allocate" | "remove" | null = useMemo(() => {
    if (!hover || !evalReport || hoveredJewel) return null;
    if (hoverPath.length > 0) return "allocate";
    const node = hover.node;
    if (
      allocated.has(node.id) &&
      !isReward(node.id) &&
      node.kind !== "class_start" &&
      node.kind !== "ascendancy_start"
    ) return "remove";
    return null;
  }, [hover, evalReport, hoveredJewel, hoverPath.length, allocated]);

  const hoverRequest = useMemo(() => {
    if (!hover || !hoverDeltaMode) return null;
    const patches =
      hoverDeltaMode === "allocate"
        ? hoverPath.map((graph_id) => ({ op: "allocate_passive" as const, graph_id }))
        : [{ op: "deallocate_passive" as const, graph_id: hover.node.id }];
    return (signal: AbortSignal) => previewWhatIf(patches, HOVER_METRICS, signal);
  }, [hover, hoverDeltaMode, hoverPath, previewWhatIf]);
  const { data: hoverDelta, run: previewHover } = useManualAnalysis(hoverRequest);
  useEffect(() => {
    if (!hoverRequest) return;
    const timer = window.setTimeout(previewHover, 65);
    return () => window.clearTimeout(timer);
  }, [hoverRequest, previewHover]);

  const circles = useMemo(() => {
    const areas = new Map<number, JewelCircle>();
    for (const socket of sockets) {
      const item = filledSockets.get(socket.id);
      if (!catalog || !item || !allocated.has(socket.id)) continue;
      const isUnique =
        item.rarity === "UNIQUE" ||
        Boolean(item.storedJewel?.uniqueRadius) ||
        Boolean(build.unique_radius_jewel_sockets?.includes(socket.id));
      const area = jewelCircle(socket, item.rawText, catalog.raw, displayPacks, { allocated, isUnique });
      if (area) areas.set(socket.id, area);
    }
    return areas;
  }, [sockets, filledSockets, allocated, catalog, displayPacks, build.unique_radius_jewel_sockets]);

  const equippedRadiusJewels = useMemo<EquippedRadiusJewelInfo[]>(() => {
    const list: EquippedRadiusJewelInfo[] = [];
    for (const [sid, circle] of circles) {
      const item = filledSockets.get(sid);
      const name = item ? translateName(item.title) : (socketLabels.get(sid) ?? `#${sid}`);
      list.push({
        socketId: sid,
        name,
        circle,
        rawText: item?.rawText,
      });
    }
    return list;
  }, [circles, filledSockets, translateName, socketLabels]);

  const getRefundJewelImpact = useCallback(
    (removedIds: readonly number[]) => {
      if (!catalog || !removedIds.length || !equippedRadiusJewels.length) return [];
      return computeRefundJewelImpact({
        removedIds,
        passives: catalog.raw.passives,
        allocated,
        equippedRadiusJewels,
        jewelRadii: catalog.raw.jewel_radii,
        weaponSetNodes,
        activeWeaponSet,
      });
    },
    [catalog, allocated, equippedRadiusJewels, weaponSetNodes, activeWeaponSet],
  );

  const hoverRefundImpact = useMemo(
    () => (hover && hoverDeltaMode === "remove" ? getRefundJewelImpact([hover.node.id]) : []),
    [hover, hoverDeltaMode, getRefundJewelImpact],
  );

  const [socketChoice, selectSocket] = useState(sockets[0]?.id);
  const socketId = (sockets.find((socket) => socket.id === socketChoice) ?? sockets[0])?.id;
  if (socketId !== socketChoice) selectSocket(socketId);
  const selectedCircle = socketId == null ? undefined : circles.get(socketId);
  const jewel = socketId == null ? undefined : filledSockets.get(socketId);
  const rawJewel = jewel ? jewel.rawText || [...jewel.implicits, ...jewel.explicits].join("\n") : "";
  const [draft, setDraft] = useState<{ socketId: number; rawJewel: string; text: string }>();
  if (draft && (draft.socketId !== socketId || draft.rawJewel !== rawJewel)) setDraft(undefined);
  const [compared, setComparison] = useState<{ source?: JewelCircle; area: JewelCircle } | null>(null);
  if (compared && (compared.source !== selectedCircle || sidebarTab !== "attr")) setComparison(null);
  const comparison = compared?.area ?? null;
  const focusSocket = (id: number, area = circles.get(id)) => {
    selectSocket(id);
    const source = circles.get(id);
    setComparison(source && area && area !== source ? { source, area } : null);
    focusNode(area?.center.id ?? id, area?.radius);
  };
  const previewCandidateCircle = (area: JewelCircle) => {
    setComparison(area !== selectedCircle ? { source: selectedCircle, area } : null);
    focusNode(area.center.id, area.radius);
  };

  useEffect(() => {
    const intent = consumeTreeSidebarIntent();
    if (intent) {
      setSidebarOpen(true);
      setSidebarTab(intent);
      if (intent === "attr") setMobileSplitPane("jewels");
    }
    const storedOverlay = readTreeCompareOverlay();
    if (storedOverlay) setCompareOverlay(storedOverlay);
  }, [routeIntent.seq]);

  const compareOverlaySets = useMemo<TreeCompareOverlaySets | null>(() => {
    if (!compareOverlay) return null;
    return {
      added: new Set(compareOverlay.added),
      removed: new Set(compareOverlay.removed),
    };
  }, [compareOverlay]);

  const dismissCompareOverlay = useCallback(() => {
    clearTreeCompareOverlay();
    setCompareOverlay(null);
  }, []);

  useEffect(() => {
    if (routeIntent.route !== "tree" || !catalog) return;
    if (!consumeRouteIntent(routeIntent.seq)) return;
    const { socket, node } = routeIntent.params;
    if (socket !== undefined) {
      const target = visibleNodes.find((n) => n.id === socket) ?? catalog.passiveById.get(socket);
      if (target) {
        setSidebarOpen(true);
        setSidebarTab("attr");
        setMobileSplitPane("jewels");
        selectSocket(socket);
        setComparison(null);
        focusNode(socket, circles.get(socket)?.radius);
      }
      return;
    }
    if (node !== undefined && visibleNodes.some((n) => n.id === node)) {
      focusNode(node);
    }
  }, [routeIntent, consumeRouteIntent, visibleNodes, catalog, circles, focusNode]);

  const applyNodes = ({ added = [], removed = [] }: Partial<TreePreview>) => {
    const keep = new Set(allocated);
    for (const id of removed) keep.delete(id);
    setPassiveNodes([...keep, ...added]);
  };
  const jewelSection = useRef<HTMLDivElement>(null);
  const attributeSection = useRef<HTMLDivElement>(null);
  const refundNode = (id: number) => {
    if (!graph) return;
    if (activeProtectedSet.has(id)) return notify(t("tree.protectedCannotRefund"), "warning");
    if (graph.bridges.includes(id)) return notify(t("tree.bridge"), "warning");
    applyNodes({ removed: [id] });
  };
  const selectedSocketPath = socketId == null ? null : pathFor(catalog?.passiveById.get(socketId));
  const selectNode = (node: UiPassiveNode) => {
    if (node.kind === "class_start" || node.kind === "ascendancy_start") return;
    if (altKeyRef.current && allocated.has(node.id)) {
      toggleProtectedNode(node.id);
      return;
    }
    if (node.kind === "jewel_socket") {
      if (!allocated.has(node.id)) {
        const path = pathFor(node);
        if (path?.length) return applyNodes({ added: path });
        if (!filledSockets.has(node.id)) {
          if (path) notify(t("tree.noPath"), "warning");
          return;
        }
      }
      setSidebarOpen(true);
      setSidebarTab("attr");
      setMobileSplitPane("jewels");
      setComparison(null);
      selectSocket(node.id);
      requestAnimationFrame(() => jewelSection.current?.scrollIntoView({ block: "start" }));
      return;
    }
    if (!allocated.has(node.id)) {
      const path = pathFor(node);
      if (!path) return;
      if (!path.length) return notify(t("tree.noPath"), "warning");
      return applyNodes({ added: path });
    }
    if (node.is_attr) {
      setSidebarOpen(true);
      setSidebarTab("attr");
      requestAnimationFrame(() => attributeSection.current?.scrollIntoView({ block: "start" }));
      return;
    }
    refundNode(node.id);
  };

  const hasWeapons = weaponSetNodes.some((nodes) => nodes.length);
  const hasThird = weaponSetNodes[2].length > 0;
  const weaponViewMode = !hasWeapons || (weaponView === 3 && !hasThird) ? "all" : weaponView;
  const artLoading = useArtLoadingState();

  return (
    <div
      ref={measurePanel}
      className={cn(
        "h-full w-full flex flex-col overflow-hidden",
        treeJewelSplit && sidebarOpen ? "md:flex-row" : "min-[35rem]:flex-row",
      )}
    >
      {treeJewelSplit && sidebarOpen ? (
        <div
          role="tablist"
          aria-label={t("split.treeJewelToggle")}
          className="md:hidden shrink-0 flex items-center gap-1 p-1.5 border-b border-border bg-surface text-xs z-20"
        >
          <PlainButton
            role="tab"
            aria-selected={mobileSplitPane === "tree"}
            aria-pressed={mobileSplitPane === "tree"}
            onClick={() => setMobileSplitPane("tree")}
            className={cn(toggleStyle, "flex-1 justify-center h-8 px-2")}
          >
            {t("split.paneTree")}
          </PlainButton>
          <PlainButton
            role="tab"
            aria-selected={mobileSplitPane === "jewels"}
            aria-pressed={mobileSplitPane === "jewels"}
            onClick={() => setMobileSplitPane("jewels")}
            className={cn(toggleStyle, "flex-1 justify-center h-8 px-2")}
          >
            {t("split.paneJewels", { count: sockets.length })}
          </PlainButton>
        </div>
      ) : null}

      <div
        className={cn(
          "@container flex-1 min-w-0 min-h-0 relative h-full",
          treeJewelSplit && sidebarOpen && mobileSplitPane === "jewels" && "max-md:hidden",
        )}
        onPointerDownCapture={(e) => {
          altKeyRef.current = e.altKey;
        }}
        onPointerUpCapture={(e) => {
          altKeyRef.current = e.altKey;
        }}
      >
        {catalog ? (
          <TreeCanvas
            visibleNodes={visibleNodes}
            allocated={allocated}
            paths={graph?.paths}
            hover={hover}
            hoverPath={hoverPath}
            attributeFor={attributeFor}
            searchMatches={searchMatches}
            heatmap={showHeatmap ? heatmap : undefined}
            preview={preview}
            compareOverlay={compareOverlaySets}
            weaponSetNodes={weaponSetNodes}
            weaponViewMode={weaponViewMode}
            exclusiveOnly={hasWeapons && exclusiveOnly}
            filledSockets={filledSockets}
            annotatedNodes={annotatedNodes}
            circles={circles}
            comparison={comparison}
            radiusHighlight={sidebarTab === "attr" ? radiusHighlight : null}
            bridges={bridgesSet}
            activeClass={activeClass}
            activeAscId={activeAscId}
            cameraCmd={cameraCmd}
            onSelect={selectNode}
            onHoverChange={setHover}
            onNodeContextMenu={openNodeAnnotation}
          />
        ) : (
          <div
            role="status"
            aria-live="polite"
            className="absolute inset-0 flex items-center justify-center bg-bg/90 p-6"
          >
            <div className="surface-card flex flex-col items-center gap-3 px-6 py-5 text-center max-w-xs">
              <div className="relative flex size-10 items-center justify-center rounded-full border border-primary/30 bg-accent/40">
                <LoaderCircleIcon className="size-5 text-primary motion-safe:animate-spin" aria-hidden="true" />
              </div>
              <div className="space-y-1">
                <p className="text-sm font-semibold text-fg">{t("tree.loadingTitle")}</p>
                <p className="text-xs text-muted leading-relaxed">{t("tree.loadingDesc")}</p>
              </div>
            </div>
          </div>
        )}

        {catalog && artLoading.loading ? (
          <div
            role="status"
            aria-live="polite"
            className="surface-overlay pointer-events-none absolute bottom-14 left-1/2 -translate-x-1/2 z-10 inline-flex items-center gap-2 rounded-app-sm border border-border bg-surface/92 px-3 py-1.5 text-xs text-fg-subtle backdrop-blur tabular-nums"
          >
            <LoaderCircleIcon className="size-3.5 text-primary motion-safe:animate-spin shrink-0" aria-hidden="true" />
            <span>
              {artLoading.total > 0
                ? t("tree.loadingArtProgress", { loaded: artLoading.loaded, total: artLoading.total })
                : t("tree.loadingArt")}
            </span>
          </div>
        ) : null}

        {pathError || powerError ? <p role="alert" className="absolute top-16 left-3 text-warning">{t("tree.planError")}</p> : null}

        {compareOverlay ? (
          <div
            role="status"
            className="surface-overlay pointer-events-auto absolute top-14 left-1/2 -translate-x-1/2 z-20 flex flex-wrap items-center gap-2 rounded-app-sm border border-primary/40 bg-surface/94 px-3 py-1.5 text-xs backdrop-blur max-w-[calc(100%-1rem)]"
          >
            <LayersIcon className="size-3.5 text-primary shrink-0" aria-hidden="true" />
            <span className="font-medium text-fg truncate max-w-[16rem] sm:max-w-[24rem]">
              {t("tree.compareOverlayBanner", { label: compareOverlay.label })}
            </span>
            <span className="inline-flex items-center gap-1.5 font-mono text-[0.6875rem] tabular-nums shrink-0">
              <span className="inline-flex items-center gap-1 text-positive">
                <span className="size-2 rounded-full bg-[#10b981]" aria-hidden="true" />
                {t("tree.compareOverlayAdded", { count: compareOverlay.added.length })}
              </span>
              <span className="text-muted">/</span>
              <span className="inline-flex items-center gap-1 text-negative">
                <span className="size-2 rounded-full border border-dashed border-[#f43f5e]" aria-hidden="true" />
                {t("tree.compareOverlayRemoved", { count: compareOverlay.removed.length })}
              </span>
            </span>
            <button
              type="button"
              onClick={dismissCompareOverlay}
              title={t("tree.compareOverlayDismiss")}
              aria-label={t("tree.compareOverlayDismiss")}
              className="p-0.5 rounded text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
            >
              <XIcon className="size-3.5" aria-hidden="true" />
            </button>
          </div>
        ) : null}

        <div className={cn(toolbar, "top-2")}>
          <div className="relative pointer-events-auto min-w-0 @max-xl:flex-1 @xl:w-72">
            <div className={cn(controls, "gap-1 pl-2.5 p-1 w-full")}>
              <Input
                type="search"
                enterKeyHint="search"
                value={search}
                onValueChange={(value) => {
                  setSearch(value);
                  setSearchListOpen(true);
                }}
                aria-label={searchLabel}
                aria-keyshortcuts="Enter Shift+Enter"
                onKeyDown={(e) => {
                  if (e.key === "Escape" && !e.nativeEvent.isComposing) {
                    setSearchListOpen(false);
                    return;
                  }
                  if (e.key !== "Enter" || e.nativeEvent.isComposing || !searchMatches.size) return;
                  e.preventDefault();
                  focusMatch(e.shiftKey);
                }}
                placeholder={searchLabel}
                className="min-w-0 flex-1 bg-transparent text-xs text-fg placeholder:text-muted"
              />
              <TreeButton
                icon={SearchIcon}
                variant="ghost"
                disabled={!searchMatches.size}
                onClick={(event) => {
                  setSearchListOpen(true);
                  focusMatch(event.shiftKey);
                }}
              >
                <span className="sr-only">{searchLabel}</span>
                <span aria-live="polite">
                  {searchMatches.size || null}
                  {focusedId != null && searchMatches.has(focusedId) ? (
                    <span className="sr-only">{localizePassive(focusedId)}</span>
                  ) : null}
                </span>
              </TreeButton>
            </div>

            {searchListOpen && searchHits.length > 0 && (
              <div className="surface-overlay absolute left-0 right-0 top-full mt-1 max-h-60 overflow-y-auto bg-surface/95 backdrop-blur border border-border rounded-app-sm z-30">
                <div className="sticky top-0 flex items-center justify-between gap-2 px-2.5 py-1.5 bg-surface-raised/95 border-b border-border text-[0.6875rem] text-muted">
                  <span>{t("tree.searchHits", { count: searchHits.length })}</span>
                  <button
                    type="button"
                    aria-label={t("import.close")}
                    onClick={() => setSearchListOpen(false)}
                    className="p-0.5 text-muted hover:text-fg cursor-pointer"
                  >
                    <XIcon className="size-3" aria-hidden="true" />
                  </button>
                </div>
                <ul className="p-0 list-none divide-y divide-border/60 text-xs">
                  {searchHits.slice(0, 40).map((node) => {
                    const isFocused = focusedId === node.id;
                    const isSpent = allocated.has(node.id);
                    return (
                      <li key={node.id}>
                        <button
                          type="button"
                          onClick={() => focusNode(node.id)}
                          className={cn(
                            "w-full px-2.5 py-1.5 text-left flex items-center justify-between gap-2 cursor-pointer transition-colors",
                            isFocused ? "bg-accent text-accent-fg font-semibold" : "hover:bg-surface-raised",
                          )}
                        >
                          <span className="truncate">{localizePassive(node.id)}</span>
                          <span className="shrink-0 text-[0.6875rem] text-muted tabular-nums">
                            {isSpent ? "● " : ""}
                            {node.kind === "keystone" ? "KS" : node.kind === "notable" ? "N" : node.kind === "jewel_socket" ? "J" : ""}
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}
          </div>

          <fieldset
            aria-label={t("tree.weaponView")}
            className={cn(controls, "min-w-0 overflow-x-auto whitespace-nowrap gap-1 p-1 text-xs @max-xl:order-last [@media(height>=48rem)]:flex-wrap", !hasWeapons && "hidden")}
          >
            {(["all", "shared", ...WEAPON_SETS] as const).map((view) => {
              const isSet = typeof view !== "string";
              const mode = isSet ? view.id : view;
              if (mode === 3 && !hasThird) return null;
              const count = isSet ? weaponSetNodes[view.id - 1].length : 0;
              const label = isSet ? t("tree.viewSetShort", { set: mode })
                : t(mode === "all" ? "tree.viewAll" : "tree.viewShared");
              return (
                <PlainButton
                  key={mode}
                  aria-pressed={weaponViewMode === mode}
                  aria-label={count ? `${label} · ${t("tree.allocatedCount", { count })}` : undefined}
                  onClick={() => setWeaponView(mode)}
                  className={cn(toggleStyle, "h-7 px-2")}
                >
                  {isSet ? (
                    <svg viewBox="0 0 18 6" className="w-4 h-1.5 shrink-0" aria-hidden="true">
                      <line
                        x1="1" y1="3" x2="17" y2="3"
                        stroke={view.color}
                        strokeWidth="2.5"
                        strokeLinecap="round"
                        strokeDasharray={view.svgDash}
                      />
                    </svg>
                  ) : null}
                  {label}
                  {count > 0 ? <span className="font-mono text-[0.6875rem] tabular-nums opacity-80">{count}</span> : null}
                </PlainButton>
              );
            })}
            <PlainButton
              disabled={weaponViewMode === "shared"}
              aria-pressed={weaponViewMode !== "shared" && exclusiveOnly}
              title={t("tree.viewExclusiveOnlyHint")}
              onClick={() => setExclusiveOnly((v) => !v)}
              className="h-7 px-2 rounded-app-sm border border-border text-muted hover:text-fg cursor-pointer disabled:opacity-35 aria-pressed:border-[var(--ws-1-border)] aria-pressed:bg-[var(--ws-1-bg)] aria-pressed:text-[var(--ws-1)] aria-pressed:font-semibold"
            >
              {t("tree.viewExclusiveOnly")}
            </PlainButton>
          </fieldset>

          <div className={cn(controls, "gap-1 p-1")}>
            <TreeButton
              title={t("split.treeJewelHint")}
              icon={Columns2Icon}
              variant={treeJewelSplit ? "primary" : "ghost"}
              aria-pressed={treeJewelSplit}
              onClick={toggleTreeJewelSplit}
            >
              <span className="@max-xl:sr-only">{t("split.treeJewelToggle")}</span>
            </TreeButton>
            <TreeButton
              title={t("tree.allocatedStatsBtn")}
              icon={SigmaIcon}
              variant={statsModalOpen ? "secondary" : "ghost"}
              disabled={!hasAllocatedNodes}
              onClick={() => setStatsModalOpen(true)}
            >
              <span className="@max-xl:sr-only">{t("tree.allocatedStatsShort")}</span>
            </TreeButton>
            <TreeButton
              title={t("tree.heatmapLabel")}
              icon={FlameIcon}
              variant={showHeatmap ? "primary" : "ghost"}
              busy={powerLoading}
              aria-pressed={showHeatmap}
              disabled={!powerQuery}
              onClick={() => heatmap.scores.size ? setHeatmapOn(!heatmapOn) : scanNodes()}
            />
            <TreeButton
              title={t(treeFullscreen ? "tree.fullscreenExit" : "tree.fullscreenEnter")}
              icon={treeFullscreen ? Minimize2Icon : Maximize2Icon}
              variant={treeFullscreen ? "secondary" : "ghost"}
              aria-pressed={treeFullscreen}
              onClick={toggleTreeFullscreen}
            />
            <TreeButton
              title={t("tree.sidebarToggle")}
              icon={sidebarOpen ? PanelRightCloseIcon : PanelRightOpenIcon}
              variant={sidebarOpen ? "secondary" : "ghost"}
              aria-expanded={sidebarOpen}
              onClick={() => handleSidebarOpen(!sidebarOpen)}
            />
          </div>
        </div>

        {!sidebarOpen ? (
          <button
            type="button"
            onClick={() => handleSidebarOpen(true)}
            title={t("layout.expandRightSidebar")}
            aria-label={t("layout.expandRightSidebar")}
            className="surface-overlay absolute right-0 top-1/2 -translate-y-1/2 z-20 inline-flex items-center justify-center h-10 w-6 rounded-l-app-sm rounded-r-none border border-r-0 border-border hover:border-border-strong bg-surface/95 hover:bg-surface-raised text-muted hover:text-fg backdrop-blur cursor-pointer transition-colors"
          >
            <PanelRightOpenIcon className="size-3.5" aria-hidden="true" />
          </button>
        ) : null}

        {hover && hoveredJewel ? (
          <CanvasItemPreview
            key={hover.node.id}
            item={hoveredJewel}
            rect={hover.rect}
            note={hoveredAnnotation}
          />
        ) : hover ? (
          <TreeHoverTooltip
            hover={hover}
            hoverPath={hoverPath}
            isAllocated={allocated.has(hover.node.id)}
            isBridge={bridgesSet.has(hover.node.id)}
            isProtected={activeProtectedSet.has(hover.node.id)}
            allocated={allocated}
            activeAscId={activeAscId}
            jewelMissingText={hoveredJewel === null}
            socketLabel={socketLabels.get(hover.node.id)}
            localizePassive={localizePassive}
            translateMod={translateMod}
            hoverDelta={hoverDelta}
            hoverDeltaMode={hoverDeltaMode}
            refundJewelImpact={hoverRefundImpact}
            baselineMetrics={evalReport?.metrics}
            powerRank={showHeatmap ? heatmap.ranks.get(hover.node.id) : undefined}
            powerPct={showHeatmap ? heatmap.pcts.get(hover.node.id) : undefined}
            annotation={hoveredAnnotation}
          />
        ) : null}

        <AllocatedStatsModal
          open={statsModalOpen}
          onOpenChange={setStatsModalOpen}
          allocated={allocated}
          treeCount={treeCount}
          onFocusNode={focusNode}
        />

        <AnnotationEditorDialog
          target={quickNoteTarget}
          onClose={() => setQuickNoteTarget(null)}
        />

        <div className={cn(toolbar, "bottom-2")}>
          <div className={cn(controls, "gap-2 p-1 text-xs max-w-full flex-wrap")}>
            <Badge
              variant="primary"
              className="tabular-nums"
              title={
                hasPointBonuses
                  ? t("tree.pointsBreakdownTitle", {
                      normal: pointSummary.normalPoints,
                      asc: pointSummary.ascendancyPoints,
                      free: pointSummary.freeNodes,
                      granted: pointSummary.grantedPassivePoints,
                      weapon: pointSummary.weaponPassivePoints,
                    })
                  : undefined
              }
            >
              {t("tree.allocatedCount", { count: treeCount })}
            </Badge>
            {pointSummary.freeNodes > 0 ? (
              <Badge variant="positive" className="tabular-nums">
                {t("tree.pointsFreeShort", { count: pointSummary.freeNodes })}
              </Badge>
            ) : null}
            {pointSummary.grantedPassivePoints > 0 ? (
              <Badge variant="positive" className="tabular-nums">
                {t("tree.pointsGrantedShort", { count: pointSummary.grantedPassivePoints })}
              </Badge>
            ) : null}
            {pointSummary.weaponPassivePoints > 0 ? (
              <Badge variant="outline" className="tabular-nums">
                {t("tree.pointsWeaponShort", { count: pointSummary.weaponPassivePoints })}
              </Badge>
            ) : null}
            {activeProtectedSet.size > 0 ? (
              <PlainButton
                onClick={() => {
                  handleSidebarOpen(true);
                  setSidebarTab("summary");
                }}
                title={t("tree.protectedHeading", { count: activeProtectedSet.size })}
                className="inline-flex items-center gap-1 rounded-app-sm border border-primary/40 bg-accent/50 px-2 py-0.5 text-[0.6875rem] font-medium text-accent-fg hover:bg-accent cursor-pointer tabular-nums"
              >
                <ShieldIcon className="size-3 shrink-0" aria-hidden="true" />
                {t("tree.protectedCount", { count: activeProtectedSet.size })}
              </PlainButton>
            ) : null}

            <NativeSelect
              aria-label={t("tree.classLabel")}
              className={selectStyle}
              value={activeClass?.name ?? "Warrior"}
              onValueChange={(name) => {
                setClassName(name);
                setCameraCmd({ kind: "fitBuild" });
              }}
            >
              {classes.map(classOption)}
            </NativeSelect>
            <NativeSelect
              aria-label={t("tree.ascLabel")}
              className={selectStyle}
              value={activeAsc?.name ?? ""}
              onValueChange={(name) => {
                setAscendancyName(name);
                setCameraCmd({ kind: name ? "focusAsc" : "fitBuild" });
              }}
            >
              <option value="">{t("library.ascendancyNone")}</option>
              {activeClass?.ascendancies.map(classOption)}
            </NativeSelect>
          </div>

          <div className={cn(controls, "gap-1 p-1")}>
            {cameraActions.map(([kind, key, icon]) => kind === "focusAsc" && !activeAscId ? null : (
              <TreeButton
                key={kind}
                title={t(key)}
                icon={icon}
                variant={kind === "focusAsc" ? "outline" : "ghost"}
                onClick={() => setCameraCmd({ kind })}
              />
            ))}
            {hasAllocatedNodes ? (
              <TreeButton icon={Trash2Icon} variant="danger" onClick={() => setPassiveNodes(rewards)}>
                {t("tree.clearAll")}
              </TreeButton>
            ) : null}
          </div>
        </div>
      </div>

      {sidebarOpen ? (
        <div
          className={cn(
            "contents",
            treeJewelSplit && mobileSplitPane === "tree" && "max-md:hidden",
            treeJewelSplit && mobileSplitPane === "jewels" && "max-md:flex max-md:flex-1 max-md:min-h-0 max-md:w-full max-md:[&>aside]:max-h-none max-md:[&>aside]:w-full max-md:[&>aside]:flex-1",
          )}
        >
          <TreeSidebar
            sideWidth={sideWidth}
            sideMin={TREE_SIDE_MIN}
            sideLimit={sideLimit}
            sideDefault={treeJewelSplit ? TREE_JEWEL_SPLIT_WIDTH : TREE_SIDE_DEFAULT}
            onSideWidthChange={handleSideWidth}
            onCollapse={() => handleSidebarOpen(false)}
            sidebarTab={sidebarTab}
            onTabChange={handleSidebarTabChange}
            metric={metric}
          onMetricChange={setMetric}
          issues={issues}
          scope={scope}
          preview={preview}
          setPreview={setPreview}
          applyNodes={applyNodes}
          focusNode={focusNode}
          includeSmall={includeSmall}
          setIncludeSmall={setIncludeSmall}
          powerMode={powerMode}
          onPowerModeChange={setPowerMode}
          maxPowerPoints={maxPowerPoints}
          onMaxPowerPointsChange={setMaxPowerPoints}
          autoRunPower={autoRunPower}
          onAutoRunPowerChange={setAutoRunPower}
          powerLoading={powerLoading}
          powerScan={powerScan}
          filteredPowerScan={filteredPowerScan}
          scanNodes={scanNodes}
          heatmapRanks={heatmap.ranks}
          bridges={bridgesSet}
          sockets={sockets}
          socketId={socketId}
          filledSockets={filledSockets}
          socketLabels={socketLabels}
          focusSocket={focusSocket}
          onPreviewCircle={previewCandidateCircle}
          onRadiusHighlight={setRadiusHighlight}
          knownPaths={graph?.paths}
          startNode={activeClass?.start_node}
          allocated={allocated}
          selectedSocketPath={selectedSocketPath}
          graphReady={!!graph}
          refundNode={refundNode}
          jewel={jewel}
          rawJewel={rawJewel}
          draftText={draft?.text}
          onDraftChange={(text) => socketId != null && setDraft({ socketId, rawJewel, text })}
          attributes={attributes}
          attrNodes={attrNodes}
          jewelSection={jewelSection}
          attributeSection={attributeSection}
          protectedNodes={activeProtectedSet}
          toggleProtectedNode={toggleProtectedNode}
          clearProtectedNodes={clearProtectedNodes}
          getRefundJewelImpact={getRefundJewelImpact}
          onEditNote={setQuickNoteTarget}
        />
        </div>
      ) : null}
    </div>
  );
}

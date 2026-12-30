import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import {
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  Maximize2Icon,
  Minimize2Icon,
  PanelRightCloseIcon,
  PanelRightOpenIcon,
  RotateCcwIcon,
  SearchIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { clampWidth } from "../../components/shared/ResizeHandle";
import { Badge } from "../../components/ui/Badge";
import { NativeSelect } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import { jewelCircle, type JewelCircle } from "../../engine/jewelRadius";
import { isReward } from "../../engine/questRewards";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta } from "../../engine/format";
import { isAllocatablePlannerNode, isVisibleTreeNode } from "../../engine/passiveGraph";
import { heroDamageMetric } from "../../engine/presets";
import { useAnalysis, useManualAnalysis } from "../../engine/useAnalysis";
import { CanvasItemPreview } from "../items/ItemPreview";
import type { MetricId, TreeScope, UiPassiveNode } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { TreeButton, type TreePreview } from "./TreeOptimizer";
import { useSocketedJewels } from "./JewelEditor";
import {
  observeSize,
  TreeCanvas,
  WEAPON_SETS,
  type TreeCameraCommand,
  type TreeHoverState,
  type TreeWeaponViewMode,
} from "./TreeCanvas";
import { TreeSidebar, type SidebarTab } from "./TreeSidebar";

const cameraActions = [
  ["fitBuild", "tree.fitBuild", CrosshairIcon],
  ["reset", "tree.resetView", RotateCcwIcon],
  ["focusAsc", "tree.focusAsc", CompassIcon],
] as const;
const emptyPath: number[] = [];

const toolbar = "absolute inset-x-2 pointer-events-none flex flex-wrap items-center justify-between gap-1 z-10";
const controls = "surface-overlay pointer-events-auto flex items-center bg-surface/92 backdrop-blur";
const selectStyle = "cursor-pointer [--control-h:1.75rem]";
const toggleStyle = "inline-flex items-center gap-1.5 rounded-app-sm cursor-pointer text-muted hover:text-fg hover:bg-surface-raised aria-pressed:bg-accent aria-pressed:text-accent-fg aria-pressed:border aria-pressed:border-primary/40 aria-pressed:font-semibold";

const TREE_SIDE_STORAGE_KEY = "pobr.treeSideWidth.v1";
const TREE_SIDE_DEFAULT = 396;
const TREE_SIDE_MIN = 280;
const TREE_SIDE_MAX = 640;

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

export function TreePanel() {
  const { t } = useI18n();
  const {
    routeIntent,
    treeFullscreen,
    setTreeFullscreen,
    build, catalog, evalReport, activeClass: selectedClass, activeAsc, setAscendancyName, setClassName,
    localizePassive, localizeAscendancy, translateMod, displayPacks,
    weaponSetNodes, setPassiveNodes,
    planTree, previewWhatIf, notify,
  } = useBuild();

  const [search, setSearch] = useState("");
  const [searchListOpen, setSearchListOpen] = useState(true);
  const [sidebarOpen, setSidebarOpen] = useState(() => window.matchMedia?.("(min-width: 64rem)").matches ?? true);
  const [preferredWidth, setPreferredWidth] = useState(readStoredTreeSideWidth);
  const [sidebarTab, setSidebarTab] = useState<SidebarTab>("route");
  const [sideLimit, setSideLimit] = useState(TREE_SIDE_MAX);
  const sideWidth = Math.min(preferredWidth, sideLimit);
  const measurePanel = useCallback((panel: HTMLDivElement | null) => observeSize(panel, ({ width }) => {
    setSideLimit(clampWidth(width - 320, TREE_SIDE_MIN, TREE_SIDE_MAX));
  }), []);

  useEffect(() => {
    if (!treeFullscreen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [role="dialog"]')) return;
      setTreeFullscreen(false);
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
  const [selectedMetric, setMetric] = useState<MetricId>();
  const gate = evalReport?.coverage_gate;
  const issues = gate ? gate.unsupported.length + gate.ambiguous.length : 0;
  const metrics = evalReport?.metrics;
  const metric = selectedMetric ?? heroDamageMetric(metrics);

  const [cameraCmd, setCameraCmd] = useState<TreeCameraCommand>({ kind: "fitBuild" });
  const [hover, setHover] = useState<TreeHoverState | null>(null);
  const [preview, setPreview] = useState<TreePreview | null>(null);
  const focusNode = useCallback((nodeId: number, radius?: number) => {
    setCameraCmd({ kind: "focusNode", nodeId, radius });
  }, []);

  const allocated = useMemo(() => new Set(build.allocated_passives), [build.allocated_passives]);
  const filledSockets = useSocketedJewels();
  const hoveredJewel = hover?.node.kind === "jewel_socket" ? filledSockets.get(hover.node.id) : undefined;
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
  const treeCount = allocated.size - rewards.length;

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
    protected_ids: [...filledSockets.keys()],
  }), [visibleNodes, activeClass, activeAscId, weaponSetNodes, filledSockets]);

  const loadPaths = useMemo(() => catalog
    ? (signal: AbortSignal) => planTree({ mode: "paths", scope }, signal)
    : null, [catalog, planTree, scope]);
  const { data: result, error: pathError } = useAnalysis(loadPaths);
  const graph = result?.mode === "paths" ? result : null;

  const powerQuery = useMemo(() => catalog
    ? (signal: AbortSignal) => planTree({ mode: "power", scope, metric, include_small: includeSmall }, signal)
    : null, [catalog, scope, planTree, metric, includeSmall]);
  const { data: scan, run: scanPower, pending: powerLoading, error: powerError } = useManualAnalysis(powerQuery);
  const powerScan = scan?.mode === "power" ? scan.rows : null;
  const scanNodes = () => {
    setHeatmapOn(true);
    void scanPower();
  };

  const heatmap = useMemo(() => {
    const scores = new Map<number, number>();
    const ranks = new Map<number, number>();
    for (const row of powerScan ?? []) {
      if (row.per_point <= 0) continue;
      const id = row.ids.at(-1)!;
      scores.set(id, row.per_point);
      if (row.complete && ranks.size < 5) ranks.set(id, ranks.size + 1);
    }
    return { scores, ranks };
  }, [powerScan]);
  const showHeatmap = heatmapOn && heatmap.scores.size > 0;

  const pathFor = (node?: UiPassiveNode) => {
    if (!node || !graph || allocated.has(node.id) || !isAllocatablePlannerNode(node, activeAscId)) return null;
    return graph.paths[node.id] ?? emptyPath;
  };
  const hoverPath = pathFor(hover?.node) ?? emptyPath;
  const hoverRequest = useMemo(() => {
    if (!hoverPath.length || !evalReport) return null;
    const patches = hoverPath.map((graph_id) => ({ op: "allocate_passive" as const, graph_id }));
    return (signal: AbortSignal) =>
      previewWhatIf(patches, ["combined_dps", "minion_dps", "max_life", "ehp"], signal);
  }, [hoverPath, evalReport, previewWhatIf]);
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
      const area = jewelCircle(socket, item.rawText, catalog.raw, displayPacks);
      if (area) areas.set(socket.id, area);
    }
    return areas;
  }, [sockets, filledSockets, allocated, catalog, displayPacks]);

  const [socketChoice, selectSocket] = useState(sockets[0]?.id);
  const socketId = (sockets.find((socket) => socket.id === socketChoice) ?? sockets[0])?.id;
  if (socketId !== socketChoice) selectSocket(socketId);
  const selectedCircle = socketId == null ? undefined : circles.get(socketId);
  const jewel = socketId == null ? undefined : filledSockets.get(socketId);
  const rawJewel = jewel ? jewel.rawText || [...jewel.implicits, ...jewel.explicits].join("\n") : "";
  const [draft, setDraft] = useState<{ socketId: number; rawJewel: string; text: string }>();
  if (draft && (draft.socketId !== socketId || draft.rawJewel !== rawJewel)) setDraft(undefined);
  const [compared, setComparison] = useState<{ source: JewelCircle; area: JewelCircle } | null>(null);
  if (compared && (compared.source !== selectedCircle || sidebarTab !== "attr")) setComparison(null);
  const comparison = compared?.area ?? null;
  const focusSocket = (id: number, area = circles.get(id)) => {
    selectSocket(id);
    const source = circles.get(id);
    setComparison(source && area && area !== source ? { source, area } : null);
    focusNode(area?.center.id ?? id, area?.radius);
  };

  const consumedRouteSeq = useRef(0);
  useEffect(() => {
    if (routeIntent.route !== "tree" || !catalog) return;
    if (routeIntent.seq === consumedRouteSeq.current) return;
    consumedRouteSeq.current = routeIntent.seq;
    const { socket, node } = routeIntent.params;
    if (socket !== undefined) {
      const target = visibleNodes.find((n) => n.id === socket) ?? catalog.passiveById.get(socket);
      if (target) {
        setSidebarOpen(true);
        setSidebarTab("attr");
        selectSocket(socket);
        setComparison(null);
        focusNode(socket, circles.get(socket)?.radius);
      }
      return;
    }
    if (node !== undefined && visibleNodes.some((n) => n.id === node)) {
      focusNode(node);
    }
  }, [routeIntent, visibleNodes, catalog, circles, focusNode]);

  const applyNodes = ({ added = [], removed = [] }: Partial<TreePreview>) => {
    const keep = new Set(allocated);
    for (const id of removed) keep.delete(id);
    setPassiveNodes([...keep, ...added]);
  };
  const jewelSection = useRef<HTMLDivElement>(null);
  const attributeSection = useRef<HTMLDivElement>(null);
  const refundNode = (id: number) => {
    if (!graph) return;
    if (graph.bridges.includes(id)) return notify(t("tree.bridge"), "warning");
    applyNodes({ removed: [id] });
  };
  const selectedSocketPath = socketId == null ? null : pathFor(catalog?.passiveById.get(socketId));
  const selectNode = (node: UiPassiveNode) => {
    if (node.kind === "class_start" || node.kind === "ascendancy_start") return;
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

  return (
    <div ref={measurePanel} className="h-full w-full flex flex-col min-[35rem]:flex-row overflow-hidden">
      <div className="@container flex-1 min-w-0 min-h-0 relative h-full">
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
            weaponSetNodes={weaponSetNodes}
            weaponViewMode={weaponViewMode}
            exclusiveOnly={hasWeapons && exclusiveOnly}
            filledSockets={filledSockets}
            circles={circles}
            comparison={comparison}
            activeClass={activeClass}
            activeAscId={activeAscId}
            cameraCmd={cameraCmd}
            onSelect={selectNode}
            onHoverChange={setHover}
          />
        ) : null}

        {pathError || powerError ? <p role="alert" className="absolute top-16 left-3 text-warning">{t("tree.planError")}</p> : null}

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
              onClick={() => setTreeFullscreen((v) => !v)}
            />
            <TreeButton
              title={t("tree.sidebarToggle")}
              icon={sidebarOpen ? PanelRightCloseIcon : PanelRightOpenIcon}
              variant={sidebarOpen ? "secondary" : "ghost"}
              aria-expanded={sidebarOpen}
              onClick={() => setSidebarOpen((v) => !v)}
            />
          </div>
        </div>

        {hover && hoveredJewel ? (
          <CanvasItemPreview key={hover.node.id} item={hoveredJewel} rect={hover.rect} />
        ) : hover ? (
          <div
            className="surface-overlay pointer-events-none absolute z-20 w-72 max-w-[calc(100%-1rem)] max-h-[50%] overflow-hidden bg-surface-overlay/96 backdrop-blur p-3 outline outline-1 outline-primary/35 space-y-1.5"
            style={{
              left: `clamp(0.5rem, ${hover.x + 16}px, 100% - 18.5rem)`,
              top: `clamp(0.5rem, ${hover.y - 10}px, 50% - 0.5rem)`,
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold text-primary">
                {localizePassive(hover.node.id)}
              </span>
              {hoverPath.length > 0 ? (
                <Badge variant="outline">
                  {t("tree.pathPoints", { count: hoverPath.length })}
                </Badge>
              ) : null}
            </div>
            {hover.node.kind === "jewel_socket" && (allocated.has(hover.node.id) || hoveredJewel === null) ? (
              <p className="text-xs text-muted">{t(hoveredJewel === null ? "tree.jewelMissingText" : "tree.jewelEmpty")}</p>
            ) : null}
            {hover.node.stats?.length ? (
              <ul className="p-0 list-none space-y-0.5 text-[0.6875rem] text-fg-subtle">
                {hover.node.stats.slice(0, 6).map((stat) => (
                  <li key={stat}>{translateMod(stat)}</li>
                ))}
              </ul>
            ) : null}
            {hoverDelta ? (
              <div className="pt-1.5 border-t border-border flex flex-wrap gap-2.5 text-[0.6875rem] tabular-nums">
                {!hoverDelta.complete ? <span className="text-warning">{t("plan.incomplete")}</span> : null}
                {hoverDelta.deltas.map(({ metric: id, delta }) => (
                  Math.abs(delta) > (id.endsWith("_dps") ? 0.1 : 0.5) ? (
                    <span key={id} className={delta > 0 ? "text-positive" : "text-negative"}>
                      {t(`metric.${id}` as TranslationKey)} {formatDelta(delta, id)}
                    </span>
                  ) : null
                ))}
              </div>
            ) : null}
          </div>
        ) : null}

        <div className={cn(toolbar, "bottom-2")}>
          <div className={cn(controls, "gap-2 p-1 text-xs max-w-full")}>
            <Badge variant="primary">
              {t("tree.allocatedCount", { count: treeCount })}
            </Badge>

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
            {treeCount > 0 ? (
              <TreeButton icon={Trash2Icon} variant="danger" onClick={() => setPassiveNodes(rewards)}>
                {t("tree.clearAll")}
              </TreeButton>
            ) : null}
          </div>
        </div>
      </div>

      {sidebarOpen ? (
        <TreeSidebar
          sideWidth={sideWidth}
          sideMin={TREE_SIDE_MIN}
          sideLimit={sideLimit}
          sideDefault={TREE_SIDE_DEFAULT}
          onSideWidthChange={handleSideWidth}
          sidebarTab={sidebarTab}
          onTabChange={setSidebarTab}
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
          powerLoading={powerLoading}
          powerScan={powerScan}
          scanNodes={scanNodes}
          heatmapRanks={heatmap.ranks}
          sockets={sockets}
          socketId={socketId}
          filledSockets={filledSockets}
          focusSocket={focusSocket}
          allocated={allocated}
          selectedSocketPath={selectedSocketPath}
          graphReady={!!graph}
          refundNode={refundNode}
          jewel={jewel}
          rawJewel={rawJewel}
          draftText={draft?.text}
          onDraftChange={(text) => socketId != null && setDraft({ socketId, rawJewel, text })}
          selectedCircle={selectedCircle}
          comparison={comparison}
          attributes={attributes}
          attrNodes={attrNodes}
          jewelSection={jewelSection}
          attributeSection={attributeSection}
        />
      ) : null}
    </div>
  );
}

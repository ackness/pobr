import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import {
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  GemIcon,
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
import { NativeSelect } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import { jewelCircle, type JewelCircle } from "../../engine/jewelRadius";
import { isReward } from "../../engine/questRewards";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta } from "../../engine/format";
import { isAllocatablePlannerNode, isVisibleTreeNode } from "../../engine/passiveGraph";
import { useAnalysis, useManualAnalysis } from "../../engine/useAnalysis";
import { CanvasItemPreview, ItemPreview } from "../items/ItemPreview";
import type { MetricId, TreeScope, UiPassiveNode } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { JewelCoverage } from "./JewelCoverage";
import { TreeButton, TreeOptimizer, TreePaths, type TreePreview } from "./TreeOptimizer";
import { JewelEditor, useSocketedJewels } from "./JewelEditor";
import {
  observeSize,
  TreeCanvas,
  WEAPON_SETS,
  type TreeCameraCommand,
  type TreeHoverState,
  type TreeWeaponViewMode,
} from "./TreeCanvas";

const tabs = [
  ["route", "tree.tabRoute", RouteIcon],
  ["power", "tree.tabPower", SparklesIcon],
  ["attr", "tree.tabJewels", GemIcon],
] as const;
type SidebarTab = (typeof tabs)[number][0];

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
    build, catalog, evalReport, activeClass: selectedClass, activeAsc, setAscendancyName, setClassName,
    localizePassive, localizeAscendancy, translateName, translateMod, displayPacks,
    weaponSetNodes, setPassiveNodes, setAttributeChoice, setJewelSocket,
    planTree, previewWhatIf, notify,
  } = useBuild();

  const [search, setSearch] = useState("");
  const [sidebarOpen, setSidebarOpen] = useState(() => window.matchMedia?.("(min-width: 64rem)").matches ?? true);
  const [preferredWidth, setPreferredWidth] = useState(readStoredTreeSideWidth);
  const [sidebarTab, setSidebarTab] = useState<SidebarTab>("route");
  const [sideLimit, setSideLimit] = useState(TREE_SIDE_MAX);
  const sideWidth = Math.min(preferredWidth, sideLimit);
  const measurePanel = useCallback((panel: HTMLDivElement | null) => observeSize(panel, ({ width }) => {
    setSideLimit(clampWidth(width - 320, TREE_SIDE_MIN, TREE_SIDE_MAX));
  }), []);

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
  const metric = selectedMetric ?? (
    (metrics?.combined_dps ?? 0) < 1 && (metrics?.minion_dps ?? 0) > 0 ? "minion_dps" : "combined_dps"
  );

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
  const searchMatches = useMemo(() => {
    const q = search.trim().toLowerCase();
    const set = new Set<number>();
    if (!q) return set;
    const matches = (text: string) => text.toLowerCase().includes(q);
    for (const { id, name, stats } of visibleNodes) {
      if (matches(localizePassive(id)) || matches(name) || stats?.some(matches)) set.add(id);
    }
    return set;
  }, [search, visibleNodes, localizePassive]);
  const focusedId = cameraCmd.kind === "focusNode" ? cameraCmd.nodeId : undefined;
  const focusMatch = (backwards: boolean) => {
    const ids = [...searchMatches];
    const index = focusedId == null ? -1 : ids.indexOf(focusedId);
    const next = backwards ? (index <= 0 ? ids.length - 1 : index - 1) : (index + 1) % ids.length;
    focusNode(ids[next]);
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

  useEffect(() => {
    if (routeIntent.route !== "tree") return;
    const { socket, node } = routeIntent.params;
    if (socket !== undefined) {
      const target = visibleNodes.find((n) => n.id === socket) ?? catalog?.passiveById.get(socket);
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
          <div className={cn(controls, "gap-1 pl-2.5 p-1 min-w-0 @max-xl:flex-1 @xl:w-72")}>
            <Input
              type="search"
              enterKeyHint="search"
              value={search}
              onValueChange={setSearch}
              aria-label={searchLabel}
              aria-keyshortcuts="Enter Shift+Enter"
              onKeyDown={(e) => {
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
              onClick={(event) => focusMatch(event.shiftKey)}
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
        <>
          <ResizeHandle
            side="right"
            width={sideWidth}
            min={TREE_SIDE_MIN}
            max={sideLimit}
            defaultWidth={Math.min(TREE_SIDE_DEFAULT, sideLimit)}
            label={t("layout.resizeRightSidebar")}
            onChange={handleSideWidth}
          />
          <aside
            style={{ "--tree-side-w": `${sideWidth}px` } as React.CSSProperties}
            className="@container max-[35rem]:max-h-[45%] max-[35rem]:border-t min-[35rem]:w-[var(--tree-side-w)] min-[35rem]:border-l shrink-0 border-border bg-surface flex flex-col overflow-hidden z-10"
          >
            <div className="shrink-0 flex items-center gap-1 p-2 border-b border-border bg-bg/40">
              {tabs.map(([tab, key, Icon]) => (
                <PlainButton
                  key={tab}
                  aria-pressed={sidebarTab === tab}
                  title={t(key)}
                  onClick={() => setSidebarTab(tab)}
                  className={cn(toggleStyle, "min-w-0 flex-1 justify-center h-8 text-xs")}
                >
                  <Icon className="size-3.5 shrink-0 @max-xs:hidden" />
                  <span className="truncate">{t(key)}</span>
                </PlainButton>
              ))}
            </div>

            <div className="flex-1 min-h-0 overflow-y-auto p-3.5 space-y-4">
              {sidebarTab !== "attr" ? (
                <label className="flex items-center justify-between gap-2 text-xs text-muted">
                  {t("items.targetMetric")}
                  <NativeSelect
                    aria-label={t("items.targetMetric")}
                    className={selectStyle}
                    value={metric}
                    onValueChange={(value) => setMetric(value as MetricId)}
                  >
                    {(["combined_dps", "minion_dps", "ehp", "max_life", "max_es"] as const).map((id) => (
                      <option key={id} value={id}>{t(`metric.${id}`)}</option>
                    ))}
                  </NativeSelect>
                </label>
              ) : null}

              {sidebarTab !== "attr" && issues > 0 ? (
                <p className="text-[0.6875rem] text-warning bg-warning-bg/45 border border-warning/30 rounded-app-sm px-2.5 py-2 leading-relaxed">
                  {t("tree.baselineUnmodeledHint", { count: issues })}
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
                />
              ) : null}

              {sidebarTab === "power" ? (
                <div className="space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <label className="inline-flex items-center gap-1.5 text-xs text-muted cursor-pointer">
                      <input
                        type="checkbox"
                        checked={includeSmall}
                        onChange={(e) => setIncludeSmall(e.target.checked)}
                        className="accent-[var(--primary)]"
                      />
                      <span>{t("tree.includeSmall")}</span>
                    </label>
                    <TreeButton
                      icon={SparklesIcon}
                      variant="primary"
                      busy={powerLoading}
                      disabled={!evalReport}
                      onClick={scanNodes}
                    >
                      {t(powerLoading ? "tree.powerScanning" : "tree.powerRun")}
                    </TreeButton>
                  </div>

                  {powerScan?.length ? (
                    <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                      <TreePaths
                        rows={powerScan.slice(0, 30)}
                        focus={focusNode}
                        metric={metric}
                        power={{ ranks: heatmap.ranks, allocate: (added) => applyNodes({ added }) }}
                      />
                    </div>
                  ) : (
                    <p className="text-xs text-muted">{t("tree.powerDesc")}</p>
                  )}
                </div>
              ) : null}

              {sidebarTab === "attr" ? (
                <div className="space-y-5">
                  <div ref={jewelSection} className="space-y-3">
                    <div className="text-xs font-semibold text-fg">
                      {t("tree.jewelSelect")} ({sockets.length})
                    </div>
                    {socketId == null ? (
                      <p className="text-xs text-muted">{t("passives.empty")}</p>
                    ) : (
                      <>
                        <div className="flex flex-wrap gap-1.5">
                          {sockets.map(({ id }) => {
                            const item = filledSockets.get(id);
                            return (
                              <ItemPreview
                                key={id}
                                item={item ?? undefined}
                                baseId={item?.baseTypeId}
                                side="left"
                                aria-pressed={socketId === id}
                                onClick={() => focusSocket(id)}
                                className={cn(toggleStyle, "px-2.5 py-1 border border-border bg-bg text-xs max-w-full truncate")}
                              >
                                {item ? translateName(item.title) : `#${id}`}
                              </ItemPreview>
                            );
                          })}
                        </div>
                        <div className="flex items-center justify-between gap-2 text-xs font-medium text-fg-subtle">
                          <span>{t("tree.jewelSocketTitle", { id: socketId })}</span>
                          <div className="flex items-center gap-1">
                            {!allocated.has(socketId) && selectedSocketPath?.length ? (
                              <Button size="sm" variant="ghost" onClick={() => applyNodes({ added: selectedSocketPath })}>
                                {t("passives.allocate")}
                              </Button>
                            ) : null}
                            {jewel === undefined ? (
                              <Button size="sm" variant="ghost" disabled={!graph} onClick={() => refundNode(socketId)}>
                                {t("tree.mode.refund")}
                              </Button>
                            ) : (
                              <Button size="sm" variant="ghost" onClick={() => setJewelSocket(socketId)}>
                                {t("items.remove")}
                              </Button>
                            )}
                          </div>
                        </div>
                        <JewelEditor
                          key={socketId}
                          socketId={socketId}
                          jewel={jewel}
                          draft={draft?.text ?? rawJewel}
                          setDraft={(text) => setDraft({ socketId, rawJewel, text })}
                        />
                        {selectedCircle ? (
                          <JewelCoverage
                            circle={selectedCircle}
                            allocated={allocated}
                            comparison={comparison}
                            onFocus={(area) => focusSocket(socketId, area)}
                          />
                        ) : null}
                      </>
                    )}
                  </div>

                  <div ref={attributeSection} className="space-y-2.5 border-t border-border pt-4">
                    <div className="text-xs font-semibold text-fg">
                      {t("tree.attrSummary", { count: attrNodes.size })}
                    </div>
                    <div className="grid grid-cols-3 gap-1.5 text-center">
                      {attributes.map(({ code, label, cssColor, count }) => (
                        <div key={code} className="flex flex-col gap-1 rounded-app-sm bg-surface-raised/60 py-2 px-1.5">
                          <div className="text-[0.6875rem] font-semibold" style={{ color: cssColor }}>{label}</div>
                          <div className="text-sm font-semibold text-fg tabular-nums">{count} (+{count * 5})</div>
                          <Button
                            size="sm"
                            className="mt-auto px-1.5! text-[0.6875rem]! whitespace-normal! leading-tight"
                            disabled={!attrNodes.size}
                            onClick={() => {
                              const choices = new Map(build.passive_attribute_choices);
                              for (const id of attrNodes.keys()) choices.set(id, code);
                              setPassiveNodes([...allocated], [...choices]);
                            }}
                          >
                            {t("tree.attrSetAll", { attr: label })}
                          </Button>
                        </div>
                      ))}
                    </div>

                    {attrNodes.size > 0 ? (
                      <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40">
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
                    ) : null}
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

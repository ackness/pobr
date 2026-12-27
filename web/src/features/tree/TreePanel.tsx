import { useCallback, useEffect, useMemo, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import {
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
import { cn } from "../../components/ui/cn";
import { jewelCircle, type JewelCircle } from "../../engine/jewelRadius";
import { isReward } from "../../engine/questRewards";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatPct } from "../../engine/format";
import { isAllocatablePlannerNode, isVisibleTreeNode } from "../../engine/passiveGraph";
import { useAnalysis, useManualAnalysis } from "../../engine/useAnalysis";
import { parseRawItemText, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import type { MetricId, TreeScope, UiPassiveNode } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { JewelCoverage } from "./JewelCoverage";
import { TreeOptimizer, type TreePreview } from "./TreeOptimizer";
import { JewelEditor } from "./JewelEditor";
import {
  TreeCanvas,
  WEAPON_SET_STYLES,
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

const toolbar = "absolute left-3 right-3 pointer-events-none flex flex-wrap items-center justify-between gap-2 z-10";
const controls = "pointer-events-auto flex items-center bg-surface/92 backdrop-blur border border-border rounded-app shadow-[var(--shadow-md)]";
const selectStyle = "h-7 min-w-0 max-w-full rounded-app-sm border border-border bg-bg px-2 text-xs text-fg cursor-pointer";
const toggleStyle = "inline-flex items-center gap-1.5 rounded-app-sm cursor-pointer text-muted hover:text-fg hover:bg-surface-raised aria-pressed:bg-accent aria-pressed:text-accent-fg aria-pressed:border aria-pressed:border-primary/40 aria-pressed:font-semibold";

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
  const { t } = useI18n();
  const {
    build, catalog, evalReport, ascendancyName, setAscendancyName, setClassName,
    localizePassive, localizeAscendancy, translateName, translateMod, displayPacks,
    vaultItems, jewelSocketItemIds, weaponSetNodes, setPassiveNodes, setAttributeChoice,
    planTree, previewWhatIf, notify,
  } = useBuild();

  const [search, setSearch] = useState("");
  const [sidebarOpen, setSidebarOpen] = useState(() => window.matchMedia?.("(min-width: 64rem)").matches ?? true);
  const [sideWidth, setSideWidth] = useState(readStoredTreeSideWidth);
  const [sidebarTab, setSidebarTab] = useState<SidebarTab>("route");

  const handleSideWidth = (next: number) => {
    setSideWidth(next);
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
  const focusNode = (nodeId: number, radius?: number) => setCameraCmd({ kind: "focusNode", nodeId, radius });

  const allocated = useMemo(() => new Set(build.allocated_passives), [build.allocated_passives]);
  const { rewards, attrNodes, attributes, attributeFor, sockets } = useMemo(() => {
    const attributes = ([
      ["str", "#ef7a68"],
      ["dex", "#6bc482"],
      ["int", "#75b9ef"],
    ] as const).map(([code, color]) => ({
      code, color, label: t(`attr.${code}`), short: t(`attr.${code}Short`), count: 0,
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
    return { rewards, attrNodes, attributes, attributeFor, sockets };
  }, [allocated, catalog, build.passive_attribute_choices, t]);
  const treeCount = allocated.size - rewards.length;

  const classes = catalog?.raw.classes ?? [];
  const activeClass = classes.find((c) => c.name.toLowerCase() === build.class_name?.toLowerCase()) ?? classes[0];
  const asc = ascendancyName.toLowerCase();
  const activeAsc = asc ? activeClass?.ascendancies.find((a) =>
    a.name.toLowerCase() === asc || a.id.toLowerCase() === asc,
  ) : undefined;
  const activeAscId = activeAsc?.id;

  const visibleNodes = useMemo(
    () => catalog?.raw.passives.filter((node) => isVisibleTreeNode(node, activeAscId)) ?? [],
    [catalog, activeAscId],
  );
  const searchMatches = useMemo(() => {
    const q = search.trim().toLowerCase();
    const set = new Set<number>();
    if (!q) return set;
    for (const n of visibleNodes) {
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
  }, [search, visibleNodes, localizePassive]);

  const scope = useMemo<TreeScope>(() => ({
    class_starts: visibleNodes.filter((n) => n.kind === "class_start").map((n) => n.id),
    start_node: activeClass?.start_node,
    ascendancy_start: activeAscId
      ? visibleNodes.find((n) => n.asc === activeAscId && n.kind === "ascendancy_start")?.id
      : undefined,
    weapon_sets: weaponSetNodes,
  }), [visibleNodes, activeClass, activeAscId, weaponSetNodes]);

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

  const pathFor = useCallback((node?: UiPassiveNode) => {
    if (!node || !graph || allocated.has(node.id) || !isAllocatablePlannerNode(node, activeAscId)) return [];
    return graph.paths[node.id] ?? [];
  }, [graph, allocated, activeAscId]);
  const hoverPath = useMemo(() => pathFor(hover?.node), [pathFor, hover?.node]);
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

  const filledSockets = useMemo(() => {
    const vault = new Map(vaultItems.map((item) => [item.id, item]));
    const filled = new Map<number, ParsedItemMeta | null>();
    for (const [node, id] of Object.entries(jewelSocketItemIds)) {
      const item = vault.get(id);
      if (Number(node) > 0 && item) filled.set(Number(node), item);
    }
    // Even packets without display text protect a socket from refunds.
    for (const [id, packets] of build.socketed_jewels ?? []) {
      if (!packets.length || filled.has(id)) continue;
      const raw = packets.find((p) => p.provenance?.raw_text)?.provenance?.raw_text;
      filled.set(id, raw ? parseRawItemText(`jewel:${id}`, raw) : null);
    }
    return filled;
  }, [vaultItems, jewelSocketItemIds, build.socketed_jewels]);

  const circles = useMemo(() => {
    const areas = new Map<number, JewelCircle>();
    for (const socket of sockets) {
      const item = filledSockets.get(socket.id);
      if (!catalog || !item) continue;
      const area = jewelCircle(socket, item.rawText, catalog.raw.passives, displayPacks);
      if (area) areas.set(socket.id, area);
    }
    return areas;
  }, [sockets, filledSockets, catalog, displayPacks]);

  const [socketChoice, selectSocket] = useState<number>();
  const socketId = (sockets.find((socket) => socket.id === socketChoice) ?? sockets[0])?.id;
  const selectedCircle = socketId == null ? undefined : circles.get(socketId);
  const jewel = socketId == null ? undefined : filledSockets.get(socketId);
  const [comparison, setComparison] = useState<JewelCircle | null>(null);
  const [jewelDraft, setJewelDraft] = useState("");
  const rawJewel = jewel ? jewel.rawText || [...jewel.implicits, ...jewel.explicits].join("\n") : "";
  useEffect(() => {
    selectSocket(socketId);
    setJewelDraft(rawJewel);
  }, [socketId, rawJewel]);
  useEffect(() => setComparison(null), [selectedCircle, sidebarTab]);

  const applyNodes = ({ added = [], removed = [] }: Partial<TreePreview>) => {
    const keep = new Set(allocated);
    for (const id of removed) keep.delete(id);
    setPassiveNodes([...keep, ...added]);
  };
  const selectNode = (node: UiPassiveNode) => {
    if (!allocated.has(node.id)) {
      const path = pathFor(node);
      if (path.length) applyNodes({ added: path });
      else if (graph && isAllocatablePlannerNode(node, activeAscId)) notify(t("tree.noPath"), "warning");
      return;
    }
    if (node.kind === "class_start" || node.kind === "ascendancy_start") return;
    if (node.is_attr || node.kind === "jewel_socket") {
      setSidebarOpen(true);
      setSidebarTab("attr");
      if (node.kind === "jewel_socket") selectSocket(node.id);
      return;
    }
    if (!graph) return;
    if (graph.bridges.includes(node.id)) return notify(t("tree.bridge"), "warning");
    applyNodes({ removed: [node.id] });
  };

  const hasWeapons = weaponSetNodes.some((nodes) => nodes.length);
  const hasThird = weaponSetNodes[2].length > 0;
  const weaponViewMode = !hasWeapons || (weaponView === 3 && !hasThird) ? "all" : weaponView;

  return (
    <div className="h-full w-full flex flex-col lg:flex-row relative overflow-hidden">
      <div className="@container flex-1 min-w-0 min-h-0 relative h-full">
        {catalog ? (
          <TreeCanvas
            visibleNodes={visibleNodes}
            passiveById={catalog.passiveById}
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

        <div className={cn(toolbar, "top-3")}>
          <div className={cn(controls, "gap-2 px-2.5 py-2 min-w-0 @max-xl:flex-1")}>
            <SearchIcon className="size-3.5 text-muted shrink-0" />
            <Input
              type="search"
              value={search}
              onValueChange={setSearch}
              aria-label={t("tree.searchPlaceholder")}
              aria-keyshortcuts="Enter Shift+Enter"
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.nativeEvent.isComposing || !searchMatches.size) return;
                e.preventDefault();
                const ids = [...searchMatches];
                const index = cameraCmd.kind === "focusNode" ? ids.indexOf(cameraCmd.nodeId) : -1;
                const next = e.shiftKey ? (index <= 0 ? ids.length - 1 : index - 1) : (index + 1) % ids.length;
                focusNode(ids[next]);
              }}
              placeholder={t("tree.searchPlaceholder")}
              className="min-w-0 w-48 @xl:w-64 bg-transparent text-xs text-fg placeholder:text-muted"
            />
            {searchMatches.size > 0 ? (
              <Badge variant="primary" aria-live="polite">
                {searchMatches.size}
                {cameraCmd.kind === "focusNode" && searchMatches.has(cameraCmd.nodeId) ? (
                  <span className="sr-only">{localizePassive(cameraCmd.nodeId)}</span>
                ) : null}
              </Badge>
            ) : null}
          </div>

          <div
            role="group"
            aria-label={t("tree.weaponView")}
            className={cn(controls, "flex-wrap gap-1 p-1 text-xs @max-xl:order-last", !hasWeapons && "hidden")}
          >
            {(["all", "shared", ...WEAPON_SETS] as const).map((mode) => {
              if (mode === 3 && !hasThird) return null;
              const style = typeof mode === "number" ? WEAPON_SET_STYLES[mode] : null;
              const count = typeof mode === "number" ? weaponSetNodes[mode - 1].length : 0;
              const label = typeof mode === "number" ? t("tree.viewSetShort", { set: mode })
                : t(mode === "all" ? "tree.viewAll" : "tree.viewShared");
              return (
                <PlainButton
                  key={mode}
                  aria-pressed={weaponViewMode === mode}
                  aria-label={count ? `${label} · ${t("tree.allocatedCount", { count })}` : undefined}
                  onClick={() => setWeaponView(mode)}
                  className={cn(toggleStyle, "h-7 px-2")}
                >
                  {style ? (
                    <svg viewBox="0 0 18 6" className="w-4 h-1.5 shrink-0" aria-hidden="true">
                      <line
                        x1="1" y1="3" x2="17" y2="3"
                        stroke={style.color}
                        strokeWidth="2.5"
                        strokeLinecap="round"
                        strokeDasharray={style.svgDash}
                      />
                    </svg>
                  ) : null}
                  {label}
                  {count > 0 ? <span className="font-mono text-[10px] opacity-80">{count}</span> : null}
                </PlainButton>
              );
            })}
            <PlainButton
              disabled={weaponViewMode === "shared"}
              aria-pressed={weaponViewMode !== "shared" && exclusiveOnly}
              title={t("tree.viewExclusiveOnlyHint")}
              onClick={() => setExclusiveOnly((v) => !v)}
              className="h-7 px-2 rounded-app-sm border border-border text-muted hover:text-fg cursor-pointer disabled:opacity-35 aria-pressed:border-[#38bdf8]/60 aria-pressed:bg-[#38bdf8]/15 aria-pressed:text-[#38bdf8] aria-pressed:font-semibold"
            >
              {t("tree.viewExclusiveOnly")}
            </PlainButton>
          </div>

          <div className={cn(controls, "gap-1 p-1")}>
            <Button
              size="sm" title={t("tree.heatmapLabel")}
              variant={showHeatmap ? "primary" : "ghost"}
              aria-pressed={showHeatmap}
              disabled={powerLoading || !powerQuery}
              onClick={() => heatmap.scores.size ? setHeatmapOn(!heatmapOn) : scanNodes()}
            >
              {powerLoading ? (
                <LoaderCircleIcon className="size-3.5 animate-spin" />
              ) : (
                <FlameIcon className="size-3.5" />
              )}
              <span className="@max-xl:sr-only">{t("tree.heatmapLabel")}</span>
            </Button>
            <Button
              size="sm" title={t("tree.sidebarToggle")}
              variant={sidebarOpen ? "secondary" : "ghost"}
              aria-expanded={sidebarOpen}
              onClick={() => setSidebarOpen((v) => !v)}
            >
              {sidebarOpen ? (
                <PanelRightCloseIcon className="size-3.5" />
              ) : (
                <PanelRightOpenIcon className="size-3.5" />
              )}
              <span className="@max-xl:sr-only">{t("tree.sidebarToggle")}</span>
            </Button>
          </div>
        </div>

        {hover ? (
          <div
            className="pointer-events-none absolute z-20 w-72 max-w-[calc(100%-1rem)] max-h-[50%] overflow-hidden rounded-app border border-primary/45 bg-surface-overlay/96 backdrop-blur p-3 shadow-[var(--shadow-lg)] space-y-1.5"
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
            {hover.node.stats?.length ? (
              <ul className="p-0 list-none space-y-0.5 text-[11px] text-fg-subtle">
                {hover.node.stats.slice(0, 6).map((s, i) => (
                  <li key={i}>{translateMod(s)}</li>
                ))}
              </ul>
            ) : null}
            {hoverDelta ? (
              <div className="pt-1.5 border-t border-border flex flex-wrap gap-2.5 text-[11px] tabular-nums">
                {!hoverDelta.complete ? <span className="text-warning">{t("plan.incomplete")}</span> : null}
                {hoverDelta.deltas.map(({ metric, delta }) => (
                  Math.abs(delta) > (metric.endsWith("_dps") ? 0.1 : 0.5) ? (
                    <span key={metric} className={delta > 0 ? "text-positive" : "text-negative"}>
                      {t(`metric.${metric}` as TranslationKey)} {formatDelta(delta, metric)}
                    </span>
                  ) : null
                ))}
              </div>
            ) : null}
          </div>
        ) : null}

        <div className={cn(toolbar, "bottom-3")}>
          <div className={cn(controls, "flex-wrap gap-2 p-1 text-xs max-w-full")}>
            <Badge variant="primary">
              {t("tree.allocatedCount", { count: treeCount })}
            </Badge>

            <select
              aria-label={t("tree.classLabel")}
              value={activeClass?.name ?? "Warrior"}
              onChange={(e) => {
                setClassName(e.target.value);
                setCameraCmd({ kind: "fitBuild" });
              }}
              className={selectStyle}
            >
              {classes.map((c) => (
                <option key={c.name} value={c.name}>
                  {localizeAscendancy(c.name, c.name)}
                </option>
              ))}
            </select>

            <select
              aria-label={t("tree.ascLabel")}
              value={activeAsc?.name ?? ""}
              onChange={(e) => {
                setAscendancyName(e.target.value);
                setCameraCmd({ kind: e.target.value ? "focusAsc" : "fitBuild" });
              }}
              className={selectStyle}
            >
              <option value="">{t("library.ascendancyNone")}</option>
              {(activeClass?.ascendancies ?? []).map((a) => (
                <option key={a.id} value={a.name}>
                  {localizeAscendancy(a.id, a.name)}
                </option>
              ))}
            </select>

          </div>

          <div className={cn(controls, "gap-1 p-1")}>
            <Button size="sm" title={t("tree.fitBuild")} variant="ghost" onClick={() => setCameraCmd({ kind: "fitBuild" })}>
              <CrosshairIcon className="size-3.5" />
              <span className="@max-xl:sr-only">{t("tree.fitBuild")}</span>
            </Button>
            <Button size="sm" title={t("tree.resetView")} variant="ghost" onClick={() => setCameraCmd({ kind: "reset" })}>
              <RotateCcwIcon className="size-3.5" />
              <span className="@max-xl:sr-only">{t("tree.resetView")}</span>
            </Button>
            {activeAscId ? (
              <Button
                size="sm" title={t("tree.focusAsc")}
                variant="outline"
                onClick={() => setCameraCmd({ kind: "focusAsc" })}
              >
                <CompassIcon className="size-3.5" />
                <span className="@max-xl:sr-only">{t("tree.focusAsc")}</span>
              </Button>
            ) : null}
            {treeCount > 0 ? (
              <Button size="sm" variant="danger" onClick={() => setPassiveNodes(rewards)}>
                <Trash2Icon className="size-3.5" />
                {t("tree.clearAll")}
              </Button>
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
            max={TREE_SIDE_MAX}
            defaultWidth={TREE_SIDE_DEFAULT}
            label={t("layout.resizeRightSidebar")}
            onChange={handleSideWidth}
          />
          <aside
            style={{ "--tree-side-w": `${sideWidth}px` } as React.CSSProperties}
            className="w-full lg:w-[var(--tree-side-w)] shrink-0 border-t lg:border-t-0 lg:border-l border-border bg-surface flex flex-col max-h-[52dvh] lg:max-h-full lg:h-full overflow-hidden z-10"
          >
            <div className="shrink-0 flex items-center gap-1 p-2 border-b border-border bg-bg/40">
              {tabs.map(([tab, key, Icon]) => (
                <PlainButton
                  key={tab}
                  aria-pressed={sidebarTab === tab}
                  onClick={() => setSidebarTab(tab)}
                  className={cn(toggleStyle, "min-w-0 flex-1 justify-center h-8 text-xs")}
                >
                  <Icon className="size-3.5 shrink-0" />
                  <span className="truncate">{t(key)}</span>
                </PlainButton>
              ))}
            </div>

            <div className="flex-1 min-h-0 overflow-y-auto p-3.5 space-y-4">
              {sidebarTab !== "attr" ? (
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs text-muted">
                    {t("items.targetMetric")}
                  </span>
                  <select
                    aria-label={t("items.targetMetric")}
                    value={metric}
                    onChange={(e) => setMetric(e.target.value as MetricId)}
                    className={selectStyle}
                  >
                    {(["combined_dps", "minion_dps", "ehp", "max_life", "max_es"] as const).map((id) => (
                      <option key={id} value={id}>{t(`metric.${id}`)}</option>
                    ))}
                  </select>
                </div>
              ) : null}

              {sidebarTab !== "attr" && issues > 0 ? (
                <p className="text-[11px] text-warning bg-warning-bg/45 border border-warning/30 rounded-app-sm px-2.5 py-2 leading-relaxed">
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
                      onClick={scanNodes}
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

                  {powerScan && powerScan.length > 0 ? (
                    <div className="divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                      {powerScan.slice(0, 30).map((row) => {
                        const id = row.ids.at(-1)!;
                        const rank = heatmap.ranks.get(id);
                        const name = localizePassive(id);
                        return (
                          <div key={id} className="relative p-2.5 space-y-1.5 hover:bg-surface-raised/50 transition-colors">
                            <div className="flex items-center justify-between gap-2">
                              <PlainButton
                                onClick={() => focusNode(id)}
                                className="text-xs font-semibold text-fg hover:text-primary text-left cursor-pointer flex items-center gap-1.5 min-w-0 after:absolute after:inset-0"
                              >
                                {rank ? (
                                  <span className="inline-flex items-center justify-center size-4 rounded-full border border-[#fde047]/70 bg-[#fde047]/15 text-[10px] font-bold text-[#fde047] shrink-0">
                                    {rank}
                                  </span>
                                ) : null}
                                <span className="truncate">{name}</span>
                              </PlainButton>
                              <div className="flex items-center gap-1.5 shrink-0">
                                <Badge variant="outline">{t("tree.pathPoints", { count: row.ids.length })}</Badge>
                                <Button
                                  size="sm"
                                  variant="outline"
                                  className="relative"
                                  aria-label={`${t("passives.allocate")} ${name}`}
                                  onClick={() => {
                                    applyNodes({ added: row.ids });
                                    focusNode(id);
                                  }}
                                >
                                  {t("passives.allocate")}
                                </Button>
                              </div>
                            </div>
                            <div className="flex items-center justify-between gap-2 text-[11px] tabular-nums">
                              <div className="flex items-center gap-2">
                                <span className={row.delta > 0 ? "font-semibold text-positive" :
                                  row.delta < 0 ? "font-semibold text-negative" : "text-muted"}>
                                  {formatDelta(row.delta, metric)} ({formatPct(row.pct_change)})
                                </span>
                                <span className="text-muted">
                                  {t("tree.perPoint", { value: formatDelta(row.per_point, metric) })}
                                </span>
                              </div>
                              <span className={row.complete ? "text-positive font-medium" : "text-warning font-medium"}>
                                {row.complete ? t("plan.complete") : row.added_unsupported
                                  ? t("tree.addsUnsupported", { count: row.added_unsupported })
                                  : t("plan.incomplete")}
                              </span>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <p className="text-xs text-muted">{t("tree.powerDesc")}</p>
                  )}
                </div>
              ) : null}

              {sidebarTab === "attr" ? (
                <div className="space-y-5">
                  <div className="space-y-2.5">
                    <div className="text-xs font-semibold text-fg">
                      {t("tree.attrSummary", { count: attrNodes.size })}
                    </div>
                    <div className="grid grid-cols-3 gap-2 text-center">
                      {attributes.map(({ code, label, color, count }) => (
                        <div key={code} className="rounded-app-sm border border-border bg-bg/60 p-2 space-y-1">
                          <div className="text-[11px] font-bold" style={{ color }}>{label}</div>
                          <div className="text-sm font-bold text-fg tabular-nums">{count} (+{count * 5})</div>
                          <PlainButton
                            disabled={!attrNodes.size}
                            onClick={() => {
                              const choices = new Map(build.passive_attribute_choices);
                              for (const id of attrNodes.keys()) choices.set(id, code);
                              setPassiveNodes([...allocated], [...choices]);
                            }}
                            className="w-full py-0.5 rounded bg-surface-raised hover:bg-accent text-[10px] text-fg-subtle hover:text-accent-fg cursor-pointer disabled:opacity-40"
                          >
                            {t("tree.attrSetAll", { attr: label })}
                          </PlainButton>
                        </div>
                      ))}
                    </div>

                    {attrNodes.size > 0 ? (
                      <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40">
                        {[...attrNodes].map(([id, selected]) => (
                          <div key={id} className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs">
                            <PlainButton onClick={() => focusNode(id)} className="text-muted hover:text-fg truncate cursor-pointer text-left">
                              {localizePassive(id)} <span className="font-mono text-[10px] opacity-70">#{id}</span>
                            </PlainButton>
                            <div className="flex items-center gap-1 shrink-0">
                              {attributes.map(({ code, short, label }) => (
                                <PlainButton
                                  key={code}
                                  aria-label={`${label} #${id}`}
                                  aria-pressed={selected === code}
                                  onClick={() => setAttributeChoice(id, code)}
                                  className="px-1.5 py-0.5 rounded text-[10px] cursor-pointer text-muted hover:text-fg aria-pressed:bg-primary aria-pressed:text-primary-fg aria-pressed:font-bold aria-[pressed=false]:border aria-[pressed=false]:border-border"
                                >
                                  {short}
                                </PlainButton>
                              ))}
                            </div>
                          </div>
                        ))}
                      </div>
                    ) : null}
                  </div>

                  <div className="space-y-3 border-t border-border pt-4">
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
                              <PlainButton
                                key={id}
                                aria-pressed={socketId === id}
                                onClick={() => {
                                  selectSocket(id);
                                  setComparison(null);
                                  const area = circles.get(id);
                                  focusNode(area?.center.id ?? id, area?.radius);
                                }}
                                className="px-2.5 py-1 rounded-app-sm border border-border bg-bg text-xs text-muted hover:text-fg cursor-pointer max-w-full truncate aria-pressed:border-primary aria-pressed:bg-accent aria-pressed:text-accent-fg aria-pressed:font-medium"
                              >
                                {item ? translateName(item.title) : `#${id}`}
                              </PlainButton>
                            );
                          })}
                        </div>
                        <div className="text-xs font-medium text-fg-subtle">
                          {t("tree.jewelSocketTitle", { id: socketId })}
                        </div>
                        {selectedCircle ? (
                          <JewelCoverage
                            circle={selectedCircle}
                            allocated={allocated}
                            comparison={comparison}
                            onFocus={(area) => {
                              setComparison(area === selectedCircle ? null : area);
                              focusNode(area.center.id, area.radius);
                            }}
                          />
                        ) : null}
                        <JewelEditor
                          key={socketId}
                          socketId={socketId}
                          jewel={jewel}
                          draft={jewelDraft}
                          setDraft={setJewelDraft}
                        />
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

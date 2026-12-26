import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import {
  CrosshairIcon,
  ListIcon,
  Maximize2Icon,
  SearchIcon,
  SparklesIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { findPassivePath } from "../../engine/catalog";
import { formatDelta, formatPct } from "../../engine/format";
import type { BuildPatch, MetricId, UiPassiveNode, WhatIfDelta } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import { Input } from "../../components/ui/Field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import { PlanReportTable } from "../shared/PlanReportTable";
import {
  TreeCanvas,
  type TreeCameraCommand,
  type TreeHoverState,
} from "./TreeCanvas";

const POWER_METRICS: readonly MetricId[] = [
  "combined_dps",
  "max_life",
  "max_es",
  "armour",
  "evasion",
];

function cleanStatLine(raw: string): string {
  return raw.replace(/\[(?:[^|\]]+\|)?([^\]]+)\]/g, "$1");
}

export function TreePanel() {
  const { t, locale } = useI18n();
  const {
    build,
    catalog,
    localizePassive,
    localizeAscendancy,
    setClassName,
    setPassiveNodes,
    setAttributeChoice,
    setJewelSocketPackets,
    decodeItemText,
    previewWhatIf,
    planReports,
    planLoading,
    planErrors,
    runPlan,
    notify,
  } = useBuild();

  const [search, setSearch] = useState("");
  const deferredSearch = useDeferredValue(search);
  const [matchCursor, setMatchCursor] = useState(0);
  const [cameraCmd, setCameraCmd] = useState<TreeCameraCommand>({
    seq: 1,
    kind: "fitBuild",
  });
  const [hover, setHover] = useState<TreeHoverState | null>(null);
  const [hoverDeltas, setHoverDeltas] = useState<WhatIfDelta[] | null>(null);
  const [specialNode, setSpecialNode] = useState<UiPassiveNode | null>(null);
  const [jewelPaste, setJewelPaste] = useState("");
  const [showList, setShowList] = useState(false);
  const [powerMetric, setPowerMetric] = useState<MetricId>("combined_dps");

  const hoverAbort = useRef<AbortController | null>(null);

  const allocated = useMemo(
    () => new Set<number>(build.allocated_passives ?? []),
    [build.allocated_passives],
  );
  const attrChoiceMap = useMemo(
    () => new Map<number, string>(build.passive_attribute_choices ?? []),
    [build.passive_attribute_choices],
  );

  const classMeta = useMemo(
    () =>
      catalog?.raw.classes.find(
        (c) => c.name.toLowerCase() === (build.class_name ?? "warrior").toLowerCase(),
      ),
    [catalog, build.class_name],
  );
  const startNode = classMeta?.start_node;

  const nodes = catalog?.raw.passives ?? [];
  const passiveById = catalog?.passiveById ?? new Map<number, UiPassiveNode>();

  // Search matches across localized name, English name, and stat lines
  const searchMatchList = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    if (!q || !catalog) return [];
    const hits: UiPassiveNode[] = [];
    for (const n of nodes) {
      if (
        n.name.toLowerCase().includes(q) ||
        localizePassive(n.id).toLowerCase().includes(q) ||
        (n.stats?.some((s) => s.toLowerCase().includes(q)) ?? false)
      ) {
        hits.push(n);
      }
    }
    return hits;
  }, [deferredSearch, catalog, nodes, localizePassive]);

  const searchMatches = useMemo(
    () => new Set(searchMatchList.map((n) => n.id)),
    [searchMatchList],
  );

  // Power scores map for heatmap overlay from latest planPassives report
  const powerScores = useMemo(() => {
    const map = new Map<number, number>();
    const report = planReports.passives;
    if (!report) return map;
    for (const row of report.ranked) {
      const id = Number(row.id);
      if (Number.isInteger(id) && row.delta > 0) {
        map.set(id, row.delta);
      }
    }
    return map;
  }, [planReports.passives]);

  // Debounced live What-If delta preview on node hover
  useEffect(() => {
    hoverAbort.current?.abort();
    setHoverDeltas(null);
    if (!hover) return;
    const isAlloc = allocated.has(hover.node.id);
    if (!isAlloc && (hover.path.length === 0 || hover.path.length > 12)) return;

    const timer = window.setTimeout(() => {
      const controller = new AbortController();
      hoverAbort.current = controller;
      const patches: BuildPatch[] = isAlloc
        ? [{ op: "deallocate_passive", graph_id: hover.node.id }]
        : hover.path.map((graph_id) => ({ op: "allocate_passive", graph_id }));
      void previewWhatIf(
        patches,
        ["combined_dps", "max_life", "max_es", "max_mana"],
        controller.signal,
      )
        .then((rep) => {
          if (!controller.signal.aborted) {
            setHoverDeltas(rep.deltas.filter((d) => Math.abs(d.delta) > 1e-4));
          }
        })
        .catch(() => {});
    }, 85);

    return () => {
      window.clearTimeout(timer);
      hoverAbort.current?.abort();
    };
  }, [hover?.node.id, allocated, previewWhatIf]);

  const handleToggleNode = (node: UiPassiveNode, path: number[]) => {
    if (allocated.has(node.id)) {
      if (node.is_attr || node.kind === "jewel_socket") {
        setSpecialNode(node);
        // Clicking an already-selected special node removes it only if it's already open.
        if (specialNode?.id !== node.id) return;
      }
      setPassiveNodes([...allocated].filter((id) => id !== node.id));
    } else {
      const toAdd = path.length > 0 ? path : [node.id];
      const next = [...allocated, ...toAdd];
      const attrChoices = [...(build.passive_attribute_choices ?? [])];
      const defaultAttr =
        build.class_name?.toLowerCase() === "witch" ||
        build.class_name?.toLowerCase() === "sorceress"
          ? "int"
          : build.class_name?.toLowerCase() === "ranger" ||
              build.class_name?.toLowerCase() === "huntress"
            ? "dex"
            : "str";
      for (const addedId of toAdd) {
        if (passiveById.get(addedId)?.is_attr && !attrChoiceMap.has(addedId)) {
          attrChoices.push([addedId, defaultAttr]);
        }
      }
      setPassiveNodes(next, attrChoices);
    }
  };

  const handleScanFrontier = () => {
    // Collect unallocated nodes within 2 hops of allocated tree (up to 40 high-signal nodes)
    const frontier = new Set<number>();
    const hop1: number[] = [];
    const seeds =
      allocated.size > 0 ? [...allocated] : startNode ? [startNode] : [];
    for (const sid of seeds) {
      const n = passiveById.get(sid);
      if (!n?.out) continue;
      for (const o of n.out) {
        if (!allocated.has(o) && passiveById.has(o)) {
          frontier.add(o);
          hop1.push(o);
        }
      }
    }
    for (const h1 of hop1) {
      const n = passiveById.get(h1);
      if (!n?.out) continue;
      for (const o of n.out) {
        const target = passiveById.get(o);
        if (!allocated.has(o) && target && (target.kind === "notable" || target.kind === "keystone")) {
          frontier.add(o);
        }
      }
    }
    const candidates = [...frontier].slice(0, 40);
    if (candidates.length === 0) return;
    void runPlan({
      kind: "passives",
      candidates,
      metric: powerMetric,
      top_k: 12,
    });
  };

  const handleSocketJewel = async () => {
    if (!specialNode || !jewelPaste.trim()) return;
    try {
      const decoded = await decodeItemText(jewelPaste.trim(), locale, "jewel");
      const slots = decoded.flatMap((d) => (d.status === "resolved" ? d.slots : []));
      if (slots.length === 0) {
        notify("No recognized jewel stats found", "warning");
        return;
      }
      setJewelSocketPackets(specialNode.id, [
        {
          instance_id: `ui_jewel:${specialNode.id}`,
          domain: { kind: "clipboard", slot: "jewel", locale },
          slots,
          provenance: {
            entity_id: `jewel:${specialNode.id}`,
            origin: "authored",
            raw_text: jewelPaste.trim(),
          },
        },
      ]);
      setJewelPaste("");
      notify(t("items.pasteResolved", { count: slots.length }), "positive");
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "negative");
    }
  };

  const jumpToSearchMatch = () => {
    if (searchMatchList.length === 0) return;
    const hit = searchMatchList[matchCursor % searchMatchList.length]!;
    setMatchCursor((c) => c + 1);
    setCameraCmd((prev) => ({ seq: prev.seq + 1, kind: "focusNode", nodeId: hit.id }));
  };

  const planReport = planReports.passives;
  const isPlanning = Boolean(planLoading.passives);
  const planError = planErrors.passives;

  return (
    <div className="space-y-[var(--space-gap)]">
      {/* Toolbar */}
      <Card>
        <CardContent className="pt-3 pb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2 flex-1 min-w-[14rem]">
            <div className="relative flex-1 min-w-[12rem] max-w-sm">
              <SearchIcon
                className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                aria-hidden="true"
              />
              <Input
                value={search}
                onValueChange={(v) => {
                  setSearch(v);
                  setMatchCursor(0);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") jumpToSearchMatch();
                }}
                placeholder={t("tree.searchPlaceholder")}
                className="pl-8"
              />
            </div>
            {search.trim() ? (
              <Button
                variant="outline"
                size="sm"
                disabled={searchMatchList.length === 0}
                onClick={jumpToSearchMatch}
              >
                {searchMatchList.length} hits
              </Button>
            ) : null}

            <Select
              items={(catalog?.raw.classes ?? []).map((c) => ({
                value: c.name,
                label: localizeAscendancy(c.name, c.name),
              }))}
              value={build.class_name ?? "Warrior"}
              onValueChange={(val) => {
                if (!val) return;
                setClassName(val);
                const target = catalog?.raw.classes.find((c) => c.name === val);
                if (target?.start_node) {
                  setCameraCmd((prev) => ({
                    seq: prev.seq + 1,
                    kind: "focusNode",
                    nodeId: target.start_node,
                  }));
                }
              }}
            >
              <SelectTrigger aria-label={t("tree.classLabel")} className="w-32">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {(catalog?.raw.classes ?? []).map((c) => (
                  <SelectItem key={c.name} value={c.name}>
                    {localizeAscendancy(c.name, c.name)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant="primary" className="font-mono tabular-nums">
              {t("tree.allocatedCount", { count: allocated.size })}
            </Badge>
            <Button
              variant="secondary"
              size="sm"
              onClick={() =>
                setCameraCmd((prev) => ({ seq: prev.seq + 1, kind: "fitBuild" }))
              }
            >
              <CrosshairIcon className="size-3.5" aria-hidden="true" />
              {t("tree.fitBuild")}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() =>
                setCameraCmd((prev) => ({ seq: prev.seq + 1, kind: "reset" }))
              }
            >
              <Maximize2Icon className="size-3.5" aria-hidden="true" />
              {t("tree.resetView")}
            </Button>
            <Button
              variant={showList ? "primary" : "ghost"}
              size="sm"
              onClick={() => setShowList((v) => !v)}
            >
              <ListIcon className="size-3.5" aria-hidden="true" />
              {t("tree.listToggle")}
            </Button>
            {allocated.size > 0 ? (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setPassiveNodes([], [])}
              >
                <Trash2Icon className="size-3.5 text-negative" aria-hidden="true" />
                {t("tree.clearAll")}
              </Button>
            ) : null}
          </div>
        </CardContent>
      </Card>

      {/* Interactive Canvas2D Passive Tree + Floating Hover Tooltip */}
      <div className="relative">
        <TreeCanvas
          nodes={nodes}
          passiveById={passiveById}
          allocated={allocated}
          attrChoiceMap={attrChoiceMap}
          searchMatches={searchMatches}
          powerScores={powerScores}
          startNode={startNode}
          cameraCmd={cameraCmd}
          onToggleNode={handleToggleNode}
          onSelectSpecial={setSpecialNode}
          onHoverChange={setHover}
        />

        {/* Subtle bottom-left interaction legend */}
        <div className="pointer-events-none absolute bottom-2.5 left-2.5 rounded-app-sm bg-[#0e1116]/85 border border-border/70 px-2.5 py-1 text-[11px] text-fg-subtle backdrop-blur-xs">
          {t("tree.clickHint")}
        </div>

        {/* Hover Node Tooltip with Live CoW What-If Delta */}
        {hover ? (
          <div
            className="pointer-events-none absolute z-20 w-72 max-w-[calc(100%-1.5rem)] rounded-app border border-border-strong bg-surface-overlay/95 p-3 shadow-[var(--shadow-lg)] space-y-1.5 text-xs backdrop-blur-sm"
            style={{
              left: Math.min(Math.max(12, hover.x + 16), 540),
              top: Math.max(12, hover.y - 12),
            }}
          >
            <div className="flex items-start justify-between gap-2">
              <div className="font-semibold text-fg leading-snug">
                {localizePassive(hover.node.id)}
              </div>
              <div className="flex items-center gap-1 shrink-0">
                {!allocated.has(hover.node.id) && hover.path.length > 0 ? (
                  <Badge variant="primary" className="font-mono">
                    {t("tree.pathPoints", { count: hover.path.length })}
                  </Badge>
                ) : null}
                <Badge variant="neutral" className="text-[10px]">
                  {hover.node.kind}
                </Badge>
              </div>
            </div>

            {hover.node.stats && hover.node.stats.length > 0 ? (
              <ul className="m-0 p-0 list-none space-y-0.5 text-[11px] text-fg-subtle leading-relaxed">
                {hover.node.stats.map((line, i) => (
                  <li key={i}>{cleanStatLine(line)}</li>
                ))}
              </ul>
            ) : null}

            {hoverDeltas && hoverDeltas.length > 0 ? (
              <div className="pt-1.5 mt-1 border-t border-border space-y-0.5">
                {hoverDeltas.map((d) => (
                  <div
                    key={d.metric}
                    className="flex items-center justify-between gap-2 text-[11px]"
                  >
                    <span className="text-muted">
                      {t(`metric.${d.metric as MetricId}` as TranslationKey)}
                    </span>
                    <span
                      className={`font-mono font-semibold tabular-nums ${
                        d.delta > 0 ? "text-positive" : "text-negative"
                      }`}
                    >
                      {formatDelta(d.delta, d.metric)} ({formatPct(d.pct_change)})
                    </span>
                  </div>
                ))}
              </div>
            ) : null}
          </div>
        ) : null}
      </div>

      {/* Special Node Drawer (Attribute Travel Node or Jewel Socket) */}
      {specialNode ? (
        <Card>
          <CardHeader>
            <CardTitle>
              {specialNode.is_attr
                ? `${t("tree.attrNodeTitle")} · #${specialNode.id}`
                : t("tree.jewelSocketTitle", { id: specialNode.id })}
            </CardTitle>
            <Button
              variant="ghost"
              size="icon"
              onClick={() => setSpecialNode(null)}
              aria-label={t("settings.close")}
            >
              <XIcon className="size-3.5" aria-hidden="true" />
            </Button>
          </CardHeader>
          <CardContent className="space-y-3">
            {specialNode.is_attr ? (
              <div className="flex flex-wrap items-center gap-2">
                {(
                  [
                    ["str", "Strength (+5 Str)", "text-[#ef4444]"],
                    ["dex", "Dexterity (+5 Dex)", "text-[#22c55e]"],
                    ["int", "Intelligence (+5 Int)", "text-[#3b82f6]"],
                  ] as const
                ).map(([attr, label, colorCls]) => {
                  const active = (attrChoiceMap.get(specialNode.id) ?? "str") === attr;
                  return (
                    <Button
                      key={attr}
                      variant={active ? "primary" : "outline"}
                      size="sm"
                      onClick={() => setAttributeChoice(specialNode.id, attr)}
                    >
                      <span className={active ? "" : colorCls}>{label}</span>
                    </Button>
                  );
                })}
              </div>
            ) : (
              <div className="space-y-2">
                <textarea
                  rows={3}
                  value={jewelPaste}
                  onChange={(e) => setJewelPaste(e.target.value)}
                  placeholder={t("tree.jewelPasteHint")}
                  className="w-full rounded-app-sm border border-border bg-bg px-2.5 py-2 text-xs font-mono text-fg"
                />
                <div className="flex gap-2">
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={!jewelPaste.trim()}
                    onClick={() => void handleSocketJewel()}
                  >
                    Socket Jewel
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setJewelSocketPackets(specialNode.id, [])}
                  >
                    Clear Socket
                  </Button>
                </div>
              </div>
            )}
          </CardContent>
        </Card>
      ) : null}

      {/* Optional Allocated Nodes List */}
      {showList ? (
        <Card>
          <CardHeader>
            <CardTitle>{t("passives.title")}</CardTitle>
            <Badge variant="neutral">{allocated.size}</Badge>
          </CardHeader>
          <CardContent>
            {allocated.size === 0 ? (
              <p className="text-xs text-muted m-0">{t("passives.empty")}</p>
            ) : (
              <div className="flex flex-wrap gap-1.5 max-h-48 overflow-y-auto">
                {[...allocated].map((id) => (
                  <span
                    key={id}
                    className="inline-flex items-center gap-1 rounded-app-sm border border-border bg-bg px-2 py-1 text-xs"
                  >
                    <button
                      type="button"
                      onClick={() =>
                        setCameraCmd((prev) => ({
                          seq: prev.seq + 1,
                          kind: "focusNode",
                          nodeId: id,
                        }))
                      }
                      className="bg-transparent border-0 p-0 text-fg hover:text-primary cursor-pointer"
                    >
                      {localizePassive(id)}
                    </button>
                    <button
                      type="button"
                      aria-label={t("passives.removeAria", { id })}
                      onClick={() =>
                        setPassiveNodes([...allocated].filter((x) => x !== id))
                      }
                      className="bg-transparent border-0 p-0 text-muted hover:text-negative cursor-pointer"
                    >
                      <XIcon className="size-3" aria-hidden="true" />
                    </button>
                  </span>
                ))}
              </div>
            )}
          </CardContent>
        </Card>
      ) : null}

      {/* Node Power Optimizer */}
      <Card>
        <CardHeader className="flex-wrap gap-2">
          <div>
            <CardTitle className="flex items-center gap-1.5">
              <SparklesIcon className="size-4 text-primary" aria-hidden="true" />
              {t("tree.powerTitle")}
            </CardTitle>
            <CardDescription>{t("tree.powerDesc")}</CardDescription>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Select
              items={POWER_METRICS.map((m) => ({
                value: m,
                label: t(`metric.${m}` as TranslationKey),
              }))}
              value={powerMetric}
              onValueChange={(v) => {
                if (v) setPowerMetric(v as MetricId);
              }}
            >
              <SelectTrigger className="w-36">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {POWER_METRICS.map((m) => (
                  <SelectItem key={m} value={m}>
                    {t(`metric.${m}` as TranslationKey)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Button
              variant="primary"
              size="sm"
              disabled={isPlanning}
              onClick={handleScanFrontier}
            >
              {isPlanning ? t("tree.powerScanning") : t("tree.powerRun")}
            </Button>
          </div>
        </CardHeader>
        {planError || planReport ? (
          <CardContent className="space-y-3">
            {planError ? (
              <p role="alert" className="text-xs text-negative m-0">
                {t("passives.planError")}: {planError}
              </p>
            ) : null}
            {planReport ? (
              <PlanReportTable
                report={planReport}
                applyLabel={t("passives.allocate")}
                formatCandidate={(idStr) => {
                  const id = Number(idStr);
                  return Number.isInteger(id)
                    ? `${localizePassive(id)} (#${id})`
                    : idStr;
                }}
                onApply={(idStr) => {
                  const id = Number(idStr);
                  if (!Number.isInteger(id)) return;
                  const path = findPassivePath(
                    passiveById,
                    allocated,
                    id,
                    startNode,
                  );
                  const toAdd = path.length > 0 ? path : [id];
                  setPassiveNodes([...allocated, ...toAdd]);
                  setCameraCmd((prev) => ({
                    seq: prev.seq + 1,
                    kind: "focusNode",
                    nodeId: id,
                  }));
                }}
              />
            ) : null}
          </CardContent>
        ) : null}
      </Card>
    </div>
  );
}

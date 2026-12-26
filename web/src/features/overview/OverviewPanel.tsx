import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  ArrowRightIcon,
  CheckCircle2Icon,
  CircleIcon,
  LayersIcon,
  ShieldIcon,
  SparklesIcon,
  SwordsIcon,
  TreePineIcon,
  XIcon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { BrandMark } from "../../components/shared/BrandMark";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { useBuild, type WorkbenchRoute } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue } from "../../engine/format";
import { PAPER_SLOT_MAP, cloneBuildSpec } from "../../engine/presets";
import type { BuildPatch, MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";

interface AblationRow {
  key: string;
  label: string;
  kind: "item" | "support";
  dpsDelta: number;
  dpsPct: number;
  ehpDelta: number;
  lifeDelta: number;
}

export function OverviewPanel() {
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const {
    hasContent,
    build,
    catalog,
    ascendancyName,
    activeBuildName,
    activeStageName,
    enemyTier,
    evalReport,
    baseline,
    importSummary,
    skillGroups,
    activeSkillGroupId,
    selectSkillGroup,
    vaultItems,
    notes,
    localizeAscendancy,
    localizeBase,
    localizeSkill,
    translateName,
    evalBatch,
    evalSpec,
    setActiveRoute,
    updatePoolStats,
    setClassName,
  } = useBuild();

  const [dismissBanner, setDismissBanner] = useState(false);
  const [ablationRows, setAblationRows] = useState<AblationRow[]>([]);
  const [ablationLoading, setAblationLoading] = useState(false);
  const [groupDps, setGroupDps] = useState<Record<string, number>>({});

  // Compute individual DPS for imported skill groups (up to 8 groups) cleanly
  useEffect(() => {
    if (!hasContent || skillGroups.length === 0) {
      setGroupDps({});
      return;
    }
    const ctrl = new AbortController();
    let alive = true;
    void (async () => {
      const out: Record<string, number> = {};
      for (const grp of skillGroups.slice(0, 8)) {
        const mainGem = grp.gems.find((g) => !g.isSupport && g.enabled && g.skillId);
        if (!mainGem) continue;
        const spec = cloneBuildSpec(build);
        spec.skill_level = [mainGem.skillId, mainGem.level];
        spec.skill_quality = mainGem.quality;
        spec.skill_set_index = mainGem.statSetIndex;
        const sups = grp.gems.filter((g) => g.isSupport && g.enabled && g.skillId);
        spec.linked_supports = sups.map((g) => g.skillId);
        spec.linked_support_levels = sups
          .filter((g) => g.level > 1)
          .map((g) => [g.skillId, g.level]);
        try {
          const r = await evalSpec(spec, ctrl.signal);
          if (!alive) return;
          const entry = catalog?.skillById.get(mainGem.skillId);
          const isMinionSkill =
            entry?.types?.some((ty) => ty === "Minion" || ty === "Companion") ||
            mainGem.skillId === "SquireCompanionPlayer" ||
            mainGem.skillId.includes("TameBeast");
          const cDps = r.metrics.combined_dps ?? 0;
          out[grp.id] =
            cDps >= 1
              ? cDps
              : isMinionSkill
                ? (r.metrics.minion_dps ?? 0)
                : cDps;
        } catch {
          if (!alive) return;
        }
      }
      if (alive) setGroupDps(out);
    })();
    return () => {
      alive = false;
      ctrl.abort();
    };
  }, [hasContent, skillGroups, build, evalSpec]);

  // Run fast CoW removal ablation automatically when build changes
  const runAblation = async (signal?: AbortSignal) => {
    if (!hasContent || !evalReport) {
      setAblationRows([]);
      return;
    }
    const dpsMetric: MetricId =
      (evalReport.metrics.combined_dps ?? 0) < 1 &&
      (evalReport.metrics.minion_dps ?? 0) > 0
        ? "minion_dps"
        : "combined_dps";
    const baseDps = evalReport.metrics[dpsMetric] ?? 0;
    const baseEhp = evalReport.metrics.ehp ?? 0;
    const baseLife = evalReport.metrics.max_life ?? 0;

    const probes: Array<{
      key: string;
      label: string;
      kind: "item" | "support";
      patches: BuildPatch[];
    }> = [];

    // Group imported item packets by PoB2 itemId (`import_item_<id>_*`) so each equipped item
    // is ablated as ONE cohesive piece of gear with its real name & slot label!
    const vaultById = new Map(vaultItems.map((i) => [i.id, i]));
    const importedGroups = new Map<string, string[]>();
    const standalonePackets: typeof build.packets = [];

    for (const pkt of build.packets ?? []) {
      const m = pkt.instance_id.match(/^import_(?:item|named_legacy|squire)_(\d+)_/);
      if (m) {
        const id = m[1]!;
        const list = importedGroups.get(id);
        if (list) list.push(pkt.instance_id);
        else importedGroups.set(id, [pkt.instance_id]);
      } else if (
        pkt.instance_id.startsWith("ui_slot:") ||
        pkt.domain.kind === "item" ||
        pkt.domain.kind === "clipboard"
      ) {
        standalonePackets.push(pkt);
      }
    }

    const coveredSlots = new Set<string>();
    for (const [itemId, instIds] of importedGroups.entries()) {
      const meta = vaultById.get(itemId);
      const slotLbl = meta?.assignedSlot
        ? t(PAPER_SLOT_MAP.get(meta.assignedSlot)!.labelKey)
        : "";
      if (meta?.assignedSlot) {
        const engSlot = PAPER_SLOT_MAP.get(meta.assignedSlot)?.engineSlot;
        if (engSlot) coveredSlots.add(engSlot);
      }
      const title = meta ? translateName(meta.title) : `Item #${itemId}`;
      const label = slotLbl ? `${title} · ${slotLbl}` : title;
      probes.push({
        key: `imp:${itemId}`,
        label,
        kind: "item",
        patches: instIds.map((instance_id) => ({
          op: "remove_packet",
          instance_id,
        })),
      });
    }

    for (const pkt of standalonePackets.slice(0, 8)) {
      const slotKey = pkt.instance_id.replace(/^ui_slot:/, "");
      const metaSlot = PAPER_SLOT_MAP.get(slotKey as never);
      const rawEntity = pkt.provenance.entity_id || slotKey;
      const entityLabel = translateName(rawEntity);
      const label = metaSlot
        ? `${entityLabel} · ${t(metaSlot.labelKey)}`
        : translateName(pkt.provenance.entity_id || pkt.instance_id);
      probes.push({
        key: `pkt:${pkt.instance_id}`,
        label,
        kind: "item",
        patches: [{ op: "remove_packet", instance_id: pkt.instance_id }],
      });
    }

    // Also probe equipped bases for slots without item mod packets (e.g. blank/starter gear)
    const seenSlots = new Set<string>();
    for (const [slot, baseId] of build.equipped_bases ?? []) {
      if (coveredSlots.has(slot)) continue;
      const dedupeKey = `${slot}:${baseId}`;
      if (seenSlots.has(dedupeKey)) continue;
      seenSlots.add(dedupeKey);
      probes.push({
        key: `base:${dedupeKey}`,
        label: localizeBase(baseId),
        kind: "item",
        patches: [{ op: "unequip_base", slot }],
      });
    }

    if (probes.length === 0) {
      setAblationRows([]);
      return;
    }

    setAblationLoading(true);
    try {
      const res = await evalBatch(
        probes.map((p) => p.patches),
        [dpsMetric, "ehp", "max_life"],
        signal,
      );
      if (!res || signal?.aborted) return;
      const stride = res.metric_ids.length;
      const rows: AblationRow[] = probes
        .map((p, idx) => {
          const afterDps = res.values[idx * stride] ?? baseDps;
          const afterEhp = res.values[idx * stride + 1] ?? baseEhp;
          const afterLife = res.values[idx * stride + 2] ?? baseLife;
          const dpsDelta = baseDps - afterDps;
          const dpsPct = baseDps > 0 ? (dpsDelta / baseDps) * 100 : 0;
          return {
            key: p.key,
            label: p.label,
            kind: p.kind,
            dpsDelta,
            dpsPct,
            ehpDelta: baseEhp - afterEhp,
            lifeDelta: baseLife - afterLife,
          };
        })
        .filter(
          (r) =>
            Math.abs(r.dpsDelta) > 0.5 ||
            Math.abs(r.ehpDelta) > 1 ||
            Math.abs(r.lifeDelta) > 1,
        )
        .sort(
          (a, b) =>
            Math.abs(b.dpsPct) - Math.abs(a.dpsPct) ||
            Math.abs(b.ehpDelta) - Math.abs(a.ehpDelta),
        )
        .slice(0, 10);
      setAblationRows(rows);
    } finally {
      if (!signal?.aborted) setAblationLoading(false);
    }
  };

  useEffect(() => {
    if (!hasContent || !evalReport) return;
    const ctrl = new AbortController();
    const timer = window.setTimeout(() => {
      void runAblation(ctrl.signal);
    }, 180);
    return () => {
      window.clearTimeout(timer);
      ctrl.abort();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    hasContent,
    evalReport?.metrics.combined_dps,
    evalReport?.metrics.minion_dps,
    evalReport?.metrics.ehp,
  ]);

  const metrics = evalReport?.metrics ?? {};

  const bottlenecks = useMemo(() => {
    const list: Array<{
      id: string;
      text: string;
      route: WorkbenchRoute;
      action: string;
      tone: "warning" | "negative";
    }> = [];
    if (!build.skill_level?.[0]) {
      list.push({
        id: "no_skill",
        text: t("overview.diagNoSkill"),
        route: "skills",
        action: t("overview.quickJumpSkills"),
        tone: "negative",
      });
    }
    const resChecks: Array<[TranslationKey, number | undefined]> = [
      ["metric.fire_res", metrics.fire_res],
      ["metric.cold_res", metrics.cold_res],
      ["metric.lightning_res", metrics.lightning_res],
    ];
    for (const [k, v] of resChecks) {
      if (v !== undefined && v < 75) {
        list.push({
          id: k,
          text: t("overview.diagLowRes", {
            element: t(k),
            value: `${v.toFixed(0)}%`,
          }),
          route: "items",
          action: t("overview.quickJumpItems"),
          tone: "warning",
        });
      }
    }
    if (metrics.chaos_res !== undefined && metrics.chaos_res < 0) {
      list.push({
        id: "chaos_res",
        text: t("overview.diagLowChaosRes", {
          value: `${metrics.chaos_res.toFixed(0)}%`,
        }),
        route: "items",
        action: t("overview.quickJumpItems"),
        tone: "warning",
      });
    }
    if (evalReport && !evalReport.complete) {
      list.push({
        id: "incomplete",
        text: t("overview.diagIncomplete", {
          count: evalReport.coverage_gate.unsupported.length,
        }),
        route: "calcs",
        action: t("overview.quickJumpCalcs"),
        tone: "warning",
      });
    }
    return list;
  }, [build.skill_level, metrics, evalReport, t]);

  /* ── Empty State (Clean welcome hero — zero hardcoded starter presets!) ── */
  if (!hasContent) {
    const startBlankWorkflow = () => {
      setClassName(build.class_name || "Warrior");
      updatePoolStats({ level: 80 });
      setActiveRoute("skills");
    };

    const steps: Array<{
      label: string;
      route: WorkbenchRoute;
      icon: typeof SwordsIcon;
    }> = [
      { label: t("overview.guideStepClass"), route: "build", icon: SparklesIcon },
      { label: t("overview.guideStepSkill"), route: "skills", icon: SwordsIcon },
      { label: t("overview.guideStepSupports"), route: "skills", icon: LayersIcon },
      { label: t("overview.guideStepGear"), route: "items", icon: ShieldIcon },
      { label: t("overview.guideStepTree"), route: "tree", icon: TreePineIcon },
      { label: t("overview.guideStepConfig"), route: "config", icon: AlertTriangleIcon },
    ];

    return (
      <div className="min-h-[72dvh] flex flex-col items-center justify-center py-10 px-4">
        <div className="max-w-2xl w-full text-center space-y-6">
          <BrandMark className="size-12 mx-auto opacity-95" />
          <div className="space-y-2.5">
            <h1 className="text-2xl sm:text-3xl font-semibold tracking-tight text-fg">
              {t("overview.emptyTitle")}
            </h1>
            <p className="text-sm text-muted max-w-xl mx-auto leading-relaxed">
              {t("overview.emptyDesc")}
            </p>
          </div>

          <div className="flex flex-wrap items-center justify-center gap-3 pt-1">
            <Button
              variant="primary"
              size="md"
              onClick={() => setActiveRoute("build")}
              className="px-5"
            >
              {t("overview.emptyCta")}
              <ArrowRightIcon className="size-4" aria-hidden="true" />
            </Button>
            <Button
              variant="outline"
              size="md"
              onClick={startBlankWorkflow}
              className="px-5"
            >
              {t("overview.startBlankCta")}
            </Button>
          </div>

          {/* Clear 6-step roadmap for building a brand-new BD from scratch */}
          <div className="pt-6 border-t border-border text-left">
            <div className="text-xs font-semibold text-fg-subtle mb-3">
              {t("overview.guideTitle")}
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {steps.map((st, idx) => {
                const Icon = st.icon;
                return (
                  <button
                    key={st.label}
                    type="button"
                    onClick={() => setActiveRoute(st.route)}
                    className="flex items-center gap-2.5 rounded-app border border-border bg-surface px-3 py-2.5 text-left hover:border-primary/50 hover:bg-surface-raised cursor-pointer transition-colors"
                  >
                    <span className="size-6 rounded-full bg-bg border border-border flex items-center justify-center text-[11px] font-mono text-primary shrink-0">
                      {idx + 1}
                    </span>
                    <span className="text-xs text-fg font-medium truncate flex-1">
                      {st.label}
                    </span>
                    <Icon className="size-3.5 text-muted shrink-0" aria-hidden="true" />
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      </div>
    );
  }

  /* ── Loaded Build Overview ── */
  const displayClass = ascendancyName
    ? localizeAscendancy(ascendancyName, ascendancyName)
    : localizeAscendancy(build.class_name ?? "Warrior", build.class_name ?? "Warrior");
  const mainSkillId = build.skill_level?.[0];
  const passiveCount = build.allocated_passives?.length ?? 0;
  const gearCount = build.equipped_bases?.length ?? 0;
  const supportCount =
    (build.linked_supports?.length ?? 0) + (build.supports?.length ?? 0);

  const checklistItems = [
    { done: Boolean(build.class_name), label: t("overview.guideStepClass"), route: "build" as WorkbenchRoute },
    { done: Boolean(mainSkillId), label: t("overview.guideStepSkill"), route: "skills" as WorkbenchRoute },
    { done: supportCount >= 2, label: t("overview.guideStepSupports"), route: "skills" as WorkbenchRoute },
    { done: gearCount >= 3, label: t("overview.guideStepGear"), route: "items" as WorkbenchRoute },
    { done: passiveCount >= 5, label: t("overview.guideStepTree"), route: "tree" as WorkbenchRoute },
  ];
  const showBuildGuide = checklistItems.some((c) => !c.done);

  const maxGroupDps = Math.max(1, ...Object.values(groupDps));
  const useMinionHero =
    (metrics.combined_dps ?? 0) < 1 && (metrics.minion_dps ?? 0) > 0;
  const heroMetric: MetricId = useMinionHero ? "minion_dps" : "combined_dps";
  const heroVal = metrics[heroMetric];
  const heroBase = baseline?.metrics[heroMetric];
  const shownStageName = /^Stage\s+(\d+)$/i.test(activeStageName)
    ? t("library.stageIndex", {
        index: Number(activeStageName.match(/\d+/)?.[0] ?? 1),
      })
    : activeStageName;

  return (
    <div className="space-y-6">
      {/* Editorial Header */}
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="text-xl font-semibold tracking-tight text-fg">
              {translateName(activeBuildName)}
            </h1>
            <Badge variant="outline">{shownStageName}</Badge>
            <Badge variant="primary">
              {t(`enemyTier.${enemyTier}` as TranslationKey)}
            </Badge>
          </div>
          <p className="text-xs text-muted mt-1">
            {displayClass} · Lv.{build.level}
            {mainSkillId ? ` · ${localizeSkill(mainSkillId)}` : ""}
            {` · ${gearCount} ${t("paper.body")} · ${passiveCount} ${t("import.passivesLabel")}`}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => setActiveRoute("skills")}>
            {t("overview.quickJumpSkills")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => setActiveRoute("items")}>
            {t("overview.quickJumpItems")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => setActiveRoute("tree")}>
            {t("overview.quickJumpTree")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => setActiveRoute("config")}>
            {t("overview.quickJumpConfig")}
          </Button>
        </div>
      </div>

      {/* Dismissible Import Verification Notice */}
      {importSummary && !dismissBanner ? (
        <div className="rounded-app border border-primary/30 bg-accent/45 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3 text-xs">
          <div className="flex flex-wrap items-center gap-3 text-fg">
            <span>{t("overview.importBanner")}</span>
            <button
              type="button"
              onClick={() => setActiveRoute("config")}
              className="text-primary font-semibold hover:underline cursor-pointer"
            >
              {t("overview.importBannerConfig")} ›
            </button>
            {evalReport && evalReport.coverage_gate.unsupported.length > 0 ? (
              <button
                type="button"
                onClick={() => setActiveRoute("calcs")}
                className="text-warning font-medium hover:underline cursor-pointer"
              >
                {t("overview.importBannerUnmodeled", {
                  count: evalReport.coverage_gate.unsupported.length,
                })}
              </button>
            ) : null}
          </div>
          <button
            type="button"
            onClick={() => setDismissBanner(true)}
            aria-label={t("settings.close")}
            className="text-muted hover:text-fg cursor-pointer"
          >
            <XIcon className="size-4" />
          </button>
        </div>
      ) : null}

      {/* Top 4 Hairline KPI Tiles */}
      <div className="grid grid-cols-2 xl:grid-cols-4 gap-3">
        {(
          [
            {
              label: t(`metric.${heroMetric}` as TranslationKey),
              val: formatMetricValue(heroMetric, heroVal),
              sub: mainSkillId ? localizeSkill(mainSkillId) : "—",
              accent: "text-primary",
              delta:
                heroBase !== undefined && heroVal !== undefined
                  ? heroVal - heroBase
                  : undefined,
              metric: heroMetric,
            },
            {
              label: t("metric.ehp"),
              val: formatMetricValue("ehp", metrics.ehp),
              sub: `${t("metric.armour")} ${formatMetricValue("armour", metrics.armour)} · ${t("metric.evade_chance")} ${formatMetricValue("evade_chance", metrics.evade_chance)}`,
              accent: "text-fg",
              delta:
                baseline?.metrics.ehp !== undefined && metrics.ehp !== undefined
                  ? metrics.ehp - baseline.metrics.ehp
                  : undefined,
              metric: "ehp",
            },
            {
              label: `${t("metric.max_life")} / ${t("metric.max_es")}`,
              val: `${formatMetricValue("max_life", metrics.max_life)} / ${formatMetricValue("max_es", metrics.max_es)}`,
              sub: `${t("metric.max_mana")} ${formatMetricValue("max_mana", metrics.max_mana)}`,
              accent: "text-[var(--color-life)]",
              delta:
                baseline?.metrics.max_life !== undefined &&
                metrics.max_life !== undefined
                  ? metrics.max_life - baseline.metrics.max_life
                  : undefined,
              metric: "max_life",
            },
            {
              label: t("metric.worst_max_hit"),
              val: formatMetricValue("worst_max_hit", metrics.worst_max_hit),
              sub: `${t("metric.phys_max_hit")} ${formatMetricValue("phys_max_hit", metrics.phys_max_hit)}`,
              accent: "text-fg",
              delta:
                baseline?.metrics.worst_max_hit !== undefined &&
                metrics.worst_max_hit !== undefined
                  ? metrics.worst_max_hit - baseline.metrics.worst_max_hit
                  : undefined,
              metric: "worst_max_hit",
            },
          ] as const
        ).map((tile) => (
          <div
            key={tile.label}
            className="rounded-app border border-border bg-surface px-4 py-3.5"
          >
            <div className="flex items-center justify-between gap-2 text-xs text-muted">
              <span className="truncate">{tile.label}</span>
              {tile.delta !== undefined && Math.abs(tile.delta) > 1e-3 ? (
                <span
                  className={
                    tile.delta > 0
                      ? "text-[11px] font-semibold text-positive tabular-nums"
                      : "text-[11px] font-semibold text-negative tabular-nums"
                  }
                >
                  {formatDelta(tile.delta, tile.metric)}
                </span>
              ) : null}
            </div>
            <div
              className={`mt-1.5 text-2xl font-bold tracking-tight tabular-nums ${tile.accent}`}
            >
              {tile.val}
            </div>
            <div className="mt-1 text-[11px] text-muted truncate">{tile.sub}</div>
          </div>
        ))}
      </div>

      {/* Build-from-scratch checklist banner (only shown while build is still early) */}
      {showBuildGuide ? (
        <section className="rounded-app border border-border bg-surface p-4 space-y-2.5">
          <div className="text-xs font-semibold text-fg">
            {t("overview.guideTitle")}
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2">
            {checklistItems.map((item) => (
              <button
                key={item.label}
                type="button"
                onClick={() => setActiveRoute(item.route)}
                className={`flex items-center gap-2 rounded-app-sm border px-2.5 py-2 text-xs text-left cursor-pointer transition-colors ${
                  item.done
                    ? "border-positive/30 bg-positive-bg/40 text-fg-subtle"
                    : "border-border bg-bg/60 text-fg hover:border-primary/50"
                }`}
              >
                {item.done ? (
                  <CheckCircle2Icon className="size-3.5 text-positive shrink-0" />
                ) : (
                  <CircleIcon className="size-3.5 text-muted shrink-0" />
                )}
                <span className="truncate">{item.label}</span>
              </button>
            ))}
          </div>
        </section>
      ) : null}

      {/* Ultrawide 2-col / 3-col Adaptive Workbench Grid */}
      <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1.05fr)_minmax(0,1.15fr)] 2xl:grid-cols-[minmax(0,1.05fr)_minmax(0,1.15fr)_minmax(0,0.8fr)] gap-5 items-start">
        {/* Column 1: Actionable Bottlenecks + Per-Skill-Group DPS */}
        <div className="space-y-5 min-w-0">
          <section className="rounded-app border border-border bg-surface p-4 space-y-3">
            <h2 className="text-sm font-semibold text-fg">
              {t("overview.diagnosticsTitle")}
            </h2>
            {bottlenecks.length === 0 ? (
              <div className="flex items-center gap-2 text-xs text-positive">
                <CheckCircle2Icon className="size-4 shrink-0" />
                <span>{t("overview.diagnosticsClear")}</span>
              </div>
            ) : (
              <div className="divide-y divide-border">
                {bottlenecks.map((b) => (
                  <div
                    key={b.id}
                    className="py-2.5 flex items-center justify-between gap-3 text-xs"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <AlertTriangleIcon
                        className={`size-3.5 shrink-0 ${
                          b.tone === "negative" ? "text-negative" : "text-warning"
                        }`}
                      />
                      <span className="text-fg truncate">{b.text}</span>
                    </div>
                    <button
                      type="button"
                      onClick={() => setActiveRoute(b.route)}
                      className="text-primary hover:underline font-medium shrink-0 cursor-pointer"
                    >
                      {b.action} ›
                    </button>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="rounded-app border border-border bg-surface p-4 space-y-3">
            <div>
              <h2 className="text-sm font-semibold text-fg">
                {t("overview.skillDamageTitle")}
              </h2>
              <p className="text-xs text-muted mt-0.5">
                {t("overview.skillDamageDesc")}
              </p>
            </div>
            {skillGroups.length === 0 ? (
              <div className="text-xs text-muted py-2">
                {mainSkillId
                  ? `${localizeSkill(mainSkillId)} · ${formatMetricValue("combined_dps", metrics.combined_dps)} DPS`
                  : t("overview.diagNoSkill")}
              </div>
            ) : (
              <div className="space-y-1.5">
                {[...skillGroups]
                  .sort((a, b) => {
                    const da =
                      a.id === activeSkillGroupId
                        ? (metrics.combined_dps ?? groupDps[a.id] ?? 0)
                        : (groupDps[a.id] ?? 0);
                    const db =
                      b.id === activeSkillGroupId
                        ? (metrics.combined_dps ?? groupDps[b.id] ?? 0)
                        : (groupDps[b.id] ?? 0);
                    if (Math.abs(db - da) > 0.5) return db - da;
                    if (a.id === activeSkillGroupId) return -1;
                    if (b.id === activeSkillGroupId) return 1;
                    return 0;
                  })
                  .slice(0, 8)
                  .map((grp) => {
                  const mainGem =
                    grp.gems.find((g) => !g.isSupport && g.skillId) ?? grp.gems[0];
                  const active = grp.id === activeSkillGroupId;
                  const activeDps = useMinionHero
                    ? (metrics.minion_dps ?? 0)
                    : (metrics.combined_dps ?? 0);
                  const dps = active
                    ? (activeDps || groupDps[grp.id] || 0)
                    : (groupDps[grp.id] ?? 0);
                  const pct = maxGroupDps > 0 ? Math.min(100, (dps / maxGroupDps) * 100) : 0;
                  const entry = mainGem?.skillId
                    ? catalog?.skillById.get(mainGem.skillId)
                    : undefined;
                  const sprite = resolveSkillSprite(
                    manifest,
                    mainGem?.skillId,
                    entry?.base_id,
                  );

                  return (
                    <button
                      key={grp.id}
                      type="button"
                      onClick={() => selectSkillGroup(grp.id)}
                      className={`w-full rounded-app-sm border px-3 py-2 text-left cursor-pointer transition-colors ${
                        active
                          ? "border-primary/50 bg-accent/55"
                          : "border-border/70 bg-bg/40 hover:border-border-strong"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2 text-xs">
                        <div className="flex items-center gap-2 min-w-0">
                          {sprite ? (
                            <ArtSprite
                              manifest={manifest}
                              frame={sprite}
                              size={20}
                              className="shrink-0 rounded-[3px]"
                            />
                          ) : null}
                          <span className="font-medium text-fg truncate">
                            {mainGem?.skillId
                              ? localizeSkill(mainGem.skillId)
                              : mainGem?.nameSpec || grp.label || grp.id}
                          </span>
                          <span className="text-[11px] text-muted shrink-0">
                            {grp.gems.filter((g) => g.isSupport && g.enabled).length}{" "}
                            {locale === "zh-TW" ? "輔" : locale === "en" ? "sup" : "辅"}
                          </span>
                        </div>
                        <span className="font-semibold text-primary tabular-nums shrink-0">
                          {formatMetricValue("combined_dps", dps)}
                        </span>
                      </div>
                      <div className="mt-1.5 h-1 rounded-full bg-border/60 overflow-hidden">
                        <div
                          className="h-full rounded-full bg-primary/80"
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        </div>

        {/* Column 2: Real CoW Removal Ablation Impact */}
        <section className="rounded-app border border-border bg-surface p-4 space-y-3 min-w-0">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h2 className="text-sm font-semibold text-fg">
                {t("overview.ablationTitle")}
              </h2>
              <p className="text-xs text-muted mt-0.5">
                {t("overview.ablationDesc")}
              </p>
            </div>
            <Button
              variant="ghost"
              size="sm"
              disabled={ablationLoading}
              onClick={() => void runAblation()}
            >
              {ablationLoading
                ? t("overview.ablationRunning")
                : t("overview.ablationRun")}
            </Button>
          </div>

          {ablationRows.length === 0 ? (
            <p className="text-xs text-muted py-4">
              {ablationLoading
                ? t("overview.ablationRunning")
                : t("overview.ablationEmpty")}
            </p>
          ) : (
            <div className="divide-y divide-border">
              {ablationRows.map((row) => (
                <div key={row.key} className="py-2.5 space-y-1.5">
                  <div className="flex items-center justify-between gap-2 text-xs">
                    <span className="font-medium text-fg truncate">
                      {row.label}
                    </span>
                    <div className="flex items-center gap-2 shrink-0 tabular-nums">
                      {Math.abs(row.dpsDelta) > 0.5 ? (
                        <span
                          className={
                            row.dpsDelta > 0
                              ? "font-semibold text-primary"
                              : "font-semibold text-negative"
                          }
                        >
                          {row.dpsDelta > 0 ? "-" : "+"}
                          {Math.abs(row.dpsPct).toFixed(1)}% DPS
                        </span>
                      ) : null}
                      {Math.abs(row.lifeDelta) > 1 ? (
                        <span className="text-[11px] text-[var(--color-life)]">
                          {row.lifeDelta > 0 ? "-" : "+"}
                          {Math.abs(row.lifeDelta).toFixed(0)} {t("metric.max_life")}
                        </span>
                      ) : null}
                    </div>
                  </div>
                  <div className="h-1.5 rounded-full bg-border/60 overflow-hidden">
                    <div
                      className="h-full rounded-full bg-primary/75"
                      style={{
                        width: `${Math.min(100, Math.max(4, Math.abs(row.dpsPct)))}%`,
                      }}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* Column 3 (3rd col on ultrawide 2xl, below on smaller): Coverage & Notes */}
        <div className="space-y-5 min-w-0 xl:col-span-2 2xl:col-span-1">
          <section className="rounded-app border border-border bg-surface p-4 space-y-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("results.coverageTitle")}
              </h2>
              <button
                type="button"
                onClick={() => setActiveRoute("calcs")}
                className="text-xs text-primary hover:underline cursor-pointer"
              >
                {t("results.inspectCoverage")} ›
              </button>
            </div>
            {evalReport ? (
              <div className="grid grid-cols-3 gap-2 text-center">
                <div className="rounded-app-sm border border-border bg-bg/50 py-2 px-1">
                  <div className="text-[11px] text-muted">
                    {t("results.modeledSlots")}
                  </div>
                  <div className="text-sm font-bold text-positive tabular-nums mt-0.5">
                    {evalReport.coverage_gate.modeled_slots}
                  </div>
                </div>
                <div className="rounded-app-sm border border-border bg-bg/50 py-2 px-1">
                  <div className="text-[11px] text-muted">
                    {t("results.noCombatSlots")}
                  </div>
                  <div className="text-sm font-bold text-fg-subtle tabular-nums mt-0.5">
                    {evalReport.coverage_gate.no_combat_slots}
                  </div>
                </div>
                <div className="rounded-app-sm border border-border bg-bg/50 py-2 px-1">
                  <div className="text-[11px] text-muted">
                    {t("plan.incomplete")}
                  </div>
                  <div
                    className={`text-sm font-bold tabular-nums mt-0.5 ${
                      evalReport.coverage_gate.unsupported.length > 0
                        ? "text-warning"
                        : "text-positive"
                    }`}
                  >
                    {evalReport.coverage_gate.unsupported.length}
                  </div>
                </div>
              </div>
            ) : null}
            <p className="text-xs text-muted leading-relaxed">
              {evalReport?.complete
                ? t("results.coverageCompleteDesc")
                : t("results.coverageIncompleteDesc")}
            </p>
          </section>

          {notes ? (
            <section className="rounded-app border border-border bg-surface p-4 space-y-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("library.notesHeading")}
              </h2>
              <p className="text-xs text-fg-subtle whitespace-pre-wrap leading-relaxed max-h-48 overflow-y-auto">
                {notes}
              </p>
            </section>
          ) : null}
        </div>
      </div>
    </div>
  );
}

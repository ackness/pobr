import { useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  SearchIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { formatMetricValue } from "../../engine/format";
import { PAPER_SLOT_MAP } from "../../engine/presets";
import {
  COMBAT_METRICS,
  DEFENCE_METRICS,
  MINION_METRICS,
  PRIMARY_METRICS,
  UTILITY_METRICS,
  type MetricId,
  type UnsupportedEntry,
} from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { RawBuildPanel } from "../json/RawBuildPanel";

type CalcsTab = "metrics" | "coverage" | "json";
type CoverageFilter = "all" | "combat" | "flask" | "buff" | "parse";

function categorizeUnsupported(u: UnsupportedEntry): Exclude<CoverageFilter, "all"> {
  if (
    u.reason === "unmodeled_buff_support" ||
    u.reason === "unmodeled_buff_stat" ||
    u.reason === "unmodeled_curse_stat" ||
    u.reason === "conflicting_duplicate_buff"
  ) {
    return "buff";
  }
  if (u.reason === "unmatched_item_line" || u.reason === "ambiguous_item_line") {
    return "parse";
  }
  const s = u.stat_id.toLowerCase();
  if (s.includes("flask") || s.includes("charm")) {
    return "flask";
  }
  return "combat";
}

const REASON_LABELS: Record<string, [string, string, string]> = {
  unmapped_stat_id: ["Unmapped stat", "未建规则映射", "未建規則映射"],
  unexecuted_mod_key: ["Unmodeled mechanic", "机制未参与计算", "機制未參與計算"],
  unmodeled_buff_support: ["Buff support", "常驻增益辅助", "常駐增益輔助"],
  unmodeled_buff_stat: ["Buff mechanic", "常驻增益机制", "常駐增益機制"],
  unmodeled_curse_stat: ["Curse stat", "诅咒额外属性", "詛咒額外屬性"],
  unmatched_item_line: ["Unmatched text", "文本未匹配", "文字未匹配"],
  ambiguous_item_line: ["Ambiguous text", "文本有歧义", "文字有歧義"],
};

export function CalcsPanel() {
  const { t, locale } = useI18n();
  const {
    evalReport,
    vaultItems,
    translateName,
    localizeSkill,
    localizePassive,
  } = useBuild();
  const [tab, setTab] = useState<CalcsTab>("metrics");
  const [search, setSearch] = useState("");
  const [covFilter, setCovFilter] = useState<CoverageFilter>("all");

  const vaultById = useMemo(
    () => new Map(vaultItems.map((it) => [it.id, it])),
    [vaultItems],
  );

  const formatSourceLabel = (instanceId: string): string => {
    const itemMatch = instanceId.match(
      /^import_(?:item|named_legacy|squire)_(\d+)_/,
    );
    if (itemMatch) {
      const meta = vaultById.get(itemMatch[1]!);
      if (meta) {
        const slotLbl = meta.assignedSlot
          ? t(PAPER_SLOT_MAP.get(meta.assignedSlot)!.labelKey)
          : "";
        const title = translateName(meta.title);
        return slotLbl ? `${slotLbl} · ${title}` : title;
      }
    }
    if (instanceId.startsWith("ui_slot:")) {
      const slotKey = instanceId.slice("ui_slot:".length);
      const slotMeta = PAPER_SLOT_MAP.get(slotKey as never);
      return slotMeta ? t(slotMeta.labelKey) : instanceId;
    }
    const supMatch = instanceId.match(/^(?:linked_support:\d+|sup):(.+)$/);
    if (supMatch) return localizeSkill(supMatch[1]!);
    const skillMatch = instanceId.match(/^(?:active_skill|active_buff):(.+)$/);
    if (skillMatch) return localizeSkill(skillMatch[1]!);
    const passiveMatch = instanceId.match(/^passive:(\d+)/);
    if (passiveMatch) return localizePassive(Number(passiveMatch[1]!));
    return instanceId;
  };

  const metrics = evalReport?.metrics ?? {};
  const gate = evalReport?.coverage_gate;
  const activeStats = evalReport?.active_skill_stats ?? {};
  const q = search.trim().toLowerCase();

  const covCounts = useMemo(() => {
    const counts = { all: 0, combat: 0, flask: 0, buff: 0, parse: 0 };
    for (const u of gate?.unsupported ?? []) {
      counts.all += 1;
      counts[categorizeUnsupported(u)] += 1;
    }
    return counts;
  }, [gate]);

  const filteredUnsupported = useMemo(() => {
    const list = gate?.unsupported ?? [];
    return list.filter((u) => {
      if (covFilter !== "all" && categorizeUnsupported(u) !== covFilter) {
        return false;
      }
      if (!q) return true;
      return (
        u.stat_id.toLowerCase().includes(q) ||
        u.instance_id.toLowerCase().includes(q) ||
        u.reason.toLowerCase().includes(q)
      );
    });
  }, [gate, covFilter, q]);

  const filteredSkillStats = useMemo(() => {
    const entries = Object.entries(activeStats);
    if (!q) return entries;
    return entries.filter(
      ([k, [, src]]) =>
        k.toLowerCase().includes(q) || src.toLowerCase().includes(q),
    );
  }, [activeStats, q]);

  const metricSections: Array<{
    title: string;
    keys: readonly MetricId[];
  }> = [
    { title: t("results.primaryMetrics"), keys: PRIMARY_METRICS },
    { title: t("calcs.sectionOffence"), keys: COMBAT_METRICS },
    { title: t("calcs.sectionDefence"), keys: DEFENCE_METRICS },
    { title: t("calcs.sectionUtility"), keys: UTILITY_METRICS },
    { title: t("calcs.sectionMinion"), keys: MINION_METRICS },
  ];

  return (
    <div className="space-y-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">
            {t("calcs.title")}
          </h1>
          <p className="text-xs text-muted mt-1">{t("calcs.desc")}</p>
        </div>

        {evalReport ? (
          <Badge variant={evalReport.complete ? "positive" : "warning"}>
            {evalReport.complete ? (
              <CheckCircle2Icon className="size-3.5" />
            ) : (
              <AlertTriangleIcon className="size-3.5" />
            )}
            {evalReport.complete
              ? t("topbar.coverageComplete")
              : t("topbar.coverageIncomplete", {
                  count: evalReport.coverage_gate.unsupported.length,
                })}
          </Badge>
        ) : null}
      </div>

      {/* Sub-Tabs + Search */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-2.5">
        <div className="flex items-center gap-1">
          {(
            [
              ["metrics", "calcs.tabMetrics"],
              ["coverage", "calcs.tabCoverage"],
              ["json", "calcs.tabJson"],
            ] as const
          ).map(([id, key]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={
                tab === id
                  ? "px-3 py-1.5 rounded-app-sm bg-accent text-accent-fg border border-primary/40 text-xs font-semibold cursor-pointer"
                  : "px-3 py-1.5 rounded-app-sm text-xs text-muted hover:text-fg hover:bg-surface-raised cursor-pointer"
              }
            >
              {t(key)}
            </button>
          ))}
        </div>

        {tab !== "json" ? (
          <div className="relative w-full sm:w-64">
            <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <Input
              value={search}
              onValueChange={setSearch}
              placeholder={t("calcs.searchStats")}
              className="pl-8"
            />
          </div>
        ) : null}
      </div>

      {/* TAB 1: Metric Totals + Active Skill Stats */}
      {tab === "metrics" ? (
        <div className="grid grid-cols-1 xl:grid-cols-2 2xl:grid-cols-3 gap-4 items-start">
          {metricSections.map((sec) => {
            const rows = sec.keys.filter((m) => {
              if (!q) return true;
              const label = t(`metric.${m}` as TranslationKey).toLowerCase();
              return label.includes(q) || m.includes(q);
            });
            if (rows.length === 0) return null;
            return (
              <section
                key={sec.title}
                className="rounded-app border border-border bg-surface p-4 space-y-2"
              >
                <h2 className="text-sm font-semibold text-fg">
                  {sec.title}
                </h2>
                <div className="divide-y divide-border/60 text-xs">
                  {rows.map((m) => (
                    <div
                      key={m}
                      className="flex items-center justify-between gap-2 py-1.5"
                    >
                      <span className="text-fg-subtle">
                        {t(`metric.${m}` as TranslationKey)}
                      </span>
                      <span className="font-mono font-semibold text-fg tabular-nums">
                        {formatMetricValue(m, metrics[m])}
                      </span>
                    </div>
                  ))}
                </div>
              </section>
            );
          })}

          {/* Active Skill Stats Table */}
          {filteredSkillStats.length > 0 ? (
            <section className="rounded-app border border-border bg-surface p-4 space-y-2 xl:col-span-2 2xl:col-span-2">
              <h2 className="text-sm font-semibold text-fg">
                {t("results.activeStats")} ({filteredSkillStats.length})
              </h2>
              <div className="max-h-72 overflow-y-auto divide-y divide-border/60 text-xs font-mono">
                {filteredSkillStats.map(([statId, [val, origin]]) => (
                  <div
                    key={statId}
                    className="flex items-center justify-between gap-3 py-1.5"
                  >
                    <span className="text-fg truncate">{statId}</span>
                    <div className="flex items-center gap-3 shrink-0 tabular-nums">
                      <span className="text-primary font-semibold">{val}</span>
                      <span className="text-[11px] text-muted">{origin}</span>
                    </div>
                  </div>
                ))}
              </div>
            </section>
          ) : null}
        </div>
      ) : null}

      {/* TAB 2: Coverage Gate Ledger */}
      {tab === "coverage" && gate ? (
        <div className="space-y-4">
          <div className="grid grid-cols-3 gap-3 max-w-lg">
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">
                {t("results.modeledSlots")}
              </div>
              <div className="text-xl font-bold text-positive tabular-nums mt-1">
                {gate.modeled_slots}
              </div>
            </div>
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">
                {t("results.noCombatSlots")}
              </div>
              <div className="text-xl font-bold text-fg tabular-nums mt-1">
                {gate.no_combat_slots}
              </div>
            </div>
            <div className="rounded-app border border-border bg-surface p-3 text-center">
              <div className="text-xs text-muted">
                {t("results.unsupportedHeading", {
                  count: gate.unsupported.length,
                })}
              </div>
              <div
                className={`text-xl font-bold tabular-nums mt-1 ${
                  gate.unsupported.length > 0 ? "text-warning" : "text-positive"
                }`}
              >
                {gate.unsupported.length}
              </div>
            </div>
          </div>

          {/* Semantic Category Filter Chips */}
          <div className="flex flex-wrap items-center gap-1.5">
            {(
              [
                ["all", "calcs.filterAll"],
                ["combat", "calcs.filterCombat"],
                ["flask", "calcs.filterFlaskCharm"],
                ["buff", "calcs.filterBuffs"],
                ["parse", "calcs.filterParse"],
              ] as const
            ).map(([cat, key]) => (
              <button
                key={cat}
                type="button"
                onClick={() => setCovFilter(cat)}
                className={
                  covFilter === cat
                    ? "px-2.5 py-1 rounded-app-sm border border-primary bg-accent text-accent-fg text-xs font-semibold cursor-pointer"
                    : "px-2.5 py-1 rounded-app-sm border border-border bg-surface text-xs text-muted hover:text-fg cursor-pointer"
                }
              >
                {t(key)} ({covCounts[cat]})
              </button>
            ))}
          </div>

          <section className="rounded-app border border-border bg-surface overflow-hidden">
            {filteredUnsupported.length === 0 ? (
              <p className="text-xs text-muted p-4">
                {t("results.noUnsupported")}
              </p>
            ) : (
              <div className="overflow-x-auto max-h-[34rem] overflow-y-auto">
                <table className="w-full border-collapse text-xs">
                  <thead className="bg-surface-raised text-muted sticky top-0">
                    <tr className="border-b border-border text-left">
                      <th className="py-2 px-3 font-medium">{t("calcs.colStat")}</th>
                      <th className="py-2 px-3 font-medium text-right">{t("calcs.colValue")}</th>
                      <th className="py-2 px-3 font-medium">{t("calcs.colReason")}</th>
                      <th className="py-2 px-3 font-medium">{t("calcs.colSource")}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border font-mono text-[11px]">
                    {filteredUnsupported.map((u, i) => (
                      <tr key={i} className="h-[var(--row-h)] hover:bg-surface-raised/50">
                        <td className="px-3 text-fg">{u.stat_id}</td>
                        <td className="px-3 text-right tabular-nums text-primary">
                          {u.value}
                        </td>
                        <td className="px-3 text-warning font-sans">
                          {REASON_LABELS[u.reason]
                            ? locale === "zh-CN"
                              ? REASON_LABELS[u.reason]![1]
                              : locale === "zh-TW"
                                ? REASON_LABELS[u.reason]![2]
                                : REASON_LABELS[u.reason]![0]
                            : u.reason}
                        </td>
                        <td
                          className="px-3 text-muted font-sans truncate max-w-[16rem]"
                          title={u.instance_id}
                        >
                          {formatSourceLabel(u.instance_id)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>
      ) : null}

      {/* TAB 3: Raw JSON */}
      {tab === "json" ? <RawBuildPanel /> : null}
    </div>
  );
}

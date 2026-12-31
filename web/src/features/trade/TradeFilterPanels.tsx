import { useEffect, useMemo, useRef, useState } from "react";
import { LoaderCircleIcon, PlusIcon, SearchIcon, XIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { formatMetricValue } from "../../engine/format";
import type { RealmId } from "../../engine/realm";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  formatIndexedTradeStat,
  loadTradeCatalog,
  searchIndexedTradeStats,
  type IndexedTradeStat,
} from "./tradeCatalogLoader";
import {
  ALL_RESIST_METRICS,
  ATTR_KEYS,
  categoryFilterGroup,
  searchTradeStatFilters,
  TRADE_STAT_FILTER_MAP,
  type CategoryFilters,
  type CharacterGoals,
  type CustomStatFilterRow,
  type DeficitOverride,
  type EquippedModOption,
  type JewelFamilyFilter,
  type JewelRadiusFilter,
  type SlotDeficitItem,
  type TriStateFilter,
} from "./tradeHelpers";

const JEWEL_FAMILY_OPTIONS: readonly { value: JewelFamilyFilter; labelKey: TranslationKey }[] = [
  { value: "", labelKey: "tradePage.jewelFamilyAny" },
  { value: "ruby", labelKey: "tradePage.jewelFamilyRuby" },
  { value: "emerald", labelKey: "tradePage.jewelFamilyEmerald" },
  { value: "sapphire", labelKey: "tradePage.jewelFamilySapphire" },
  { value: "time_lost", labelKey: "tradePage.jewelFamilyTimeLost" },
  { value: "timeless", labelKey: "tradePage.jewelFamilyTimeless" },
];

const JEWEL_RADIUS_OPTIONS: readonly { value: JewelRadiusFilter; labelKey: TranslationKey }[] = [
  { value: "", labelKey: "tradePage.jewelRadiusAny" },
  { value: "Small", labelKey: "tradePage.jewelRadiusSmall" },
  { value: "Medium", labelKey: "tradePage.jewelRadiusMedium" },
  { value: "Large", labelKey: "tradePage.jewelRadiusLarge" },
  { value: "VeryLarge", labelKey: "tradePage.jewelRadiusVeryLarge" },
  { value: "Massive", labelKey: "tradePage.jewelRadiusMassive" },
];

const TRI_STATE_OPTIONS: readonly { value: TriStateFilter; labelKey: TranslationKey }[] = [
  { value: "any", labelKey: "tradePage.triAny" },
  { value: "yes", labelKey: "tradePage.triYes" },
  { value: "no", labelKey: "tradePage.triNo" },
];

export function TradeFilterPanels({
  realm,
  category,
  isJewelMode,
  categoryFilters,
  onChangeCategoryFilters,
  goals,
  onChangeGoals,
  deficits,
  deficitPending,
  deficitOverrides,
  onChangeDeficitOverrides,
  equippedMods,
  keptModIds,
  onChangeKeptModIds,
  customFilters,
  onChangeCustomFilters,
}: {
  realm: RealmId;
  category: string;
  isJewelMode: boolean;
  categoryFilters: CategoryFilters;
  onChangeCategoryFilters: (next: CategoryFilters) => void;
  goals: CharacterGoals;
  onChangeGoals: (next: CharacterGoals) => void;
  deficits: readonly SlotDeficitItem[];
  deficitPending: boolean;
  deficitOverrides: Readonly<Record<string, DeficitOverride>>;
  onChangeDeficitOverrides: (
    updater: (prev: Record<string, DeficitOverride>) => Record<string, DeficitOverride>,
  ) => void;
  equippedMods: readonly EquippedModOption[];
  keptModIds: Readonly<Record<string, boolean>>;
  onChangeKeptModIds: (
    updater: (prev: Record<string, boolean>) => Record<string, boolean>,
  ) => void;
  customFilters: readonly CustomStatFilterRow[];
  onChangeCustomFilters: (
    updater: (prev: CustomStatFilterRow[]) => CustomStatFilterRow[],
  ) => void;
}) {
  const { t, locale } = useI18n();
  const [statQuery, setStatQuery] = useState("");
  const [fullCatalog, setFullCatalog] = useState<IndexedTradeStat[] | null>(null);
  const composingRef = useRef(false);
  const filterGroup = categoryFilterGroup(category);

  useEffect(() => {
    let active = true;
    void loadTradeCatalog().then((loaded) => {
      if (active && loaded?.length) setFullCatalog(loaded);
    });
    return () => {
      active = false;
    };
  }, []);

  const statMatches = useMemo(() => {
    const curated = searchTradeStatFilters(statQuery, t).map((f) => ({
      id: f.id,
      label: t(f.labelKey),
      group: f.group as string,
      isLocal: f.scope === "local",
    }));
    if (!fullCatalog || !statQuery.trim()) return curated;
    const seen = new Set(curated.map((c) => c.id));
    const extra = searchIndexedTradeStats(fullCatalog, statQuery, realm, locale, 12)
      .filter((entry) => !seen.has(entry.id))
      .map((entry) => ({
        id: entry.id,
        label: formatIndexedTradeStat(entry, locale),
        group: entry.group,
        isLocal: entry.isLocal,
      }));
    return [...curated, ...extra].slice(0, 10);
  }, [statQuery, t, fullCatalog, realm, locale]);

  function addStatFilter(match: { id: string; label: string; group: string; isLocal: boolean }) {
    onChangeCustomFilters((prev) =>
      prev.some((r) => r.statId === match.id)
        ? prev
        : [
            ...prev,
            {
              uid: `${match.id}:${Date.now()}`,
              statId: match.id,
              min: "",
              label: match.label,
              group: match.group,
              isLocal: match.isLocal,
            },
          ],
    );
    setStatQuery("");
  }

  return (
    <div className="space-y-4">
      {/* Category-specific filters & item state */}
      <div className="border-t border-border/70 pt-3.5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="font-medium text-fg">{t("tradePage.categoryFiltersHeading")}</span>
        </div>

        {filterGroup === "weapon" && (
          <div className="space-y-1.5">
            <div className="flex items-center gap-2">
              <span className="text-[0.6875rem] font-medium text-fg-subtle">
                {t("tradePage.categoryWeaponHeading")}
              </span>
              <Badge variant="primary">{t("tradePage.filterRemoteBadge")}</Badge>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterPdps")}</span>
                <Input
                  type="number"
                  min={0}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minPdps}
                  onValueChange={(v) => onChangeCategoryFilters({ ...categoryFilters, minPdps: v })}
                />
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterEdps")}</span>
                <Input
                  type="number"
                  min={0}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minEdps}
                  onValueChange={(v) => onChangeCategoryFilters({ ...categoryFilters, minEdps: v })}
                />
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterAps")}</span>
                <Input
                  type="number"
                  min={0}
                  step="0.05"
                  placeholder={t("trade.min")}
                  value={categoryFilters.minAps}
                  onValueChange={(v) => onChangeCategoryFilters({ ...categoryFilters, minAps: v })}
                />
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterRuneSockets")}</span>
                <Input
                  type="number"
                  min={0}
                  max={6}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minRuneSockets}
                  onValueChange={(v) =>
                    onChangeCategoryFilters({ ...categoryFilters, minRuneSockets: v })
                  }
                />
              </label>
            </div>
          </div>
        )}

        {filterGroup === "armour" && (
          <div className="space-y-1.5">
            <div className="flex items-center gap-2">
              <span className="text-[0.6875rem] font-medium text-fg-subtle">
                {t("tradePage.categoryArmourHeading")}
              </span>
              <Badge variant="primary">{t("tradePage.filterRemoteBadge")}</Badge>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterArmour")}</span>
                <Input
                  type="number"
                  min={0}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minArmour}
                  onValueChange={(v) =>
                    onChangeCategoryFilters({ ...categoryFilters, minArmour: v })
                  }
                />
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterEvasion")}</span>
                <Input
                  type="number"
                  min={0}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minEvasion}
                  onValueChange={(v) =>
                    onChangeCategoryFilters({ ...categoryFilters, minEvasion: v })
                  }
                />
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterEs")}</span>
                <Input
                  type="number"
                  min={0}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minEs}
                  onValueChange={(v) => onChangeCategoryFilters({ ...categoryFilters, minEs: v })}
                />
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterRuneSockets")}</span>
                <Input
                  type="number"
                  min={0}
                  max={6}
                  placeholder={t("trade.min")}
                  value={categoryFilters.minRuneSockets}
                  onValueChange={(v) =>
                    onChangeCategoryFilters({ ...categoryFilters, minRuneSockets: v })
                  }
                />
              </label>
            </div>
          </div>
        )}

        {filterGroup === "jewel" && (
          <div className="space-y-1.5">
            <div className="flex items-center gap-2">
              <span className="text-[0.6875rem] font-medium text-fg-subtle">
                {t("tradePage.categoryJewelHeading")}
              </span>
              <Badge variant="outline">{t("tradePage.filterLocalBadge")}</Badge>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterJewelFamily")}</span>
                <NativeSelect
                  aria-label={t("tradePage.filterJewelFamily")}
                  value={categoryFilters.jewelFamily}
                  onValueChange={(v) =>
                    onChangeCategoryFilters({
                      ...categoryFilters,
                      jewelFamily: v as JewelFamilyFilter,
                    })
                  }
                  className="w-full"
                >
                  {JEWEL_FAMILY_OPTIONS.map((opt) => (
                    <option key={opt.value || "any"} value={opt.value}>
                      {t(opt.labelKey)}
                    </option>
                  ))}
                </NativeSelect>
              </label>
              <label className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t("tradePage.filterJewelRadius")}</span>
                <NativeSelect
                  aria-label={t("tradePage.filterJewelRadius")}
                  value={categoryFilters.jewelRadius}
                  onValueChange={(v) =>
                    onChangeCategoryFilters({
                      ...categoryFilters,
                      jewelRadius: v as JewelRadiusFilter,
                    })
                  }
                  className="w-full"
                >
                  {JEWEL_RADIUS_OPTIONS.map((opt) => (
                    <option key={opt.value || "any"} value={opt.value}>
                      {t(opt.labelKey)}
                    </option>
                  ))}
                </NativeSelect>
              </label>
            </div>
          </div>
        )}

        <div className="space-y-1.5">
          <div className="flex items-center gap-2">
            <span className="text-[0.6875rem] font-medium text-fg-subtle">
              {t("tradePage.categoryItemStateHeading")}
            </span>
            <Badge variant="primary">{t("tradePage.filterRemoteBadge")}</Badge>
          </div>
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
            <label className="space-y-1 text-[0.6875rem] text-muted">
              <span className="block truncate">{t("tradePage.filterCorrupted")}</span>
              <NativeSelect
                aria-label={t("tradePage.filterCorrupted")}
                value={categoryFilters.corrupted}
                onValueChange={(v) =>
                  onChangeCategoryFilters({ ...categoryFilters, corrupted: v as TriStateFilter })
                }
                className="w-full"
              >
                {TRI_STATE_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {t(opt.labelKey)}
                  </option>
                ))}
              </NativeSelect>
            </label>
            <label className="space-y-1 text-[0.6875rem] text-muted">
              <span className="block truncate">{t("tradePage.filterFractured")}</span>
              <NativeSelect
                aria-label={t("tradePage.filterFractured")}
                value={categoryFilters.fractured}
                onValueChange={(v) =>
                  onChangeCategoryFilters({ ...categoryFilters, fractured: v as TriStateFilter })
                }
                className="w-full"
              >
                {TRI_STATE_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {t(opt.labelKey)}
                  </option>
                ))}
              </NativeSelect>
            </label>
            <label className="space-y-1 text-[0.6875rem] text-muted">
              <span className="block truncate">{t("tradePage.filterDesecrated")}</span>
              <NativeSelect
                aria-label={t("tradePage.filterDesecrated")}
                value={categoryFilters.desecrated}
                onValueChange={(v) =>
                  onChangeCategoryFilters({ ...categoryFilters, desecrated: v as TriStateFilter })
                }
                className="w-full"
              >
                {TRI_STATE_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {t(opt.labelKey)}
                  </option>
                ))}
              </NativeSelect>
            </label>
            <label className="space-y-1 text-[0.6875rem] text-muted">
              <span className="block truncate">{t("tradePage.filterMinIlvl")}</span>
              <Input
                type="number"
                min={0}
                max={100}
                placeholder={t("trade.min")}
                value={categoryFilters.minItemLevel}
                onValueChange={(v) =>
                  onChangeCategoryFilters({ ...categoryFilters, minItemLevel: v })
                }
              />
            </label>
          </div>
        </div>
      </div>

      {!isJewelMode && (
        <div className="border-t border-border/70 pt-3.5 space-y-2">
          <div className="text-xs font-medium text-fg-subtle">{t("tradePage.goalsHeading")}</div>
          <div className="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2">
            {ALL_RESIST_METRICS.map((res) => (
              <label key={res} className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t(`metric.${res}`)} (%)</span>
                <Input
                  type="number"
                  min={0}
                  max={90}
                  value={String(goals[res])}
                  onValueChange={(v) =>
                    onChangeGoals({ ...goals, [res]: Math.max(0, Math.min(90, Number(v) || 0)) })
                  }
                />
              </label>
            ))}
            {ATTR_KEYS.map((attr) => (
              <label key={attr} className="space-y-1 text-[0.6875rem] text-muted">
                <span className="block truncate">{t(`attr.${attr}`)}</span>
                <Input
                  type="number"
                  min={0}
                  value={String(goals[attr])}
                  onValueChange={(v) =>
                    onChangeGoals({ ...goals, [attr]: Math.max(0, Number(v) || 0) })
                  }
                />
              </label>
            ))}
          </div>
        </div>
      )}

      {!isJewelMode && (
        <div className="border-t border-border/70 pt-3.5 grid grid-cols-1 lg:grid-cols-2 gap-4">
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <span className="font-medium text-fg">{t("tradePage.mustHaveHeading")}</span>
              {deficitPending && (
                <LoaderCircleIcon
                  className="size-3.5 text-primary motion-safe:animate-spin"
                  aria-hidden="true"
                />
              )}
            </div>
            {deficitPending ? (
              <p className="text-muted">{t("tradePage.mustHaveComputing")}</p>
            ) : (
              <div className="space-y-1.5">
                {deficits
                  .filter((d) => d.isResist || d.goal > 0 || d.known)
                  .map((d) => {
                    const ov = deficitOverrides[d.key];
                    const enabled = ov ? ov.enabled : d.known && d.deficit > 0;
                    const minValue = ov
                      ? ov.min
                      : d.known && d.deficit > 0
                        ? String(d.deficit)
                        : "";
                    const label = d.isResist
                      ? t(`metric.${d.key}` as TranslationKey)
                      : t(`attr.${d.key}` as TranslationKey);
                    const unit = d.isResist ? "%" : "";
                    return (
                      <div
                        key={d.key}
                        className="flex flex-wrap items-center gap-2 py-1 border-b border-border/40 last:border-b-0"
                      >
                        <label className="inline-flex items-center gap-1.5 min-w-24 text-fg-subtle cursor-pointer">
                          <input
                            type="checkbox"
                            className="accent-[var(--primary)]"
                            checked={enabled}
                            onChange={(e) =>
                              onChangeDeficitOverrides((prev) => ({
                                ...prev,
                                [d.key]: { enabled: e.target.checked, min: minValue },
                              }))
                            }
                          />
                          <span className="font-medium">{label}</span>
                        </label>
                        <Input
                          type="number"
                          min={0}
                          aria-label={`${label} ${t("trade.min")}`}
                          placeholder={t("trade.min")}
                          value={minValue}
                          onValueChange={(val) =>
                            onChangeDeficitOverrides((prev) => ({
                              ...prev,
                              [d.key]: { enabled: Number(val) > 0, min: val },
                            }))
                          }
                          className="w-20"
                        />
                        <Badge variant={d.localOnly ? "outline" : "primary"}>
                          {t(d.localOnly ? "tradePage.filterLocalOnly" : "tradePage.filterApiQuery")}
                        </Badge>
                        <span className="text-[0.6875rem] text-muted flex-1 min-w-36">
                          {!d.known
                            ? t("tradePage.mustHaveUnknown")
                            : d.deficit === 0
                              ? t("tradePage.mustHaveCapped", { goal: `${d.goal}${unit}` })
                              : t("tradePage.mustHaveLine", {
                                  without: d.isResist
                                    ? formatMetricValue(d.key, d.withoutSlotValue)
                                    : String(d.withoutSlotValue),
                                  goal: `${d.goal}${unit}`,
                                })}
                        </span>
                      </div>
                    );
                  })}
              </div>
            )}
          </div>

          <div className="space-y-2 lg:border-l lg:border-border/60 lg:pl-4">
            <div className="flex items-center justify-between gap-2">
              <span className="font-medium text-fg">{t("tradePage.equippedModsHeading")}</span>
              {equippedMods.length > 0 && (
                <div className="flex gap-1">
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() =>
                      onChangeKeptModIds(() =>
                        Object.fromEntries(equippedMods.map((m) => [m.id, true])),
                      )
                    }
                  >
                    {t("tradePage.selectAll")}
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => onChangeKeptModIds(() => ({}))}>
                    {t("tradePage.clearAll")}
                  </Button>
                </div>
              )}
            </div>
            {!equippedMods.length ? (
              <p className="text-muted">{t("tradePage.equippedModsEmpty")}</p>
            ) : (
              <ul className="p-0 m-0 list-none space-y-1.5 max-h-52 overflow-y-auto">
                {equippedMods.map((mod) => (
                  <li key={mod.id} className="flex items-start gap-2">
                    <input
                      type="checkbox"
                      id={`keep-${mod.id}`}
                      className="mt-0.5 accent-[var(--primary)]"
                      checked={!!keptModIds[mod.id]}
                      onChange={(e) =>
                        onChangeKeptModIds((prev) => ({ ...prev, [mod.id]: e.target.checked }))
                      }
                    />
                    <label
                      htmlFor={`keep-${mod.id}`}
                      className="flex-1 text-fg-subtle cursor-pointer leading-snug"
                    >
                      {mod.text}
                    </label>
                    <Badge variant={mod.localOnly ? "outline" : "primary"} className="shrink-0">
                      {t(mod.localOnly ? "tradePage.filterLocalOnly" : "tradePage.filterApiQuery")}
                    </Badge>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}

      {/* Searchable stat filter input (EN / zh-CN / zh-TW / pinyin, IME-safe Enter) */}
      <div className="border-t border-border/70 pt-3.5 space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <label htmlFor="trade-stat-search" className="font-medium text-fg block">
            {t("tradePage.statSearchLabel")}
          </label>
          {fullCatalog && <Badge variant="outline">{t("tradePage.catalogLoaded")}</Badge>}
        </div>
        <div className="relative">
          <SearchIcon
            className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            aria-hidden="true"
          />
          <Input
            id="trade-stat-search"
            className="pl-8"
            value={statQuery}
            onValueChange={setStatQuery}
            placeholder={t("tradePage.statSearchPlaceholder")}
            onCompositionStart={() => {
              composingRef.current = true;
            }}
            onCompositionEnd={() => {
              composingRef.current = false;
            }}
            onKeyDown={(e) => {
              if (e.key !== "Enter") return;
              if (e.nativeEvent.isComposing || composingRef.current || e.keyCode === 229) return;
              if (statQuery.trim() && statMatches[0]) {
                e.preventDefault();
                addStatFilter(statMatches[0]);
              }
            }}
          />
        </div>

        {statQuery.trim() && (
          <div className="flex flex-wrap gap-1.5">
            {!statMatches.length ? (
              <span className="text-muted">{t("tradePage.statSearchNoMatch")}</span>
            ) : (
              statMatches.slice(0, 8).map((f) => (
                <Button key={f.id} size="sm" variant="outline" onClick={() => addStatFilter(f)}>
                  <PlusIcon className="size-3" aria-hidden="true" />
                  <span className="max-w-56 truncate">{f.label}</span>
                  <span className="text-[0.625rem] text-muted">
                    {f.group === "explicit" ? t("tradePage.filterGroupExplicit") : f.group} ·{" "}
                    {t(
                      f.isLocal
                        ? "tradePage.filterScopeLocal"
                        : "tradePage.filterScopeGlobal",
                    )}
                  </span>
                </Button>
              ))
            )}
          </div>
        )}

        {customFilters.length > 0 && (
          <div className="space-y-1.5 pt-1">
            {customFilters.map((row) => {
              const def = TRADE_STAT_FILTER_MAP.get(row.statId);
              const label = def ? t(def.labelKey) : (row.label ?? row.statId);
              const isLocal = def ? def.scope === "local" : Boolean(row.isLocal);
              const groupLabel =
                !row.group || row.group === "explicit"
                  ? t("tradePage.filterGroupExplicit")
                  : row.group;
              return (
                <div key={row.uid} className="flex flex-wrap items-center gap-2">
                  <span className="font-medium text-fg flex-1 min-w-36 truncate" title={label}>
                    {label}
                  </span>
                  <Badge variant="primary">{t("tradePage.filterRemoteBadge")}</Badge>
                  <Badge variant="outline">
                    {groupLabel} ·{" "}
                    {t(isLocal ? "tradePage.filterScopeLocal" : "tradePage.filterScopeGlobal")}
                  </Badge>
                  <Input
                    type="number"
                    min={0}
                    aria-label={`${label} ${t("trade.min")}`}
                    placeholder={t("trade.min")}
                    value={row.min}
                    onValueChange={(val) =>
                      onChangeCustomFilters((prev) =>
                        prev.map((r) => (r.uid === row.uid ? { ...r, min: val } : r)),
                      )
                    }
                    className="w-24"
                  />
                  <Button
                    size="icon"
                    variant="ghost"
                    aria-label={t("tradePage.removeFilter")}
                    onClick={() =>
                      onChangeCustomFilters((prev) => prev.filter((r) => r.uid !== row.uid))
                    }
                  >
                    <XIcon className="size-3.5" aria-hidden="true" />
                  </Button>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}

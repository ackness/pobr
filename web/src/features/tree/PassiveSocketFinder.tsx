import { useMemo, useState } from "react";
import { Button as PlainButton } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  RADIUS_SIZE_ORDER,
  searchSocketsForPassives,
  type JewelCircle,
  type JewelSocketFilter,
  type PassiveSocketMatch,
} from "../../engine/jewelRadius";
import { isAllocatablePlannerNode } from "../../engine/passiveGraph";
import { useI18n, type TranslationKey } from "../../i18n";

const FILTERS: readonly JewelSocketFilter[] = ["all", "allocated", "empty", "occupied", "reachable"];
const BUDGETS = [null, 0, 1, 2, 3, 5, 10] as const;

interface PassiveChipPickerProps {
  label: string;
  selected: readonly number[];
  onAdd: (id: number) => void;
  onRemove: (id: number) => void;
  options: readonly { id: number; label: string; kind: string; allocated: boolean }[];
  localizePassive: (id: number) => string;
}

function PassiveChipPicker({
  label,
  selected,
  onAdd,
  onRemove,
  options,
  localizePassive,
}: PassiveChipPickerProps) {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const selectedSet = useMemo(() => new Set(selected), [selected]);
  const suggestions = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const hits: typeof options[number][] = [];
    for (const opt of options) {
      if (selectedSet.has(opt.id)) continue;
      if (opt.label.toLowerCase().includes(q)) {
        hits.push(opt);
        if (hits.length >= 12) break;
      }
    }
    return hits;
  }, [query, options, selectedSet]);

  return (
    <div className="space-y-1">
      <span className="text-[0.6875rem] font-medium text-fg-subtle">{label}</span>
      {selected.length > 0 ? (
        <div className="flex flex-wrap gap-1">
          {selected.map((id) => (
            <Badge key={id} variant="primary" className="gap-1 pr-1">
              <span className="truncate max-w-36">{localizePassive(id)}</span>
              <button
                type="button"
                aria-label={`${t("items.remove")} ${localizePassive(id)}`}
                onClick={() => onRemove(id)}
                className="p-0.5 hover:text-fg cursor-pointer"
              >
                <XIcon className="size-3" />
              </button>
            </Badge>
          ))}
        </div>
      ) : null}
      <div className="relative">
        <Input
          type="search"
          value={query}
          onValueChange={setQuery}
          placeholder={t("tree.radiusAddPassive")}
          aria-label={label}
          className="h-7 text-[0.6875rem]"
        />
        {suggestions.length > 0 ? (
          <ul className="absolute left-0 right-0 top-full mt-0.5 max-h-36 overflow-y-auto rounded-app-sm border border-border bg-surface-overlay shadow-md z-20 p-0 list-none divide-y divide-border/60">
            {suggestions.map((opt) => (
              <li key={opt.id}>
                <button
                  type="button"
                  onClick={() => {
                    onAdd(opt.id);
                    setQuery("");
                  }}
                  className="w-full px-2 py-1 text-left text-[0.6875rem] flex items-center justify-between gap-2 hover:bg-surface-raised cursor-pointer"
                >
                  <span className="truncate">{opt.label}</span>
                  <span className="text-muted shrink-0">
                    {opt.allocated ? "● " : ""}
                    {opt.kind === "keystone" ? "KS" : opt.kind === "notable" ? "N" : "S"}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        ) : null}
      </div>
    </div>
  );
}

interface PassiveSocketFinderProps {
  allocated: ReadonlySet<number>;
  occupiedSockets: ReadonlySet<number>;
  knownPaths?: Record<number, number[]>;
  startNode?: number;
  onFocusCircle: (circle: JewelCircle) => void;
  onHighlight: (highlight: { circle: JewelCircle; nodeIds: readonly number[]; path?: readonly number[] | null } | null) => void;
  onFocusPassive: (nodeId: number) => void;
}

export function PassiveSocketFinder({
  allocated,
  occupiedSockets,
  knownPaths,
  startNode,
  onFocusCircle,
  onHighlight,
  onFocusPassive,
}: PassiveSocketFinderProps) {
  const { t } = useI18n();
  const { catalog, localizePassive, weaponSetNodes, activeWeaponSet } = useBuild();
  const availableSizes = useMemo(() => {
    const radii = catalog?.raw.jewel_radii;
    if (!radii) return ["Small"];
    return RADIUS_SIZE_ORDER.filter((key) => key in radii);
  }, [catalog]);

  const [radiusSize, setRadiusSize] = useState("Small");
  const [ring, setRing] = useState(false);
  const [nonUnique, setNonUnique] = useState(true);
  const [filter, setFilter] = useState<JewelSocketFilter>("all");
  const [maxPoints, setMaxPoints] = useState<number | null>(null);
  const [requiredIds, setRequiredIds] = useState<number[]>([]);
  const [excludedIds, setExcludedIds] = useState<number[]>([]);
  const [minNotable, setMinNotable] = useState(0);
  const [minNormal, setMinNormal] = useState(0);
  const [minKeystone, setMinKeystone] = useState(0);

  const passiveOptions = useMemo(() => {
    const nodes = catalog?.raw.passives ?? [];
    return nodes
      .filter((n) => !n.asc && (n.kind === "notable" || n.kind === "keystone" || n.kind === "normal") && isAllocatablePlannerNode(n, null))
      .map((n) => ({ id: n.id, label: localizePassive(n.id), kind: n.kind, allocated: allocated.has(n.id) }))
      .sort((a, b) =>
        Number(b.allocated) - Number(a.allocated) ||
        (a.kind === "normal" ? 1 : 0) - (b.kind === "normal" ? 1 : 0) ||
        a.label.localeCompare(b.label),
      );
  }, [catalog, localizePassive, allocated]);

  const effectiveSize = availableSizes.includes(radiusSize) ? radiusSize : availableSizes[0] ?? "Small";
  const matches = useMemo<PassiveSocketMatch[]>(() => {
    if (!catalog) return [];
    return searchSocketsForPassives({
      catalog: catalog.raw,
      allocated,
      occupiedSockets,
      radiusSize: effectiveSize,
      ring,
      isUnique: ring || !nonUnique,
      weaponSetNodes,
      activeWeaponSet,
      knownPaths,
      startNode,
      filter,
      maxPoints,
      requiredPassives: requiredIds,
      excludedPassives: excludedIds,
      minAllocatedNotable: minNotable,
      minAllocatedNormal: minNormal,
      minAllocatedKeystone: minKeystone,
      localizePassive,
      formatSocketLabel: (name) => t("tree.socketNear", { name }),
    });
  }, [
    catalog, allocated, occupiedSockets, effectiveSize, ring, nonUnique,
    weaponSetNodes, activeWeaponSet, knownPaths, startNode, filter, maxPoints,
    requiredIds, excludedIds, minNotable, minNormal, minKeystone, localizePassive, t,
  ]);

  const addUnique = (setter: React.Dispatch<React.SetStateAction<number[]>>, id: number) =>
    setter((prev) => (prev.includes(id) ? prev : [...prev, id]));
  const removeId = (setter: React.Dispatch<React.SetStateAction<number[]>>, id: number) =>
    setter((prev) => prev.filter((item) => item !== id));

  return (
    <div className="space-y-2.5 text-xs">
      <div className="grid grid-cols-2 gap-1.5">
        <label className="space-y-0.5 text-[0.6875rem] text-muted">
          <span>{t("tree.radiusSizeLabel")}</span>
          <NativeSelect
            size="sm"
            aria-label={t("tree.radiusSizeLabel")}
            value={effectiveSize}
            onValueChange={setRadiusSize}
            className="w-full"
          >
            {availableSizes.map((size) => (
              <option key={size} value={size}>
                {t(`tree.radiusSize.${size}` as TranslationKey)}
              </option>
            ))}
          </NativeSelect>
        </label>
        <div className="flex flex-col justify-end gap-1 pb-0.5">
          <label className="inline-flex items-center gap-1.5 text-[0.6875rem] text-muted cursor-pointer">
            <input type="checkbox" checked={ring} onChange={(e) => setRing(e.target.checked)} className="accent-[var(--primary)]" />
            <span>{t("tree.radiusRingMode")}</span>
          </label>
          {!ring ? (
            <label className="inline-flex items-center gap-1.5 text-[0.6875rem] text-muted cursor-pointer">
              <input type="checkbox" checked={nonUnique} onChange={(e) => setNonUnique(e.target.checked)} className="accent-[var(--primary)]" />
              <span>{t("tree.radiusNonUnique")}</span>
            </label>
          ) : null}
        </div>
      </div>

      <div className="grid grid-cols-2 gap-1.5">
        <NativeSelect
          size="sm"
          aria-label={t("tree.radiusFilter.all")}
          value={filter}
          onValueChange={(v) => setFilter(v as JewelSocketFilter)}
        >
          {FILTERS.map((f) => (
            <option key={f} value={f}>{t(`tree.radiusFilter.${f}` as TranslationKey)}</option>
          ))}
        </NativeSelect>
        <NativeSelect
          size="sm"
          aria-label={t("tree.radiusMaxPts")}
          value={maxPoints == null ? "" : String(maxPoints)}
          onValueChange={(v) => setMaxPoints(v === "" ? null : Number(v))}
        >
          {BUDGETS.map((b) => (
            <option key={String(b)} value={b == null ? "" : String(b)}>
              {b == null ? t("tree.radiusAnyPts") : b === 0 ? t("tree.radiusFreeOnly") : t("tree.radiusMaxPtsN", { count: b })}
            </option>
          ))}
        </NativeSelect>
      </div>

      <PassiveChipPicker
        label={t("tree.radiusRequired")}
        selected={requiredIds}
        onAdd={(id) => addUnique(setRequiredIds, id)}
        onRemove={(id) => removeId(setRequiredIds, id)}
        options={passiveOptions}
        localizePassive={localizePassive}
      />
      <PassiveChipPicker
        label={t("tree.radiusExcluded")}
        selected={excludedIds}
        onAdd={(id) => addUnique(setExcludedIds, id)}
        onRemove={(id) => removeId(setExcludedIds, id)}
        options={passiveOptions}
        localizePassive={localizePassive}
      />

      <div className="grid grid-cols-3 gap-1.5 text-[0.6875rem] text-muted">
        {(
          [
            ["tree.radiusMinNotable", minNotable, setMinNotable],
            ["tree.radiusMinNormal", minNormal, setMinNormal],
            ["tree.radiusMinKeystone", minKeystone, setMinKeystone],
          ] as const
        ).map(([key, value, setter]) => (
          <label key={key} className="space-y-0.5">
            <span className="block truncate">{t(key)}</span>
            <Input
              type="number"
              min={0}
              max={30}
              value={String(value)}
              onValueChange={(raw) => setter(Math.max(0, Math.min(30, Number(raw) || 0)))}
              className="h-7 text-center tabular-nums"
            />
          </label>
        ))}
      </div>

      {matches.length === 0 ? (
        <p className="text-muted py-2">{t("tree.radiusNoMatches")}</p>
      ) : (
        <div
          className="max-h-64 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40"
          onMouseLeave={() => onHighlight(null)}
        >
          {matches.map((match) => {
            const highlightIds = match.matchedRequired.length
              ? match.matchedRequired.map((n) => n.id)
              : match.allocatedIds;
            const displayRefs = match.matchedRequired.length
              ? match.matchedRequired
              : [...match.allocatedKeystones, ...match.allocatedNotables];
            return (
              <div
                key={match.socket.id}
                onMouseEnter={() => onHighlight({ circle: match.circle, nodeIds: highlightIds, path: match.path })}
                className="p-2 space-y-1.5 hover:bg-surface-raised/60 transition-colors"
              >
                <div className="flex items-center justify-between gap-2">
                  <PlainButton
                    onClick={() => onFocusCircle(match.circle)}
                    className="min-w-0 flex-1 text-left font-medium text-fg hover:text-primary cursor-pointer truncate"
                  >
                    {match.label}
                  </PlainButton>
                  <Badge variant={match.zeroCost ? "positive" : "outline"} className="tabular-nums shrink-0">
                    {match.pointCost == null ? "—" : match.pointCost === 0 ? "0 pt" : `+${match.pointCost}`}
                  </Badge>
                </div>
                <div className="flex flex-wrap gap-2 text-[0.6875rem] text-muted tabular-nums">
                  <span>{t("tree.coverage.notable")}: {match.counts.notable.allocated}/{match.counts.notable.total}</span>
                  <span>{t("tree.coverage.normal")}: {match.counts.normal.allocated}/{match.counts.normal.total}</span>
                  <span>{t("tree.coverage.keystone")}: {match.counts.keystone.allocated}/{match.counts.keystone.total}</span>
                </div>
                {displayRefs.length > 0 ? (
                  <div className="flex flex-wrap gap-1">
                    {displayRefs.slice(0, 8).map((ref) => (
                      <button
                        key={ref.id}
                        type="button"
                        onClick={() => onFocusPassive(ref.id)}
                        className="rounded-app-sm border border-border px-1.5 py-0.5 text-[0.625rem] text-fg-subtle hover:border-primary hover:text-primary cursor-pointer"
                      >
                        {ref.allocated ? "● " : ""}{ref.name}
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

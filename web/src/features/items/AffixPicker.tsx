import { useMemo, useState } from "react";
import { HammerIcon, PlusIcon, SearchIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { craftRanges, formatCraftModLine } from "../../engine/catalog";
import { useI18n } from "../../i18n";
import { AffixStatus } from "./ModLines";
import { formatTagLabel } from "./Poe2ItemFrame";

const CRAFTER_TAGS = [
  "life", "mana", "defences", "resistance", "attack", "caster", "physical",
  "elemental", "chaos", "speed", "critical", "attribute", "minion", "gem",
];

export function AffixPicker({ baseId, itemLevel, add }: {
  baseId?: string;
  itemLevel: number;
  add: (lines: string[]) => void;
}) {
  const { t, locale } = useI18n();
  const { craftMods, notify } = useBuild();
  const [crafterOpen, setCrafterOpen] = useState(true);
  const [craftSide, setCraftSide] = useState<"ALL" | "P" | "S">("ALL");
  const [craftTag, setCraftTag] = useState<string>("");
  const [craftQuery, setCraftQuery] = useState("");
  const [pickedModId, setPickedModId] = useState<string | null>(null);
  const [pickedTierIdx, setPickedTierIdx] = useState(0);
  const [rollRatio, setRollRatio] = useState(0.5);
  const [craftStatus, setCraftStatus] = useState("");

  const available = baseId && craftMods?.get(baseId);
  const filteredCraftMods = useMemo(() => {
    const q = craftQuery.trim().toLowerCase();
    return (available || []).filter(({ side, tags, tiers, id }) => {
      if (craftSide !== "ALL" && side !== craftSide) return false;
      if (craftTag && !tags.includes(craftTag)) return false;
      const { cn, en, tw } = tiers[0]!;
      return !q || [id, cn, en, tw].some((text) => text.toLowerCase().includes(q));
    });
  }, [available, craftSide, craftTag, craftQuery]);
  const pickedMod = filteredCraftMods.find((m) => m.id === pickedModId);
  const activeTier = pickedMod?.tiers[pickedTierIdx];
  const handleAddCraftedMod = () => {
    if (!activeTier || activeTier.ilvl > itemLevel) return;
    const prefix = craftStatus ? `{${craftStatus}}` : "";
    add(formatCraftModLine(activeTier, rollRatio, "en").split("\n").map((line) => prefix + line));
    notify(`${t("items.crafterAdd")}: ${formatCraftModLine(activeTier, rollRatio, locale)}`, "info");
  };

  return available ? (
    <div className="border-t border-border pt-3 flex flex-col gap-2.5">
      <button
        type="button"
        aria-expanded={crafterOpen}
        onClick={() => setCrafterOpen((v) => !v)}
        className="w-full flex items-center justify-between text-xs font-semibold text-primary cursor-pointer"
      >
        <span className="flex items-center gap-1.5">
          <HammerIcon className="size-3.5" aria-hidden="true" />
          {t("items.crafterTitle")}
        </span>
        <span className="text-[0.6875rem] text-muted font-normal tabular-nums">{filteredCraftMods.length}</span>
      </button>

      {crafterOpen ? (
        <div className="flex flex-col gap-2.5">
          <div className="flex flex-wrap items-center gap-1.5">
            {(
              [
                ["ALL", "items.crafterAll"],
                ["P", "items.crafterPrefixes"],
                ["S", "items.crafterSuffixes"],
              ] as const
            ).map(([val, key]) => (
              <button
                key={val}
                type="button"
                aria-pressed={craftSide === val}
                onClick={() => setCraftSide(val)}
                className={`px-2 py-1 rounded-app-sm border text-[0.6875rem] cursor-pointer transition-colors ${
                  craftSide === val
                    ? "border-primary bg-accent text-accent-fg font-semibold"
                    : "border-border bg-surface text-muted hover:text-fg"
                }`}
              >
                {t(key)}
              </button>
            ))}
            <div className="relative flex-1 min-w-[10rem]">
              <SearchIcon className="size-3 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" aria-hidden="true" />
              <Input
                value={craftQuery}
                onValueChange={setCraftQuery}
                placeholder={t("items.crafterSearch")}
                className="pl-7 h-7! text-[0.75rem]"
              />
            </div>
          </div>

          {/* Orthogonal Tag Filter Chips */}
          <div className="flex flex-wrap gap-1">
            {CRAFTER_TAGS.filter((tag) => available.some((mod) => mod.tags.includes(tag))).map((tag) => {
              const active = craftTag === tag;
              return (
                <button
                  key={tag}
                  aria-pressed={active}
                  type="button"
                  onClick={() => setCraftTag(active ? "" : tag)}
                  className={`px-1.5 py-0.5 rounded-app-sm text-[0.6875rem] border cursor-pointer transition-colors ${
                    active
                      ? "border-primary bg-primary text-primary-fg font-semibold"
                      : "border-border/80 bg-surface-raised/50 text-muted hover:text-fg"
                  }`}
                >
                  {formatTagLabel(tag, locale)}
                </button>
              );
            })}
          </div>

          {/* Filtered Slot-Compatible Mod List */}
          <div className="max-h-40 overflow-y-auto divide-y divide-border/70 rounded-app-sm border border-border bg-bg/40">
            {!filteredCraftMods.length && (
              <p role="status" className="p-3 text-xs text-muted">{t("items.noAffixes")}</p>
            )}
            {filteredCraftMods.map((mod) => {
              const selected = mod.id === pickedModId;
              const t1 = mod.tiers[0]!;
              const preview = formatCraftModLine(t1, 1, locale);
              return (
                <button
                  key={mod.id}
                  aria-pressed={selected}
                  type="button"
                  onClick={() => {
                    setPickedModId(mod.id);
                    setPickedTierIdx(
                      Math.max(
                        0,
                        mod.tiers.findIndex((tr) => tr.ilvl <= itemLevel),
                      ),
                    );
                    setRollRatio(0.5);
                  }}
                  className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-left text-xs cursor-pointer transition-colors ${
                    selected ? "bg-accent/70 text-accent-fg" : "hover:bg-surface-raised text-fg"
                  }`}
                >
                  <span className="flex items-center gap-1.5 min-w-0">
                    <span
                      className={`px-1.5 py-px rounded-app-sm text-[0.6875rem] font-semibold shrink-0 border ${
                        mod.side === "P"
                          ? "text-[var(--affix-prefix)] border-[var(--affix-prefix-border)] bg-[var(--affix-prefix-bg)]"
                          : "text-[var(--affix-suffix)] border-[var(--affix-suffix-border)] bg-[var(--affix-suffix-bg)]"
                      }`}
                    >
                      {mod.side === "P" ? t("items.prefix") : t("items.suffix")}
                    </span>
                    <span className="truncate">{preview}</span>
                  </span>
                  <span className="text-[0.6875rem] font-mono text-muted tabular-nums shrink-0">
                    T1–T{mod.tiers.length}
                  </span>
                </button>
              );
            })}
          </div>

          {/* Selected Mod Tier & Roll Controls */}
          {pickedMod && activeTier ? (
            <div className="rounded-app-sm bg-surface-raised/65 p-2.5 flex flex-col gap-2">
              <div className="text-xs font-semibold text-fg whitespace-pre-line">
                {formatCraftModLine(activeTier, rollRatio, locale)}
              </div>
              {activeTier.ilvl > itemLevel && (
                <span className="text-warning text-xs">
                  {t("items.needsLevel", { level: activeTier.ilvl })}
                </span>
              )}
              <div className="flex flex-wrap gap-2 items-center">
                <NativeSelect
                  size="sm"
                  aria-label={t("items.tier")}
                  value={pickedTierIdx}
                  onValueChange={(value) => setPickedTierIdx(Number(value) || 0)}
                  className="bg-bg text-[0.6875rem]"
                >
                  {pickedMod.tiers.map((tr, idx) => (
                    <option key={idx} value={idx} disabled={tr.ilvl > itemLevel}>
                      T{idx + 1} [{craftRanges(tr)}] ({t("items.ilvl")} {tr.ilvl})
                    </option>
                  ))}
                </NativeSelect>

                {activeTier.rolls.some(([lo, hi]) => lo !== hi) && (
                  <label className="flex items-center gap-2 text-[0.6875rem] text-muted tabular-nums">
                    <span className="shrink-0">
                      {t("items.crafterRoll")} {Math.round(rollRatio * 100)}%
                    </span>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      value={Math.round(rollRatio * 100)}
                      onChange={(e) => setRollRatio(Number(e.target.value) / 100)}
                      className="w-24 accent-[var(--primary)]"
                    />
                  </label>
                )}

                <div className="flex items-center gap-1.5">
                  <AffixStatus value={craftStatus} change={setCraftStatus} />
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={activeTier.ilvl > itemLevel}
                    onClick={handleAddCraftedMod}
                  >
                    <PlusIcon className="size-3.5" aria-hidden="true" />
                    {t("items.crafterAdd")}
                  </Button>
                </div>
              </div>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  ) : null;
}

import { useMemo, useState } from "react";
import { HammerIcon, PlusIcon, SearchIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import {
  formatCraftModLine,
  scaleCraftStatValue,
  type CraftModEntry,
} from "../../engine/catalog";
import type { PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";
const CRAFTER_TAGS: ReadonlyArray<{ id: string; en: string; cn: string; tw: string }> = [
  { id: "life", en: "Life", cn: "生命", tw: "生命" },
  { id: "mana", en: "Mana", cn: "魔力", tw: "魔力" },
  { id: "defences", en: "Defences", cn: "防御", tw: "防禦" },
  { id: "resistance", en: "Resist", cn: "抗性", tw: "抗性" },
  { id: "attack", en: "Attack", cn: "攻击", tw: "攻擊" },
  { id: "caster", en: "Spell", cn: "法术", tw: "法術" },
  { id: "physical", en: "Phys", cn: "物理", tw: "物理" },
  { id: "elemental", en: "Elem", cn: "元素", tw: "元素" },
  { id: "chaos", en: "Chaos", cn: "混沌", tw: "混沌" },
  { id: "speed", en: "Speed", cn: "速度", tw: "速度" },
  { id: "critical", en: "Crit", cn: "暴击", tw: "暴擊" },
  { id: "attribute", en: "Attr", cn: "属性", tw: "屬性" },
  { id: "minion", en: "Minion", cn: "召唤", tw: "召喚" },
  { id: "gem", en: "Gem", cn: "宝石", tw: "寶石" },
];

type CraftStatus = "" | "crafted" | "fractured" | "desecrated";

export function AffixPicker({
  slotId,
  baseId,
  baseName,
  itemLevel,
  add,
}: {
  slotId: PaperSlotId;
  baseId?: string;
  baseName: string;
  itemLevel: number;
  add: (line: string) => void;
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
  const [craftStatus, setCraftStatus] = useState<CraftStatus>("");

  // Filter official PoE2 craftable affixes for the active slot + Prefix/Suffix + Tag + search
  const normalizedSlotKey = slotId.replace(/^squire_/, "");
  const isSceptreBase =
    (baseName || "").toLowerCase().includes("sceptre") || (baseId || "").includes("/Sceptres/");
  const filteredCraftMods = useMemo<CraftModEntry[]>(() => {
    const q = craftQuery.trim().toLowerCase();
    return craftMods
      .filter((m) => {
        if (m.slots.length > 0 && !m.slots.includes(normalizedSlotKey)) {
          return false;
        }
        // Sceptre-only presence/ally mods clutter sword/mace/bow craft pickers
        if (
          !isSceptreBase &&
          (normalizedSlotKey === "weapon1" || normalizedSlotKey === "weapon2") &&
          /^Allies in your Presence/i.test(m.en)
        ) {
          return false;
        }
        if (craftSide !== "ALL" && m.side !== craftSide) return false;
        if (craftTag && !m.tags.some((tg) => tg.includes(craftTag))) return false;
        if (!q) return true;
        return (
          m.cn.toLowerCase().includes(q) ||
          m.tw.toLowerCase().includes(q) ||
          m.en.toLowerCase().includes(q) ||
          m.id.toLowerCase().includes(q)
        );
      })
      .slice(0, 40);
  }, [craftMods, normalizedSlotKey, isSceptreBase, craftSide, craftTag, craftQuery]);

  const pickedMod = useMemo(
    () => filteredCraftMods.find((m) => m.id === pickedModId) ?? null,
    [filteredCraftMods, pickedModId],
  );
  const activeTier = pickedMod?.tiers[pickedTierIdx] ?? pickedMod?.tiers[0] ?? null;

  const handleAddCraftedMod = () => {
    if (!pickedMod || !activeTier) return;
    const enLine = formatCraftModLine(pickedMod, activeTier, rollRatio, "en");
    const tagged = craftStatus ? `{${craftStatus}}${enLine}` : enLine;
    add(tagged);
    notify(
      `${t("items.crafterAdd")}: ${formatCraftModLine(pickedMod, activeTier, rollRatio, locale)}`,
      "info",
    );
  };

  return craftMods.length > 0 ? (
    <div className="rounded-app-sm border border-primary/30 bg-bg/55 p-3 flex flex-col gap-2.5">
      <button
        type="button"
        onClick={() => setCrafterOpen((v) => !v)}
        className="w-full flex items-center justify-between text-xs font-semibold text-primary cursor-pointer"
      >
        <span className="flex items-center gap-1.5">
          <HammerIcon className="size-3.5" />
          {t("items.crafterTitle")}
        </span>
        <span className="text-[11px] text-muted font-normal">{filteredCraftMods.length}</span>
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
                onClick={() => setCraftSide(val)}
                className={`px-2 py-0.5 rounded-[4px] border text-[11px] cursor-pointer ${
                  craftSide === val
                    ? "border-primary bg-accent text-accent-fg font-semibold"
                    : "border-border bg-surface text-muted hover:text-fg"
                }`}
              >
                {t(key)}
              </button>
            ))}
            <div className="relative flex-1 min-w-[10rem]">
              <SearchIcon className="size-3 text-muted absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none" />
              <Input
                value={craftQuery}
                onValueChange={setCraftQuery}
                placeholder={t("items.crafterSearch")}
                className="pl-7 !h-7 text-[11px]"
              />
            </div>
          </div>

          {/* Orthogonal Tag Filter Chips */}
          <div className="flex flex-wrap gap-1">
            {CRAFTER_TAGS.map((tg) => {
              const active = craftTag === tg.id;
              const lbl = locale === "zh-CN" ? tg.cn : locale === "zh-TW" ? tg.tw : tg.en;
              return (
                <button
                  key={tg.id}
                  type="button"
                  onClick={() => setCraftTag(active ? "" : tg.id)}
                  className={`px-1.5 py-0.5 rounded-[3px] text-[10.5px] border cursor-pointer transition-colors ${
                    active
                      ? "border-primary bg-primary text-primary-fg font-semibold"
                      : "border-border/80 bg-surface text-muted hover:text-fg"
                  }`}
                >
                  {lbl}
                </button>
              );
            })}
          </div>

          {/* Filtered Slot-Compatible Mod List */}
          <div className="max-h-40 overflow-y-auto divide-y divide-border/70 rounded-app-sm border border-border bg-surface">
            {filteredCraftMods.map((mod) => {
              const selected = mod.id === pickedModId;
              const t1 = mod.tiers[0]!;
              const preview = formatCraftModLine(mod, t1, 1, locale);
              return (
                <button
                  key={mod.id}
                  type="button"
                  onClick={() => {
                    setPickedModId(mod.id);
                    setPickedTierIdx(
                      Math.max(
                        0,
                        mod.tiers.findIndex((tr) => tr[5] <= itemLevel),
                      ),
                    );
                    setRollRatio(0.5);
                  }}
                  className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-left text-xs cursor-pointer ${
                    selected ? "bg-accent/70 text-accent-fg" : "hover:bg-surface-raised text-fg"
                  }`}
                >
                  <span className="flex items-center gap-1.5 min-w-0">
                    <span
                      className={`px-1 py-px rounded-[3px] text-[9.5px] font-semibold shrink-0 border ${
                        mod.side === "P"
                          ? "text-[#7fb2ff] border-[#4f84d6]/45 bg-[#15243b]/80"
                          : "text-[#e6be74] border-[#c49646]/45 bg-[#2e2312]/80"
                      }`}
                    >
                      {mod.side === "P" ? t("items.prefix") : t("items.suffix")}
                    </span>
                    <span className="truncate">{preview}</span>
                  </span>
                  <span className="text-[10px] font-mono text-muted shrink-0">
                    T1–T{mod.tiers.length}
                  </span>
                </button>
              );
            })}
          </div>

          {/* Selected Mod Tier & Roll Controls */}
          {pickedMod && activeTier ? (
            <div className="rounded-app-sm border border-primary/40 bg-surface p-2.5 flex flex-col gap-2">
              <div className="text-xs font-semibold text-fg">
                {formatCraftModLine(pickedMod, activeTier, rollRatio, locale)}
              </div>
              {activeTier[5] > itemLevel && (
                <span className="text-warning text-xs">
                  {t("items.needsLevel", { level: activeTier[5] })}
                </span>
              )}
              <div className="flex flex-wrap gap-2 items-center">
                <select
                  aria-label={t("items.tier")}
                  value={pickedTierIdx}
                  onChange={(e) => setPickedTierIdx(Number(e.target.value) || 0)}
                  className="h-7 rounded-app-sm border border-border-strong bg-bg px-2 text-[11px] text-fg outline-none"
                >
                  {pickedMod.tiers.map((tr, idx) => {
                    const s1Min = scaleCraftStatValue(pickedMod, tr[1]);
                    const s1Max = scaleCraftStatValue(pickedMod, tr[2]);
                    const s2 =
                      tr[3] !== null && tr[4] !== null
                        ? ` / ${scaleCraftStatValue(pickedMod, tr[3], 1)}–${scaleCraftStatValue(pickedMod, tr[4], 1)}`
                        : "";
                    return (
                      <option key={idx} value={idx} disabled={tr[5] > itemLevel}>
                        T{tr[0]} [{s1Min}–{s1Max}
                        {s2}] ({t("items.ilvl")} {tr[5]})
                      </option>
                    );
                  })}
                </select>

                <label className="flex items-center gap-2 text-[11px] text-muted">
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

                <div className="flex items-center gap-1.5">
                  <select
                    value={craftStatus}
                    onChange={(e) => setCraftStatus(e.target.value as CraftStatus)}
                    className="h-7 flex-1 rounded-app-sm border border-border-strong bg-bg px-1.5 text-[11px] text-fg outline-none"
                  >
                    <option value="">{t("items.statusNormal")}</option>
                    <option value="crafted">{t("items.crafted")}</option>
                    <option value="fractured">{t("items.fractured")}</option>
                    <option value="desecrated">{t("items.desecrated")}</option>
                  </select>
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={activeTier[5] > itemLevel}
                    onClick={handleAddCraftedMod}
                  >
                    <PlusIcon className="size-3.5" />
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

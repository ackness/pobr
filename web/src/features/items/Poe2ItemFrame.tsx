import { useEffect, useMemo, useState } from "react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { useBuild } from "../../engine/BuildProvider";
import {
  classifyAffixTier,
  type AffixTierMatch,
} from "../../engine/catalog";
import {
  detectModLocale,
  type ItemRarity,
  type ModSourceTag,
  type ParsedItemMeta,
  type ParsedModLine,
} from "../../engine/pobXmlMeta";
import type { LineDecode, SlotKind } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import type { Locale } from "../../i18n/types";
import {
  resolveItemSprite,
  useArtManifest,
  type ArtManifest,
  type SpriteFrame,
} from "../../lib/artAtlas";

function AtlasFrameSvg({
  manifest,
  frame,
  className,
  stretch = false,
  style,
}: {
  manifest: ArtManifest | null;
  frame: SpriteFrame | undefined;
  className?: string;
  stretch?: boolean;
  style?: React.CSSProperties;
}) {
  if (!manifest || !frame) return null;
  const sheet = manifest.sheets[frame.sheet];
  if (!sheet) return null;
  const url = sheet.url || `/data/art/${sheet.file}`;
  return (
    <svg
      aria-hidden="true"
      viewBox={`${frame.x} ${frame.y} ${frame.w} ${frame.h}`}
      preserveAspectRatio={stretch ? "none" : "xMidYMid meet"}
      className={className}
      style={style}
    >
      <image href={url} width={sheet.width} height={sheet.height} />
    </svg>
  );
}

const RARITY_SEP_KEY: Record<ItemRarity, string> = {
  NORMAL: "sep_normal",
  MAGIC: "sep_magic",
  RARE: "sep_rare",
  UNIQUE: "sep_unique",
};

const RARITY_HEADER_PREFIX: Record<ItemRarity, string> = {
  NORMAL: "header_normal",
  MAGIC: "header_magic",
  RARE: "header_rare",
  UNIQUE: "header_unique",
};

const SOURCE_BADGE: Record<
  ModSourceTag,
  { key: TranslationKey; cls: string }
> = {
  crafted: {
    key: "items.crafted",
    cls: "text-[#8ab8ff] border-[#5f8ee6]/45 bg-[#1b2842]/75",
  },
  fractured: {
    key: "items.fractured",
    cls: "text-[#e3c37f] border-[#c49c52]/50 bg-[#2d2414]/80",
  },
  desecrated: {
    key: "items.desecrated",
    cls: "text-[#82d98e] border-[#4ca85a]/50 bg-[#132917]/80",
  },
  forgemarked: { key: "items.forgemarked", cls: "text-primary border-primary/40 bg-accent" },
  mutated: {
    key: "items.mutated",
    cls: "text-[#d78ee8] border-[#a85ec2]/50 bg-[#271530]/80",
  },
  rune: {
    key: "items.runeMod",
    cls: "text-[#dfc788] border-[#b89a56]/45 bg-[#292214]/80",
  },
  enchant: {
    key: "items.enchantMod",
    cls: "text-[#90d8d0] border-[#4ca89e]/45 bg-[#132a28]/80",
  },
};

const PROP_LABEL_MAP: Record<string, Record<Locale, string>> = {
  armour: { en: "Armour", "zh-CN": "护甲", "zh-TW": "護甲" },
  evasion: { en: "Evasion", "zh-CN": "闪避", "zh-TW": "閃避" },
  "evasion rating": { en: "Evasion Rating", "zh-CN": "闪避值", "zh-TW": "閃避值" },
  "energy shield": { en: "Energy Shield", "zh-CN": "能量护盾", "zh-TW": "能量護盾" },
  block: { en: "Block", "zh-CN": "格挡", "zh-TW": "格擋" },
  "block chance": { en: "Block Chance", "zh-CN": "格挡几率", "zh-TW": "格擋機率" },
  "physical damage": { en: "Physical Damage", "zh-CN": "物理伤害", "zh-TW": "物理傷害" },
  "elemental damage": { en: "Elemental Damage", "zh-CN": "元素伤害", "zh-TW": "元素傷害" },
  "chaos damage": { en: "Chaos Damage", "zh-CN": "混沌伤害", "zh-TW": "混沌傷害" },
  "critical hit chance": { en: "Crit Chance", "zh-CN": "暴击率", "zh-TW": "暴擊率" },
  "critical strike chance": { en: "Crit Chance", "zh-CN": "暴击率", "zh-TW": "暴擊率" },
  "attacks per second": { en: "Attacks/sec", "zh-CN": "每秒攻击次数", "zh-TW": "每秒攻擊次數" },
  "weapon range": { en: "Range", "zh-CN": "攻击距离", "zh-TW": "攻擊距離" },
  "charm slots": { en: "Charm Slots", "zh-CN": "咒符槽位", "zh-TW": "咒符槽位" },
  radius: { en: "Radius", "zh-CN": "范围", "zh-TW": "範圍" },
  "limited to": { en: "Limited to", "zh-CN": "仅限", "zh-TW": "僅限" },
};

const MOD_TAG_LABELS: Record<string, [string, string, string]> = {
  life: ["Life", "生命", "生命"],
  mana: ["Mana", "魔力", "魔力"],
  defences: ["Def", "防御", "防禦"],
  armour: ["Armour", "护甲", "護甲"],
  evasion: ["Evasion", "闪避", "閃避"],
  energy_shield: ["ES", "护盾", "護盾"],
  attack: ["Attack", "攻击", "攻擊"],
  spell: ["Spell", "法术", "法術"],
  caster: ["Caster", "施法", "施法"],
  caster_damage: ["Spell Dmg", "法伤", "法傷"],
  damage: ["Dmg", "伤害", "傷害"],
  physical: ["Phys", "物理", "物理"],
  physical_damage: ["Phys", "物理", "物理"],
  elemental: ["Elem", "元素", "元素"],
  elemental_damage: ["Elem", "元素", "元素"],
  fire: ["Fire", "火焰", "火焰"],
  cold: ["Cold", "冰霜", "冰霜"],
  lightning: ["Light", "闪电", "閃電"],
  chaos: ["Chaos", "混沌", "混沌"],
  chaos_damage: ["Chaos", "混沌", "混沌"],
  resistance: ["Res", "抗性", "抗性"],
  elemental_resistance: ["Elem Res", "元素抗", "元素抗"],
  fire_resistance: ["Fire Res", "火抗", "火抗"],
  cold_resistance: ["Cold Res", "冰抗", "冰抗"],
  lightning_resistance: ["Light Res", "电抗", "電抗"],
  chaos_resistance: ["Chaos Res", "混沌抗", "混沌抗"],
  speed: ["Speed", "速度", "速度"],
  attack_speed: ["Atk Spd", "攻速", "攻速"],
  cast_speed: ["Cast Spd", "施速", "施速"],
  critical: ["Crit", "暴击", "暴擊"],
  attribute: ["Attr", "属性", "屬性"],
  minion: ["Minion", "召唤", "召喚"],
  gem: ["Gem", "宝石", "寶石"],
  ailment: ["Ailment", "异常", "異常"],
  bleed: ["Bleed", "流血", "流血"],
  poison: ["Poison", "中毒", "中毒"],
  ignite: ["Ignite", "点燃", "點燃"],
  flask: ["Flask", "药剂", "藥劑"],
  charm: ["Charm", "咒符", "咒符"],
  resource: ["Resrc", "资源", "資源"],
  accuracy: ["Acc", "命中", "命中"],
  aura: ["Aura", "光环", "光環"],
  curse: ["Curse", "诅咒", "詛咒"],
  warcry: ["Warcry", "战吼", "戰吼"],
  banner: ["Banner", "战旗", "戰旗"],
  movement: ["Move", "移速", "移速"],
  skill: ["Skill", "技能", "技能"],
  spirit: ["Spirit", "精魂", "精魂"],
  block: ["Block", "格挡", "格擋"],
  stun: ["Stun", "眩晕", "暈眩"],
  totem: ["Totem", "图腾", "圖騰"],
  trap: ["Trap", "陷阱", "陷阱"],
  mark: ["Mark", "印记", "印記"],
  focus: ["Focus", "法器", "法器"],
  shield: ["Shield", "盾牌", "盾牌"],
  drop: ["Drop", "掉落", "掉落"],
  socket: ["Socket", "插槽", "插槽"],
  companion: ["Companion", "伙伴", "夥伴"],
  presence: ["Presence", "在场", "存在"],
};

function formatTagLabel(tag: string, locale: Locale): string {
  const key = tag.toLowerCase().replace(/\s+/g, "_");
  const entry = MOD_TAG_LABELS[key];
  if (!entry) return tag;
  return locale === "zh-CN" ? entry[1] : locale === "zh-TW" ? entry[2] : entry[0];
}

const PROP_VALUE_MAP: Record<string, Record<Locale, string>> = {
  small: { en: "Small", "zh-CN": "小", "zh-TW": "小" },
  medium: { en: "Medium", "zh-CN": "中", "zh-TW": "中" },
  large: { en: "Large", "zh-CN": "大", "zh-TW": "大" },
  "very large": { en: "Very Large", "zh-CN": "极大", "zh-TW": "極大" },
};

function formatPropLabel(label: string, locale: Locale): string {
  return PROP_LABEL_MAP[label.toLowerCase()]?.[locale] ?? label;
}

function formatPropValue(value: string, locale: Locale): string {
  return PROP_VALUE_MAP[value.trim().toLowerCase()]?.[locale] ?? value;
}

function fallbackModLines(item: ParsedItemMeta): ParsedModLine[] {
  if (item.modLines && item.modLines.length > 0) return item.modLines;
  const out: ParsedModLine[] = [];
  for (const text of item.implicits) {
    const isBonded = /^Bonded:/i.test(text);
    out.push({
      raw: text,
      text,
      section: isBonded ? "rune" : "implicit",
      sources: isBonded ? ["rune"] : [],
      isBonded,
      modTags: [],
    });
  }
  for (const text of item.explicits) {
    out.push({
      raw: text,
      text,
      section: "explicit",
      sources: [],
      isBonded: false,
      modTags: [],
    });
  }
  return out;
}

const decodedLineCache = new Map<string, LineDecode[]>();

interface Poe2ItemFrameProps {
  item: ParsedItemMeta;
  baseId?: string;
  engineSlot?: SlotKind;
  localizedBaseName?: string;
  compact?: boolean;
}

/** Authentic PoE2 3-slice ornamental item card with localization, runes, affix tiers, craft status & tags. */
export function Poe2ItemFrame({
  item,
  baseId,
  engineSlot = "armour",
  localizedBaseName,
  compact = false,
}: Poe2ItemFrameProps) {
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const { affixTiers, decodeItemText, translateName, translateMod } = useBuild();
  const [showOriginal, setShowOriginal] = useState(false);

  const ui = manifest?.ui;
  const prefix = RARITY_HEADER_PREFIX[item.rarity] ?? "header_normal";
  const isTwoLine =
    item.rarity === "RARE" ||
    item.rarity === "UNIQUE" ||
    (item.title && item.baseName && item.title !== item.baseName);

  const sprite = resolveItemSprite(
    manifest,
    baseId,
    item.rarity === "UNIQUE" ? item.title : item.baseName,
    item.baseName,
  );
  const runeFrame = ui?.rune_socket_filled;
  const emblemFrame = item.desecrated
    ? ui?.emblem_desecrated
    : item.fractured
      ? ui?.emblem_fractured
      : item.corrupted
        ? ui?.emblem_vaal
        : undefined;

  const useTranslated = locale !== "en" && !showOriginal;
  const displayTitle = useTranslated ? translateName(item.title) : item.title;
  const translatedBase =
    localizedBaseName || (useTranslated ? translateName(item.baseName) : item.baseName);
  const baseSubtitle =
    translatedBase && translatedBase !== displayTitle
      ? translatedBase
      : item.baseName !== item.title
        ? item.baseName
        : null;

  const allLines = useMemo(() => fallbackModLines(item), [item]);
  const runeMods = useMemo(
    () => allLines.filter((l) => l.section === "rune"),
    [allLines],
  );
  const enchantMods = useMemo(
    () => allLines.filter((l) => l.section === "enchant"),
    [allLines],
  );
  const implicitMods = useMemo(
    () => allLines.filter((l) => l.section === "implicit"),
    [allLines],
  );
  const explicitMods = useMemo(
    () => allLines.filter((l) => l.section === "explicit"),
    [allLines],
  );

  // Lazily decode Rare/Magic explicit mods to compute real PoE2 Prefix/Suffix + Tier (T1..TN)
  const canClassifyTiers =
    !compact &&
    affixTiers !== null &&
    (item.rarity === "RARE" || item.rarity === "MAGIC") &&
    explicitMods.length > 0;
  const explicitTextKey = useMemo(
    () =>
      explicitMods
        .map((m) =>
          m.text.replace(
            /\(\s*([+-]?\d+(?:\.\d+)?)\s*-\s*([+-]?\d+(?:\.\d+)?)\s*\)/g,
            (_, a: string, b: string) =>
              String(Math.round(((Number(a) + Number(b)) / 2) * 10) / 10),
          ),
        )
        .join("\n"),
    [explicitMods],
  );
  const [decodedExplicits, setDecodedExplicits] = useState<LineDecode[] | null>(
    null,
  );

  useEffect(() => {
    if (!canClassifyTiers || !explicitTextKey) {
      setDecodedExplicits(null);
      return;
    }
    const modLocale = detectModLocale(explicitTextKey, locale);
    const cacheKey = `${engineSlot}:${modLocale}:${explicitTextKey}`;
    const cached = decodedLineCache.get(cacheKey);
    if (cached) {
      setDecodedExplicits(cached);
      return;
    }
    let alive = true;
    void decodeItemText(explicitTextKey, modLocale, engineSlot)
      .then((res) => {
        if (decodedLineCache.size > 240) decodedLineCache.clear();
        decodedLineCache.set(cacheKey, res);
        if (alive) setDecodedExplicits(res);
      })
      .catch(() => {
        if (alive) setDecodedExplicits(null);
      });
    return () => {
      alive = false;
    };
  }, [canClassifyTiers, explicitTextKey, engineSlot, locale, decodeItemText]);

  const tierByExplicitIdx = useMemo(() => {
    const out = new Map<number, AffixTierMatch>();
    if (!decodedExplicits || !affixTiers) return out;
    decodedExplicits.forEach((line, idx) => {
      const slot =
        line.status === "resolved"
          ? line.slots[0]
          : line.status === "ambiguous"
            ? line.candidates[0]?.slots[0]
            : undefined;
      if (!slot) return;
      const hit = classifyAffixTier(slot.stat_id, slot.value, affixTiers);
      if (hit) out.set(idx, hit);
    });
    return out;
  }, [decodedExplicits, affixTiers]);

  const renderModText = (text: string) =>
    useTranslated ? translateMod(text) : text;

  const hasRunesSection = (item.runes?.length ?? 0) > 0 || runeMods.length > 0;
  const propsList = item.properties ?? [];

  const renderSourcePills = (
    sources: ModSourceTag[],
    omitRune = false,
  ) =>
    sources
      .filter((s) => !(omitRune && s === "rune"))
      .map((src) => {
        const meta = SOURCE_BADGE[src];
        return (
          <span
            key={src}
            className={`inline-flex items-center px-1 py-px rounded-[3px] border text-[9.5px] font-medium leading-tight ${meta.cls}`}
          >
            {t(meta.key)}
          </span>
        );
      });

  const headerLeft = ui?.[`${prefix}_left`];
  const headerMid = ui?.[`${prefix}_middle`];
  const headerRight = ui?.[`${prefix}_right`];
  const sepFrame = ui?.[RARITY_SEP_KEY[item.rarity] ?? "sep_normal"];
  const headerH = isTwoLine ? 56 : 42;
  const capW = headerLeft ? Math.round((headerLeft.w / headerLeft.h) * headerH) : 45;

  const renderSep = () =>
    sepFrame ? (
      <AtlasFrameSvg
        manifest={manifest}
        frame={sepFrame}
        stretch
        className="w-full h-[9px] my-0.5 block opacity-85"
      />
    ) : (
      <div className="poe2-sep" />
    );

  return (
    <div className="poe2-item-card text-xs" data-rarity={item.rarity}>
      {/* Authentic Pixel-Perfect 3-Slice PoE2 Ornamental Header */}
      <div
        className="poe2-header-bar"
        style={{ minHeight: `${headerH}px` }}
      >
        {headerLeft && headerMid && headerRight ? (
          <div className="poe2-header-slices">
            <AtlasFrameSvg
              manifest={manifest}
              frame={headerLeft}
              className="shrink-0 block h-full"
              style={{ width: `${capW}px` }}
            />
            <AtlasFrameSvg
              manifest={manifest}
              frame={headerMid}
              stretch
              className="flex-1 min-w-0 block h-full"
            />
            <AtlasFrameSvg
              manifest={manifest}
              frame={headerRight}
              className="shrink-0 block h-full"
              style={{ width: `${capW}px` }}
            />
          </div>
        ) : null}

        {emblemFrame ? (
          <div className="absolute left-2.5 top-1/2 -translate-y-1/2 z-[2] opacity-85">
            <ArtSprite manifest={manifest} frame={emblemFrame} size={18} />
          </div>
        ) : null}

        {!compact && locale !== "en" ? (
          <button
            type="button"
            onClick={() => setShowOriginal((v) => !v)}
            className="absolute right-2 top-1/2 -translate-y-1/2 z-[3] px-1.5 py-0.5 rounded-[3px] border border-white/15 bg-black/55 text-[10px] text-fg-subtle hover:text-fg hover:border-primary/60 cursor-pointer transition-colors"
          >
            {showOriginal ? t("items.showTranslated") : t("items.showOriginal")}
          </button>
        ) : null}

        <div className="poe2-header-content">
          <div
            className="font-semibold text-[0.875rem] leading-tight tracking-tight"
            style={{ color: "var(--rarity-c)" }}
          >
            {displayTitle}
          </div>
          {isTwoLine && baseSubtitle ? (
            <div
              className="text-xs leading-tight mt-0.5 opacity-90"
              style={{ color: "var(--rarity-c)" }}
            >
              {baseSubtitle}
            </div>
          ) : null}
        </div>
      </div>

      {/* Body: Item Art + Properties + Runes + Implicits + Explicits */}
      <div
        className={
          compact
            ? "px-3 py-2.5 flex flex-col gap-2"
            : "px-3.5 py-3 flex flex-col gap-2.5"
        }
      >
        <div className="flex items-center justify-center gap-3.5">
          {sprite ? (
            <div className="relative p-1.5 rounded-app-sm bg-[#08090b] border border-white/5 shrink-0">
              <ArtSprite
                manifest={manifest}
                frame={sprite}
                size={compact ? 52 : 68}
              />
              {item.runeCount > 0 ? (
                <div className="absolute -bottom-1.5 left-1/2 -translate-x-1/2 flex items-center gap-0.5">
                  {Array.from({ length: Math.min(item.runeCount, 4) }).map(
                    (_, i) =>
                      runeFrame ? (
                        <ArtSprite
                          key={i}
                          manifest={manifest}
                          frame={runeFrame}
                          size={14}
                        />
                      ) : (
                        <span
                          key={i}
                          className="size-2.5 rounded-full bg-primary border border-black"
                        />
                      ),
                  )}
                </div>
              ) : null}
            </div>
          ) : null}

          <div className="text-[11px] text-muted flex flex-col gap-0.5 text-left min-w-0">
            {item.itemLevel ? (
              <div>
                {t("items.ilvl")}:{" "}
                <span className="text-fg font-mono">{item.itemLevel}</span>
                {item.levelReq ? (
                  <span className="ml-2">
                    {t("items.levelReq")}:{" "}
                    <span className="text-fg font-mono">{item.levelReq}</span>
                  </span>
                ) : null}
              </div>
            ) : null}
            {item.quality ? (
              <div>
                {t("items.quality")}:{" "}
                <span className="text-[#88a8ff] font-mono">
                  +{item.quality}%
                </span>
              </div>
            ) : null}
            {propsList.slice(0, compact ? 3 : 6).map((p, idx) => (
              <div key={idx} className="truncate">
                {useTranslated ? formatPropLabel(p.label, locale) : p.label}:{" "}
                <span className="text-fg font-mono">
                  {useTranslated ? formatPropValue(p.value, locale) : p.value}
                </span>
              </div>
            ))}
            {item.sockets ? (
              <div className="flex items-center gap-1.5">
                <span>{t("items.socketsLabel")}:</span>
                <span className="inline-flex items-center gap-0.5">
                  {item.sockets
                    .trim()
                    .split(/\s+/)
                    .filter(Boolean)
                    .map((_, i) =>
                      runeFrame ? (
                        <ArtSprite
                          key={i}
                          manifest={manifest}
                          frame={runeFrame}
                          size={12}
                        />
                      ) : (
                        <span
                          key={i}
                          className="size-2 rounded-full bg-primary/80 border border-black"
                        />
                      ),
                    )}
                </span>
                <span className="text-fg font-mono">
                  {item.sockets.trim().split(/\s+/).filter(Boolean).length}
                </span>
              </div>
            ) : null}
          </div>
        </div>

        {/* Dedicated Socketed Runes / Soul Cores & Bonded Section */}
        {hasRunesSection ? (
          <>
            {renderSep()}
            <div className="flex flex-col gap-1.5">
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-[#d8b66f]/85 text-center">
                {t("items.socketedRunes")}
              </div>
              {(item.runes?.length ?? 0) > 0 ? (
                <div className="flex flex-wrap items-center justify-center gap-1.5">
                  {item.runes!.map((rune, idx) => {
                    const rSprite = resolveItemSprite(manifest, undefined, rune);
                    const rName = useTranslated ? translateName(rune) : rune;
                    return (
                      <span
                        key={`${rune}-${idx}`}
                        className="inline-flex items-center gap-1 rounded-[4px] border border-[#b89a56]/40 bg-[#1a1610] px-1.5 py-0.5 text-[11px] text-[#e5cf94]"
                      >
                        {rSprite ? (
                          <ArtSprite manifest={manifest} frame={rSprite} size={14} />
                        ) : null}
                        <span>{rName}</span>
                      </span>
                    );
                  })}
                </div>
              ) : null}
              {runeMods.length > 0 ? (
                <ul className="p-0 list-none flex flex-col gap-1 text-center">
                  {runeMods.map((mod, i) => (
                    <li
                      key={i}
                      className="text-[11.5px] text-[#dfca8e] leading-snug flex items-center justify-center flex-wrap gap-1"
                    >
                      <span className="inline-flex items-center px-1 py-px rounded-[3px] border border-[#b89a56]/45 bg-[#292214]/80 text-[9.5px] text-[#dfc788]">
                        {t("items.runeMod")}
                      </span>
                      <span>{renderModText(mod.text)}</span>
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          </>
        ) : null}

        {/* Enchants */}
        {enchantMods.length > 0 ? (
          <>
            {renderSep()}
            <ul className="p-0 list-none flex flex-col gap-1 text-center">
              {enchantMods.map((mod, i) => (
                <li
                  key={i}
                  className="text-[12px] text-[#8fd9d2] leading-snug flex items-center justify-center flex-wrap gap-1"
                >
                  {renderSourcePills(mod.sources)}
                  <span>{renderModText(mod.text)}</span>
                </li>
              ))}
            </ul>
          </>
        ) : null}

        {/* Implicits */}
        {implicitMods.length > 0 ? (
          <>
            {renderSep()}
            <ul className="p-0 list-none flex flex-col gap-1 text-center">
              {implicitMods.map((mod, i) => (
                <li
                  key={i}
                  className="text-[12px] text-[#9eb6ff] leading-snug flex items-center justify-center flex-wrap gap-1"
                >
                  {renderSourcePills(mod.sources)}
                  <span>{renderModText(mod.text)}</span>
                </li>
              ))}
            </ul>
          </>
        ) : null}

        {/* Explicits with PoE2 Prefix/Suffix, Exact Tier (T1..TN), Craft Status & Tags */}
        {explicitMods.length > 0 ? (
          <>
            {renderSep()}
            <ul className="p-0 list-none flex flex-col gap-1.5">
              {explicitMods.map((mod, i) => {
                const tier = tierByExplicitIdx.get(i);
                const isFractured = mod.sources.includes("fractured");
                const isCrafted = mod.sources.includes("crafted");
                const isDesecrated = mod.sources.includes("desecrated");
                const textCls = isFractured
                  ? "text-[#e5ca87]"
                  : isDesecrated
                    ? "text-[#8be096]"
                    : isCrafted
                      ? "text-[#a6c8ff]"
                      : "text-[#8ea5ff]";
                const rawTags = !compact
                  ? (mod.modTags.length > 0 ? mod.modTags : (tier?.tags ?? []))
                  : [];
                const tags = Array.from(
                  new Set(rawTags.map((tag) => formatTagLabel(tag, locale))),
                ).slice(0, 3);
                const hasBadges =
                  Boolean(tier) || mod.sources.length > 0 || tags.length > 0;

                return (
                  <li
                    key={i}
                    className={
                      hasBadges && !compact
                        ? "rounded-[4px] bg-white/[0.02] px-2 py-1 flex flex-col gap-0.5 text-left"
                        : "text-center"
                    }
                  >
                    <div className={`text-[12px] leading-snug ${textCls}`}>
                      {renderModText(mod.text)}
                    </div>
                    {hasBadges && !compact ? (
                      <div className="flex flex-wrap items-center gap-1 mt-0.5">
                        {tier ? (
                          <>
                            <span
                              className={`inline-flex items-center px-1 py-px rounded-[3px] border text-[9.5px] font-semibold leading-tight ${
                                tier.side === "P"
                                  ? "text-[#7fb2ff] border-[#4f84d6]/45 bg-[#15243b]/80"
                                  : "text-[#e6be74] border-[#c49646]/45 bg-[#2e2312]/80"
                              }`}
                            >
                              {tier.side === "P"
                                ? t("items.prefix")
                                : t("items.suffix")}
                            </span>
                            <span
                              title={`T${tier.tier}/${tier.total} · [${tier.min}–${tier.max}] · iLvl ${tier.ilvl}`}
                              className={`inline-flex items-center px-1 py-px rounded-[3px] border text-[9.5px] font-mono leading-tight ${
                                tier.tier === 1
                                  ? "text-[#f2cf78] border-[#d8b66f]/65 bg-[#332710]/85 font-bold"
                                  : tier.tier <= 3
                                    ? "text-[#d9c18a] border-[#967d46]/45 bg-[#231d12]/80 font-semibold"
                                    : "text-muted border-border bg-bg/70"
                              }`}
                            >
                              T{tier.tier}
                            </span>
                          </>
                        ) : null}
                        {renderSourcePills(mod.sources, true)}
                        {tags.map((tag) => (
                          <span
                            key={tag}
                            className="inline-flex items-center px-1 py-px rounded-[3px] bg-white/[0.05] text-[9.5px] text-muted leading-tight"
                          >
                            {tag}
                          </span>
                        ))}
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </>
        ) : null}

        {item.corrupted ? (
          <>
            {renderSep()}
            <div className="text-center text-xs font-semibold text-[#d94d4d]">
              {t("items.corrupted")}
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}

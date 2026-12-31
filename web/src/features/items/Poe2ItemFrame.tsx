import { Fragment, useMemo, useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { useBuild } from "../../engine/BuildProvider";
import { classifyAffixTier } from "../../engine/catalog";
import { sourceLineCount } from "../../engine/equipment";
import { cleanPoeMarkup } from "../../engine/format";
import { itemTerms } from "../../engine/itemHelp";
import { formatDecodedModLine } from "../../engine/statDescriptions";
import { useAnalysis } from "../../engine/useAnalysis";
import {
  BONDED_PREFIX,
  detectModLocale,
  type ModSourceTag,
  type ParsedItemMeta,
  type ParsedModLine,
} from "../../engine/pobXmlMeta";
import type { SlotKind } from "../../engine/types";
import { useI18n, type TranslationKey } from "../../i18n";
import { messages } from "../../i18n/locales/messages";
import { LOCALES, type Locale } from "../../i18n/types";
import { resolveItemSprite, useArtManifest, type SpriteFrame } from "../../lib/artAtlas";
import { ItemTermHint } from "./ItemTermHint";

// `.poe2-item-card` defines its own dark token scope in globals.css so the atlas stays readable in light mode.
const CARD = "poe2-item-card text-xs";
const TITLE_STYLE = { color: "var(--rarity-c)" };
const BADGE = "inline-flex items-center px-1.5 py-px rounded-app-sm text-[0.6875rem]";
const SOURCE_BADGES: Record<ModSourceTag, [TranslationKey, string]> = {
  crafted: ["items.crafted", "text-[#8ab8ff] border-[#5f8ee6]/45 bg-[#1b2842]/75"],
  fractured: ["items.fractured", "text-[#e3c37f] border-[#c49c52]/50 bg-[#2d2414]/80"],
  desecrated: ["items.desecrated", "text-[#82d98e] border-[#4ca85a]/50 bg-[#132917]/80"],
  forgemarked: ["items.forgemarked", "text-primary border-primary/40 bg-accent"],
  mutated: ["items.mutated", "text-[#d78ee8] border-[#a85ec2]/50 bg-[#271530]/80"],
  rune: ["items.runeMod", "text-[#dfc788] border-[#b89a56]/45 bg-[#292214]/80"],
  enchant: ["items.enchantMod", "text-[#90d8d0] border-[#4ca89e]/45 bg-[#132a28]/80"],
};

type Labels = Record<string, [string, string, string]>;

const TAG_ALIASES: Record<string, string> = {
  has_attack_mod: "attack",
  physical_damage: "physical",
  elemental_damage: "elemental",
  chaos_damage: "chaos",
};

const MOD_TAG_LABELS: Labels = {
  life: messages["metric.max_life"],
  mana: messages["metric.max_mana"],
  defences: ["Def", "防御", "防禦"],
  armour: messages["metric.armour"],
  evasion: messages["metric.evasion"],
  energy_shield: messages["metric.max_es"],
  ailment: ["Ailment", "异常状态", "異常狀態"],
  attack: ["Attack", "攻击", "攻擊"],
  spell: ["Spell", "法术", "法術"],
  caster: ["Caster", "施法", "施法"],
  caster_critical: ["Spell Crit", "法术暴击", "法術暴擊"],
  caster_speed: ["Cast Spd", "施法速度", "施法速度"],
  flat_life_regen: ["Life Regen", "生命再生", "生命再生"],
  caster_damage: ["Spell Dmg", "法伤", "法傷"],
  damage: ["Dmg", "伤害", "傷害"],
  physical: ["Phys", "物理", "物理"],
  elemental: ["Elem", "元素", "元素"],
  fire: messages["damage.fire"],
  cold: messages["damage.cold"],
  lightning: ["Light", "闪电", "閃電"],
  chaos: messages["damage.chaos"],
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
  bleed: ["Bleed", "流血", "流血"],
  poison: ["Poison", "中毒", "中毒"],
  ignite: ["Ignite", "点燃", "點燃"],
  flask: messages["slot.flask"],
  charm: messages["slot.charm"],
  resource: ["Resrc", "资源", "資源"],
  accuracy: ["Acc", "命中", "命中"],
  aura: messages["skills.roleAura"],
  curse: messages["skills.roleCurse"],
  warcry: ["Warcry", "战吼", "戰吼"],
  banner: messages["skills.roleBanner"],
  movement: ["Move", "移速", "移速"],
  skill: ["Skill", "技能", "技能"],
  spirit: messages["metric.spirit"],
  block: ["Block", "格挡", "格擋"],
  stun: ["Stun", "眩晕", "暈眩"],
  totem: ["Totem", "图腾", "圖騰"],
  trap: ["Trap", "陷阱", "陷阱"],
  mark: ["Mark", "印记", "印記"],
  focus: messages["trade.focus"],
  shield: messages["slot.shield"],
  drop: ["Drop", "掉落", "掉落"],
  socket: ["Socket", "插槽", "插槽"],
  companion: ["Companion", "伙伴", "夥伴"],
  presence: ["Presence", "在场", "存在"],
};

export function formatTagLabel(tag: string, locale: Locale): string {
  const key = tag.toLowerCase().replace(/\s+/g, "_");
  return MOD_TAG_LABELS[TAG_ALIASES[key] ?? key]?.[LOCALES.indexOf(locale)] ?? tag;
}

const PROPERTY_LABELS: Labels = {
  armour: MOD_TAG_LABELS.armour,
  evasion: MOD_TAG_LABELS.evasion,
  "evasion rating": ["Evasion Rating", "闪避值", "閃避值"],
  "energy shield": messages["metric.max_es"],
  block: MOD_TAG_LABELS.block,
  "block chance": ["Block Chance", "格挡几率", "格擋機率"],
  "physical damage": ["Physical Damage", "物理伤害", "物理傷害"],
  "elemental damage": ["Elemental Damage", "元素伤害", "元素傷害"],
  "chaos damage": ["Chaos Damage", "混沌伤害", "混沌傷害"],
  "critical hit chance": messages["metric.crit_chance"],
  "critical strike chance": messages["metric.crit_chance"],
  "attacks per second": ["Attacks/sec", "每秒攻击次数", "每秒攻擊次數"],
  "weapon range": ["Range", "攻击距离", "攻擊距離"],
  "charm slots": ["Charm Slots", "咒符槽位", "護符欄位"],
  radius: ["Radius", "范围", "範圍"],
  "limited to": ["Limited to", "仅限", "僅限"],
  spirit: messages["metric.spirit"],
  "fire damage": ["Fire Damage", "火焰伤害", "火焰傷害"],
  "cold damage": ["Cold Damage", "冰霜伤害", "冰霜傷害"],
  "lightning damage": ["Lightning Damage", "闪电伤害", "閃電傷害"],
};

const PROPERTY_VALUES: Labels = {
  small: ["Small", "小", "小"],
  medium: ["Medium", "中", "中"],
  large: ["Large", "大", "大"],
  "very large": ["Very Large", "极大", "極大"],
  "very small": ["Very Small", "极小", "極小"],
  "medium-small": ["Medium-Small", "中小", "中小"],
  "medium-large": ["Medium-Large", "中大", "中大"],
  massive: ["Massive", "巨大", "巨大"],
};

const PROPERTY_LABEL_ALIASES: Record<string, [string, string, string]> = {
  "暴击几率": messages["metric.crit_chance"],
  "暴擊機率": messages["metric.crit_chance"],
  "武器范围": PROPERTY_LABELS["weapon range"],
  "武器範圍": PROPERTY_LABELS["weapon range"],
  "半径": PROPERTY_LABELS.radius,
  "半徑": PROPERTY_LABELS.radius,
  "闪避": MOD_TAG_LABELS.evasion,
  "閃避": MOD_TAG_LABELS.evasion,
};

function buildReversePropertyMap(
  table: Labels,
  extra?: Record<string, [string, string, string]>,
): Map<string, [string, string, string]> {
  const map = new Map<string, [string, string, string]>();
  for (const [key, triple] of Object.entries(table)) {
    map.set(key.toLowerCase(), triple);
    for (const label of triple) {
      const norm = label.trim().toLowerCase();
      if (norm && !map.has(norm)) map.set(norm, triple);
    }
  }
  if (extra) {
    for (const [key, triple] of Object.entries(extra)) {
      map.set(key.toLowerCase(), triple);
    }
  }
  return map;
}

const PROPERTY_LABEL_LOOKUP = buildReversePropertyMap(PROPERTY_LABELS, PROPERTY_LABEL_ALIASES);
const PROPERTY_VALUE_LOOKUP = buildReversePropertyMap(PROPERTY_VALUES);

function localizePropertyLabel(label: string, column: number): string {
  const hit = PROPERTY_LABEL_LOOKUP.get(label.trim().toLowerCase());
  return hit ? hit[column] : label;
}

function localizePropertyValue(value: string, locale: Locale, column: number): string {
  const trimmed = value.trim();
  const hit = PROPERTY_VALUE_LOOKUP.get(trimmed.toLowerCase());
  if (hit) return hit[column];
  if (locale === "en") return trimmed.replace(/\s*(?:米|公尺)$/, " metres");
  if (locale === "zh-TW") return trimmed.replace(/\s*(?:metres?|meters?|米)$/i, " 公尺");
  return trimmed.replace(/\s*(?:metres?|meters?|公尺)$/i, " 米");
}

function detectItemLocale(item: ParsedItemMeta, fallback: Locale): Locale {
  const sample = [
    item.title,
    item.baseName,
    ...item.implicits,
    ...item.explicits,
    ...(item.grantedSkills ?? []),
    ...(item.properties ?? []).map((p) => `${p.label}: ${p.value}`),
  ]
    .filter(Boolean)
    .join("\n");
  return detectModLocale(sample, fallback);
}

const MOD_SECTIONS: readonly Section[] = ["rune", "enchant", "implicit", "explicit"];
const BONDED_PREFIX_ANY = new RegExp(`^(?:${BONDED_PREFIX.source.replace(/^\^/, "")}|(?:羁绊|羈絆)\\s*[:：]\\s*)`, "i");

type Section = ParsedModLine["section"];
type Mod = Pick<ParsedModLine, "text" | "sources" | "modTags">;

const LINE_STYLE = {
  rune: "text-[0.75rem] text-[#dfca8e]",
  enchant: "text-[0.75rem] text-[#8fd9d2]",
  implicit: "text-[0.75rem] text-[#9eb6ff]",
};

function groupMods(item: ParsedItemMeta) {
  const groups: Record<Section, Mod[]> = { rune: [], enchant: [], implicit: [], explicit: [] };
  if (item.modLines?.length) {
    for (const mod of item.modLines) {
      if (Object.hasOwn(groups, mod.section)) groups[mod.section].push(mod);
    }
  } else {
    for (const text of item.implicits) {
      const section = /^Bonded:/i.test(text) ? "rune" : "implicit";
      groups[section].push({ text, sources: [], modTags: [] });
    }
    for (const text of item.explicits) groups.explicit.push({ text, sources: [], modTags: [] });
  }
  return groups;
}

function property(label: string, value: string | number, quality = false) {
  return (
    <>
      {label}:{" "}
      <span className={`${quality ? "text-[#88a8ff]" : "text-fg"} font-mono`}>
        {quality ? <>+{value}%</> : value}
      </span>
    </>
  );
}

interface Poe2ItemFrameProps {
  item: ParsedItemMeta;
  baseId?: string;
  engineSlot?: SlotKind;
  compact?: boolean;
}

export function Poe2ItemFrame({
  item,
  baseId,
  engineSlot = "armour",
  compact = false,
}: Poe2ItemFrameProps) {
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const {
    craftMods,
    decodeItemText,
    translateName,
    translateMod,
    localizeBase,
    statDescriptions,
    itemHelp,
  } = useBuild();
  const [showOriginal, setShowOriginal] = useState(false);
  const { itemLevel, rarity, runes = [], properties = [] } = item;
  const groups = useMemo(() => groupMods(item), [item]);
  const sourceLocale = useMemo(() => detectItemLocale(item, locale), [item, locale]);
  const isCrossLocale = sourceLocale !== locale;
  const translated = !showOriginal && isCrossLocale;

  const decodeRequest = useMemo(() => {
    const pool = !compact && (rarity === "RARE" || rarity === "MAGIC") && baseId
      ? craftMods?.get(baseId)
      : undefined;
    const needTiers = Boolean(pool && groups.explicit.length > 0);
    const needCsd =
      translated &&
      statDescriptions.length > 0 &&
      MOD_SECTIONS.some((sec) => groups[sec].length > 0);
    if (!needTiers && !needCsd) return null;
    return async (signal: AbortSignal) => {
      const csdByLine = new Map<string, string>();
      let tiers: (ReturnType<typeof classifyAffixTier> | undefined)[] | undefined;
      const sectionsToDecode: Section[] = needCsd ? [...MOD_SECTIONS] : ["explicit"];
      for (const section of sectionsToDecode) {
        const lines = groups[section];
        if (!lines.length) continue;
        const prepared = lines.map((mod) => {
          const clean = cleanPoeMarkup(mod.text).trim();
          const stripped = clean.replace(BONDED_PREFIX_ANY, "");
          return { text: stripped || clean, bonded: stripped !== clean };
        });
        const payload = prepared.map((p) => p.text).join("\n");
        const lang = detectModLocale(payload, sourceLocale);
        const rows = await decodeItemText(payload, lang, engineSlot, signal);
        if (section === "explicit" && needTiers && pool) {
          tiers = new Array(lines.length);
        }
        let cursor = 0;
        for (const row of rows) {
          const span = Math.max(1, sourceLineCount(row));
          if (cursor < lines.length) {
            if (section === "explicit" && tiers && pool) {
              tiers[cursor] = classifyAffixTier(row, pool, itemLevel);
            }
            if (needCsd && span === 1) {
              const formatted = formatDecodedModLine(row, statDescriptions, engineSlot);
              if (formatted) {
                const prefix = prepared[cursor]?.bonded
                  ? locale === "en"
                    ? "Bonded: "
                    : locale === "zh-TW"
                      ? "羈絆："
                      : "羁绊："
                  : "";
                csdByLine.set(`${section}:${cursor}`, `${prefix}${formatted}`);
              }
            }
          }
          cursor += span;
        }
      }
      return { tiers, csdByLine };
    };
  }, [
    compact,
    rarity,
    baseId,
    craftMods,
    groups,
    translated,
    statDescriptions,
    sourceLocale,
    decodeItemText,
    engineSlot,
    itemLevel,
    locale,
  ]);
  const { data: decoded } = useAnalysis(decodeRequest);
  const tiers = decoded?.tiers;
  const csdByLine = decoded?.csdByLine;

  const displayName = (text: string) => (translated ? translateName(text) : text);
  const title = displayName(item.title);
  const distinctBase = item.baseName && item.baseName !== item.title;
  const base = showOriginal
    ? item.baseName
    : (baseId && localizeBase(baseId)) || displayName(item.baseName);
  const subtitle = base && base !== title ? base : distinctBase ? displayName(item.baseName) : null;
  const toggleLabel = t(showOriginal ? "items.showTranslated" : "items.showOriginal");
  const column = LOCALES.indexOf(locale);

  const ui = manifest?.ui;
  const rarityKey = ["MAGIC", "RARE", "UNIQUE"].includes(rarity) ? rarity.toLowerCase() : "normal";
  const left = ui?.[`header_${rarityKey}_left`];
  const middle = ui?.[`header_${rarityKey}_middle`];
  const right = ui?.[`header_${rarityKey}_right`];
  const twoLines = rarity === "RARE" || rarity === "UNIQUE" || !!subtitle;
  const height = twoLines ? 56 : 42;
  const capWidth = left && Math.round((left.w / left.h) * height);
  const emblem = item.desecrated
    ? ui?.emblem_desecrated
    : item.fractured
      ? ui?.emblem_fractured
      : item.corrupted
        ? ui?.emblem_vaal
        : undefined;
  const spriteName = rarity === "UNIQUE" ? item.title : undefined;
  const sprite = resolveItemSprite(manifest, baseId, spriteName, item.baseName);
  const socketCount = item.sockets?.match(/\S+/g)?.length ?? 0;

  function slice(frame: SpriteFrame, className: string, width?: number) {
    const sheet = manifest?.sheets[frame.sheet];
    if (!sheet) return null;
    return (
      <svg
        aria-hidden="true"
        viewBox={`${frame.x} ${frame.y} ${frame.w} ${frame.h}`}
        preserveAspectRatio={width === undefined ? "none" : "xMidYMid meet"}
        className={className}
        style={{ width }}
      >
        <image href={sheet.url || `/data/art/${sheet.file}`} width={sheet.width} height={sheet.height} />
      </svg>
    );
  }

  const divider = ui?.[`sep_${rarityKey}`];
  const separator = divider ? (
    slice(divider, "w-full h-[9px] my-0.5 block opacity-85")
  ) : (
    <div className="poe2-sep" />
  );

  function sockets(count: number, size: 12 | 14) {
    const frame = ui?.rune_socket_filled;
    const fallback = size === 14 ? "size-2.5 bg-primary" : "size-2 bg-primary/80";
    return Array.from({ length: count }, (_, slot) =>
      frame ? (
        <ArtSprite key={slot} manifest={manifest} frame={frame} size={size} />
      ) : (
        <span key={slot} className={`${fallback} rounded-full border border-black`} />
      ),
    );
  }

  function sourceBadges(section: Section, sources: ModSourceTag[]) {
    const shown: ModSourceTag[] = section === "rune" ? ["rune"] : sources;
    const style = section === "rune" ? "" : "font-medium leading-tight";
    return shown.map((source) => {
      if (!Object.hasOwn(SOURCE_BADGES, source) || (section === "explicit" && source === "rune")) return null;
      const [key, color] = SOURCE_BADGES[source];
      return (
        <span key={source} className={`${BADGE} border ${style} ${color}`}>
          {t(key)}
        </span>
      );
    });
  }

  function tierBadges(tier: NonNullable<ReturnType<typeof classifyAffixTier>>) {
    const prefix = tier.side === "P";
    const sideColor = prefix
      ? "text-[#7fb2ff] border-[#4f84d6]/45 bg-[#15243b]/80"
      : "text-[#e6be74] border-[#c49646]/45 bg-[#2e2312]/80";
    const tierColor =
      tier.tier === 1
        ? "text-[#f2cf78] border-[#d8b66f]/65 bg-[#332710]/85 font-semibold"
        : tier.tier <= 3
          ? "text-[#d9c18a] border-[#967d46]/45 bg-[#231d12]/80 font-semibold"
          : "text-muted border-border bg-bg/70";
    const pct = tier.rollPos !== null ? Math.round(tier.rollPos * 100) : null;
    const title = [
      `T${tier.tier}/${tier.total}`,
      `[${tier.ranges}]`,
      pct !== null ? t("items.rollRangePos", { pct }) : null,
      `iLvl ${tier.ilvl}`,
    ]
      .filter(Boolean)
      .join(" · ");
    return (
      <>
        <span className={`${BADGE} border font-semibold leading-tight ${sideColor}`}>
          {t(prefix ? "items.prefix" : "items.suffix")}
        </span>
        <span title={title} className={`${BADGE} border font-mono leading-tight ${tierColor}`}>
          T{tier.tier}
        </span>
        {pct !== null && (
          <span
            title={title}
            aria-label={t("items.rollRangePos", { pct })}
            className="inline-flex items-center gap-1"
          >
            <span className="inline-block h-1.5 w-8 rounded-full bg-white/10 overflow-hidden">
              <span
                className={
                  pct >= 80
                    ? "block h-full rounded-full bg-[#e3c37f]"
                    : pct >= 40
                      ? "block h-full rounded-full bg-[#8ab8ff]"
                      : "block h-full rounded-full bg-muted"
                }
                style={{ width: `${Math.max(6, pct)}%` }}
              />
            </span>
          </span>
        )}
      </>
    );
  }

  function modText(text: string, csdText?: string) {
    const label = translated ? (csdText ?? translateMod(text)) : cleanPoeMarkup(text);
    if (compact) return label;
    const terms = itemTerms(label, text, itemHelp);
    if (!terms.length) return label;
    return terms.map((entry, i) => (
      <Fragment key={entry.start}>
        {label.slice(terms[i - 1]?.end ?? 0, entry.start)}
        <ItemTermHint entry={entry} tag={entry.affinity && formatTagLabel(entry.affinity.tag, locale)}>
          {label.slice(entry.start, entry.end)}
        </ItemTermHint>
        {i === terms.length - 1 ? label.slice(entry.end) : null}
      </Fragment>
    ));
  }

  function modList(section: Section) {
    const lines = groups[section];
    if (!lines.length) return null;
    const spacing = section === "explicit" ? "gap-1.5" : "gap-1 text-center";
    return (
      <>
        {section !== "rune" && separator}
        <ul className={`p-0 list-none flex flex-col ${spacing}`}>
          {lines.map(({ text, sources, modTags }, i) => {
            const key = `${text}-${i}`;
            const label = modText(text, csdByLine?.get(`${section}:${i}`));
            if (section !== "explicit") {
              return (
                <li
                  key={key}
                  className={`${LINE_STYLE[section]} leading-snug flex items-center justify-center flex-wrap gap-1`}
                >
                  {sourceBadges(section, sources)}
                  <span>{label}</span>
                </li>
              );
            }

            const tier = tiers?.[i];
            const color = sources.includes("fractured")
              ? "text-[#e5ca87]"
              : sources.includes("desecrated")
                ? "text-[#8be096]"
                : sources.includes("crafted")
                  ? "text-[#a6c8ff]"
                  : "text-[#8ea5ff]";
            const rawTags = modTags.length ? modTags : (tier?.tags ?? []);
            const tags = compact
              ? []
              : [...new Set(rawTags.map((tag) => formatTagLabel(tag, locale)))].slice(0, 3);
            const details = !compact && (tier || sources.length > 0 || tags.length > 0);
            return (
              <li
                key={key}
                className={
                  details
                    ? "rounded-app-sm bg-white/[0.03] px-2 py-1 flex flex-col gap-0.5 text-left"
                    : "text-center"
                }
              >
                <div className={`text-xs leading-snug ${color}`}>{label}</div>
                {details && (
                  <div className="flex flex-wrap items-center gap-1 mt-0.5">
                    {tier && tierBadges(tier)}
                    {sourceBadges(section, sources)}
                    {tags.map((tag) => (
                      <span key={tag} className={`${BADGE} bg-white/[0.05] text-muted leading-tight`}>
                        {tag}
                      </span>
                    ))}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      </>
    );
  }

  return (
    <div className={CARD} data-rarity={rarity} style={{ [`--rarity-${rarityKey}`]: "initial" }}>
      <div className="poe2-header-bar" style={{ minHeight: height }}>
        {left && middle && right && (
          <div className="poe2-header-slices">
            {slice(left, "shrink-0 block h-full", capWidth)}
            {slice(middle, "flex-1 min-w-0 block h-full")}
            {slice(right, "shrink-0 block h-full", capWidth)}
          </div>
        )}
        {emblem && (
          <div className="absolute left-2.5 top-1/2 -translate-y-1/2 z-[2] opacity-85">
            <ArtSprite manifest={manifest} frame={emblem} size={18} />
          </div>
        )}
        {!compact && isCrossLocale && (
          <Button
            aria-label={`${toggleLabel} · ${title}`}
            onClick={() => setShowOriginal((value) => !value)}
            className="absolute right-2 top-1/2 -translate-y-1/2 z-[3] px-1.5 py-0.5 rounded-app-sm border border-white/15 bg-black/55 text-[0.6875rem] text-[#c8c5bc] hover:text-fg hover:border-primary/60 cursor-pointer transition-colors"
          >
            {toggleLabel}
          </Button>
        )}
        <div className="poe2-header-content">
          <div className="font-semibold text-[0.875rem] leading-tight tracking-tight" style={TITLE_STYLE}>
            {title}
          </div>
          {twoLines && subtitle && (
            <div className="text-xs leading-tight mt-0.5 opacity-90" style={TITLE_STYLE}>
              {subtitle}
            </div>
          )}
        </div>
      </div>

      <div className={compact ? "px-3 py-2.5 flex flex-col gap-2" : "px-3.5 py-3 flex flex-col gap-2.5"}>
        <div className="flex items-center justify-center gap-3.5">
          {sprite && (
            <div className="relative p-1.5 rounded-app-sm bg-[#08090b] border border-white/5 shrink-0">
              <ArtSprite manifest={manifest} frame={sprite} size={compact ? 52 : 68} />
              {item.runeCount > 0 && (
                <div className="absolute -bottom-1.5 left-1/2 -translate-x-1/2 flex items-center gap-0.5">
                  {sockets(Math.min(item.runeCount, 4), 14)}
                </div>
              )}
            </div>
          )}

          <div className="text-[0.6875rem] text-muted flex flex-col gap-0.5 text-left min-w-0">
            {!!itemLevel && (
              <div>
                {property(t("items.ilvl"), itemLevel)}
                {!!item.levelReq && (
                  <span className="ml-2">{property(t("items.levelReq"), item.levelReq)}</span>
                )}
              </div>
            )}
            {!!item.quality && <div>{property(t("items.quality"), item.quality, true)}</div>}
            {properties
              .filter(({ label }) => !item.quality || !/^(?:quality|品质|品質)$/i.test(label.trim()))
              .slice(0, compact ? 3 : 6)
              .map(({ label, value }, i) => (
              <div key={`${label}-${i}`} className="truncate">
                {property(
                  translated ? localizePropertyLabel(label, column) : label,
                  translated ? localizePropertyValue(value, locale, column) : value,
                )}
              </div>
            ))}
            {item.sockets && (
              <div className="flex items-center gap-1.5">
                <span>{t("items.socketsLabel")}:</span>
                <span className="inline-flex items-center gap-0.5">{sockets(socketCount, 12)}</span>
                <span className="text-fg font-mono">{socketCount}</span>
              </div>
            )}
          </div>
        </div>

        {(runes.length > 0 || groups.rune.length > 0) && (
          <>
            {separator}
            <div className="flex flex-col gap-1.5">
              <div className="text-[0.6875rem] font-medium text-[#d8b66f]/90 text-center">
                {t("items.socketedRunes")}
              </div>
              {runes.length > 0 && (
                <div className="flex flex-wrap items-center justify-center gap-1.5">
                  {runes.map((rune, i) => (
                    <span
                      key={`${rune}-${i}`}
                      className="inline-flex items-center gap-1 rounded-app-sm border border-[#b89a56]/40 bg-[#1a1610] px-1.5 py-0.5 text-[0.6875rem] text-[#e5cf94]"
                    >
                      <ArtSprite
                        manifest={manifest}
                        frame={resolveItemSprite(manifest, undefined, rune)}
                        size={14}
                      />
                      <span>{displayName(rune)}</span>
                    </span>
                  ))}
                </div>
              )}
              {modList("rune")}
            </div>
          </>
        )}
        {item.grantedSkills && item.grantedSkills.length > 0 && (
          <>
            {separator}
            <ul className="p-0 list-none flex flex-col gap-1 text-center">
              {item.grantedSkills.map((line, i) => (
                <li key={`${line}-${i}`} className="text-[0.75rem] text-[#9eb6ff] leading-snug">
                  {translated ? translateMod(line) : line}
                </li>
              ))}
            </ul>
          </>
        )}
        {modList("enchant")}
        {modList("implicit")}
        {modList("explicit")}
        {item.corrupted && (
          <>
            {separator}
            <div className="text-center text-xs font-semibold text-[#d94d4d]">{t("items.corrupted")}</div>
          </>
        )}
      </div>
    </div>
  );
}

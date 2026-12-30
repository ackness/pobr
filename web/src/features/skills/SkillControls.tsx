import { useMemo, useState } from "react";
import {
  Command,
  CommandInput,
  CommandItem,
  CommandList,
} from "@ui-sdk/react/command";
import { CheckIcon, PlusIcon, SearchIcon, Trash2Icon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { boundedNumberProps, Input, NativeSelect } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { cleanPoeMarkup } from "../../engine/format";
import type { UiSkillEntry } from "../../engine/types";
import { useI18n } from "../../i18n";
import { LOCALES, type Locale } from "../../i18n/types";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";

const SKILL_TAG_LABELS: Record<string, [string, string, string]> = {
  Attack: ["Attack", "攻击", "攻擊"],
  Spell: ["Spell", "法术", "法術"],
  Melee: ["Melee", "近战", "近戰"],
  Projectile: ["Projectile", "投射物", "投射物"],
  Area: ["AoE", "范围", "範圍"],
  Hit: ["Hit", "击中", "擊中"],
  Physical: ["Physical", "物理", "物理"],
  Fire: ["Fire", "火焰", "火焰"],
  Cold: ["Cold", "冰霜", "冰霜"],
  Lightning: ["Lightning", "闪电", "閃電"],
  Chaos: ["Chaos", "混沌", "混沌"],
  Minion: ["Minion", "召唤", "召喚"],
  Duration: ["Duration", "持续", "持續"],
  Channel: ["Channelling", "引导", "引導"],
  Aura: ["Aura", "光环", "光環"],
  Curse: ["Curse", "诅咒", "詛咒"],
  Mark: ["Mark", "印记", "印記"],
  Warcry: ["Warcry", "战吼", "戰吼"],
  Banner: ["Banner", "战旗", "戰旗"],
  Slam: ["Slam", "猛击", "猛擊"],
  Totem: ["Totem", "图腾", "圖騰"],
  Trap: ["Trap", "陷阱", "陷阱"],
  Grenade: ["Grenade", "榴弹", "榴彈"],
  Bow: ["Bow", "弓", "弓"],
  Crossbow: ["Crossbow", "弩", "弩"],
  Triggered: ["Triggered", "触发", "觸發"],
  Persistent: ["Persistent", "常驻", "常駐"],
  Buff: ["Buff", "增益", "增益"],
  Shapeshift: ["Shapeshift", "变形", "變形"],
  ShieldSkill: ["Shield", "盾牌", "盾牌"],
  Strike: ["Strike", "打击", "打擊"],
  DamageOverTime: ["DoT", "持续伤害", "持續傷害"],
  DegenOnlySpellDamage: ["Spell DoT", "法术持续伤害", "法術持續傷害"],
  Cooldown: ["Cooldown", "冷却", "冷卻"],
  AffectedByCooldownRate: ["Cooldown", "冷却", "冷卻"],
  AppliesCurse: ["Curse", "诅咒", "詛咒"],
  SummonsTotem: ["Totem", "图腾", "圖騰"],
  UsedByTotem: ["Totem", "图腾", "圖騰"],
  CreatesMinion: ["Minion", "召唤", "召喚"],
  CommandableMinion: ["Commandable Minion", "可指令召唤物", "可指令召喚物"],
  Companion: ["Companion", "伙伴", "夥伴"],
  Herald: ["Herald", "捷", "捷"],
  Meta: ["Meta", "元技能", "元技能"],
  Instant: ["Instant", "瞬发", "瞬發"],
  CrossbowAmmoSkill: ["Crossbow", "弩", "弩"],
  CrossbowSkill: ["Crossbow", "弩", "弩"],
  Spear: ["Spear", "长矛", "長矛"],
  RangedAttack: ["Ranged Attack", "远程攻击", "遠程攻擊"],
  Nova: ["Nova", "新星", "新星"],
  Plant: ["Plant", "植物", "植物"],
  Wind: ["Wind", "风", "風"],
  Travel: ["Travel", "位移", "位移"],
  Chains: ["Chaining", "连锁", "連鎖"],
  CannotChain: ["Cannot Chain", "无法连锁", "無法連鎖"],
  Rain: ["Rain", "箭雨/降雨", "箭雨/降雨"],
  CreatesFissure: ["Fissure", "裂隙", "裂隙"],
  GeneratesRemnants: ["Remnant", "残片", "殘片"],
  GeneratesCharges: ["Charge", "球/充能", "球/充能"],
  ComboStacking: ["Combo", "连击", "連擊"],
  Orb: ["Orb", "法球", "法球"],
  Hazard: ["Hazard", "陷阱地形", "陷阱地形"],
  EmpowersOtherSkill: ["Empowers Skill", "强化技能", "強化技能"],
  TriggeredByTrap: ["Trap", "陷阱", "陷阱"],
};

const PICKER_FILTER_TAGS = [
  "Attack",
  "Spell",
  "Melee",
  "Projectile",
  "Area",
  "Physical",
  "Fire",
  "Cold",
  "Lightning",
  "Chaos",
  "Minion",
  "Duration",
  "Aura",
  "Curse",
] as const;

export function skillTagLabel(tag: string, locale: Locale): string {
  return SKILL_TAG_LABELS[tag]?.[LOCALES.indexOf(locale)] ?? tag;
}

export function skillTags(types: string[], locale: Locale, preview = false) {
  const index = LOCALES.indexOf(locale);
  const tags = preview
    ? types.slice(0, 3)
    : types.filter((type) => Object.hasOwn(SKILL_TAG_LABELS, type)).slice(0, 8);
  return tags.map((tag) => SKILL_TAG_LABELS[tag]?.[index] ?? tag).join(" · ");
}

const INTERNAL_SKILL_TYPE_RE =
  /^(?:SupportedBy|CannotBeSupportedBy|(?:Has|CannotHave)(?:UsageCondition|Cooldown|Seals|Reservation)$|UsedByProxy$|SkillGrantedBySupport$|SingleLevelSkill$|NoAttackOrCastTime$)/;

type RpnNode =
  | { kind: "expr"; text: string; op: "atom" | "not" | "and" | "or" }
  | { kind: "ignore" }
  | { kind: "unknown" };

/**
 * Formats PoE2 support RPN boolean expressions (`AND` / `OR` / `NOT`) into player-readable
 * localized tag rules. Strips internal engine bookkeeping tokens (`SupportedBy*`) as boolean
 * identities while refusing to relax unknown gameplay atoms in `AND`/`OR` clauses.
 */
export function formatSkillTypeRpn(tokens: readonly string[], locale: Locale): string {
  if (!tokens.length) return "";
  const isZh = locale !== "en";
  const andJoin = isZh ? " 且 " : " & ";
  const orJoin = isZh ? " 或 " : " / ";
  const notPrefix = isZh ? "非" : "Not ";

  const wrap = (node: Extract<RpnNode, { kind: "expr" }>, parent: "not" | "and" | "or") => {
    if (parent === "not" && (node.op === "and" || node.op === "or")) return `(${node.text})`;
    if (parent === "and" && node.op === "or") return `(${node.text})`;
    return node.text;
  };

  const stack: RpnNode[] = [];
  for (const tok of tokens) {
    if (tok === "NOT") {
      const a = stack.pop();
      if (!a || a.kind === "ignore") stack.push({ kind: "ignore" });
      else if (a.kind === "unknown") stack.push({ kind: "unknown" });
      else stack.push({ kind: "expr", text: `${notPrefix}${wrap(a, "not")}`, op: "not" });
    } else if (tok === "AND" || tok === "OR") {
      const b = stack.pop() ?? { kind: "ignore" as const };
      const a = stack.pop() ?? { kind: "ignore" as const };
      if (a.kind === "ignore") stack.push(b);
      else if (b.kind === "ignore") stack.push(a);
      else if (a.kind === "unknown" || b.kind === "unknown") stack.push({ kind: "unknown" });
      else {
        const op = tok === "AND" ? "and" : "or";
        const sep = op === "and" ? andJoin : orJoin;
        stack.push({ kind: "expr", text: `${wrap(a, op)}${sep}${wrap(b, op)}`, op });
      }
    } else if (INTERNAL_SKILL_TYPE_RE.test(tok)) {
      stack.push({ kind: "ignore" });
    } else {
      const label = SKILL_TAG_LABELS[tok]?.[LOCALES.indexOf(locale)];
      stack.push(label ? { kind: "expr", text: label, op: "atom" } : { kind: "unknown" });
    }
  }

  // Remaining items on the stack are implicitly OR'd in PoE2 support definitions.
  const parts: string[] = [];
  for (const node of stack) {
    if (node.kind === "ignore") continue;
    if (node.kind === "unknown") return "";
    parts.push(node.text);
  }
  return [...new Set(parts)].join(orJoin);
}

const SUPPORT_TAG_ALIASES: Record<string, readonly string[]> = {
  CrossbowAmmoSkill: ["Crossbow"],
  CrossbowSkill: ["Crossbow"],
  CreatesMinion: ["Minion"],
  CommandableMinion: ["Minion"],
  AppliesCurse: ["Curse"],
  RangedAttack: ["Attack", "Projectile"],
  SummonsTotem: ["Totem"],
  UsedByTotem: ["Totem"],
  TriggeredByTrap: ["Trap"],
  DegenOnlySpellDamage: ["Spell"],
  Strike: ["Melee", "Attack"],
};

/**
 * Extracts positively referenced filter tags from a support gem's RPN `allowed` expression
 * while excluding negated atoms and top-level `excluded` tags.
 */
export function extractPositiveSupportTags(
  allowed?: readonly string[],
  excluded?: readonly string[],
): Set<string> {
  const out = new Set<string>();
  if (!allowed?.length) return out;

  type AtomSet = { pos: string[]; neg: string[] };
  const stack: AtomSet[] = [];
  for (const tok of allowed) {
    if (tok === "NOT") {
      const a = stack.pop();
      if (a) stack.push({ pos: a.neg, neg: a.pos });
    } else if (tok === "AND" || tok === "OR") {
      const b = stack.pop() ?? { pos: [], neg: [] };
      const a = stack.pop() ?? { pos: [], neg: [] };
      stack.push({ pos: [...a.pos, ...b.pos], neg: [...a.neg, ...b.neg] });
    } else {
      stack.push({ pos: [tok], neg: [] });
    }
  }

  const excludedTop = new Set<string>();
  if (excluded?.length && !excluded.includes("NOT") && !excluded.includes("AND")) {
    for (const tok of excluded) {
      if (tok !== "OR") excludedTop.add(tok);
    }
  }

  for (const node of stack) {
    for (const tok of node.pos) {
      if (excludedTop.has(tok)) continue;
      if ((PICKER_FILTER_TAGS as readonly string[]).includes(tok)) out.add(tok);
      for (const alias of SUPPORT_TAG_ALIASES[tok] ?? []) out.add(alias);
    }
  }
  return out;
}

export function useSkillIcon() {
  const manifest = useArtManifest();
  return (id: string | undefined, baseId?: string, size = 24) => (
    <ArtSprite
      manifest={manifest}
      frame={resolveSkillSprite(manifest, id, baseId)}
      size={size}
      className="shrink-0 rounded-app-sm"
    />
  );
}

const PICKERS = {
  first: ["skills.searchActive", 24],
  group: ["skills.addGroupPlaceholder", 24],
  socket: ["skills.searchSocketedSkill", 20],
  support: ["skills.searchSupport", 48],
  buff: ["skills.searchBuff", 18],
  minion: ["skills.searchMinion", 20],
} as const;

type Option = Pick<UiSkillEntry, "id" | "name" | "base_id" | "types" | "allowed" | "excluded">;

function filterTagsForOption(item: Option, kind: keyof typeof PICKERS): Set<string> {
  if (item.types?.length) return new Set(item.types);
  if (kind === "support") return extractPositiveSupportTags(item.allowed, item.excluded);
  return new Set();
}

export function SkillPicker({
  kind,
  items,
  selected,
  onPick,
}: {
  kind: keyof typeof PICKERS;
  items?: readonly Option[];
  selected?: ReadonlySet<string>;
  onPick: (id: string) => void;
}) {
  const { t, locale } = useI18n();
  const { localizeSkill, localizeMinion } = useBuild();
  const icon = useSkillIcon();
  const [query, setQuery] = useState("");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [prompt, limit] = PICKERS[kind];
  const placeholder = t(prompt);
  const first = kind === "first";
  const grid = kind === "socket" || kind === "support";
  const supportsTagFilter = kind === "first" || kind === "group" || kind === "socket" || kind === "support";
  const itemTagMap = useMemo(() => {
    const map = new Map<string, Set<string>>();
    if (!supportsTagFilter || !items?.length) return map;
    for (const item of items) map.set(item.id, filterTagsForOption(item, kind));
    return map;
  }, [supportsTagFilter, items, kind]);
  const availableTags = useMemo(() => {
    if (!supportsTagFilter || !items?.length) return [];
    const present = new Set<string>();
    for (const tags of itemTagMap.values()) {
      for (const tag of tags) present.add(tag);
    }
    return PICKER_FILTER_TAGS.filter((tag) => present.has(tag));
  }, [supportsTagFilter, items, itemTagMap]);
  const activeTags = useMemo(
    () => selectedTags.filter((tag) => availableTags.includes(tag as (typeof PICKER_FILTER_TAGS)[number])),
    [selectedTags, availableTags],
  );
  const toggleTag = (tag: string) =>
    setSelectedTags((prev) => (prev.includes(tag) ? prev.filter((x) => x !== tag) : [...prev, tag]));

  const localize = kind === "minion" ? localizeMinion : localizeSkill;
  const results = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q && !first && activeTags.length === 0) return [];
    const matches = [];
    for (const item of items ?? []) {
      if (!q && activeTags.length === 0 && !item.base_id) continue;
      if (activeTags.length > 0) {
        const tags = itemTagMap.get(item.id);
        if (!tags || !activeTags.every((tag) => tags.has(tag))) continue;
      }
      const label = localize(item.id, item.name);
      if (
        q &&
        !label.toLowerCase().includes(q) &&
        !item.name.toLowerCase().includes(q) &&
        (kind === "buff" || !item.id.toLowerCase().includes(q))
      )
        continue;
      matches.push({ item, label });
      if (matches.length === limit) break;
    }
    return matches;
  }, [query, first, activeTags, items, localize, kind, limit]);

  return (
    <Command
      query={query}
      onQueryChange={setQuery}
      filter={false}
      onAction={(id) => {
        onPick(id);
        if (kind !== "buff") setQuery("");
      }}
    >
      <div className="relative">
        <SearchIcon
          aria-hidden="true"
          className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted"
        />
        <CommandInput
          aria-label={placeholder}
          placeholder={placeholder}
          className="w-full min-w-0 h-[var(--control-h)] pl-8 pr-2 rounded-app-sm border border-border-input bg-surface-raised text-fg text-base sm:text-xs placeholder:text-muted focus:border-primary"
        />
      </div>
      {availableTags.length > 0 && (
        <div
          role="group"
          aria-label={t("skills.tagFilterLabel")}
          className="mt-1.5 flex flex-wrap items-center gap-1"
        >
          {availableTags.map((tag) => {
            const on = activeTags.includes(tag);
            return (
              <button
                key={tag}
                type="button"
                aria-pressed={on}
                onClick={() => toggleTag(tag)}
                className={cn(
                  "px-2 py-0.5 rounded-full border text-[0.6875rem] cursor-pointer transition-colors",
                  on
                    ? "border-primary/60 bg-accent text-accent-fg font-semibold"
                    : "border-border bg-bg/60 text-muted hover:text-fg hover:border-border-strong",
                )}
              >
                {skillTagLabel(tag, locale)}
              </button>
            );
          })}
          {activeTags.length > 0 && (
            <button
              type="button"
              onClick={() => setSelectedTags([])}
              className="px-1.5 py-0.5 text-[0.6875rem] text-muted hover:text-fg underline cursor-pointer"
            >
              {t("skills.tagFilterClear")}
            </button>
          )}
        </div>
      )}
      <CommandList
        className={cn(
          "mt-2 overflow-y-auto overscroll-contain empty:hidden",
          first
            ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2 max-h-[26rem]"
            : grid
              ? "grid grid-cols-1 sm:grid-cols-2 gap-1.5 max-h-52"
              : "max-h-56 divide-y divide-border rounded-app-sm border border-border bg-bg",
        )}
      >
        {results.map(({ item: { id, base_id, types }, label }) => {
          const picked = selected?.has(id);
          return (
            <CommandItem
              key={id}
              value={id}
              label={label}
              aria-label={
                picked && kind === "buff"
                  ? `${t("skills.remove")} · ${label}`
                  : undefined
              }
              disabled={picked && kind !== "buff"}
              className={cn(
                "flex min-w-0 items-center gap-2 px-2.5 py-2 text-xs cursor-pointer hover:bg-surface-raised data-highlighted:bg-accent data-highlighted:text-accent-fg data-disabled:cursor-default data-disabled:opacity-50",
                (first || grid) &&
                  "rounded-app-sm border border-border bg-bg/60 data-highlighted:border-primary",
              )}
            >
              {kind !== "minion" &&
                kind !== "buff" &&
                icon(id, base_id, first ? 26 : 20)}
              <span className="min-w-0 flex-1">
                <span className="block truncate font-medium">{label}</span>
                {first && types && (
                  <span className="block truncate text-[0.6875rem] text-muted">
                    {skillTags(types, locale, true)}
                  </span>
                )}
              </span>
              {!first &&
                (picked ? (
                  <CheckIcon className="size-3.5 shrink-0 text-positive" />
                ) : (
                  <PlusIcon className="size-3.5 shrink-0 text-primary" />
                ))}
            </CommandItem>
          );
        })}
      </CommandList>
    </Command>
  );
}

export function StatSetSelect({
  sets,
  value,
  onChange,
}: {
  sets: UiSkillEntry["stat_sets"];
  value: number;
  onChange: (index: number) => void;
}) {
  const { t } = useI18n();
  if (!sets || sets.length < 2) return null;
  const caption = t("skills.statSet");
  return (
    <label className="col-span-2 sm:col-span-1 flex min-w-0 flex-col gap-1 text-xs text-muted">
      {caption}
      <NativeSelect
        aria-label={caption}
        value={value}
        onValueChange={(id) => {
          const next = sets.find((s) => String(s.index) === id);
          if (next) onChange(next.index);
        }}
      >
        {!sets.some((s) => s.index === value) && (
          <option value={value} disabled>{t("skills.unlistedStatSet", { index: value })}</option>
        )}
        {sets.map(({ index, set_id, label }) => (
          <option key={index} value={index} title={set_id}>
            {label ? cleanPoeMarkup(label) : index === 0 ? t("skills.defaultStatSet") : set_id}
            {label && sets.some((s) => s.index !== index && s.label === label) && ` #${index}`}
          </option>
        ))}
      </NativeSelect>
    </label>
  );
}

const FIELDS = {
  level: ["skills.level", [1, 40]],
  quality: ["skills.quality", [0, 30]],
} as const;

export function GemInput({
  field,
  value,
  owner,
  onChange,
  fallback,
}: {
  field: keyof typeof FIELDS;
  value: number;
  owner?: string;
  onChange: (value: number) => void;
  fallback?: number;
}) {
  const { t } = useI18n();
  const [key, range] = FIELDS[field];
  const label = t(key);
  return (
    <label
      className={
        owner
          ? "w-14 shrink-0"
          : "flex min-w-0 flex-col justify-end gap-1 text-xs text-muted"
      }
    >
      {!owner && <span>{label}</span>}
      <Input
        {...boundedNumberProps(range, value, onChange, fallback)}
        aria-label={owner ? `${owner} · ${label}` : label}
        title={label}
        className="tabular-nums"
      />
    </label>
  );
}

export function RemoveButton({
  name,
  onRemove,
}: {
  name: string;
  onRemove: () => void;
}) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      onClick={onRemove}
      aria-label={`${t("skills.remove")} · ${name}`}
      className="shrink-0 p-1.5 rounded-app-sm text-muted hover:text-negative cursor-pointer"
    >
      <Trash2Icon className="size-3.5" />
    </button>
  );
}

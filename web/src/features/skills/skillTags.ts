import { LOCALES, type Locale } from "../../i18n/types";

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
  MinionsAreUndamagable: ["Invulnerable minions", "召唤物无法受伤", "召喚物無法受傷"],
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

export const PICKER_FILTER_TAGS = [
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

export function skillTags(types: string[], locale: Locale, preview = false): string {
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

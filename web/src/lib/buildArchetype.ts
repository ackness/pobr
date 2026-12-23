/** Build archetype detection and bilingual semantic keyword chips for jewel trade search. */

import type { CalculateBuildResponse, GemCatalogEntry, SlotItemInput, SocketGroupInput } from '../api/types';
import { squireSlotsFor } from './equipmentSlots';
import { mainMinion } from './mainMinion';
import { normalizeSearchText } from './searchMatch';
import { activeSkillEffects } from './skillSelection';

export interface KeywordChip {
  id: string;
  label: { 'en-US': string; 'zh-CN': string; 'zh-TW': string };
  /** Matching any normalized term in this chip selects the entry. */
  terms: readonly string[];
  /** True when the current build's skills/stats indicate this group is directly relevant. */
  recommended: boolean;
}

interface ChipDef {
  id: string;
  label: { 'en-US': string; 'zh-CN': string; 'zh-TW': string };
  terms: readonly string[];
}

const CHIP_DEFS: readonly ChipDef[] = [
  {
    id: 'minion',
    label: { 'en-US': 'Minion', 'zh-CN': '召唤物', 'zh-TW': '召喚物' },
    terms: ['minion', '召唤', '召喚', 'leadership', 'horde'],
  },
  {
    id: 'companion',
    label: { 'en-US': 'Companion', 'zh-CN': '伙伴', 'zh-TW': '夥伴' },
    terms: ['companion', '伙伴', '夥伴', '同伴', 'bond affinity'],
  },
  {
    id: 'allies',
    label: { 'en-US': 'Allies / Presence', 'zh-CN': '友军 / 存在范围', 'zh-TW': '友軍 / 存在範圍' },
    terms: ['allies', 'ally', 'presence', '友军', '友軍', '存在范围', '在场'],
  },
  {
    id: 'aura',
    label: { 'en-US': 'Aura', 'zh-CN': '光环', 'zh-TW': '光環' },
    terms: ['aura', '光环', '光環', 'influence affinity', 'vigour affinity', 'morale affinity'],
  },
  {
    id: 'spirit',
    label: { 'en-US': 'Spirit / Reservation', 'zh-CN': '精魂 / 保留', 'zh-TW': '精魂 / 保留' },
    terms: ['spirit', 'reservation', '精魂', '保留'],
  },
  {
    id: 'command',
    label: { 'en-US': 'Command / Puppet Master', 'zh-CN': '指挥 / 傀儡师', 'zh-TW': '指揮 / 傀儡師' },
    terms: ['command', 'puppet master', '指挥', '指揮', '傀儡师', 'adjuration'],
  },
  {
    id: 'minion_defense',
    label: { 'en-US': 'Minion Survival', 'zh-CN': '召唤生存 / 复活', 'zh-TW': '召喚生存 / 復活' },
    terms: ['minions revive', 'revives', 'gigantic', 'minions have +', 'minions have #%', 'minions regenerate', '复活', '復活', '巨大'],
  },
  {
    id: 'crit',
    label: { 'en-US': 'Critical', 'zh-CN': '暴击', 'zh-TW': '暴擊' },
    terms: ['critical', 'crit', '暴击', '暴擊'],
  },
  {
    id: 'spell',
    label: { 'en-US': 'Spell / Cast', 'zh-CN': '法术 / 施法', 'zh-TW': '法術 / 施法' },
    terms: ['spell', 'cast speed', '法术', '法術', '施法', 'arcana'],
  },
  {
    id: 'attack',
    label: { 'en-US': 'Attack / Melee', 'zh-CN': '攻击 / 近战', 'zh-TW': '攻擊 / 近戰' },
    terms: ['attack', 'melee', 'weapon', '攻击', '攻擊', '近战', '近戰', 'assault'],
  },
  {
    id: 'projectile',
    label: { 'en-US': 'Projectile / Area', 'zh-CN': '投射物 / 范围', 'zh-TW': '投射物 / 範圍' },
    terms: ['projectile', 'pierce', 'area of effect', '投射物', '穿透', '效果区域', '范围'],
  },
  {
    id: 'elemental',
    label: { 'en-US': 'Fire / Cold / Lightning', 'zh-CN': '元素伤害', 'zh-TW': '元素傷害' },
    terms: ['elemental', 'fire damage', 'cold damage', 'lightning damage', 'exposure', '元素', '火焰', '冰霜', '闪电', '曝露'],
  },
  {
    id: 'chaos_dot',
    label: { 'en-US': 'Chaos / DoT / Ailment', 'zh-CN': '混沌 / 持续 / 异常', 'zh-TW': '混沌 / 持續 / 異常' },
    terms: ['chaos', 'ailment', 'bleed', 'poison', 'ignite', 'wither', '混沌', '异常', '流血', '中毒', '点燃', '凋零'],
  },
  {
    id: 'defence',
    label: { 'en-US': 'Life / ES / Armour / Evasion', 'zh-CN': '生命 / 护盾 / 护甲 / 闪避', 'zh-TW': '生命 / 護盾 / 護甲 / 閃避' },
    terms: ['maximum life', 'energy shield', 'armour', 'evasion', 'block', '最大生命', '能量护盾', '护甲', '闪避', '格挡'],
  },
  {
    id: 'resistance',
    label: { 'en-US': 'Resistance / Max Res', 'zh-CN': '抗性 / 抗性上限', 'zh-TW': '抗性 / 抗性上限' },
    terms: ['resistance', '抗性'],
  },
  {
    id: 'speed',
    label: { 'en-US': 'Speed / Cooldown / Duration', 'zh-CN': '速度 / 冷却 / 持续', 'zh-TW': '速度 / 冷卻 / 持續' },
    terms: ['movement speed', 'skill speed', 'cooldown', 'duration', '移动速度', '技能速度', '冷却', '持续时间'],
  },
  {
    id: 'recovery',
    label: { 'en-US': 'Mana / Recoup / Leech', 'zh-CN': '魔力 / 偷取 / 回复', 'zh-TW': '魔力 / 偷取 / 回復' },
    terms: ['mana', 'recoup', 'leech', 'regenerate', 'recovery', '魔力', '偷取', '回复', '恢复', '再生'],
  },
  {
    id: 'curse',
    label: { 'en-US': 'Curse / Totem / Warcry', 'zh-CN': '诅咒 / 图腾 / 战吼', 'zh-TW': '詛咒 / 圖騰 / 戰吼' },
    terms: ['curse', 'totem', 'warcry', '诅咒', '圖騰', '图腾', '战吼'],
  },
];

/** User-typed domain aliases that do not appear verbatim in game mod wording. */
const SYNONYM_EXPANSIONS: Readonly<Record<string, readonly string[]>> = {
  侍从: ['companion', 'minion', 'ally', 'allies', '伙伴', '召唤', '友军'],
  squire: ['companion', 'minion', 'ally', 'allies', '伙伴', '召唤', '友军'],
  召唤: ['minion', '召唤'],
  伙伴: ['companion', '伙伴', '同伴'],
  同伴: ['companion', '伙伴', '同伴'],
  友军: ['ally', 'allies', 'presence', '友军', '在场'],
  光环: ['aura', '光环'],
  精魂: ['spirit', 'reservation', '精魂', '保留'],
  保留: ['reservation', 'spirit', '保留', '精魂'],
  指挥: ['command', 'puppet master', '指挥', '傀儡师'],
  傀儡师: ['puppet master', 'command', '傀儡师', '指挥'],
  护盾: ['energy shield', '护盾'],
  暴击: ['critical', '暴击'],
  冷却: ['cooldown', '冷却'],
  移速: ['movement speed', '移动速度'],
};

export interface ArchetypeInput {
  calc: CalculateBuildResponse | null | undefined;
  socketGroups: readonly SocketGroupInput[];
  allocatedNodes: readonly number[];
  squireItems?: readonly SlotItemInput[];
  beastCompanion?: string | null;
  skillCatalog: ReadonlyMap<string, GemCatalogEntry>;
  mainSocketGroup?: number;
}

/** Detect build archetypes directly from structured skill tags, minion outputs, and stats. */
export function buildKeywordChips(input: ArchetypeInput): KeywordChip[] {
  const recommended = new Set<string>();
  const { calc, socketGroups, allocatedNodes, squireItems, beastCompanion, skillCatalog, mainSocketGroup } = input;

  const hasSquire = squireSlotsFor(allocatedNodes, socketGroups, squireItems).length > 0;
  const hasMinionOutput = Boolean(mainMinion(calc)) || Boolean(calc?.minions?.length);
  const enabledTags = new Set<string>();
  const mainTags = new Set<string>();

  socketGroups.forEach((group, index) => {
    if (group.enabled === false) return;
    const isMain = mainSocketGroup === index;
    for (const gem of group.gems) {
      if (gem.enabled === false) continue;
      const entry = skillCatalog.get(gem.skill_id);
      for (const tag of entry?.tags ?? []) {
        enabledTags.add(tag);
        if (isMain) mainTags.add(tag);
      }
    }
    if (isMain && skillCatalog.size) {
      const effect = activeSkillEffects(group, skillCatalog)[(group.main_active_skill ?? 1) - 1];
      if (effect) {
        for (const tag of skillCatalog.get(effect.skillId)?.tags ?? []) mainTags.add(tag);
      }
    }
  });

  const hasCompanion = hasSquire || Boolean(beastCompanion)
    || enabledTags.has('Companion') || enabledTags.has('CreatesCompanion');
  const hasMinion = hasMinionOutput || hasCompanion
    || enabledTags.has('Minion') || enabledTags.has('CreatesMinion');

  if (hasMinion) {
    recommended.add('minion');
    recommended.add('allies');
    recommended.add('minion_defense');
    recommended.add('spirit');
  }
  if (hasCompanion) {
    recommended.add('companion');
  }
  if (enabledTags.has('CommandsMinions')) {
    recommended.add('command');
  }
  if (enabledTags.has('Aura') || enabledTags.has('AffectsPresence') || enabledTags.has('HasReservation')) {
    recommended.add('aura');
    recommended.add('spirit');
  }

  const statValue = (id: string) => {
    const row = calc?.stats.find(entry => entry.id === id);
    return typeof row?.value === 'number' ? row.value : 0;
  };
  if (statValue('Spirit') > 0 || statValue('SpiritReserved') > 0) recommended.add('spirit');
  if (statValue('CritChance') >= 15) recommended.add('crit');

  const focusTags = mainTags.size ? mainTags : enabledTags;
  if (focusTags.has('Spell')) recommended.add('spell');
  if (focusTags.has('Attack') || focusTags.has('Melee')) recommended.add('attack');
  if (focusTags.has('Projectile') || focusTags.has('Area')) recommended.add('projectile');
  if (focusTags.has('Fire') || focusTags.has('Cold') || focusTags.has('Lightning')) recommended.add('elemental');
  if (focusTags.has('Chaos') || focusTags.has('DamageOverTime')) recommended.add('chaos_dot');
  if (enabledTags.has('AppliesCurse') || enabledTags.has('SummonsTotem') || enabledTags.has('Warcry')) recommended.add('curse');

  const hit = calc?.main_skill?.hit_damage;
  if (hit?.length) {
    if (hit.some(part => ['Fire', 'Cold', 'Lightning'].includes(part.damage_type) && part.avg > 0)) recommended.add('elemental');
    if (hit.some(part => part.damage_type === 'Chaos' && part.avg > 0)) recommended.add('chaos_dot');
  }

  recommended.add('defence');
  recommended.add('resistance');

  const chips = CHIP_DEFS.map(def => ({ ...def, recommended: recommended.has(def.id) }));
  return [
    ...chips.filter(chip => chip.recommended),
    ...chips.filter(chip => !chip.recommended),
  ];
}

export interface CompiledKeywordFilter {
  /** Normalized clauses; each clause is an array of synonym-expanded alternatives. */
  clauses: readonly (readonly string[])[];
  /** Human-readable alias expansions applied to the user's query (for UI hint). */
  expandedFrom: readonly { term: string; aliases: readonly string[] }[];
  mode: 'or' | 'and';
  activeChipTerms: readonly string[];
}

export function compileKeywordFilter(
  query: string,
  activeChips: readonly KeywordChip[],
  mode: 'or' | 'and' = 'or',
): CompiledKeywordFilter {
  const rawTokens = normalizeSearchText(query)
    .split(/[\s,，、/|]+/)
    .map(token => token.trim())
    .filter(Boolean);

  const expandedFrom: { term: string; aliases: readonly string[] }[] = [];
  const clauses = rawTokens.map(token => {
    const aliases = Object.hasOwn(SYNONYM_EXPANSIONS, token) ? SYNONYM_EXPANSIONS[token] : undefined;
    if (aliases) {
      expandedFrom.push({ term: token, aliases });
      return [...new Set([token, ...aliases.map(normalizeSearchText)])];
    }
    return [token];
  });

  const activeChipTerms = [...new Set(activeChips.flatMap(chip => chip.terms.map(normalizeSearchText)))];
  return { clauses, expandedFrom, mode, activeChipTerms };
}

/**
 * Matches a normalized haystack against user query + selected keyword chips.
 * - Selected chips always union (OR) so clicking `[Minion]` + `[Companion]` returns both.
 * - Free-text query uses `mode` (`'or'` by default so `"召唤 伙伴"` matches either; `'and'` narrows).
 * - When both chips and free-text query are active, an entry matches if it hits either the chips OR the query
 *   in `'or'` mode, or BOTH in `'and'` mode.
 */
export function matchesKeywordFilter(normalizedHaystack: string, filter: CompiledKeywordFilter): boolean {
  const hasQuery = filter.clauses.length > 0;
  const hasChips = filter.activeChipTerms.length > 0;
  if (!hasQuery && !hasChips) return true;

  const chipHit = hasChips && filter.activeChipTerms.some(term => normalizedHaystack.includes(term));
  const queryHit = hasQuery && (filter.mode === 'and'
    ? filter.clauses.every(alts => alts.some(term => normalizedHaystack.includes(term)))
    : filter.clauses.some(alts => alts.some(term => normalizedHaystack.includes(term))));

  if (hasChips && hasQuery) {
    return filter.mode === 'and' ? chipHit && queryHit : chipHit || queryHit;
  }
  return hasChips ? chipHit : queryHit;
}

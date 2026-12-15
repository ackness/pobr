// Pure ESM item-line cleanup, structural line localization, and continuation merging,
// shared between the React UI (`hooks/useLocalizedLines.ts`, `lib/continuedLines.ts`)
// and Node-only audits (`web/scripts/display-audit.mjs`).

/** PoB structural label keys -> localization (the mod-template translation layer does not handle these lines). */
const STRUCT_LINE_KEYS = {
  'Rarity': { 'zh-TW': '稀有度', 'zh-CN': '稀有度' },
  'Item Level': { 'zh-TW': '物品等級', 'zh-CN': '物品等级' },
  'LevelReq': { 'zh-TW': '需求等級', 'zh-CN': '需求等级' },
  'Requires Level': { 'zh-TW': '需求等級', 'zh-CN': '需求等级' },
  'Str': { 'zh-TW': '需求力量', 'zh-CN': '需求力量' },
  'Dex': { 'zh-TW': '需求敏捷', 'zh-CN': '需求敏捷' },
  'Int': { 'zh-TW': '需求智慧', 'zh-CN': '需求智慧' },
  'Implicits': { 'zh-TW': '固有詞綴', 'zh-CN': '固有词缀' },
  'Unique ID': { 'zh-TW': '唯一 ID', 'zh-CN': '唯一 ID' },
  'Quality': { 'zh-TW': '品質', 'zh-CN': '品质' },
  'Armour': { 'zh-TW': '護甲', 'zh-CN': '护甲' },
  'Evasion': { 'zh-TW': '閃避', 'zh-CN': '闪避' },
  'Evasion Rating': { 'zh-TW': '閃避值', 'zh-CN': '闪避值' },
  'Energy Shield': { 'zh-TW': '能量護盾', 'zh-CN': '能量护盾' },
  'Physical Damage': { 'zh-TW': '物理傷害', 'zh-CN': '物理伤害' },
  'Elemental Damage': { 'zh-TW': '元素傷害', 'zh-CN': '元素伤害' },
  'Chaos Damage': { 'zh-TW': '混沌傷害', 'zh-CN': '混沌伤害' },
  'Critical Hit Chance': { 'zh-TW': '暴擊機率', 'zh-CN': '暴击几率' },
  'Critical Strike Chance': { 'zh-TW': '暴擊機率', 'zh-CN': '暴击几率' },
  'Attacks per Second': { 'zh-TW': '每秒攻擊次數', 'zh-CN': '每秒攻击次数' },
  'Weapon Range': { 'zh-TW': '武器範圍', 'zh-CN': '武器范围' },
  'Block chance': { 'zh-TW': '格擋機率', 'zh-CN': '格挡几率' },
  'Block Chance': { 'zh-TW': '格擋機率', 'zh-CN': '格挡几率' },
  'Ward': { 'zh-TW': '結界', 'zh-CN': '结界' },
  'Spirit': { 'zh-TW': '精魂', 'zh-CN': '精魂' },
  'Charm Slots': { 'zh-TW': '護符插槽', 'zh-CN': '咒符插槽' },
  'Radius': { 'zh-TW': '範圍', 'zh-CN': '范围' },
  'Limited to': { 'zh-TW': '限裝', 'zh-CN': '限装' },
  'Sockets': { 'zh-TW': '插槽', 'zh-CN': '插槽' },
};

const STRUCT_VALUES = {
  NORMAL: { 'zh-TW': '普通', 'zh-CN': '普通' },
  MAGIC: { 'zh-TW': '魔法', 'zh-CN': '魔法' },
  RARE: { 'zh-TW': '稀有', 'zh-CN': '稀有' },
  UNIQUE: { 'zh-TW': '傳奇', 'zh-CN': '传奇' },
  RELIC: { 'zh-TW': '遺物', 'zh-CN': '遗物' },
  Small: { 'zh-TW': '小型', 'zh-CN': '小型' },
  Medium: { 'zh-TW': '中型', 'zh-CN': '中型' },
  Large: { 'zh-TW': '大型', 'zh-CN': '大型' },
  Corrupted: { 'zh-TW': '已汙染', 'zh-CN': '已腐化' },
  'Twice Corrupted': { 'zh-TW': '二次汙染', 'zh-CN': '二次腐化' },
  Mirrored: { 'zh-TW': '已複製', 'zh-CN': '已镜像' },
  Unidentified: { 'zh-TW': '未鑑定', 'zh-CN': '未鉴定' },
  Split: { 'zh-TW': '已分割', 'zh-CN': '已分割' },
  Sanctified: { 'zh-TW': '已聖化', 'zh-CN': '已圣化' },
};

/** Rune / Soul Core socketed name prefix (value is an item name and translated separately). */
const RUNE_PREFIXES = {
  'Rune': { 'zh-TW': '符文', 'zh-CN': '符文' },
  'Soul Core': { 'zh-TW': '靈魂核心', 'zh-CN': '灵核' },
};

const BONDED = /^Bonded:\s*/;
const BONDED_PREFIX_PROBE = 'Bonded: {0}';
const CATALYST_QUALITY = /^(Quality \([^)]+ Modifiers\)):\s*(.+)$/;

function runeLineParts(line) {
  const m = line.match(/^(Rune|Soul Core):\s*(.+)$/);
  return m ? { prefix: m[1], name: m[2].trim() } : null;
}

/** Whether `translated` is the `""` of a non-blank `source` line covered by the line before it. */
export function isContinuation(source, translated) {
  return translated === '' && source.trim() !== '';
}

/** One line's text where its row cannot be dropped: a covered line keeps its source text. */
export function lineText(source, translated) {
  return translated === undefined || isContinuation(source, translated) ? source : translated;
}

/** PoB wraps some rune descriptions mid-sentence. Keep positions for classified
 * rows, but send the complete effect to the language pack before translating. */
export function mergeModifierContinuations(lines) {
  return mergeRuneLines(lines, false);
}

// Classified item rows have stable indices. A repeated prefix on a lowercase
// continuation can be removed here without changing the source modifier list.
function mergeRuneLines(lines, stripRepeatedPrefix) {
  const merged = [...lines];
  for (let index = 0; index < merged.length; index++) {
    if (!/^Bonded:\s*/.test(merged[index])) continue;
    let next = index + 1;
    while (next < merged.length && /\b(?:a|an|the|to|of|and|or|with|gain)\s*$/i.test(merged[index])) {
      // Some exports repeat the prefix on every wrapped fragment.
      const continuation = stripRepeatedPrefix ? merged[next].replace(BONDED, '') : merged[next];
      if (!/^[a-z]/.test(continuation) || /^[a-z]+:/.test(continuation)) break;
      merged[index] += ` ${continuation.trim()}`;
      merged[next++] = '';
    }
  }
  return merged;
}

/** Only the canonical item metadata line identifies an otherwise ambiguous base. */
export function itemBaseRequest(name, raw) {
  const ids = new Set([...raw.matchAll(/^[ \t]*Base Type Id:[ \t]*(Metadata\/Items\/[A-Za-z0-9_/]+)[ \t]*\r?$/gm)].map(match => match[1]));
  return ids.size === 1 ? { kind: 'base', name, id: [...ids][0] } : { kind: 'base', name };
}

/** Strip inline `{tags}` and `[A|B]` annotations (PoB internal mod markup) for display. */
export function cleanLine(line) {
  return line
    // The braced text in this game tag is a visible skill name, unlike item metadata.
    .replace(/<underline>\{([^{}\r\n]+)\}/g, '$1')
    .replace(/\{[^}]*\}/g, '')
    .replace(/\[([^\]|]*)\|([^\]]*)\]/g, '$2')
    .replace(/\[([^\]]*)\]/g, '$1')
    .trim();
}

/** Structural line localization for a legacy game locale (`zh-CN` / `zh-TW`); returns null otherwise. */
export function localizeStructLineForLocale(line, locale) {
  if (!locale) return null;
  if (Object.hasOwn(STRUCT_VALUES, line)) return STRUCT_VALUES[line][locale];
  const m = line.match(/^([A-Za-z' ]+):\s*(.*)$/);
  if (!m) return null;
  const key = m[1].trim();
  if (!Object.hasOwn(STRUCT_LINE_KEYS, key)) return null;
  const value = Object.hasOwn(STRUCT_VALUES, m[2]) ? STRUCT_VALUES[m[2]][locale] : m[2];
  return `${STRUCT_LINE_KEYS[key][locale]}: ${value}`;
}

export function linesToTranslateForLocale(lines, locale) {
  lines = mergeRuneLines(lines, true);
  const sent = lines.map((line) => {
    if (!line || localizeStructLineForLocale(line, locale)) return '';
    return runeLineParts(line)?.name ?? line.match(CATALYST_QUALITY)?.[1] ?? line;
  });
  const bonded = lines.filter((l, index) => sent[index] && BONDED.test(l));
  if (!bonded.length) return sent;
  return [...sent, ...bonded.flatMap((l) => ['', l.replace(BONDED, '')]), '', BONDED_PREFIX_PROBE];
}

function composedBonded(line, effect, prefix) {
  const bare = line.replace(BONDED, '');
  return effect && effect !== bare && prefix && prefix !== BONDED_PREFIX_PROBE && prefix.includes('{0}')
    ? prefix.replace('{0}', effect) : line;
}

/** Detailed display lines preserving `origin` alongside `text` for every rendered line. */
export function localizedLinesDetailedForLocale(lines, lang, locale, translated) {
  const merged = mergeRuneLines(lines, true);
  if (merged.some((line, index) => line !== lines[index])) lines = merged;
  if (lang === 'en-US') return lines.map(text => ({ text, origin: null }));
  let extra = lines.length;
  const prefixEntry = translated.at(-1);
  const prefix = prefixEntry?.text;
  return lines.map((l, index) => {
    if (!l) return { text: '', origin: null };
    const struct = localizeStructLineForLocale(l, locale);
    if (struct) return { text: struct, origin: null };
    const outEntry = translated[index];
    const out = outEntry?.text;
    const outOrigin = outEntry?.origin ?? null;
    const quality = l.match(CATALYST_QUALITY);
    if (quality) return { text: `${out || quality[1]}: ${quality[2]}`, origin: out ? outOrigin : null };
    const rune = runeLineParts(l);
    if (rune) {
      const name = lineText(rune.name, out);
      if (!locale && name === rune.name) return { text: l, origin: null };
      const runePrefix = locale ? RUNE_PREFIXES[rune.prefix][locale] : rune.prefix;
      return { text: `${runePrefix}: ${name}`, origin: name === rune.name ? null : outOrigin };
    }
    if (BONDED.test(l)) {
      extra += 2;
      const official = (text) => lang === 'zh-CN' ? text.replace(/^(?:Bonded|羁绊|纽带)\s*[:：]\s*/, '羁绊：') : text;
      if (out !== undefined && out !== l && !BONDED.test(out)) {
        return { text: official(out), origin: outOrigin };
      }
      const effectEntry = translated[extra - 1];
      const composed = composedBonded(l, effectEntry?.text, lang === 'zh-CN' ? '羁绊：{0}' : prefix);
      if (composed !== l) {
        const origin = effectEntry?.origin ?? (lang === 'zh-CN' ? null : prefixEntry?.origin ?? null);
        return { text: official(composed), origin };
      }
      if (out !== undefined && out !== l) return { text: official(out), origin: outOrigin };
      return { text: l, origin: null };
    }
    return out !== undefined ? { text: out, origin: outOrigin } : { text: l, origin: null };
  });
}

export function localizedLinesForLocale(lines, lang, locale, translated) {
  const merged = mergeRuneLines(lines, true);
  const active = merged.some((line, index) => line !== lines[index]) ? merged : lines;
  if (lang === 'en-US') return active;
  return localizedLinesDetailedForLocale(
    active,
    lang,
    locale,
    translated.map(text => (text === undefined ? undefined : { text, origin: null })),
  ).map(entry => entry.text);
}

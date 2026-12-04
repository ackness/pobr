const rarities = {
  NORMAL: ['普通'], MAGIC: ['魔法'], RARE: ['稀有'],
  UNIQUE: ['传奇', '傳奇', '独特', '獨特'], RELIC: ['遗物', '遺物'],
} as const;

type ItemRarity = keyof typeof rarities;
const rarityNames = new Map<string, ItemRarity>(Object.entries(rarities).flatMap(([key, names]) =>
  [key, ...names].map(name => [name, key as ItemRarity])));

export function itemRarity(header: string): ItemRarity | undefined {
  const value = header.trim().match(/^(?:Rarity|稀有度)\s*[:：]\s*(\S+)$/i)?.[1];
  return value ? rarityNames.get(value.toUpperCase()) : undefined;
}

export function itemHasTitle(rarity?: string): boolean {
  return rarity === 'RARE' || rarity === 'UNIQUE' || rarity === 'RELIC';
}

/** Keep the candidate's source for editing and applying. The normalized header is for clipboard validation. */
export function readCopiedItem(input: string) {
  if (input.length > 50000) throw new Error('invalid-item');
  const headers: Record<string, string> = { '品质': 'Quality', '品質': 'Quality', '需求': 'Requirements', '需求等级': 'Level', '需求等級': 'Level',
    '等级': 'Level', '等級': 'Level', '物品等级': 'Item Level', '物品等級': 'Item Level', '护甲': 'Armour', '護甲': 'Armour',
    '闪避值': 'Evasion Rating', '閃避值': 'Evasion Rating', '能量护盾': 'Energy Shield', '能量護盾': 'Energy Shield',
    '力量': 'Str', '敏捷': 'Dex', '智慧': 'Int', '智力': 'Int', '插槽': 'Sockets' };
  // Legacy market sums are metadata even when the candidate is kept in its original language.
  const source = input.replace(/^([ \t]*)Unmodeled market effect \(pseudoMods\):[ \t]*/gm, '$1Note: ');
  const lines = source.trim().replace(/\r/g, '').split('\n').map(line => {
    const value = line.trim();
    const rarity = itemRarity(value);
    if (rarity) return `Rarity: ${rarity}`;
    const match = value.match(/^(Rarity|稀有度|[\u3400-\u9fff]+)\s*[:：]\s*(.*)$/i);
    if (match && headers[match[1]]) return `${headers[match[1]]}: ${match[2]}`.replace(/^(Requirements:)\s*(等级|等級)\s*[:：]?\s*/, '$1 Level: ').replace(/，/g, ',');
    return value === '已腐化' ? 'Corrupted' : value;
  });
  const start = lines.findIndex(line => itemRarity(line));
  if (start < 0 || !lines[start + 1] || lines.filter(line => /^(?:Rarity|稀有度)\s*[:：]/i.test(line)).length !== 1) throw new Error('invalid-item');
  return { source, normalized: lines.slice(start).join('\n') };
}

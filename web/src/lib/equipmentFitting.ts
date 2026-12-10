import { charmSlotCap, utilitySlotsFor } from './equipmentSlots';
import { readCopiedItem } from './itemClipboard';
import { getBackend } from '../api/backend';
import type { CalculateBuildRequest, DisplayStatValue } from '../api/types';
import { compareReplacementPositions } from './itemReplacement';
import { evaluateVariants } from './optimize';
import type { TradeBase } from './tradeOptimizer';

type Stat = Pick<DisplayStatValue, 'id' | 'value'>;
export interface FitPosition {
  slot: string;
  after: Stat[];
  unsupported: string[];
  limitWarning?: boolean;
  unchecked?: boolean;
  charmLimit?: number;
  outsidePack?: boolean;
}
export interface EquipmentFit {
  text: string;
  before: Stat[];
  positions: FitPosition[];
  rejected?: { slot: string; reason: string }[];
}
const statsOf = (record: Record<string, number>): Stat[] => Object.entries(record).map(([id, value]) => ({ id, value }));
const isLimbSlot = (slot: string) => /^(arm|leg)[12]$/.test(slot);

/** Conservative main/off-hand check for inline try-on without breaking existing Giant's Blood setups. */
export function validateFitWeaponPair(
  request: CalculateBuildRequest,
  slot: string,
  base: TradeBase,
  findBase: (text: string) => TradeBase | undefined,
) {
  if (slot !== 'weapon1' && slot !== 'weapon2') return;
  const currentText = request.items?.find(item => item.slot === slot)?.text;
  const oldBase = currentText ? findBase(currentText) : undefined;
  const otherText = request.items?.find(item => item.slot === (slot === 'weapon1' ? 'weapon2' : 'weapon1'))?.text;
  const other = otherText ? findBase(otherText) : undefined;
  const main = slot === 'weapon1' ? base : other;
  const off = slot === 'weapon2' ? base : other;
  if (off?.category === 'armour.quiver') {
    if (main?.category !== 'weapon.bow') throw new Error('weapon-type');
    return;
  }
  if (off && main?.category === 'weapon.bow') throw new Error('weapon-type');
  // Replacing an already-equipped same-category slot keeps an established setup
  // (e.g. a Giant's Blood build upgrading its two-handed mace or shield).
  if (oldBase) return;
  // Filling an empty hand beside an unknown or two-handed weapon cannot be verified
  // on the client because grip keystones (such as Giant's Blood) are resolved by the engine.
  if (otherText && !other) throw new Error('weapon-pair-unverified');
  if (off && main && (main.tags.includes('twohand') || main.tags.includes('two_hand_weapon'))) {
    throw new Error('weapon-pair-unverified');
  }
}

async function findLimbBase(text: string, signal: AbortSignal) {
  const backend = await getBackend();
  const [lines, catalog] = await Promise.all([backend.classifyItemLines(text), backend.itemCraftingCatalog()]);
  signal.throwIfAborted();
  const baseLine = lines.find(line => line.kind === 'base') ?? lines.find(line => line.kind === 'name');
  const header = baseLine?.text.trim();
  const magic = /^Rarity:\s*MAGIC$/im.test(text);
  const matchBase = (candidate: string, name: string) =>
    candidate === name || (magic && (
      candidate.endsWith(` ${name}`) || candidate.startsWith(`${name} of `) || candidate.includes(` ${name} of `)
      || (/[㐀-鿿]/.test(name) && candidate.includes(name))
    ));
  const sorted = [...catalog.bases].sort((a, b) => b.name.length - a.name.length);
  const base = sorted.find(b => {
    const names = [b.name, ...Object.values(b.display_names ?? {})].filter((n): n is string => Boolean(n));
    return header && names.some(name => matchBase(header, name));
  });
  return { backend, base };
}

async function fitLimbs(
  request: CalculateBuildRequest,
  before: Stat[],
  raw: string,
  limbSlots: readonly string[],
  signal: AbortSignal,
): Promise<EquipmentFit> {
  const { source, normalized: text } = readCopiedItem(raw);
  if (/^(Unidentified|未鉴定|未鑑定)$/mi.test(text)) throw new Error('unidentified-item');
  const { backend, base } = await findLimbBase(text, signal);
  if (!base) throw new Error('unknown-base');
  const family = base.item_class === 'IncursionArm' ? 'arm' : base.item_class === 'IncursionLeg' ? 'leg' : null;
  const targets = limbSlots.filter(slot => family && slot.startsWith(family));
  if (!targets.length) throw new Error('wrong-slot');
  const levels = [...text.matchAll(/(?:^|,|Requirements:)\s*(?:Requires\s+)?(?:Level|LevelReq):?\s*(\d+)/gmi)].map(m => Number(m[1]));
  if (levels.some(level => level > (request.character?.level ?? 1))) throw new Error('item-level');
  const positions: FitPosition[] = [];
  for (const slot of targets) {
    signal.throwIfAborted();
    const limbs = [...(request.limbs ?? []).filter(i => i.slot !== slot), { slot, text: source }];
    const result = await backend.calculateBuild({ ...request, limbs, breakdowns: [] });
    signal.throwIfAborted();
    const issue = result.item_errors.find(i => i.slot === slot);
    if (issue) throw new Error(issue.message);
    positions.push({ slot, after: result.stats, unsupported: result.unsupported_modifiers });
  }
  return { text: source, before, positions };
}

/** Try the exact candidate (including its own runes), without touching the editor session. */
export async function fitEquipment(request: CalculateBuildRequest, before: Stat[], raw: string,
  slots: readonly string[], signal: AbortSignal): Promise<EquipmentFit> {
  if (!slots.length) throw new Error('no-compatible-slot');
  const limbSlots = slots.filter(isLimbSlot);
  const standardSlots = slots.filter(slot => !isLimbSlot(slot));
  if (!standardSlots.length) return fitLimbs(request, before, raw, limbSlots, signal);
  try {
    const report = await compareReplacementPositions(request, raw, signal, {
      destinationSlots: standardSlots,
      defaultAugments: { mode: 'original' },
      validateSlot: (slot, base, findBase) => validateFitWeaponPair(request, slot, base, findBase),
      evaluate: opts => evaluateVariants({ ...opts, stats: before.length ? before.map(s => s.id) : undefined }),
    });
    const cap = charmSlotCap(before);
    const validSlots = utilitySlotsFor(cap);
    return {
      text: report.text,
      before: statsOf(report.baseline),
      rejected: report.rejected,
      positions: report.positions.map(row => {
        const utilities = row.variant?.flasks;
        const unchecked = utilities?.some(item => item.slot === row.slot && item.active === false);
        const limit = row.stats.CharmLimit;
        // The engine admits selected charms in request order, including a newly appended charm.
        const outsidePack = row.slot.startsWith('Charm ') && !validSlots.includes(row.slot);
        const charmIndex = utilities?.filter(item => item.slot.startsWith('Charm ') && validSlots.includes(item.slot) && item.active !== false)
          .findIndex(item => item.slot === row.slot);
        return {
          slot: row.slot,
          after: statsOf(row.stats),
          unsupported: row.unsupported,
          limitWarning: !!row.augments.limitWarning,
          unchecked,
          outsidePack: outsidePack || undefined,
          charmLimit: outsidePack ? cap : Number.isFinite(limit) && charmIndex !== undefined && charmIndex >= 0 && charmIndex >= limit ? limit : undefined,
        };
      }),
    };
  } catch (error) {
    if (error instanceof Error && error.message === 'unknown-base') {
      signal.throwIfAborted();
      if (limbSlots.length) return fitLimbs(request, before, raw, limbSlots, signal);
      const { base } = await findLimbBase(readCopiedItem(raw).normalized, signal);
      if (base && (base.item_class === 'IncursionArm' || base.item_class === 'IncursionLeg')) {
        throw new Error('wrong-slot');
      }
    }
    throw error;
  }
}

import { DOLL_SLOTS, isSquireSlot, squireSlotsFor, utilitySlotsFor } from './equipmentSlots';
import { declaredRequiredLevels, itemHasTitle, itemRarity, readCopiedItem } from './itemClipboard';
import type { CalculateBuildRequest, ItemLineJson, VariantInput } from '../api/types';
import { evaluateVariants } from './optimize';
import { basesForSlot, loadTradeCatalog, tradeItemVariant, type TradeBase, type TradeCatalog } from './tradeOptimizer';
import { getBackend } from '../api/backend';
import type { PobrBackend } from '../api/backend';
import { planReplacementAugments, type AugmentSelection, type ReplacementAugments } from './replacementAugments';

/**
 * A paste whose comparison has not begun: no receipt, nothing running and no failure
 * on show. Nothing has run against the old context, so a change of context (the trade
 * catalog or the passive tree arriving, the build being recalculated) leaves nothing
 * stale to discard, and the paste is compared under the new context instead of being
 * dropped. A comparison that has begun, finished or failed is discarded as before.
 *
 * It matters most when the engine runs in a worker, where such inputs reach the page a
 * moment after it is interactive.
 */
export function pasteNotStarted(state: {
  pending: boolean; hasReceipt: boolean; busy: boolean; failed: boolean;
}): boolean {
  return state.pending && !state.hasReceipt && !state.busy && !state.failed;
}

interface ComparisonDependencies {
  catalog?: TradeCatalog;
  includeEmptySlots?: boolean;
  charmSlotCap?: number;
  /** The equipment page only offers destinations visible on its paper doll. */
  destinationSlots?: readonly string[];
  defaultAugments?: AugmentSelection;
  /** Optional caller-specific slot guard (inline try-on uses this without altering Trade). */
  validateSlot?: (slot: string, base: TradeBase, findBase: (text: string) => TradeBase | undefined) => void;
  translate?: PobrBackend['translateLines'];
  evaluate?: typeof evaluateVariants;
  classify?: (text: string) => Promise<ItemLineJson[]>;
  jewelSocketNodes?: readonly number[];
  augmentInfo?: PobrBackend['itemAugmentInfo'];
  reforge?: PobrBackend['reforgeRunes'];
  runeCatalog?: PobrBackend['runeCatalog'];
  augmentPlans?: Record<string, AugmentSelection>;
}

async function loadBaseLookup(catalog: TradeCatalog, translate: PobrBackend['translateLines'], localized: boolean) {
  const names = catalog.bases.map(base => base.name);
  const tables = localized ? await Promise.all([translate(names, 'zh-CN'), translate(names, 'zh-TW')]) : [];
  const aliases = catalog.bases.flatMap((base, index) => [base.name, ...tables.map(table => table[index])]
    .filter(Boolean).map(name => ({ base, name })));
  // An exact header always wins; a decorated magic name takes its longest alias in any language.
  const exact = new Map<string, TradeBase>();
  for (const { base, name } of aliases) if (!exact.has(name)) exact.set(name, base);
  const affixed = [...aliases].sort((a, b) => b.name.length - a.name.length);
  return (raw: string) => {
    const lines = raw.split('\n').map(line => line.trim()).filter(Boolean);
    const start = lines.findIndex(line => /^(?:Rarity|稀有度)\s*[:：]/i.test(line));
    if (start < 0) return;
    const rarity = itemRarity(lines[start]);
    if (!rarity) return;
    const magic = rarity === 'MAGIC';
    const header = [lines[start + (itemHasTitle(rarity) ? 2 : 1)] ?? ''];
    if (magic && lines[start + 3] === '--------') header.push(lines[start + 2] ?? '');
    for (const line of header) {
      const base = exact.get(line);
      if (base) return base;
    }
    if (!magic) return;
    // Magic clipboard names may include a prefix/suffix around the base name.
    return affixed.find(({ name }) => header.some(line => line.endsWith(` ${name}`) || line.startsWith(`${name} of `)
      || line.includes(` ${name} of `) || (/[\u3400-\u9fff]/.test(name) && line.includes(name))))?.base;
  };
}

/** A planning run can validate several candidates against the same immutable catalog. */
function replacementContexts(catalog: TradeCatalog, translate: PobrBackend['translateLines']) {
  const lookups = new Map<boolean, Awaited<ReturnType<typeof loadBaseLookup>>>();
  return async (request: CalculateBuildRequest, text: string) => {
    if (/^(Unidentified|未鉴定|未鑑定)$/mi.test(text)) throw new Error('unidentified-item');
    const localized = /[\u3400-\u9fff]/.test(text) || !!request.items?.some(item => /[\u3400-\u9fff]/.test(item.text));
    let findBase = lookups.get(localized);
    if (!findBase) {
      findBase = await loadBaseLookup(catalog, translate, localized);
      lookups.set(localized, findBase);
    }
    const base = findBase(text);
    if (!base) throw new Error('unknown-base');
    if (base.requirement_known === false) throw new Error('unknown-required-level');
    const requiredLevel = Math.max(base.level, ...declaredRequiredLevels(text));
    if (requiredLevel > (request.character?.level ?? 1)) throw new Error('item-level');
    return { base, requiredLevel, findBase };
  };
}

function validateSlot(request: CalculateBuildRequest, slot: string, base: TradeBase,
  catalog: TradeCatalog, findBase: (text: string) => TradeBase | undefined) {
  if (slot.startsWith('Jewel@') && !(request.allocated_nodes ?? []).includes(Number(slot.slice(6)))) throw new Error('wrong-slot');
  if (!basesForSlot(catalog, slot).includes(base)) throw new Error('wrong-slot');
  if (slot === 'weapon1' || slot === 'weapon2') {
    const current = request.items?.find(item => item.slot === slot)?.text;
    const oldBase = current ? findBase(current) : undefined;
    // A different weapon family needs a coordinated skill/offhand change. This
    // preview deliberately operates on one slot and cannot validate that setup.
    if (oldBase && base.category !== oldBase.category) throw new Error('weapon-type');
    const main = findBase(request.items?.find(item => item.slot === 'weapon1')?.text ?? '');
    if (slot === 'weapon2' && ((base.category === 'armour.quiver' && main?.category !== 'weapon.bow') ||
      (main?.category === 'weapon.bow' && base.category !== 'armour.quiver'))) throw new Error('weapon-type');
  }
}

export function replacementValidator(catalog: TradeCatalog, translate: PobrBackend['translateLines']) {
  const contextFor = replacementContexts(catalog, translate);
  return async (request: CalculateBuildRequest, slot: string, text: string) => {
    const { base, findBase } = await contextFor(request, text);
    validateSlot(request, slot, base, catalog, findBase);
    return base;
  };
}

/** Validate the slot before calling the permissive calculation API. */
export function validateReplacement(request: CalculateBuildRequest, slot: string, text: string,
  catalog: TradeCatalog, translate: PobrBackend['translateLines']) {
  return replacementValidator(catalog, translate)(request, slot, text);
}

export interface ReplacementPosition {
  slot: string;
  variant: VariantInput;
  stats: Record<string, number>;
  unsupported: string[];
  lines: ItemLineJson[];
  augments: ReplacementAugments;
}

export interface ReplacementReport {
  text: string;
  base: TradeBase;
  requiredLevel: number;
  lines: ItemLineJson[];
  baseline: Record<string, number>;
  positions: ReplacementPosition[];
  rejected: { slot: string; reason: string }[];
}

/** Discover all relevant positions once and calculate each complete replacement in one batch. */
export async function compareReplacementPositions(request: CalculateBuildRequest, text: string,
  signal?: AbortSignal, dependencies: ComparisonDependencies = {}): Promise<ReplacementReport> {
  const { source, normalized } = readCopiedItem(text);
  signal?.throwIfAborted();
  const catalog = dependencies.catalog ?? await loadTradeCatalog();
  signal?.throwIfAborted();
  const backend = !dependencies.translate || !dependencies.classify || !dependencies.augmentInfo || !dependencies.reforge || !dependencies.runeCatalog ? await getBackend() : undefined;
  signal?.throwIfAborted();
  const context = await replacementContexts(catalog, dependencies.translate ?? backend!.translateLines)(request, normalized);
  signal?.throwIfAborted();
  const allocated = new Set(request.allocated_nodes ?? []);
  const sockets = new Set([...(dependencies.jewelSocketNodes ?? []), ...(request.jewels ?? []).map(jewel => jewel.socket_node)]);
  const squireSlots = squireSlotsFor(request.allocated_nodes ?? [], request.socket_groups ?? [], request.squire_items ?? []);
  const emptySlots = dependencies.includeEmptySlots ? [...DOLL_SLOTS, ...squireSlots, ...utilitySlotsFor(dependencies.charmSlotCap ?? 3)] : [];
  const slots = [...new Set(dependencies.destinationSlots ?? [...emptySlots, ...squireSlots, ...(request.items ?? []).map(item => item.slot), ...(request.squire_items ?? []).map(item => item.slot), ...(request.flasks ?? []).map(item => item.slot),
    ...[...sockets].filter(node => allocated.has(node)).sort((a, b) => a - b).map(node => `Jewel@${node}`)])]
    .filter(slot => basesForSlot(catalog, slot).includes(context.base));
  const rejected: ReplacementReport['rejected'] = [];
  const compatible = slots.filter(slot => {
    try {
      validateSlot(request, slot, context.base, catalog, context.findBase);
      dependencies.validateSlot?.(slot, context.base, context.findBase);
      return true;
    } catch (error) { rejected.push({ slot, reason: error instanceof Error ? error.message : 'wrong-slot' }); return false; }
  });
  if (!compatible.length) throw new Error(rejected[0]?.reason ?? 'no-compatible-slot');
  const lines = await (dependencies.classify ?? backend!.classifyItemLines)(source);
  signal?.throwIfAborted();
  const augmentInfo = dependencies.augmentInfo ?? backend!.itemAugmentInfo;
  const info = await augmentInfo(source);
  signal?.throwIfAborted();
  const augmentCatalog = await (dependencies.runeCatalog ?? backend!.runeCatalog)();
  signal?.throwIfAborted();
  const augmentLevel = Math.max(0, ...info.runes.map(name => info.options.find(option => option.name === name)?.required_level ?? 0));
  if (augmentLevel > (request.character?.level ?? 1)) throw new Error('item-level');
  const preparations = await Promise.allSettled(compatible.map(async slot => {
    const selection = dependencies.augmentPlans?.[slot] ?? dependencies.defaultAugments ?? { mode: 'inherit' as const };
    const currentText = isSquireSlot(slot)
      ? request.squire_items?.find(item => item.slot === slot)?.text
      : request.items?.find(item => item.slot === slot)?.text;
    const current = selection.mode === 'inherit' && info.editable && !info.runes.some(Boolean) && currentText
      ? await augmentInfo(currentText) : undefined;
    signal?.throwIfAborted();
    const augments = planReplacementAugments(info, current, request.character?.level ?? 1, selection,
      { catalog: augmentCatalog, items: isSquireSlot(slot) ? (request.squire_items ?? []) : (request.items ?? []), slot });
    const itemText = augments.source === 'original' ? source
      : await (dependencies.reforge ?? backend!.reforgeRunes)(source, augments.runes, augments.sockets);
    signal?.throwIfAborted();
    const itemLines = itemText === source ? lines : await (dependencies.classify ?? backend!.classifyItemLines)(itemText);
    return { slot, augments, lines: itemLines, variant: tradeItemVariant(request, slot, itemText) };
  }));
  signal?.throwIfAborted();
  const prepared = preparations.flatMap((result, index) => {
    if (result.status === 'fulfilled') return [result.value];
    rejected.push({ slot: compatible[index], reason: result.reason instanceof Error ? result.reason.message : 'invalid-augments' });
    return [];
  });
  if (!prepared.length) throw new Error(rejected[0]?.reason ?? 'invalid-augments');
  const variants = prepared.map(item => item.variant);
  const result = await (dependencies.evaluate ?? evaluateVariants)({ request, signal, variants });
  if (result.aborted || signal?.aborted) throw new DOMException('Cancelled', 'AbortError');
  const positions = result.results.flatMap(row => {
    const slot = prepared[row.index]?.slot;
    if (!slot) return [];
    if (row.error) { rejected.push({ slot, reason: row.error }); return []; }
    return [{ ...prepared[row.index], stats: row.stats, unsupported: row.unsupported ?? [] }];
  });
  if (!positions.length) throw new Error(rejected[0]?.reason ?? 'No replacement result');
  return { text: source, base: context.base, requiredLevel: Math.max(context.requiredLevel, augmentLevel), lines, baseline: result.baseline, positions, rejected };
}

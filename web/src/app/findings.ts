import type { CalculateBuildResponse, ImportWarningJson, SocketGroupInput, UnmodelledMetaTrigger } from '../api/types';
import { SQUIRE_SKILL_ID } from '../lib/equipmentSlots';
import type { Route } from './routes';

export type Severity = 'bad' | 'warn';

const RESOURCE_RECOVERY_STATS = ['NetLifeRegen', 'NetManaRegen', 'NetEnergyShieldRegen', 'NetWardRegen'] as const;
type RecoveryStat = typeof RESOURCE_RECOVERY_STATS[number] | 'TotalNetRegen';
export type Finding =
  | { kind: 'no-main-skill'; severity: Severity; route: Route }
  | { kind: 'item-errors'; severity: Severity; route: Route; slots: string[] }
  | { kind: 'spirit'; severity: Severity; route: Route; value: number }
  | { kind: 'attribute'; severity: Severity; route: Route; attribute: 'Str' | 'Dex' | 'Int'; have: number; need: number }
  | { kind: 'resist'; severity: Severity; route: Route; element: 'Fire' | 'Cold' | 'Lightning' | 'Chaos'; value: number; missing: number }
  | { kind: 'hit-chance'; severity: Severity; route: Route; value: number }
  | { kind: 'net-regen'; severity: Severity; route: Route; stat: RecoveryStat; value: number }
  | { kind: 'unmodelled-meta-trigger'; severity: Severity; route: Route; trigger: UnmodelledMetaTrigger }
  | { kind: 'squire-no-gear'; severity: Severity; route: Route }
  | { kind: 'choice-quests-unset'; severity: Severity; route: Route }
  | { kind: 'unsupported'; severity: Severity; route: Route; count: number };

const ELEMENTS = ['Fire', 'Cold', 'Lightning'] as const;
const ATTRIBUTES = ['Str', 'Dex', 'Int'] as const;

const MULTI_CHOICE_QUEST_KEYS = [
  'questAct 3Venom CryptsVenom Draught',
  'questAct 4Eye of HinekoraTribal Medicine',
  "questAct 4Halls Of The DeadNgamahu's Test",
  "questAct 4Halls Of The DeadTasalio's Test",
  "questAct 4Halls Of The DeadTawhoa's Test",
  'questInterlude 2QimahSeven Pillars',
] as const;

export interface FindingsContext {
  socketGroups?: readonly SocketGroupInput[];
  squireItems?: readonly { slot: string; text: string }[];
  importWarnings?: readonly ImportWarningJson[];
  configInputs?: Readonly<Record<string, unknown>>;
}

export function hasUnsetChoiceQuests(
  importWarnings: readonly ImportWarningJson[] | undefined,
  configInputs: Readonly<Record<string, unknown>> | undefined,
): boolean {
  if (!importWarnings?.some(w => w.kind === 'choice_quests_omitted')) return false;
  if (!configInputs) return true;
  return !MULTI_CHOICE_QUEST_KEYS.some(key => {
    const val = configInputs[key];
    return typeof val === 'string' && val.trim() !== '' && val !== 'None';
  });
}

export function hasEmptySquireEquipment(
  socketGroups: readonly SocketGroupInput[] | undefined,
  squireItems: readonly { slot: string; text: string }[] | undefined,
): boolean {
  const hasSquireSkill = Boolean(
    socketGroups?.some(g => g.enabled !== false && g.gems.some(gem => gem.enabled !== false && gem.skill_id === SQUIRE_SKILL_ID)),
  );
  if (!hasSquireSkill) return false;
  return !squireItems?.some(item => item.text.trim().length > 0);
}

/**
 * What a player importing someone else's build should look at first, read off the numbers the
 * engine already returned. Nothing here recalculates; each rule only compares two outputs, so a
 * finding always points at a value the player can open in Calculations.
 */
export function deriveFindings(
  calc: CalculateBuildResponse | null,
  hasSkills: boolean,
  context?: FindingsContext,
): Finding[] {
  if (!calc) return [];
  const stat = new Map(calc.stats.map(entry => [entry.id, entry.value] as const));
  const num = (id: string) => { const value = stat.get(id); return typeof value === 'number' && Number.isFinite(value) ? value : null; };
  const found: Finding[] = [];

  if (hasSkills && !calc.main_skill && !calc.main_event) found.push({ kind: 'no-main-skill', severity: 'bad', route: 'skills' });
  if (calc.main_skill && calc.unmodelled_meta_trigger) found.push({ kind: 'unmodelled-meta-trigger', severity: 'warn', route: 'skills', trigger: calc.unmodelled_meta_trigger });
  if (calc.item_errors.length) found.push({ kind: 'item-errors', severity: 'bad', route: 'items', slots: calc.item_errors.map(issue => issue.slot) });

  const spirit = num('SpiritUnreserved');
  if (spirit !== null && spirit < 0) found.push({ kind: 'spirit', severity: 'bad', route: 'skills', value: spirit });

  for (const attribute of ATTRIBUTES) {
    const have = num(attribute), need = num(`Req${attribute}`);
    if (have !== null && need !== null && need > have) found.push({ kind: 'attribute', severity: 'bad', route: 'items', attribute, have, need });
  }
  for (const element of ELEMENTS) {
    const value = num(`${element}Resist`), max = num(`${element}ResistMax`) ?? 75;
    if (value !== null && value < max) found.push({ kind: 'resist', severity: value < 0 ? 'bad' : 'warn', route: 'items', element, value, missing: max - value });
  }
  const chaos = num('ChaosResist');
  if (chaos !== null && chaos < 0) found.push({ kind: 'resist', severity: 'warn', route: 'items', element: 'Chaos', value: chaos, missing: -chaos });

  const hit = num('HitChance');
  if (hit !== null && hit > 0 && hit < 95) found.push({ kind: 'hit-chance', severity: hit < 80 ? 'bad' : 'warn', route: 'items', value: hit });
  for (const stat of RESOURCE_RECOVERY_STATS) {
    const value = num(stat);
    if (value !== null && value < 0) found.push({ kind: 'net-regen', severity: 'warn', route: 'calcs', stat, value });
  }
  // Older results can provide just the total; keep a link to the available calculation.
  const net = num('TotalNetRegen');
  if (net !== null && net < 0 && !found.some(finding => finding.kind === 'net-regen')) {
    found.push({ kind: 'net-regen', severity: 'warn', route: 'calcs', stat: 'TotalNetRegen', value: net });
  }
  if (context && hasEmptySquireEquipment(context.socketGroups, context.squireItems)) {
    found.push({ kind: 'squire-no-gear', severity: 'warn', route: 'items' });
  }
  if (context && hasUnsetChoiceQuests(context.importWarnings, context.configInputs)) {
    found.push({ kind: 'choice-quests-unset', severity: 'warn', route: 'config' });
  }
  if (calc.unsupported_modifiers.length) found.push({ kind: 'unsupported', severity: 'warn', route: 'calcs', count: calc.unsupported_modifiers.length });

  return found.sort((a, b) => Number(b.severity === 'bad') - Number(a.severity === 'bad'));
}

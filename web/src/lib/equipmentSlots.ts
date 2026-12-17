import type { AttributionSourceKind, SlotItemInput } from '../api/types';

export const DOLL_SLOTS = ['weapon1', 'weapon2', 'helmet', 'bodyarmour', 'gloves', 'boots', 'amulet', 'ring1', 'ring2', 'belt'];
export const COIN_SLOTS = ['coin1', 'coin2'] as const;
/** Passive node ID for Prospero's Blade (`AscendancyShadow1Notable5` / "You can equip up to 2 Prospero's Coins"). */
export const PROSPERO_BLADE_NODE = 1053;
export const UTILITY_SLOTS = ['Flask 1', 'Flask 2', 'Charm 1', 'Charm 2', 'Charm 3', 'Charm 4', 'Charm 5', 'Charm 6'];

export function charmSlotCap(stats?: readonly { id: string; value: number | null }[]) {
  return stats?.find(stat => stat.id === 'CharmSlotCap')?.value ?? 3;
}

/** Keep imported slots editable even when this game version cannot use them. */
export function utilitySlotsFor(cap: number, stored: readonly { slot: string }[] = []) {
  return UTILITY_SLOTS.filter((slot, i) => i < 2 + cap || stored.some(item => item.slot === slot));
}

/** Show Prospero's Coin slots when Prospero's Blade is allocated or a coin is already equipped. */
export function coinSlotsFor(
  allocatedNodes?: readonly number[],
  stored: readonly { slot: string }[] = [],
): string[] {
  const unlocked = allocatedNodes?.includes(PROSPERO_BLADE_NODE) ?? false;
  return unlocked
    ? [...COIN_SLOTS]
    : COIN_SLOTS.filter(slot => stored.some(item => item.slot === slot));
}

export const LIMB_SLOTS = ['arm1', 'arm2', 'leg1', 'leg2'];
export const SQUIRE_SLOTS = [
  'squire_weapon1', 'squire_weapon2', 'squire_helmet', 'squire_bodyarmour', 'squire_gloves', 'squire_boots',
] as const;
/** Passive node ID for Esteemed Mentor (Knight ascendancy granting Summon Squire). */
export const ESTEEMED_MENTOR_NODE = 52006;
export const SQUIRE_SKILL_ID = 'SquireCompanionPlayer';
export const isSquireSlot = (slot: string) => (SQUIRE_SLOTS as readonly string[]).includes(slot);
/** Map `squire_weapon1` -> `weapon1` etc. for shared crafting/catalog/library filtering. */
export const squireBaseSlot = (slot: string) => (slot.startsWith('squire_') ? slot.slice('squire_'.length) : slot);

/** Show Summon Squire's 6 equipment slots when Esteemed Mentor is allocated, Summon Squire is socketed, or any Squire slot is occupied. */
export function squireSlotsFor(
  allocatedNodes?: readonly number[],
  socketGroups?: readonly { gems: readonly { skill_id: string }[] }[],
  stored: readonly { slot: string }[] = [],
): string[] {
  const active = (allocatedNodes?.includes(ESTEEMED_MENTOR_NODE) ?? false)
    || (socketGroups?.some(group => group.gems.some(gem => gem.skill_id === SQUIRE_SKILL_ID)) ?? false)
    || stored.length > 0;
  return active ? [...SQUIRE_SLOTS] : [];
}

const ADDRESSABLE_ITEM_SLOTS: readonly string[] = [...DOLL_SLOTS, ...COIN_SLOTS];

export type EquipmentSource = { kind: AttributionSourceKind; id: string };

export function hasEquippedSource(
  { kind, id }: EquipmentSource,
  equipment: { items: SlotItemInput[]; flasks: SlotItemInput[]; limbs: SlotItemInput[]; squireItems?: SlotItemInput[] },
): boolean {
  const occupied = (slots: readonly string[], items: SlotItemInput[]) =>
    slots.includes(id) && items.some(item => item.slot === id && item.text.trim());
  switch (kind) {
    case 'item': return occupied(ADDRESSABLE_ITEM_SLOTS, equipment.items) || occupied(SQUIRE_SLOTS, equipment.squireItems ?? []);
    case 'flask': return occupied(UTILITY_SLOTS, equipment.flasks);
    case 'limb': return occupied(LIMB_SLOTS, equipment.limbs);
    default: return false;
  }
}

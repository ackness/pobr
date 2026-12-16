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

const ADDRESSABLE_ITEM_SLOTS: readonly string[] = [...DOLL_SLOTS, ...COIN_SLOTS];

export type EquipmentSource = { kind: AttributionSourceKind; id: string };

export function hasEquippedSource(
  { kind, id }: EquipmentSource,
  equipment: { items: SlotItemInput[]; flasks: SlotItemInput[]; limbs: SlotItemInput[] },
): boolean {
  const occupied = (slots: readonly string[], items: SlotItemInput[]) =>
    slots.includes(id) && items.some(item => item.slot === id && item.text.trim());
  switch (kind) {
    case 'item': return occupied(ADDRESSABLE_ITEM_SLOTS, equipment.items);
    case 'flask': return occupied(UTILITY_SLOTS, equipment.flasks);
    case 'limb': return occupied(LIMB_SLOTS, equipment.limbs);
    default: return false;
  }
}

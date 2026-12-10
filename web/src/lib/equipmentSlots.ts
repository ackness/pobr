import type { AttributionSourceKind, SlotItemInput } from '../api/types';

export const DOLL_SLOTS = ['weapon1', 'weapon2', 'helmet', 'bodyarmour', 'gloves', 'boots', 'amulet', 'ring1', 'ring2', 'belt'];
export const UTILITY_SLOTS = ['Flask 1', 'Flask 2', 'Charm 1', 'Charm 2', 'Charm 3', 'Charm 4', 'Charm 5', 'Charm 6'];

export function charmSlotCap(stats?: readonly { id: string; value: number | null }[]) {
  return stats?.find(stat => stat.id === 'CharmSlotCap')?.value ?? 3;
}

/** Keep imported slots editable even when this game version cannot use them. */
export function utilitySlotsFor(cap: number, stored: readonly { slot: string }[] = []) {
  return UTILITY_SLOTS.filter((slot, i) => i < 2 + cap || stored.some(item => item.slot === slot));
}
export const LIMB_SLOTS = ['arm1', 'arm2', 'leg1', 'leg2'];

export type EquipmentSource = { kind: AttributionSourceKind; id: string };

export function hasEquippedSource(
  { kind, id }: EquipmentSource,
  equipment: { items: SlotItemInput[]; flasks: SlotItemInput[]; limbs: SlotItemInput[] },
): boolean {
  const occupied = (slots: string[], items: SlotItemInput[]) =>
    slots.includes(id) && items.some(item => item.slot === id && item.text.trim());
  switch (kind) {
    case 'item': return occupied(DOLL_SLOTS, equipment.items);
    case 'flask': return occupied(UTILITY_SLOTS, equipment.flasks);
    case 'limb': return occupied(LIMB_SLOTS, equipment.limbs);
    default: return false;
  }
}

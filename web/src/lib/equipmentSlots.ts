import type { AttributionSourceKind, SlotItemInput } from '../api/types';

export const DOLL_SLOTS = ['weapon1', 'weapon2', 'helmet', 'bodyarmour', 'gloves', 'boots', 'amulet', 'ring1', 'ring2', 'belt'];
export const UTILITY_SLOTS = ['Flask 1', 'Flask 2', 'Charm 1', 'Charm 2', 'Charm 3'];
export const LIMB_SLOTS = ['arm1', 'arm2', 'leg1', 'leg2'];
export const ALL_SLOTS = [...DOLL_SLOTS, ...UTILITY_SLOTS, ...LIMB_SLOTS];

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

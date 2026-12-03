import type { UtilitySlotInput } from '../api/types';

/** Text edits and replacements update existing slots in place and retain selection; a newly equipped utility is selected. */
export function replaceUtility(items: UtilitySlotInput[], slot: string, text: string | null): UtilitySlotInput[] {
  if (text === null) return items.filter(item => item.slot !== slot);
  const index = items.findIndex(item => item.slot === slot);
  if (index < 0) return [...items, { slot, text, active: true }];
  const updated = { slot, text, active: items[index].active ?? true };
  return [...items.slice(0, index), updated, ...items.slice(index + 1).filter(item => item.slot !== slot)];
}

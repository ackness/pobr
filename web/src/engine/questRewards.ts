import type { BuildSpec } from "./types";

// The tree contains the quest sockets. The selectable effects exist only in GamePack.
export const fixedRewards = [
  [34570, "questAct 1ClearfellBeira"],
  [46213, "questAct 1FreythornKing In The Mists"],
  [17386, "questAct 1Ogham ManorCandlemass"],
  [49308, "questAct 2Spires of DesharSisters of Garukhan Shrine"],
  [14354, "questAct 3Azak BogIgnagduk"],
  [49123, "questAct 3Jiquani's MachinariumBlackjaw"],
  [9654, "questAct 4Eye of HinekoraSilent Hall"],
  [48343, "questInterlude 2Khari CrossingMolten Shrine"],
  [55625, "questInterlude 3Kriar VillageLythara"],
] as const;

export const choiceRewards = [
  [22820, "questAct 2Valley of the TitansMedallion", [59392, 53229]],
  [52660, "questAct 3Venom CryptsVenom Draught", [51539, 1322, 23584]],
  [61963, "questAct 4Eye of HinekoraTribal Medicine", [53541, 28333]],
  [30762, "questAct 4Halls Of The DeadTawhoa's Test", [27836, 24890]],
  [61559, "questAct 4Halls Of The DeadTasalio's Test", [29191, 37405]],
  [7855, "questAct 4Halls Of The DeadNgamahu's Test", [28411, 47471]],
  [64768, "questAct 4Abandoned PrisonGoddess of Justice", [37114, 57480]],
] as const;

export const logbookBoons = [44745, 7753, 57906] as const;
const rewardIds = new Set<number>([
  ...fixedRewards.map(([id]) => id),
  ...choiceRewards.map(([id]) => id),
  ...logbookBoons,
]);

export function isReward(id: number) {
  return rewardIds.has(id);
}

export function readReward(build: BuildSpec, id: number): number | undefined {
  if (!build.allocated_passives?.includes(id)) return undefined;
  return build.passive_variant_overrides?.find(([node]) => node === id)?.[1] ?? id;
}

export function setReward(build: BuildSpec, id: number, effect?: number): BuildSpec {
  const choice = choiceRewards.find(([node]) => node === id);
  if (!isReward(id) || (effect !== undefined &&
      (choice ? !choice[2].some((v) => v === effect) : id !== effect))) return build;
  const nodes = new Set(build.allocated_passives);
  const variants = (build.passive_variant_overrides ?? []).filter(([n]) => n !== id);
  if (effect === undefined) nodes.delete(id);
  else {
    nodes.add(id);
    if (choice) variants.push([id, effect]);
  }
  return {
    ...build,
    allocated_passives: [...nodes].sort((a, b) => a - b),
    passive_variant_overrides: variants,
  };
}

export interface QuestInput {
  name: string;
  checked: boolean;
  text: string;
}

// PoB2 serializes choices as English modifier lines, independent of display locale.
const optionText: Record<number, string> = {
  59392: "30% increased Charm Charges Gained +1 Charm Slot",
  53229: "30% increased Charm Effect Duration +1 Charm Slot",
  51539: "25% increased Stun Threshold",
  1322: "30% increased Elemental Ailment Threshold",
  23584: "25% increased Mana Regeneration Rate",
  53541: "30% increased Global Armour, Evasion and Energy Shield",
  28333: "+15% of Armour also applies to Elemental Damage Gain Deflection Rating equal to 12% of Evasion Rating 12% faster start of Energy Shield Recharge",
  27836: "+5 to Dexterity",
  24890: "+5% to Lightning Resistance",
  29191: "+5 to Intelligence",
  37405: "+5% to Cold Resistance",
  28411: "+5 to Strength",
  47471: "+5% to Fire Resistance",
  37114: "30% increased Life Recovery from Flasks",
  57480: "30% increased Mana Recovery from Flasks",
};

export function importQuestInputs(build: BuildSpec, inputs: QuestInput[]): BuildSpec {
  const seen = new Set<string>();
  const duplicates = new Set<string>();
  for (const { name } of inputs) {
    if (seen.has(name)) duplicates.add(name);
    seen.add(name);
  }
  // PoB2 omits default-on checkboxes. Keep explicit graph-based imports authoritative.
  const graphRewards = build.allocated_passives?.some(isReward);
  for (const [id, key] of fixedRewards) {
    const input = inputs.find((i) => i.name === key);
    if (duplicates.has(key) || input?.text || (!input && graphRewards)) continue;
    build = setReward(build, id, !input || input.checked ? id : undefined);
  }

  // The core decoder numbers config_quest packets by non-empty line. Retire only
  // lines replaced by a known graph effect, retaining unknown rewards and diagnostics.
  const replaced = new Set<number>();
  let line = 0;
  for (const { name, text } of inputs) {
    if (duplicates.has(name)) continue;
    const lines = text.split(/ {2,}|\n/).map((s) => s.trim())
      .filter((s) => s && !/^none$/i.test(s) && !s.startsWith("--------"));
    const choice = choiceRewards.find(([, key]) => key === name);
    const value = lines.join(" ").replace(/\s+/g, " ").toLowerCase();
    const effect = choice?.[2].find((id) => optionText[id].toLowerCase() === value);
    if (choice && effect) {
      build = setReward(build, choice[0], effect);
      lines.forEach((_, i) => replaced.add(line + i));
    }
    line += lines.length;
  }
  if (!replaced.size) return build;
  const keep = ({ instance_id }: { instance_id: string }) => {
    const match = /^config_quest_(\d+)(?:_\d+)?$/.exec(instance_id);
    return !match || !replaced.has(Number(match[1]));
  };
  return {
    ...build,
    packets: build.packets?.filter(keep),
    import_unsupported: build.import_unsupported?.filter(keep),
  };
}

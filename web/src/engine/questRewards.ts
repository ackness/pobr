import type { BuildSpec } from "./types";

// The tree contains the quest sockets. The selectable effects exist only in GamePack.
export const fixedRewards = [34570, 46213, 17386, 49308, 14354, 49123, 9654, 48343, 55625] as const;

export const choiceRewards = [
  [22820, [59392, 53229]],
  [52660, [51539, 1322, 23584]],
  [61963, [53541, 28333]],
  [30762, [27836, 24890]],
  [61559, [29191, 37405]],
  [7855, [28411, 47471]],
  [64768, [37114, 57480]],
] as const;

export const logbookBoons = [44745, 7753, 57906] as const;
const rewardIds = new Set<number>([
  ...fixedRewards,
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
      (choice ? !choice[1].some((v) => v === effect) : id !== effect))) return build;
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

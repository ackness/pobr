import { expect, test } from "bun:test";
import { createBlankBuild } from "./presets";
import {
  choiceRewards, fixedRewards, logbookBoons, readReward, setReward,
} from "./questRewards";
import type { BuildSpec } from "./types";

test("WeGame/VariantOverride choices are read directly and replaced atomically", () => {
  const imported: BuildSpec = {
    ...createBlankBuild(),
    allocated_passives: [77, 7855],
    passive_variant_overrides: [[77, 88], [7855, 47471]],
  };
  expect(readReward(imported, 7855)).toBe(47471);
  expect(readReward({ ...imported, allocated_passives: [77] }, 7855)).toBeUndefined();
  expect(setReward(imported, 7855, 24890)).toBe(imported);
  const switched = setReward(imported, 7855, 28411);
  expect(switched.allocated_passives).toEqual([77, 7855]);
  expect(switched.passive_variant_overrides).toEqual([[77, 88], [7855, 28411]]);
  const cleared = setReward(switched, 7855);
  expect(cleared.allocated_passives).toEqual([77]);
  expect(cleared.passive_variant_overrides).toEqual([[77, 88]]);
  expect(readReward(imported, 7855)).toBe(47471);
});

test("all campaign and logbook rewards can coexist without allocating effect IDs", () => {
  let build = createBlankBuild();
  for (const id of [...fixedRewards, ...logbookBoons]) {
    build = setReward(build, id, id);
    expect(readReward(build, id)).toBe(id);
  }
  for (const [id, options] of choiceRewards) {
    for (const effect of options) {
      build = setReward(build, id, effect);
      expect(readReward(build, id)).toBe(effect);
      expect(build.allocated_passives).not.toContain(effect);
    }
  }
  expect(new Set(build.allocated_passives).size).toBe(19);
  expect(build.passive_variant_overrides).toHaveLength(7);
  expect(setReward(build, 44745).allocated_passives).not.toContain(44745);
});

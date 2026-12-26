import { expect, test } from "bun:test";
import { createBlankBuild } from "./presets";
import {
  choiceRewards, fixedRewards, importQuestInputs, logbookBoons, readReward, setReward,
} from "./questRewards";
import type { BuildSpec, SourcePacket } from "./types";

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
  for (const id of [...fixedRewards.map(([id]) => id), ...logbookBoons]) {
    build = setReward(build, id, id);
    expect(readReward(build, id)).toBe(id);
  }
  for (const [id, , options] of choiceRewards) {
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

test("PoB2 respects explicit false, omitted checkboxes and only replaces matched packet lines", () => {
  const packets = ["config_quest_0_1", "config_quest_1_2", "config_quest_2_3", "item_4"]
    .map((instance_id) => ({ instance_id } as SourcePacket));
  const result = importQuestInputs({ ...createBlankBuild(), packets }, [
    { name: "questAct 1ClearfellBeira", checked: false, text: "" },
    { name: "questFuture", checked: false, text: "+3 to Intelligence" },
    { name: "questAct 2Valley of the TitansMedallion", checked: false, text: "30% increased Charm Charges Gained  +1 Charm Slot" },
    { name: "questAct 4Halls Of The DeadNgamahu's Test", checked: false, text: "+5% to Fire Resistance" },
  ]);
  expect(result.packets).toEqual([packets[0], packets[3]]);
  expect(result.allocated_passives).toHaveLength(10);
  expect(readReward(result, 34570)).toBeUndefined();
  expect(readReward(result, 17386)).toBe(17386);
  expect(readReward(result, 22820)).toBe(59392);
  expect(readReward(result, 7855)).toBe(47471);
  expect(importQuestInputs(result, []).allocated_passives).toEqual(result.allocated_passives);
  const allUnchecked = fixedRewards.map(([, name]) => ({ name, checked: false, text: "" }));
  expect(importQuestInputs(createBlankBuild(), allUnchecked).allocated_passives).toEqual([]);
});

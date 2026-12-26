import { describe, expect, test } from "bun:test";
import {
  MAX_HISTORY,
  pushHistory,
  stepRedo,
  stepUndo,
  type HistoryStack,
} from "./workspaceStore";
import {
  assignBasesToPaperSlots,
  BUILD_PRESETS,
  clearPaperSlotBase,
  selectEvalMetrics,
  setPaperSlotBase,
} from "./presets";
import { formatDelta, formatMetricValue } from "./format";

describe("workspaceStore history stack", () => {
  test("supports undo/redo and truncates future on new edit", () => {
    let stack: HistoryStack<number> = { past: [], future: [] };
    stack = pushHistory(stack, 1);
    stack = pushHistory(stack, 2);

    const u1 = stepUndo(stack, 3);
    expect(u1?.next).toBe(2);
    const u2 = stepUndo(u1!.stack, 2);
    expect(u2?.next).toBe(1);
    expect(stepUndo(u2!.stack, 1)).toBeNull();

    const r1 = stepRedo(u2!.stack, 1);
    expect(r1?.next).toBe(2);

    const branched = pushHistory(r1!.stack, 2);
    expect(branched.future).toEqual([]);
  });

  test("caps history length at MAX_HISTORY", () => {
    let stack: HistoryStack<number> = { past: [], future: [] };
    for (let i = 0; i < MAX_HISTORY + 10; i++) {
      stack = pushHistory(stack, i);
    }
    expect(stack.past.length).toBe(MAX_HISTORY);
    expect(stack.past[0]).toBe(10);
  });
});

describe("presets paper-slot mapping & eval metric selection", () => {
  test("replaces specific armour/ring sub-slot without clobbering siblings", () => {
    const start = BUILD_PRESETS[0]!.build;
    const before = assignBasesToPaperSlots(start.equipped_bases);
    expect(before.get("helmet")?.baseId).toContain("FourHelmetStr2");
    expect(before.get("bodyarmour")?.baseId).toContain("FourBodyStr15");

    const updated = setPaperSlotBase(
      start,
      "helmet",
      "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame",
    );
    const after = assignBasesToPaperSlots(updated.equipped_bases);
    expect(after.get("helmet")?.baseId).toContain("FourHelmetInt8Endgame");
    expect(after.get("bodyarmour")?.baseId).toContain("FourBodyStr15");

    const cleared = clearPaperSlotBase(updated, "helmet");
    const afterClear = assignBasesToPaperSlots(cleared.equipped_bases);
    expect(afterClear.has("helmet")).toBe(false);
    expect(afterClear.get("bodyarmour")?.baseId).toContain("FourBodyStr15");
  });

  test("selectEvalMetrics guards ehp and evade_chance behind scenario fields", () => {
    const bossMetrics = selectEvalMetrics(BUILD_PRESETS[0]!.build);
    expect(bossMetrics).toContain("ehp");
    expect(bossMetrics).toContain("evade_chance");

    const bareMetrics = selectEvalMetrics(BUILD_PRESETS[2]!.build);
    expect(bareMetrics).not.toContain("ehp");
    expect(bareMetrics).not.toContain("evade_chance");
  });

  test("formats block_chance/evade_chance as 0..100% and crit_chance as 0..1 ratio", () => {
    expect(formatMetricValue("block_chance", 25)).toBe("25%");
    expect(formatDelta(-25, "block_chance")).toBe("-25%");
    expect(formatDelta(-12, "evade_chance")).toBe("-12%");
    expect(formatDelta(0.05, "crit_chance")).toBe("+5.0%");
    expect(formatDelta(0.25, "crit_mult")).toBe("+25%");
  });
});

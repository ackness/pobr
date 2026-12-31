import { describe, expect, test } from "bun:test";
import type { ParsedSkillGroup } from "../../engine/pobXmlMeta";
import {
  collectSpiritQueries,
  gemDetailKey,
  summarizeSpiritBudget,
  type GemSpiritDetail,
} from "./spiritSummary";

function group(
  id: string,
  gems: Array<{ skillId: string; isSupport?: boolean; level?: number; enabled?: boolean; statSetIndex?: number }>,
  opts?: { enabled?: boolean; sets?: [boolean, boolean] },
): ParsedSkillGroup {
  return {
    id,
    label: id,
    enabled: opts?.enabled ?? true,
    sets: opts?.sets,
    gems: gems.map((g) => ({
      skillId: g.skillId,
      nameSpec: g.skillId,
      isSupport: g.isSupport ?? false,
      level: g.level ?? 20,
      quality: 0,
      enabled: g.enabled ?? true,
      statSetIndex: g.statSetIndex ?? 0,
    })),
  };
}

describe("spiritSummary", () => {
  test("filters by active weapon set, disabled groups/gems, and life-reserved groups", () => {
    const groups = [
      group("herald", [
        { skillId: "HeraldOfIce", level: 20 },
        { skillId: "VitalitySupport", isSupport: true, level: 1 },
      ]),
      group("ws2Only", [{ skillId: "WindDancer", level: 20 }], { sets: [false, true] }),
      group("disabledGroup", [{ skillId: "GhostDance", level: 20 }], { enabled: false }),
      group("bloodMagicGroup", [
        { skillId: "HeraldOfThunder", level: 20 },
        { skillId: "BloodMagicSupport", isSupport: true, level: 1 },
      ]),
      group("disabledGem", [
        { skillId: "Blink", level: 20, enabled: false },
      ]),
    ];
    const lifeReserves = new Set(["BloodMagicSupport"]);

    const queriesWs1 = collectSpiritQueries(groups, 1, lifeReserves);
    expect(queriesWs1.map((q) => q.skillId)).toEqual(["HeraldOfIce", "VitalitySupport"]);

    const details = new Map<string, GemSpiritDetail>([
      [gemDetailKey("HeraldOfIce", 20, 0), { spirit_reservation: 30, reservation_multiplier: 100 }],
      [gemDetailKey("VitalitySupport", 1, 0), { spirit_reservation: 20, reservation_multiplier: 100 }],
      [gemDetailKey("WindDancer", 20, 0), { spirit_reservation: 30, reservation_multiplier: 100 }],
    ]);

    const ws1 = summarizeSpiritBudget(groups, 1, details, 100, lifeReserves);
    expect(ws1.reserved).toBe(50);
    expect(ws1.total).toBe(100);
    expect(ws1.remaining).toBe(50);
    expect(ws1.overBudget).toBe(false);
    expect(ws1.usagePct).toBe(50);
    expect(ws1.groups).toEqual([
      {
        groupId: "herald",
        skillId: "HeraldOfIce",
        fallbackName: "HeraldOfIce",
        spirit: 50,
        baseSpirit: 30,
        supportSpirit: 20,
      },
    ]);

    const ws2 = summarizeSpiritBudget(groups, 2, details, 100, lifeReserves);
    expect(ws2.reserved).toBe(80);
    expect(ws2.remaining).toBe(20);
    expect(ws2.groups.map((g) => g.groupId)).toEqual(["herald", "ws2Only"]);
  });

  test("applies reservation multiplier, flags over-budget, and never fabricates unavailable total", () => {
    const groups = [
      group("castOnCrit", [
        { skillId: "MetaCastOnCrit", level: 20 },
        { skillId: "CostlySupport", isSupport: true, level: 1 },
      ]),
    ];
    const details = new Map<string, GemSpiritDetail>([
      [gemDetailKey("MetaCastOnCrit", 20, 0), { spirit_reservation: 100, reservation_multiplier: 100 }],
      [gemDetailKey("CostlySupport", 1, 0), { spirit_reservation: 0, reservation_multiplier: 120 }],
    ]);

    const over = summarizeSpiritBudget(groups, 1, details, 100);
    expect(over.reserved).toBe(120);
    expect(over.remaining).toBe(-20);
    expect(over.overBudget).toBe(true);
    expect(over.usagePct).toBe(100);

    const unknownTotal = summarizeSpiritBudget(groups, 1, details, undefined);
    expect(unknownTotal.total).toBeNull();
    expect(unknownTotal.remaining).toBeNull();
    expect(unknownTotal.overBudget).toBe(false);
  });
});

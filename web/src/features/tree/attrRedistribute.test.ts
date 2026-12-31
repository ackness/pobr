import { describe, expect, test } from "bun:test";
import {
  allAttrCounts,
  countTravelAttrs,
  distributeTravelAttrs,
  evenAttrCounts,
  stepTravelAttr,
} from "./attrRedistribute";

describe("attrRedistribute", () => {
  test("stepTravelAttr preserves total count by shifting from largest other pool", () => {
    const start = { str: 2, dex: 5, int: 1 };
    const incStr = stepTravelAttr(start, "str", 1);
    expect(incStr).toEqual({ str: 3, dex: 4, int: 1 });
    expect(incStr.str + incStr.dex + incStr.int).toBe(8);

    const decDex = stepTravelAttr(start, "dex", -1);
    expect(decDex).toEqual({ str: 2, dex: 4, int: 2 });
    expect(decDex.str + decDex.dex + decDex.int).toBe(8);

    // Clamps cleanly at bounds without changing total.
    expect(stepTravelAttr({ str: 4, dex: 0, int: 0 }, "str", 1)).toEqual({ str: 4, dex: 0, int: 0 });
    expect(stepTravelAttr({ str: 4, dex: 0, int: 0 }, "dex", -1)).toEqual({ str: 4, dex: 0, int: 0 });
  });

  test("evenAttrCounts and allAttrCounts sum to total", () => {
    expect(evenAttrCounts(7)).toEqual({ str: 3, dex: 2, int: 2 });
    expect(evenAttrCounts(8)).toEqual({ str: 3, dex: 3, int: 2 });
    expect(evenAttrCounts(0)).toEqual({ str: 0, dex: 0, int: 0 });
    expect(allAttrCounts(5, "int")).toEqual({ str: 0, dex: 0, int: 5 });
  });

  test("distributeTravelAttrs preserves existing assignments and returns deterministic node pairs", () => {
    const current = new Map<number, string>([
      [30, "int"],
      [10, "str"],
      [20, "dex"],
      [40, "dex"],
    ]);
    const next = distributeTravelAttrs([30, 10, 20, 40], current, { str: 2, dex: 1, int: 1 });
    expect(next).toEqual([
      [10, "str"],
      [20, "dex"],
      [30, "int"],
      [40, "str"],
    ]);
    expect(countTravelAttrs(new Map(next))).toEqual({ str: 2, dex: 1, int: 1 });
  });
});

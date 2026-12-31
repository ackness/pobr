import { describe, expect, test } from "bun:test";
import {
  MAX_ANNOTATION_LENGTH,
  annotatedNodeIds,
  annotationKey,
  consumePendingNotesTarget,
  countAnnotations,
  groupAnnotations,
  isValidAnnotationKey,
  isValidAnnotationMap,
  normalizeAnnotations,
  parseAnnotationKey,
  setAnnotationEntry,
  setPendingNotesTarget,
} from "./annotations";

describe("contextual element annotations helpers", () => {
  test("builds and parses canonical annotation keys for all 4 element kinds", () => {
    expect(annotationKey("passive", 12345)).toBe("passive:12345");
    expect(annotationKey("jewel", 32763)).toBe("jewel:32763");
    expect(annotationKey("slot", "weapon1")).toBe("slot:weapon1");
    expect(annotationKey("skill", "grp_1")).toBe("skill:grp_1");

    expect(parseAnnotationKey("passive:12345")).toEqual({
      kind: "passive",
      id: "12345",
      numericId: 12345,
    });
    expect(parseAnnotationKey("jewel:32763")).toEqual({
      kind: "jewel",
      id: "32763",
      numericId: 32763,
    });
    expect(parseAnnotationKey("slot:helmet")).toEqual({
      kind: "slot",
      id: "helmet",
    });
    expect(parseAnnotationKey("skill:grp_main")).toEqual({
      kind: "skill",
      id: "grp_main",
    });
  });

  test("rejects malformed annotation keys and invalid maps", () => {
    for (const bad of [
      "",
      "passive:",
      "passive:0",
      "passive:-5",
      "passive:abc",
      "jewel:1.5",
      "slot:nonexistent",
      "skill:",
      "skill:   ",
      "skill:bad\nline",
      "unknown:1",
      "__proto__:1",
    ]) {
      expect(parseAnnotationKey(bad), bad).toBeNull();
      expect(isValidAnnotationKey(bad), bad).toBe(false);
    }

    expect(isValidAnnotationMap(undefined)).toBe(true);
    expect(isValidAnnotationMap({})).toBe(true);
    expect(isValidAnnotationMap({ "passive:10": "Good node", "slot:ring1": "Cap res" })).toBe(true);
    expect(isValidAnnotationMap(null)).toBe(false);
    expect(isValidAnnotationMap([])).toBe(false);
    expect(isValidAnnotationMap({ "bad:1": "nope" })).toBe(false);
    expect(isValidAnnotationMap({ "passive:10": 123 })).toBe(false);
    expect(isValidAnnotationMap({ "passive:10": "a".repeat(MAX_ANNOTATION_LENGTH + 1) })).toBe(false);
  });

  test("normalizes annotations by trimming, dropping empty entries, and clamping length", () => {
    const oversized = `  ${"x".repeat(MAX_ANNOTATION_LENGTH + 50)}  `;
    const normalized = normalizeAnnotations({
      "passive:42": "  Pick early  ",
      "slot:helmet": "   ",
      "slot:invalid": "dropped",
      "jewel:99": 123,
      "skill:grp_1": oversized,
    });
    expect(normalized["passive:42"]).toBe("Pick early");
    expect(normalized["slot:helmet"]).toBeUndefined();
    expect(normalized["slot:invalid"]).toBeUndefined();
    expect(normalized["jewel:99"]).toBeUndefined();
    expect(normalized["skill:grp_1"]).toHaveLength(MAX_ANNOTATION_LENGTH);
  });

  test("setAnnotationEntry adds, updates, deletes, and preserves reference on no-op", () => {
    const empty = {};
    expect(setAnnotationEntry(empty, "passive:10", "   ")).toBe(empty);

    const added = setAnnotationEntry(empty, "passive:10", "  Core keystone  ");
    expect(added).toEqual({ "passive:10": "Core keystone" });
    expect(setAnnotationEntry(added, "passive:10", "Core keystone")).toBe(added);

    const updated = setAnnotationEntry(added, "passive:10", "Updated tip");
    expect(updated).toEqual({ "passive:10": "Updated tip" });

    const cleared = setAnnotationEntry(updated, "passive:10", "   ");
    expect(cleared).toEqual({});

    expect(setAnnotationEntry(added, "invalid:key", "ignored")).toBe(added);
  });

  test("groupAnnotations, countAnnotations, and annotatedNodeIds organize entries cleanly", () => {
    const map = {
      "passive:200": "Second passive",
      "passive:10": "First passive",
      "jewel:50": "Time-Lost Diamond here",
      "slot:boots": "Move speed priority",
      "slot:weapon1": "High phys DPS",
      "skill:grp_b": "Utility curse",
      "skill:grp_a": "Main clear skill",
      "slot:ring1": "   ",
    };

    const grouped = groupAnnotations(map);
    expect(grouped.passive.map((e) => e.numericId)).toEqual([10, 200]);
    expect(grouped.jewel.map((e) => e.numericId)).toEqual([50]);
    expect(grouped.slot.map((e) => e.id)).toEqual(["weapon1", "boots"]);
    expect(grouped.skill.map((e) => e.id)).toEqual(["grp_a", "grp_b"]);

    expect(countAnnotations(map)).toBe(7);
    expect([...annotatedNodeIds(map)].sort((a, b) => a - b)).toEqual([10, 50, 200]);
  });

  test("pending notes target handoff consumes once", () => {
    setPendingNotesTarget("slot:amulet");
    expect(consumePendingNotesTarget()).toBe("slot:amulet");
    expect(consumePendingNotesTarget()).toBeNull();
  });
});

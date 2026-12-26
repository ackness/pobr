import { expect, test } from "bun:test";
import { isAllocatablePlannerNode, isSameTreePlane, isVisibleTreeNode } from "./passiveGraph";
import type { UiPassiveNode } from "./types";

test("tree rendering hides placeholders, quests and cross-plane edges", () => {
  const start: UiPassiveNode = { id: 1, key: "", kind: "class_start", name: "WARRIOR", x: 0, y: 0 };
  const blankAsc: UiPassiveNode = { ...start, id: 900, kind: "ascendancy_start", asc: "Marauder1", name: "" };
  const titan = { ...blankAsc, id: 901, asc: "Warrior1", name: "Titan" };
  const mainNode: UiPassiveNode = { ...start, id: 10, name: "Melee Damage", kind: "normal" };
  const rangerCross = { ...mainNode, id: 902, asc: "Ranger3" };
  expect(isVisibleTreeNode({ ...mainNode, id: 34570 }, null)).toBe(false);
  expect(isVisibleTreeNode(blankAsc, "")).toBe(false);
  expect(isVisibleTreeNode(titan, "")).toBe(false);
  expect(isVisibleTreeNode(rangerCross, "")).toBe(false);
  expect(isAllocatablePlannerNode(blankAsc, "Marauder1")).toBe(false);
  expect(isSameTreePlane(start, titan, "Warrior1")).toBe(false);
  expect(isSameTreePlane(mainNode, rangerCross, "Warrior1")).toBe(false);
  expect(isSameTreePlane(start, mainNode, "Warrior1")).toBe(true);
});

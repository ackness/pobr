import { expect, test } from "bun:test";
import { isAllocatablePlannerNode, isSameTreePlane, isVisibleTreeNode } from "./passiveGraph";
import type { UiPassiveNode } from "./types";
import { ASC_RADIUS, CELL_SIZE, treeLayout } from "../features/tree/treeLayout";

test("centering the ascendancy moves its hit targets, free start and links while keeping native jewel positions", () => {
  const start: UiPassiveNode = { id: 1, key: "start", kind: "ascendancy_start", name: "", asc: "A", x: 5000, y: -9000, out: [2] };
  const skill: UiPassiveNode = { ...start, id: 2, kind: "notable", name: "Skill", x: 5100, y: -8500, out: [1, 3] };
  const jewel: UiPassiveNode = { id: 3, key: "socket", kind: "jewel_socket", name: "Socket", x: 2500, y: -1000 };
  const { ascStart, edges, grid, passiveById } = treeLayout([start, skill, jewel], "A");
  const a = passiveById.get(1)!, b = passiveById.get(2)!;
  expect(ascStart).toBe(1);
  expect(a.x + b.x).toBeCloseTo(0);
  expect(a.y + b.y).toBeCloseTo(0);
  expect(Math.hypot(a.x, a.y)).toBeLessThan(ASC_RADIUS);
  expect(edges).toEqual([[a, b]]);
  expect(grid.get(`${Math.floor(a.x / CELL_SIZE)},${Math.floor(a.y / CELL_SIZE)}`)).toContain(a);
  expect(passiveById.get(3)).toBe(jewel);
  expect([start.x, start.y]).toEqual([5000, -9000]);
});

test("tree rendering hides placeholders, quests and cross-plane edges", () => {
  const start: UiPassiveNode = { id: 1, key: "", kind: "class_start", name: "WARRIOR", x: 0, y: 0 };
  const blankAsc: UiPassiveNode = { ...start, id: 900, kind: "ascendancy_start", asc: "Marauder1", name: "" };
  const titan = { ...blankAsc, id: 901, asc: "Warrior1", name: "Titan" };
  const mainNode: UiPassiveNode = { ...start, id: 10, name: "Melee Damage", kind: "normal", stats: ["+10%"] };
  const marker = { ...mainNode, id: 65353, name: "Banner Mastery", stats: [], out: [10] };
  expect(isVisibleTreeNode(marker, null)).toBe(false);
  expect(isSameTreePlane(mainNode, marker, null)).toBe(false);
  expect(isVisibleTreeNode({ ...marker, stats: ["+5"] }, null)).toBe(true);
  expect(isVisibleTreeNode({ ...marker, is_attr: true }, null)).toBe(true);
  expect(isVisibleTreeNode({ ...marker, kind: "jewel_socket" }, null)).toBe(true);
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

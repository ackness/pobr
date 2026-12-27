import { expect, test } from "bun:test";
import { jewelCircle, jewelCoverage } from "./jewelRadius";
import type { UiCatalog, UiPassiveNode } from "./types";

const socket: UiPassiveNode = {
  id: 1, kind: "jewel_socket", name: "Socket", key: "socket", x: 100, y: 170,
};
const keystone: UiPassiveNode = {
  ...socket, id: 2, kind: "keystone", name: "Avatar of Fire", x: 8000,
};

const catalog = (passives: UiPassiveNode[] = []) => ({
  passives,
  jewel_radii: {
    Small: [840, 672, 924], Medium: [966, 924, 1176], Large: [1092, 1176, 1428],
    MediumLarge: [1029, 1050, 1302], VeryLarge: [1260, 1386, 1638],
  },
}) satisfies Pick<UiCatalog, "passives" | "jewel_radii">;

test("radius text, upgrades and localized bases use current projected tree distances", () => {
  for (const [text, distance] of [
    ["Against the Darkness\nTime-Lost Diamond", 840],
    ["Timeless Jewel", 1260],
    ["永恒珠宝", 1260],
    ["永恆珠寶", 1260],
    ["Radius: Small\nUpgrades Radius to Medium", 966],
    ["失落的宝钻\n将范围升级为极大型", 1260],
    ["時迭鑽石\n升級範圍至大", 1092],
    ["普通宝钻", undefined],
    ["Only affects Passives in Medium Ring", 1176],
    ["From Nothing\nRadius: Small", undefined],
  ] as const) {
    expect(jewelCircle(socket, text, catalog())?.radius).toBe(distance);
  }
});

test("From Nothing follows only the selected, resolved keystone, independent of socket", () => {
  const text = [
    "Selected Variant: 2",
    "{variant:1}Passives in Radius of Mind Over Matter can be Allocated",
    "{variant:2}Passives in Radius of Avatar of Fire can be Allocated",
  ].join("\n");
  expect(jewelCircle(socket, text, catalog([keystone]))?.center).toBe(keystone);
  expect(jewelCircle(socket, text, catalog())).toBeUndefined();
  const maps = {
    "zh-CN": { entries: { "Avatar of Fire": "火之化身" }, monsters: {}, support_texts: {}, templates: {} },
    "zh-TW": null,
  };
  expect(jewelCircle(socket, "火之化身范围内的天赋可以在 未连结至天赋树的情况下配置", catalog([keystone]), maps)?.center).toBe(keystone);
});

test("coverage includes the boundary, separates allocated nodes and ignores other planes and rewards", () => {
  const small: UiPassiveNode = { ...socket, id: 3, kind: "normal", is_attr: true, x: 940 };
  const nodes: UiPassiveNode[] = [
    socket, small, { ...small, id: 4, x: 940.1 },
    { ...small, id: 5, kind: "notable" }, { ...small, id: 6, kind: "class_start" },
    { ...small, id: 7, asc: "Warrior1" }, { ...small, id: 34570 },
    { ...keystone, x: 50 }, { ...socket, id: 8 },
  ];
  expect(jewelCoverage(nodes, new Set([3, 5]), jewelCircle(socket, "Radius: Small", catalog(nodes))!)).toEqual({
    normal: { allocated: 1, total: 1 },
    notable: { allocated: 1, total: 1 },
    keystone: { allocated: 0, total: 1 },
  });
});

test("variable rings exclude the center and include both boundaries", () => {
  const ring = jewelCircle(socket, "只影响中大环形范围内的天赋", catalog())!;
  expect(ring.inner).toBe(1050);
  expect(ring.radius).toBe(1302);
  const nodes = [1049, 1050, 1302, 1303].map((distance, i) => ({
    ...keystone, id: i + 2, x: socket.x + distance,
  }));
  expect(jewelCoverage(nodes, new Set([2, 3]), ring).keystone).toEqual({ allocated: 1, total: 2 });
});

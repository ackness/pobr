import { expect, test } from "bun:test";
import { buildCatalogIndex } from "./catalog";
import { replaceJewel, swapJewels } from "./jewels";
import { createBlankBuild } from "./presets";
import { createBlankStage } from "./workspaceStore";
import { decodeRadiusJewelPaste, toEquippableJewel } from "../features/tree/jewelEval";
import {
  buildSocketTradeHandoff,
  consumeSocketTradeHandoff,
  sortSocketJewelMatches,
  writeSocketTradeHandoff,
  type FinderCandidate,
} from "../features/tree/socketJewelEval";
import { memoryStorage } from "../test/memoryStorage";
import { parseRawItemText } from "./pobXmlMeta";
import {
  aggregateAllocatedTreeStats,
  buildSocketLabelMap,
  classifyJewelFamily,
  computeRefundJewelImpact,
  filterSocketJewelCandidates,
  jewelCircle,
  jewelCoverage,
  jewelSocketLabel,
  mergeProtectedNodeIds,
  parseListingPriceLine,
  searchSocketsForJewel,
  searchSocketsForPassives,
  type SocketJewelCandidateInput,
} from "./jewelRadius";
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
    VerySmall: [600, 480, 660],
    Small: [840, 672, 924],
    MediumSmall: [900, 780, 1020],
    Medium: [966, 924, 1176],
    MediumLarge: [1029, 1050, 1302],
    Large: [1092, 1176, 1428],
    VeryLarge: [1260, 1386, 1638],
    Massive: [1500, 1500, 1800],
  },
}) satisfies Pick<UiCatalog, "passives" | "jewel_radii">;

test("radius text, upgrades and localized bases use current projected tree distances", () => {
  for (const [text, distance] of [
    ["Against the Darkness\nTime-Lost Diamond", 840],
    ["Timeless Jewel", 1260],
    ["永恒珠宝", 1260],
    ["永恆珠寶", 1260],
    ["Radius: Small\nUpgrades Radius to Medium", 966],
    ["Radius: Massive", 1500],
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

test("Baryanic Leylines expands non-unique jewel radius but leaves unique jewels unchanged", () => {
  const baryanic: UiPassiveNode = {
    id: 36891,
    kind: "notable",
    asc: "Chronomancer",
    name: "Baryanic Leylines",
    key: "baryanic_leylines",
    x: 0,
    y: 0,
    stats: ["Non-Unique Jewels have 40% increased Radius"],
  };
  const farNotable: UiPassiveNode = {
    id: 11366,
    kind: "notable",
    name: "Pure Power",
    key: "pure_power",
    x: socket.x + 1100,
    y: socket.y,
    stats: ["10% increased Lightning Damage"],
  };
  const nodes = [socket, baryanic, farNotable];
  const rareJewel = "Rarity: RARE\nTest Time-Lost\nTime-Lost Ruby\nRadius: Small";
  const uniqueJewel = "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: Small";

  const withoutBl = jewelCircle(socket, rareJewel, catalog(nodes), undefined, { allocated: new Set([1, 11366]) })!;
  expect(withoutBl.radius).toBe(840);
  expect(jewelCoverage(nodes, new Set([1, 11366]), withoutBl).notable.allocated).toBe(0);

  const withBl = jewelCircle(socket, rareJewel, catalog(nodes), undefined, { allocated: new Set([1, 11366, 36891]) })!;
  expect(withBl.radius).toBe(1176);
  expect(jewelCoverage(nodes, new Set([1, 11366, 36891]), withBl).notable.allocated).toBe(1);

  const uniqueWithBl = jewelCircle(socket, uniqueJewel, catalog(nodes), undefined, { allocated: new Set([1, 11366, 36891]) })!;
  expect(uniqueWithBl.radius).toBe(840);
  expect(jewelCoverage(nodes, new Set([1, 11366, 36891]), uniqueWithBl).notable.allocated).toBe(0);
});

test("jewelSocketLabel names sockets by nearest notable with deterministic tie-breaking and fallback", () => {
  const s1: UiPassiveNode = { id: 10, kind: "jewel_socket", name: "Jewel Socket", key: "s1", x: 0, y: 0 };
  const s2: UiPassiveNode = { id: 11, kind: "jewel_socket", name: "Jewel Socket", key: "s2", x: 5000, y: 0 };
  const tieHigh: UiPassiveNode = { id: 200, kind: "notable", name: "Beta Power", key: "b", x: 100, y: 0, stats: ["+10 Str"] };
  const tieLow: UiPassiveNode = { id: 150, kind: "notable", name: "Pure Power", key: "a", x: -100, y: 0, stats: ["+10 Int"] };
  const ascNotable: UiPassiveNode = { id: 50, kind: "notable", asc: "Oracle", name: "Asc Closer", key: "c", x: 1, y: 0, stats: ["+10 Int"] };

  const localized: Record<number, string> = { 150: "纯粹之力", 200: "贝塔之力" };
  const loc = (id: number) => localized[id] ?? `#${id}`;

  expect(jewelSocketLabel(s1, [s1, tieHigh, tieLow, ascNotable], (id) => (id === 150 ? "Pure Power" : "Beta Power"))).toBe(
    "Socket near Pure Power",
  );
  expect(jewelSocketLabel(s1, [s1, tieHigh, tieLow, ascNotable], loc, (name) => `靠近 ${name} 的珠宝孔`)).toBe(
    "靠近 纯粹之力 的珠宝孔",
  );
  expect(jewelSocketLabel(s2, [s2], loc)).toBe("#11");

  const map = buildSocketLabelMap([s1, s2, tieHigh, tieLow], (id) => (id === 150 ? "Pure Power" : "Beta Power"));
  expect(map.get(10)).toBe("Socket near Pure Power");
  expect(map.get(11)).toBe("Socket near Beta Power");
});

test("searchSocketsForJewel computes shortest paths, filters, weapon-set allocation, and affected scope", () => {
  const start: UiPassiveNode = { id: 100, kind: "class_start", name: "Start", key: "start", x: 0, y: 0, out: [101] };
  const sAlloc: UiPassiveNode = { id: 101, kind: "jewel_socket", name: "Jewel Socket", key: "s1", x: 0, y: 0, out: [100, 102, 103] };
  const nNear1: UiPassiveNode = { id: 102, kind: "notable", name: "Pure Power", key: "n1", x: 200, y: 0, stats: ["+10% Damage"], out: [101, 104] };
  const small1: UiPassiveNode = { id: 103, kind: "normal", name: "Small Int", key: "sm1", is_attr: true, x: -200, y: 0, out: [101] };
  const travel: UiPassiveNode = { id: 104, kind: "normal", name: "Travel", key: "tr", is_attr: true, x: 1200, y: 0, out: [102, 105] };
  const sReach: UiPassiveNode = { id: 105, kind: "jewel_socket", name: "Jewel Socket", key: "s2", x: 2400, y: 0, out: [104] };
  const nNear2: UiPassiveNode = { id: 106, kind: "notable", name: "Stormcharged", key: "n2", x: 2600, y: 0, stats: ["+20% Crit"], out: [107] };
  const nInactiveWs: UiPassiveNode = { id: 107, kind: "notable", name: "Weapon Swap Notable", key: "n3", x: 2500, y: 100, stats: ["+10% Speed"], out: [106] };
  const sUnreach: UiPassiveNode = { id: 108, kind: "jewel_socket", name: "Jewel Socket", key: "s3", x: 9000, y: 0, out: [109] };
  const nFar: UiPassiveNode = { id: 109, kind: "notable", name: "Far Notable", key: "n4", x: 9100, y: 0, stats: ["+5% Life"], out: [108] };

  const nodes = [start, sAlloc, nNear1, small1, travel, sReach, nNear2, nInactiveWs, sUnreach, nFar];
  const allocated = new Set([101, 102, 103, 106, 107]);
  const occupied = new Set([101]);
  const jewelText = [
    "Rarity: UNIQUE",
    "Against the Darkness",
    "Time-Lost Diamond",
    "Radius: Small",
    "Notable Passive Skills in Radius also grant 4% increased Maximum Life",
  ].join("\n");

  const result = searchSocketsForJewel({
    rawText: jewelText,
    catalog: catalog(nodes),
    allocated,
    occupiedSockets: occupied,
    sourceSocketId: 101,
    weaponSetNodes: [[], [107], []],
    activeWeaponSet: 1,
    startNode: 100,
    localizePassive: (id) => nodes.find((n) => n.id === id)?.name ?? `#${id}`,
  });

  expect(result.zeroCostMoves.map((m) => m.socket.id)).toEqual([101]);
  expect(result.pointCostMoves.map((m) => m.socket.id)).toEqual([105, 108]);

  const m101 = result.matches.find((m) => m.socket.id === 101)!;
  expect(m101.label).toBe("Socket near Pure Power");
  expect(m101.pointCost).toBe(0);
  expect(m101.inCircleIds.sort()).toEqual([102, 103]);
  expect(m101.allocatedIds.sort()).toEqual([102, 103]);
  // Notable-only jewel affects only notable 102, not small passive 103.
  expect(m101.affectedIds).toEqual([102]);

  const m105 = result.matches.find((m) => m.socket.id === 105)!;
  expect(m105.path).toEqual([104, 105]);
  expect(m105.pointCost).toBe(2);
  // Node 107 is exclusive to Weapon Set 2, so active Weapon Set 1 counts only 106 as allocated/affected.
  expect(m105.inCircleIds.sort()).toEqual([106, 107]);
  expect(m105.allocatedIds).toEqual([106]);
  expect(m105.affectedIds).toEqual([106]);

  const m108 = result.matches.find((m) => m.socket.id === 108)!;
  expect(m108.reachable).toBe(false);
  expect(m108.pointCost).toBeNull();

  const reachableBudget2 = searchSocketsForJewel({
    rawText: jewelText,
    catalog: catalog(nodes),
    allocated,
    occupiedSockets: occupied,
    filter: "reachable",
    maxPoints: 2,
    startNode: 100,
  });
  expect(reachableBudget2.matches.map((m) => m.socket.id)).toEqual([101, 105]);

  const emptyOnly = searchSocketsForJewel({
    rawText: jewelText,
    catalog: catalog(nodes),
    allocated,
    occupiedSockets: occupied,
    filter: "empty",
    maxPoints: 2,
    startNode: 100,
  });
  expect(emptyOnly.matches.map((m) => m.socket.id)).toEqual([105]);
});

test("searchSocketsForPassives filters by localized required/excluded passives and min allocated counts", () => {
  const s1: UiPassiveNode = { id: 1, kind: "jewel_socket", name: "Socket", key: "s1", x: 0, y: 0, out: [10] };
  const s2: UiPassiveNode = { id: 2, kind: "jewel_socket", name: "Socket", key: "s2", x: 3000, y: 0, out: [20] };
  const p10: UiPassiveNode = { id: 10, kind: "notable", name: "Pure Power", key: "p10", x: 200, y: 0, stats: ["+10% Lightning"], out: [1] };
  const p11: UiPassiveNode = { id: 11, kind: "notable", name: "Lightning Quick", key: "p11", x: -200, y: 0, stats: ["+8% Cast Speed"], out: [1] };
  const p12: UiPassiveNode = { id: 12, kind: "normal", name: "Small Int", key: "p12", is_attr: true, x: 0, y: 200, out: [1] };
  const p20: UiPassiveNode = { id: 20, kind: "notable", name: "Pure Power", key: "p20", x: 3200, y: 0, stats: ["+10% Lightning"], out: [2] };
  const p21: UiPassiveNode = { id: 21, kind: "keystone", name: "Chaos Inoculation", key: "p21", x: 3300, y: 0, stats: ["Maximum Life becomes 1"], out: [2] };

  const nodes = [s1, s2, p10, p11, p12, p20, p21];
  const locMap: Record<number, string> = {
    10: "纯粹之力",
    11: "雷电迅捷",
    12: "智慧",
    20: "纯粹之力",
    21: "异灵之体",
  };
  const localize = (id: number) => locMap[id] ?? `#${id}`;

  const matches = searchSocketsForPassives({
    catalog: catalog(nodes),
    allocated: new Set([1, 10, 11, 12, 20, 21]),
    radiusSize: "Small",
    requiredPassives: ["纯粹之力"],
    excludedPassives: ["异灵之体"],
    minAllocatedNotable: 2,
    minAllocatedNormal: 1,
    localizePassive: localize,
  });

  expect(matches.map((m) => m.socket.id)).toEqual([1]);
  expect(matches[0]!.matchedRequired.map((n) => n.name)).toEqual(["纯粹之力"]);
  expect(matches[0]!.allocatedNotables.map((n) => n.id)).toEqual([10, 11]);
  expect(matches[0]!.allocatedNormals.map((n) => n.id)).toEqual([12]);

  const byId = searchSocketsForPassives({
    catalog: catalog(nodes),
    allocated: new Set([1, 2, 10, 20, 21]),
    radiusSize: "Small",
    requiredPassives: [21],
    minAllocatedKeystone: 1,
    localizePassive: localize,
  });
  expect(byId.map((m) => m.socket.id)).toEqual([2]);
  expect(byId[0]!.allocatedKeystones.map((n) => n.name)).toEqual(["异灵之体"]);
});

test("From Nothing search centers on keystone and includes unallocated passives in affectedIds", () => {
  const s1: UiPassiveNode = { id: 1, kind: "jewel_socket", name: "Socket", key: "s1", x: 0, y: 0, out: [3] };
  const nNearKs: UiPassiveNode = { id: 3, kind: "notable", name: "Near Fire", key: "nf", x: 8200, y: 170, stats: ["+15% Fire"], out: [1] };
  const nodes = [s1, keystone, nNearKs];
  const res = searchSocketsForJewel({
    rawText: "From Nothing\nPassives in Radius of Avatar of Fire can be Allocated without being connected to your tree",
    catalog: catalog(nodes),
    allocated: new Set([1]),
    occupiedSockets: new Set(),
    localizePassive: (id) => nodes.find((n) => n.id === id)?.name ?? `#${id}`,
  });
  expect(res.keystoneCentered).toBe(true);
  expect(res.matches).toHaveLength(1);
  expect(res.matches[0]!.circle.center.id).toBe(keystone.id);
  expect(res.matches[0]!.inCircleIds).toEqual([3]);
  expect(res.matches[0]!.allocatedIds).toEqual([]);
  expect(res.matches[0]!.affectedIds).toEqual([3]);
});

test("aggregateAllocatedTreeStats groups modifier lines by category with occurrence counts", () => {
  const nodes: UiPassiveNode[] = [
    { id: 1, kind: "class_start", name: "Start", key: "s", x: 0, y: 0, stats: ["Should Ignore"] },
    { id: 2, kind: "normal", name: "Attr 1", key: "a1", is_attr: true, x: 10, y: 0 },
    { id: 3, kind: "normal", name: "Attr 2", key: "a2", is_attr: true, x: 20, y: 0 },
    { id: 4, kind: "notable", name: "N1", key: "n1", x: 30, y: 0, stats: ["10% increased Spell Damage", "+15% to Fire Resistance"] },
    { id: 5, kind: "notable", name: "N2", key: "n2", x: 40, y: 0, stats: ["10% increased Spell Damage", "8% increased Cast Speed"] },
    { id: 6, kind: "notable", name: "Unallocated", key: "n3", x: 50, y: 0, stats: ["99% increased Damage"] },
    { id: 34570, kind: "normal", name: "Quest Reward", key: "q", x: 60, y: 0, stats: ["+20 to Maximum Life"] },
  ];

  const groups = aggregateAllocatedTreeStats({
    passives: nodes,
    allocated: new Set([1, 2, 3, 4, 5, 34570]),
    attributeChoices: [[2, "int"], [3, "int"]],
  });

  const byCategory = new Map(groups.map((g) => [g.category, g]));
  expect(byCategory.get("attributes")?.lines).toEqual([
    { raw: "+5 to Intelligence", text: "+5 to Intelligence", count: 2, category: "attributes", nodeIds: [2, 3] },
  ]);
  expect(byCategory.get("offence")?.lines[0]).toMatchObject({
    raw: "10% increased Spell Damage",
    count: 2,
    nodeIds: [4, 5],
  });
  expect(byCategory.get("resistances")?.lines[0]?.raw).toBe("+15% to Fire Resistance");
  expect(byCategory.get("speed")?.lines[0]?.raw).toBe("8% increased Cast Speed");
  expect(byCategory.has("life_es_mana")).toBe(false);
});

test("searchSocketsForJewel preserves unscaled baseRadius under Baryanic Leylines and recognizes unique CN headers", () => {
  const s1: UiPassiveNode = { id: 1, kind: "jewel_socket", name: "Socket", key: "s1", x: 0, y: 0, out: [2] };
  const baryanic: UiPassiveNode = {
    id: 2,
    kind: "notable",
    name: "Baryanic Leylines",
    key: "bl",
    x: 100,
    y: 0,
    stats: ["Non-Unique Jewels have 40% increased Radius"],
    out: [1],
  };
  const cat = catalog([s1, baryanic]);
  const res = searchSocketsForJewel({
    rawText: "Rarity: RARE\nTime-Lost Ruby\nRadius: Small\nNotable Passive Skills in Radius also grant +10 to Strength",
    catalog: cat,
    allocated: new Set([1, 2]),
    occupiedSockets: new Set(),
    localizePassive: (id) => (id === 2 ? "Baryanic Leylines" : `#${id}`),
  });
  expect(res.radius).toBeCloseTo(1176, 5);
  expect(res.baseRadius).toBe(840);

  // Chinese 独特 / RELIC rarity header is treated as unique (no Baryanic Leylines scaling).
  const uniqueCn = searchSocketsForJewel({
    rawText: "稀 有 度: 独特\n神秘珠宝\n半径: 小\n范围内核心天赋额外提供 +10 力量",
    catalog: cat,
    allocated: new Set([1, 2]),
    occupiedSockets: new Set(),
    localizePassive: (id) => `#${id}`,
  });
  expect(uniqueCn.radius).toBe(840);
  expect(uniqueCn.baseRadius).toBe(840);
});

test("decodeRadiusJewelPaste does not count resolved radius grants as omitted and cleans unsupported on unequip", async () => {
  const decoded = await decodeRadiusJewelPaste(
    "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: Large\nImplicits: 0\nNotable Passive Skills in Radius also grant +10 to Strength\nSmall Passive Skills in Radius also grant +4 to Intelligence",
    10,
    1300,
    "en",
    null,
    () => "",
    async (text) =>
      text.split("\n").filter(Boolean).map((line) => ({
        line,
        status: "resolved" as const,
        slots: [{ stat_id: line.includes("Strength") ? "base_strength" : "base_intelligence", value: 10 }],
      })),
  );
  expect(decoded.grants).toHaveLength(2);
  expect(decoded.omitted).toBe(0);

  // Time-Lost effect stats move into grants and display radius change is stripped.
  const sapphire = "Metadata/Items/Jewels/JewelRadiusInt";
  const effectDecoded = await decodeRadiusJewelPaste(
    "Rarity: RARE\nStorm Heart\nTime-Lost Sapphire\nRadius: Small\nImplicits: 0\nUpgrades Radius to Medium\nNotable Passive Skills in Radius have 12% increased Effect",
    10,
    840,
    "en",
    buildCatalogIndex({
      meta: { schema_version: 1, game_patch: "test", realm: "international", facts_sha256: "" },
      bases: [{ name: "Time-Lost Sapphire", id: sapphire, slot_group: "jewel", drop_level: 1 }],
      classes: [], skills: [], minions: [], passives: [],
    }),
    () => "",
    async () => [
      { line: "Upgrades Radius to Medium", status: "resolved", slots: [{ stat_id: "local_jewel_display_radius_change", value: 1 }] },
      { line: "Notable Passive Skills in Radius have 12% increased Effect", status: "resolved", slots: [{ stat_id: "local_jewel_notable_passive_in_radius_effect_+%", value: 12 }] },
    ],
  );
  expect(effectDecoded.packet.slots).toEqual([]);
  expect(effectDecoded.packet.provenance.entity_id).toBe(sapphire);
  expect(effectDecoded.grants).toEqual([[840, true, "local_jewel_notable_passive_in_radius_effect_+%", 12]]);

  // If a radius jewel has a genuinely unresolved line and empty packet slots, unequipping cleans import_unsupported.
  const equippable = toEquippableJewel({ ...decoded, omitted: 1 });
  const stage = createBlankStage(createBlankBuild("Witch"), "Stage 1");
  const equipped = replaceJewel(stage, 10, equippable.item, equippable.packet, equippable.omitted);
  expect(equipped.build.import_unsupported).toHaveLength(1);
  const removed = replaceJewel(equipped, 10);
  expect(removed.build.import_unsupported).toEqual([]);

  // swapJewels still moves payload-only sockets even when jewelSocketItemIds[from] is absent.
  const rawStage = {
    ...stage,
    jewelSocketItemIds: {},
    build: {
      ...stage.build,
      radius_jewel_grants: [[10, 840, true, "base_strength", 10] as [number, number, boolean, string, number]],
    },
  };
  const moved = swapJewels(rawStage, 10, 20);
  expect(moved.build.radius_jewel_grants).toEqual([[20, 840, true, "base_strength", 10]]);
});

test("Socket -> Jewels candidate filtering handles family, radius/ring, mod+roll, price, Baryanic Leylines and From Nothing", () => {
  const baryanic: UiPassiveNode = {
    id: 36891,
    kind: "notable",
    asc: "Chronomancer",
    name: "Baryanic Leylines",
    key: "bl",
    x: 0,
    y: 0,
    stats: ["Non-Unique Jewels have 40% increased Radius"],
  };
  const nearNotable: UiPassiveNode = {
    id: 10,
    kind: "notable",
    name: "Pure Power",
    key: "pp",
    x: socket.x + 400,
    y: socket.y,
    stats: ["+10% Lightning Damage"],
  };
  const baryanicNotable: UiPassiveNode = {
    id: 11,
    kind: "notable",
    name: "Stormcharged",
    key: "sc",
    x: socket.x + 1100,
    y: socket.y,
    stats: ["+20% Crit"],
  };
  const nearKeystoneNotable: UiPassiveNode = {
    id: 12,
    kind: "notable",
    name: "Fire Mastery",
    key: "fm",
    x: keystone.x + 200,
    y: keystone.y,
    stats: ["+15% Fire Damage"],
  };
  const nodes = [socket, keystone, baryanic, nearNotable, baryanicNotable, nearKeystoneNotable];
  const cat = catalog(nodes);
  const allocated = new Set([socket.id, baryanic.id, nearNotable.id, baryanicNotable.id]);

  const candidates: SocketJewelCandidateInput[] = [
    {
      id: "tl-rare",
      source: "vault",
      title: "Foe Spark",
      baseName: "Time-Lost Ruby",
      rawText: "Rarity: RARE\nFoe Spark\nTime-Lost Ruby\nRadius: Small\nNotable Passive Skills in Radius have 12% increased Effect",
      modLines: ["Notable Passive Skills in Radius have 12% increased Effect"],
      isUnique: false,
    },
    {
      id: "atd-cheap",
      source: "paste",
      title: "Against the Darkness",
      baseName: "Time-Lost Diamond",
      rawText: "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: Small\nNotable Passive Skills in Radius also grant 4% increased Maximum Life",
      modLines: ["Notable Passive Skills in Radius also grant 4% increased Maximum Life"],
      isUnique: true,
      price: { amount: 3, currency: "divine" },
    },
    {
      id: "atd-expensive",
      source: "paste",
      title: "Against the Darkness",
      baseName: "Time-Lost Diamond",
      rawText: "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: Small\nNotable Passive Skills in Radius also grant 8% increased Maximum Life",
      modLines: ["Notable Passive Skills in Radius also grant 8% increased Maximum Life"],
      isUnique: true,
      price: { amount: 25, currency: "divine" },
    },
    {
      id: "cm-ring",
      source: "paste",
      title: "Controlled Metamorphosis",
      baseName: "Diamond",
      rawText: "Rarity: UNIQUE\nControlled Metamorphosis\nDiamond\nOnly affects Passives in Medium Ring",
      modLines: ["Only affects Passives in Medium Ring"],
      isUnique: true,
      price: { amount: 5, currency: "exalted" },
    },
    {
      id: "fn-aof",
      source: "vault",
      title: "From Nothing",
      baseName: "Diamond",
      rawText: "Rarity: UNIQUE\nFrom Nothing\nDiamond\nPassives in Radius of Avatar of Fire can be Allocated without being connected to your tree",
      modLines: ["Passives in Radius of Avatar of Fire can be Allocated without being connected to your tree"],
      isUnique: true,
    },
    {
      id: "std-ruby",
      source: "vault",
      title: "Viper Heart",
      baseName: "Ruby",
      rawText: "Rarity: RARE\nViper Heart\nRuby\n15% increased Maximum Life\n+12% to Fire Resistance",
      modLines: ["15% increased Maximum Life", "+12% to Fire Resistance"],
      isUnique: false,
    },
  ];

  expect(classifyJewelFamily(candidates[0]!.rawText, candidates[0]!.baseName, candidates[0]!.title)).toBe("time_lost");
  expect(classifyJewelFamily(candidates[1]!.rawText, candidates[1]!.baseName, candidates[1]!.title)).toBe("against_the_darkness");
  expect(classifyJewelFamily(candidates[3]!.rawText, candidates[3]!.baseName, candidates[3]!.title)).toBe("controlled_metamorphosis");
  expect(classifyJewelFamily("Rarity: UNIQUE\n可控变形\n宝钻", "宝钻", "可控变形")).toBe("controlled_metamorphosis");
  expect(classifyJewelFamily(candidates[4]!.rawText, candidates[4]!.baseName, candidates[4]!.title)).toBe("from_nothing");
  expect(classifyJewelFamily("Rarity: UNIQUE\n從無到有\n鑽石", "鑽石", "從無到有")).toBe("from_nothing");
  expect(classifyJewelFamily(candidates[5]!.rawText, candidates[5]!.baseName, candidates[5]!.title)).toBe("ruby");
  expect(parseListingPriceLine("Rarity: RARE\nRuby\nNote: ~price 4.5 divine")).toEqual({ amount: 4.5, currency: "divine" });

  // Base / family filter
  const onlyRuby = filterSocketJewelCandidates({
    socket, candidates, catalog: cat, allocated, filters: { family: "ruby" },
  });
  expect(onlyRuby.map((m) => m.candidate.id)).toEqual(["std-ruby"]);

  // Ring filter
  const onlyRing = filterSocketJewelCandidates({
    socket, candidates, catalog: cat, allocated, filters: { radius: "ring" },
  });
  expect(onlyRing.map((m) => m.candidate.id)).toEqual(["cm-ring"]);
  expect(onlyRing[0]!.circle?.inner).toBe(924);

  // Mod text + min roll + max price (vault jewels are never excluded by maxPrice)
  const lifeHighAffordable = filterSocketJewelCandidates({
    socket,
    candidates,
    catalog: cat,
    allocated,
    filters: { modQuery: "Maximum Life", minRoll: 4, maxPrice: 10, priceCurrency: "divine" },
  });
  expect(lifeHighAffordable.map((m) => m.candidate.id)).toEqual(["atd-cheap", "std-ruby"]);

  // Higher minRoll excludes atd-cheap (4%) while keeping std-ruby (15%)
  const lifeMin10 = filterSocketJewelCandidates({
    socket,
    candidates,
    catalog: cat,
    allocated,
    filters: { modQuery: "maximum life", minRoll: 10, maxPrice: 10 },
  });
  expect(lifeMin10.map((m) => m.candidate.id)).toEqual(["std-ruby"]);

  // Unpriced pasted listings must NOT bypass maxPrice or specific priceCurrency, and mixed currencies never mix under maxPrice with currency="any"
  const unpricedAndMixed: SocketJewelCandidateInput[] = [
    ...candidates,
    {
      id: "unpriced-paste",
      source: "paste",
      title: "Unpriced Ruby",
      baseName: "Ruby",
      rawText: "Rarity: RARE\nUnpriced Ruby\nRuby\n10% increased Maximum Life",
      modLines: ["10% increased Maximum Life"],
      isUnique: false,
    },
    {
      id: "chaos-paste",
      source: "paste",
      title: "Cheap Chaos Ruby",
      baseName: "Ruby",
      rawText: "Rarity: RARE\nCheap Chaos Ruby\nRuby\n10% increased Maximum Life",
      modLines: ["10% increased Maximum Life"],
      isUnique: false,
      price: { amount: 2, currency: "chaos" },
    },
  ];
  const divOnly = filterSocketJewelCandidates({
    socket,
    candidates: unpricedAndMixed,
    catalog: cat,
    allocated,
    filters: { maxPrice: 5, priceCurrency: "divine" },
  });
  expect(divOnly.filter((m) => m.candidate.source === "paste").map((m) => m.candidate.id)).toEqual(["atd-cheap"]);

  const currencyOnly = filterSocketJewelCandidates({
    socket,
    candidates: unpricedAndMixed,
    catalog: cat,
    allocated,
    filters: { priceCurrency: "chaos" },
  });
  expect(currencyOnly.filter((m) => m.candidate.source === "paste").map((m) => m.candidate.id)).toEqual(["chaos-paste"]);

  const mixedAnyCurrencyMax = filterSocketJewelCandidates({
    socket,
    candidates: unpricedAndMixed,
    catalog: cat,
    allocated,
    filters: { maxPrice: 5, priceCurrency: "any" },
  });
  expect(mixedAnyCurrencyMax.filter((m) => m.candidate.source === "paste")).toEqual([]);

  // Baryanic Leylines expands non-unique Time-Lost Ruby to cover baryanicNotable (1100), preserving baseRadius=840
  const tlMatch = filterSocketJewelCandidates({
    socket, candidates, catalog: cat, allocated, filters: { family: "time_lost" },
  })[0]!;
  expect(tlMatch.circle?.radius).toBe(1176);
  expect(tlMatch.baseRadius).toBe(840);
  expect(tlMatch.allocatedNotables.map((n) => n.id)).toEqual([10, 11]);

  // From Nothing centers on Avatar of Fire and affects nearKeystoneNotable
  const fnMatch = filterSocketJewelCandidates({
    socket, candidates, catalog: cat, allocated, filters: { family: "from_nothing" },
  })[0]!;
  expect(fnMatch.circle?.keystoneCentered).toBe(true);
  expect(fnMatch.circle?.center.id).toBe(keystone.id);
  expect(fnMatch.affectedIds).toEqual([12]);
});

test("computeRefundJewelImpact detects covered nodes, socket removal, Baryanic Leylines shrink, and protected node exclusion", () => {
  const baryanic: UiPassiveNode = {
    id: 36891,
    kind: "notable",
    asc: "Chronomancer",
    name: "Baryanic Leylines",
    key: "bl",
    x: 0,
    y: 0,
    stats: ["Non-Unique Jewels have 40% increased Radius"],
  };
  const insideNotable: UiPassiveNode = {
    id: 10,
    kind: "notable",
    name: "Pure Power",
    key: "pp",
    x: socket.x + 300,
    y: socket.y,
    stats: ["+10% Damage"],
  };
  const insideSmall: UiPassiveNode = {
    id: 11,
    kind: "normal",
    name: "Small Str",
    key: "ss",
    x: socket.x + 250,
    y: socket.y,
    stats: ["+5 Str"],
  };
  const outerBaryanicNotable: UiPassiveNode = {
    id: 12,
    kind: "notable",
    name: "Far Power",
    key: "fp",
    x: socket.x + 1100,
    y: socket.y,
    stats: ["+12% Damage"],
  };
  const outsideNotable: UiPassiveNode = {
    id: 99,
    kind: "notable",
    name: "Distant Notable",
    key: "dn",
    x: socket.x + 5000,
    y: socket.y,
    stats: ["+10% Armour"],
  };
  const nodes = [socket, baryanic, insideNotable, insideSmall, outerBaryanicNotable, outsideNotable];
  const cat = catalog(nodes);
  const allocated = new Set([socket.id, baryanic.id, 10, 11, 12, 99]);

  const atdRaw =
    "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: Small\nNotable Passive Skills in Radius also grant 4% increased Maximum Life";
  const atdCircle = jewelCircle(socket, atdRaw, cat, undefined, { allocated, isUnique: true })!;
  const equippedAtd = [{ socketId: socket.id, name: "Against the Darkness", circle: atdCircle, rawText: atdRaw }];

  // Normal refund outside radius produces no impact
  expect(
    computeRefundJewelImpact({
      removedIds: [99],
      passives: nodes,
      allocated,
      equippedRadiusJewels: equippedAtd,
      jewelRadii: cat.jewel_radii,
    }),
  ).toEqual([]);

  // Refunding a small passive inside a notable-only jewel produces no impact
  expect(
    computeRefundJewelImpact({
      removedIds: [11],
      passives: nodes,
      allocated,
      equippedRadiusJewels: equippedAtd,
      jewelRadii: cat.jewel_radii,
    }),
  ).toEqual([]);

  // Refunding a covered notable warns with jewel name & -1 covered node
  const notableImpact = computeRefundJewelImpact({
    removedIds: [10],
    passives: nodes,
    allocated,
    equippedRadiusJewels: equippedAtd,
    jewelRadii: cat.jewel_radii,
  });
  expect(notableImpact).toEqual([
    {
      socketId: socket.id,
      jewelName: "Against the Darkness",
      droppedNodeIds: [10],
      droppedNotables: 1,
      droppedNormals: 0,
      droppedKeystones: 0,
      socketRemoved: false,
      radiusShrunk: false,
    },
  ]);

  // Refunding Baryanic Leylines shrinks non-unique Time-Lost jewel and drops outerBaryanicNotable
  const rareRaw =
    "Rarity: RARE\nFoe Spark\nTime-Lost Ruby\nRadius: Small\nNotable Passive Skills in Radius have 12% increased Effect";
  const rareCircle = jewelCircle(socket, rareRaw, cat, undefined, { allocated, isUnique: false })!;
  const shrinkImpact = computeRefundJewelImpact({
    removedIds: [baryanic.id],
    passives: nodes,
    allocated,
    equippedRadiusJewels: [{ socketId: socket.id, name: "Foe Spark", circle: rareCircle, rawText: rareRaw }],
    jewelRadii: cat.jewel_radii,
  });
  expect(shrinkImpact).toHaveLength(1);
  expect(shrinkImpact[0]).toMatchObject({
    jewelName: "Foe Spark",
    droppedNodeIds: [12],
    droppedNotables: 1,
    radiusShrunk: true,
    socketRemoved: false,
  });

  // Protected node merging deduplicates and sorts socket + manual protected IDs
  const mergedProtected = mergeProtectedNodeIds([socket.id], [10, 99, socket.id]);
  expect(mergedProtected).toEqual([1, 10, 99]);
});

test("sortSocketJewelMatches isolates currencies without mixing and hands off supported filters to Trade", () => {
  const makeMatch = (
    id: string,
    source: "vault" | "paste",
    price?: { amount: number; currency: string },
  ) => {
    const raw = `Rarity: RARE\n${id}\nRuby`;
    const candidate: FinderCandidate = {
      id,
      source,
      item: parseRawItemText(id, raw),
      title: id,
      baseName: "Ruby",
      rawText: raw,
      modLines: [],
      isUnique: false,
      price,
    };
    return {
      candidate,
      family: "ruby" as const,
      circle: null,
      baseRadius: 0,
      scope: null,
      affectedIds: [],
      allocatedNotables: [],
      affectedNodes: [],
      counts: null,
    };
  };

  const matches = [
    makeMatch("unpriced", "paste"),
    makeMatch("cheap-div", "paste", { amount: 1, currency: "divine" }),
    makeMatch("chaos-10", "paste", { amount: 10, currency: "chaos" }),
    makeMatch("chaos-2", "paste", { amount: 2, currency: "chaos" }),
    makeMatch("owned-vault", "vault"),
  ];

  // Dominant currency is chaos (2 listings vs 1 divine): vault first, then chaos ascending, then divine grouped separately, then unpriced last.
  const byChaos = sortSocketJewelMatches(matches, new Map(), "price");
  expect(byChaos.activeCurrency).toBe("chaos");
  expect(byChaos.sorted.map((m) => m.candidate.id)).toEqual([
    "owned-vault",
    "chaos-2",
    "chaos-10",
    "cheap-div",
    "unpriced",
  ]);

  // Explicitly selecting divine isolates divine first without mixing chaos ahead of it.
  const byDivine = sortSocketJewelMatches(matches, new Map(), "price", "divine");
  expect(byDivine.activeCurrency).toBe("divine");
  expect(byDivine.sorted.map((m) => m.candidate.id)).toEqual([
    "owned-vault",
    "cheap-div",
    "chaos-2",
    "chaos-10",
    "unpriced",
  ]);

  // Socket -> Trade one-shot handoff carries supported filters and clears after consumption.
  const storage = memoryStorage();
  const handoff = buildSocketTradeHandoff({
    socketId: 42,
    family: "time_lost",
    radius: "Large",
    maxPrice: "5",
    priceCurrency: "divine",
  });
  writeSocketTradeHandoff(handoff, storage);
  expect(consumeSocketTradeHandoff(42, storage)).toEqual({
    socketId: 42,
    jewelFamily: "time_lost",
    jewelRadius: "Large",
    maxPrice: "5",
    currency: "divine",
  });
  expect(consumeSocketTradeHandoff(42, storage)).toBeNull();
});

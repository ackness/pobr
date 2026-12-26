import type { DisplayLocaleMaps } from "./catalog";
import { cleanPoeMarkup } from "./format";
import { isAllocatablePlannerNode } from "./passiveGraph";
import type { UiPassiveNode } from "./types";

export interface JewelCircle {
  socketId: number;
  center: UiPassiveNode;
  radius: number;
  inner?: number;
}

// Display distances in the 1.0.1.2.2 tree coordinate system. The named bands
// come from PassiveJewelRadii and GameConstants.PassiveTreeJewelDistanceMultiplier.
const radii = { small: 840, medium: 966, large: 1092, veryLarge: 1260 };

// Variable rings listed from the smallest to the largest. Distances are
// already in canvas units, just like the named radii above.
const bands = [
  [/very small|极小|極小/i, 546, 798],
  [/small|小型|小/i, 672, 924],
  [/medium-small|中小|中至小/i, 798, 1050],
  [/medium|中型|中/i, 924, 1176],
  [/medium-large|中大|中至大/i, 1050, 1302],
  [/large|大型|大/i, 1176, 1428],
  [/very\s+large|极大|極大/i, 1386, 1638],
  [/massive|巨大/i, 1512, 1764],
] as const;

function namedRadius(label: string) {
  if (/^(very\s+large|极大|極大|非常大)/i.test(label)) return radii.veryLarge;
  if (/^(large|大)/i.test(label)) return radii.large;
  if (/^(medium|中)/i.test(label)) return radii.medium;
  if (/^(small|小)/i.test(label)) return radii.small;
  return undefined;
}

export function jewelCircle(
  socket: UiPassiveNode,
  raw: string,
  nodes: readonly UiPassiveNode[],
  translations?: DisplayLocaleMaps,
): JewelCircle | undefined {
  if (socket.asc || socket.kind !== "jewel_socket") return;
  const variant = /^Selected Variant:\s*(\d+)/im.exec(raw)?.[1];
  const text = cleanPoeMarkup(raw).split(/\r?\n/).filter((line) => {
    const variants = /\{variant:([\d,]+)\}/i.exec(line)?.[1];
    return !variants || variants.split(",").includes(variant ?? "1");
  }).join("\n").replace(/\{[^}]+\}/g, "");
  const keystone = (
    /Passives in Radius of (.+?) can be Allocated/i.exec(text)?.[1] ??
    /^(.+?)\s*(?:范围内的天赋|範圍內的天賦)(?:可以|无需|無需)/m.exec(text)?.[1] ??
    /^範圍(.+?)內的天賦可以/m.exec(text)?.[1]
  )?.trim();
  if (keystone) {
    // From Nothing is centered on the named keystone, independent of socket position.
    const center = nodes.find((n) => !n.asc && n.kind === "keystone" &&
      [n.name, translations?.["zh-CN"]?.entries[n.name], translations?.["zh-TW"]?.entries[n.name]]
        .some((name) => name && cleanPoeMarkup(name).toLowerCase() === keystone.toLowerCase()));
    return center ? { socketId: socket.id, center, radius: radii.small } : undefined;
  }
  if (/From Nothing|无根之源/i.test(text)) return;
  const ring = /Only affects Passives in (.+?) Ring/i.exec(text)?.[1]
    ?? /只影响(.+?)环形范围内的天赋/.exec(text)?.[1]
    ?? /只會影響(.+?)範圍內的天賦/.exec(text)?.[1];
  if (ring) {
    const band = bands.find(([pattern]) => pattern.exec(ring)?.[0] === ring);
    return band ? { socketId: socket.id, center: socket, inner: band[1], radius: band[2] } : undefined;
  }

  const label = /(?:Upgrades Radius to |将范围升级为|升級範圍至|將範圍升級至)(.+)/i.exec(text)?.[1]
    ?? /^(?:Radius|半径|半徑|范围|範圍)[:：]\s*(.+)/im.exec(text)?.[1];
  const radius = label ? namedRadius(label.trim()) :
    /Timeless Jewel|永恒珠宝|永恆珠寶/i.test(text) ? radii.veryLarge :
    /Against the Darkness|抗衡黑暗|力抗黑暗|Time-Lost (?:Ruby|Diamond|Sapphire|Emerald)|失落的(?:红玉|蓝玉|宝钻|翡翠)|時迭(?:紅寶石|藍寶石|鑽石|綠寶石)/i.test(text)
      ? radii.small : undefined;
  return radius ? { socketId: socket.id, center: socket, radius } : undefined;
}

export function jewelCoverage(
  nodes: readonly UiPassiveNode[],
  allocated: ReadonlySet<number>,
  { center, radius, inner = 0 }: JewelCircle,
) {
  const counts = {
    notable: { allocated: 0, total: 0 },
    normal: { allocated: 0, total: 0 },
    keystone: { allocated: 0, total: 0 },
  };
  for (const node of nodes) {
    if (node.id === center.id || node.asc ||
        (node.kind !== "normal" && node.kind !== "notable" && node.kind !== "keystone") ||
        !isAllocatablePlannerNode(node, null)) continue;
    const distance = Math.hypot(node.x - center.x, node.y - center.y);
    if (distance < inner || distance > radius) continue;
    const count = counts[node.kind];
    count.total++;
    if (allocated.has(node.id)) count.allocated++;
  }
  return counts;
}

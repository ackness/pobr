import type { DisplayLocaleMaps } from "./catalog";
import { cleanPoeMarkup } from "./format";
import { isAllocatablePlannerNode } from "./passiveGraph";
import type { UiCatalog, UiPassiveNode } from "./types";

export interface JewelCircle {
  socketId: number;
  center: UiPassiveNode;
  radius: number;
  inner?: number;
}

const sizes = [
  ["VerySmall", /^(?:very small|极小|極小)/i],
  ["Small", /^(?:small|小)/i],
  ["MediumSmall", /^(?:medium-small|中小|中至小)/i],
  ["MediumLarge", /^(?:medium-large|中大|中至大)/i],
  ["Medium", /^(?:medium|中)/i],
  ["VeryLarge", /^(?:very\s+large|极大|極大|非常大)/i],
  ["Massive", /^(?:massive|巨大)/i],
  ["Large", /^(?:large|大)/i],
] as const;

export function jewelCircle(
  socket: UiPassiveNode,
  raw: string,
  { passives: nodes, jewel_radii: radii }: Pick<UiCatalog, "passives" | "jewel_radii">,
  translations?: DisplayLocaleMaps,
): JewelCircle | undefined {
  if (!radii || socket.asc || socket.kind !== "jewel_socket") return;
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
    return center && radii.Small ? { socketId: socket.id, center, radius: radii.Small[0] } : undefined;
  }
  if (/From Nothing|无根之源/i.test(text)) return;
  const ring = /Only affects Passives in (.+?) Ring/i.exec(text)?.[1]
    ?? /只影响(.+?)环形范围内的天赋/.exec(text)?.[1]
    ?? /只會影響(.+?)範圍內的天賦/.exec(text)?.[1];
  const label = ring ?? /(?:Upgrades Radius to |将范围升级为|升級範圍至|將範圍升級至)(.+)/i.exec(text)?.[1]
    ?? /^(?:Radius|半径|半徑|范围|範圍)[:：]\s*(.+)/im.exec(text)?.[1];
  const size = label ? sizes.find(([, pattern]) => pattern.test(label.trim()))?.[0] :
    /Timeless Jewel|永恒珠宝|永恆珠寶/i.test(text) ? "VeryLarge" :
    /Against the Darkness|抗衡黑暗|力抗黑暗|Time-Lost (?:Ruby|Diamond|Sapphire|Emerald)|失落的(?:红玉|蓝玉|宝钻|翡翠)|時迭(?:紅寶石|藍寶石|鑽石|綠寶石)/i.test(text)
      ? "Small" : undefined;
  if (!size || !radii[size]) return;
  const [radius, inner, outer] = radii[size];
  return { socketId: socket.id, center: socket, ...(ring ? { inner, radius: outer } : { radius }) };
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

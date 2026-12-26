import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  findScopedPassivePath,
  isSameTreePlane,
  isVisibleTreeNode,
} from "../../engine/passivePlanner";
import type { JewelCircle } from "../../engine/jewelRadius";
import type { TreePreview } from "./TreeOptimizer";
import type { UiPassiveNode } from "../../engine/types";
import {
  getSheetImage,
  resolveTreeFrame,
  resolveTreeIcon,
  useArtManifest,
  useArtSheetRevision,
} from "../../lib/artAtlas";

export interface TreeCameraCommand {
  seq: number;
  kind: "fitBuild" | "reset" | "focusNode" | "focusAsc";
  nodeId?: number;
  radius?: number;
}

export type TreeWeaponViewMode = "all" | "shared" | 1 | 2 | 3;

/** Colorblind-safe (Okabe-Ito + luminance + dash pattern) encoding for PoE2 Weapon Sets 1/2/3. */
export const WEAPON_SET_STYLES: Record<
  1 | 2 | 3,
  {
    color: string;
    glow: string;
    dash: readonly number[];
    minScreenDash: readonly number[];
    svgDash?: string;
  }
> = {
  1: { color: "#38bdf8", glow: "rgba(56, 189, 248, 0.32)", dash: [], minScreenDash: [] },
  2: {
    color: "#fb923c",
    glow: "rgba(251, 146, 60, 0.32)",
    dash: [46, 32],
    minScreenDash: [8, 5.5],
    svgDash: "5 3",
  },
  3: {
    color: "#f8fafc",
    glow: "rgba(248, 250, 252, 0.34)",
    dash: [18, 28],
    minScreenDash: [3.2, 5],
    svgDash: "2 2.5",
  },
};

export interface TreeHoverState {
  node: UiPassiveNode;
  path: number[];
  x: number;
  y: number;
}

/** Resolves exact PoE2 background sprite key for class (`Class0`) or ascendancy (`Druid1` -> `classDruid:Class1`, `Witch3b` -> `classWitch:Class4`). */
function resolveAscBackgroundKey(
  className: string | undefined,
  ascId: string | null | undefined,
): string | null {
  if (!ascId) return null;
  if (ascId === "Witch3b") return "classWitch:Class4";
  const m = /^([A-Za-z]+)(\d+)$/.exec(ascId);
  if (m) return `class${m[1]}:Class${m[2]}`;
  if (className) return `class${className}:Class1`;
  return null;
}

interface TreeCanvasProps {
  nodes: readonly UiPassiveNode[];
  passiveById: ReadonlyMap<number, UiPassiveNode>;
  allocated: ReadonlySet<number>;
  attrChoiceMap: ReadonlyMap<number, string>;
  searchMatches: ReadonlySet<number>;
  powerScores: ReadonlyMap<number, number>;
  topPowerRanks?: ReadonlyMap<number, number>;
  preview: TreePreview | null;
  circles: ReadonlyMap<number, JewelCircle>;
  comparison: JewelCircle | null;
  weaponSetNodes?: readonly [readonly number[], readonly number[], readonly number[]];
  weaponViewMode?: TreeWeaponViewMode;
  exclusiveOnly?: boolean;
  filledJewelSockets?: ReadonlySet<number>;
  attrBadges?: readonly [string, string, string];
  className?: string;
  activeAscId?: string | null;
  startNode?: number;
  cameraCmd: TreeCameraCommand;
  onToggleNode: (node: UiPassiveNode, path: number[]) => void;
  onSelectSpecial?: (node: UiPassiveNode) => void;
  onHoverChange: (hover: TreeHoverState | null) => void;
}

const CELL_SIZE = 450;

function nodeRadius(kind: UiPassiveNode["kind"]): number {
  switch (kind) {
    case "class_start":
      return 84;
    case "keystone":
      return 64;
    case "notable":
      return 48;
    case "ascendancy_start":
      return 46;
    case "jewel_socket":
      return 44;
    default:
      return 28;
  }
}

export function TreeCanvas({
  nodes,
  passiveById,
  allocated,
  attrChoiceMap,
  searchMatches,
  powerScores,
  topPowerRanks,
  preview,
  circles,
  comparison,
  weaponSetNodes,
  weaponViewMode = "all",
  exclusiveOnly = false,
  filledJewelSockets,
  attrBadges = ["S", "D", "I"],
  className,
  activeAscId,
  startNode,
  cameraCmd,
  onToggleNode,
  onSelectSpecial,
  onHoverChange,
}: TreeCanvasProps) {
  const manifest = useArtManifest();
  const sheetRev = useArtSheetRevision();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const [size, setSize] = useState({ w: 960, h: 680 });
  const cameraRef = useRef({ x: 0, y: 0, scale: 0.065 });
  const dragRef = useRef<{
    active: boolean;
    moved: boolean;
    startX: number;
    startY: number;
    camX: number;
    camY: number;
  }>({ active: false, moved: false, startX: 0, startY: 0, camX: 0, camY: 0 });
  const hoverNodeRef = useRef<UiPassiveNode | null>(null);
  const hoverPathRef = useRef<number[]>([]);
  const [drawTick, setDrawTick] = useState(0);

  const plannedSet = useMemo(() => new Set(preview?.added), [preview]);
  const refunded = useMemo(() => new Set(preview?.removed), [preview]);
  const animation = useRef(0);

  // Weapon-set visibility lens (all / shared / 1 / 2 / 3 + exclusiveOnly)
  const weaponView = useMemo(() => {
    const allOwner = new Map<number, 1 | 2 | 3>();
    const visibleOwner = new Map<number, 1 | 2 | 3>();
    const lists = weaponSetNodes ?? [[], [], []];
    ([1, 2, 3] as const).forEach((set) => {
      for (const id of lists[set - 1] ?? []) allOwner.set(id, set);
    });
    const visibleSets: Array<1 | 2 | 3> =
      weaponViewMode === "shared"
        ? []
        : weaponViewMode === "all"
          ? [1, 2, 3]
          : [weaponViewMode];
    for (const set of visibleSets) {
      for (const id of lists[set - 1] ?? []) visibleOwner.set(id, set);
    }
    const showShared = weaponViewMode === "shared" || !exclusiveOnly;
    const dimShared =
      showShared && weaponViewMode !== "shared" && visibleOwner.size > 0;
    const visibleAllocated = new Set<number>();
    if (showShared) {
      for (const id of allocated) {
        if (!allOwner.has(id)) visibleAllocated.add(id);
      }
    }
    for (const id of visibleOwner.keys()) {
      visibleAllocated.add(id);
    }
    return { allOwner, visibleOwner, visibleAllocated, dimShared, showShared };
  }, [allocated, weaponSetNodes, weaponViewMode, exclusiveOnly]);

  // Filter strictly to visible main-tree + selected-ascendancy nodes & same-plane edges (ZERO spiderweb lines!)
  const graph = useMemo(() => {
    const visibleNodes: UiPassiveNode[] = [];
    const edges: Array<[UiPassiveNode, UiPassiveNode]> = [];
    const grid = new Map<string, UiPassiveNode[]>();
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    let ascMinX = Infinity;
    let ascMaxX = -Infinity;
    let ascMinY = Infinity;
    let ascMaxY = -Infinity;

    for (const n of nodes) {
      if (!isVisibleTreeNode(n, activeAscId)) continue;
      visibleNodes.push(n);

      // Include BOTH main tree and active ascendancy in overall tree bounds so reset/initial view
      // displays the circular Ascendancy Medallion alongside the main passive tree (matching pobr.win).
      if (n.x < minX) minX = n.x;
      if (n.x > maxX) maxX = n.x;
      if (n.y < minY) minY = n.y;
      if (n.y > maxY) maxY = n.y;

      if (n.asc) {
        if (n.x < ascMinX) ascMinX = n.x;
        if (n.x > ascMaxX) ascMaxX = n.x;
        if (n.y < ascMinY) ascMinY = n.y;
        if (n.y > ascMaxY) ascMaxY = n.y;
      }

      const key = `${Math.floor(n.x / CELL_SIZE)},${Math.floor(n.y / CELL_SIZE)}`;
      const bucket = grid.get(key);
      if (bucket) bucket.push(n);
      else grid.set(key, [n]);

      if (n.out) {
        for (const toId of n.out) {
          if (n.id < toId) {
            const target = passiveById.get(toId);
            if (target && isSameTreePlane(n, target, activeAscId)) {
              edges.push([n, target]);
            }
          }
        }
      }
    }

    const ascBounds = Number.isFinite(ascMinX)
      ? {
          minX: ascMinX,
          maxX: ascMaxX,
          minY: ascMinY,
          maxY: ascMaxY,
          cx: (ascMinX + ascMaxX) / 2,
          cy: (ascMinY + ascMaxY) / 2,
          radius: Math.max(ascMaxX - ascMinX, ascMaxY - ascMinY) * 0.62,
        }
      : null;

    return {
      visibleNodes,
      edges,
      grid,
      ascBounds,
      bounds: {
        minX: Number.isFinite(minX) ? minX : -8000,
        maxX: Number.isFinite(maxX) ? maxX : 8000,
        minY: Number.isFinite(minY) ? minY : -8000,
        maxY: Number.isFinite(maxY) ? maxY : 8000,
      },
    };
  }, [nodes, passiveById, activeAscId]);

  const canAllocate = useMemo(() => {
    const set = new Set<number>();
    const addAdj = (node: UiPassiveNode) => {
      if (!node.out) return;
      for (const o of node.out) {
        const target = passiveById.get(o);
        if (target && !allocated.has(o) && isSameTreePlane(node, target, activeAscId)) {
          set.add(o);
        }
      }
    };
    for (const id of allocated) {
      const n = passiveById.get(id);
      if (n) addAdj(n);
    }
    if (activeAscId) {
      for (const n of graph.visibleNodes) {
        if (n.asc === activeAscId && n.kind === "ascendancy_start") {
          addAdj(n);
        }
      }
    }
    if (set.size === 0 && startNode) set.add(startNode);
    return set;
  }, [allocated, passiveById, startNode, activeAscId, graph.visibleNodes]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 0 && rect.height > 0) {
        setSize({ w: Math.round(rect.width), h: Math.round(rect.height) });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const { w, h } = size;
    if (cameraCmd.kind === "focusNode" && cameraCmd.nodeId !== undefined) {
      const node = passiveById.get(cameraCmd.nodeId);
      if (node) {
        const from = cameraRef.current;
        const scale = cameraCmd.radius
          ? Math.max(0.025, Math.min(0.35, (w - 48) / (2 * cameraCmd.radius), (h - 220) / (2 * cameraCmd.radius)))
          : Math.max(from.scale, 0.2);
        const start = performance.now();
        const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        const move = (now: number) => {
          const t = reduced ? 1 : Math.min(1, Math.max(0, (now - start) / 300));
          const eased = 1 - (1 - t) ** 3;
          cameraRef.current = {
            x: from.x + (node.x - from.x) * eased,
            y: from.y + (node.y - from.y) * eased,
            scale: from.scale + (scale - from.scale) * eased,
          };
          setDrawTick((tick) => tick + 1);
          if (t < 1) animation.current = requestAnimationFrame(move);
        };
        move(start);
        return () => cancelAnimationFrame(animation.current);
      }
      return;
    }

    if (cameraCmd.kind === "focusAsc" && graph.ascBounds) {
      const ab = graph.ascBounds;
      const spanX = Math.max(1200, ab.maxX - ab.minX + 900);
      const spanY = Math.max(1200, ab.maxY - ab.minY + 900);
      cameraRef.current = {
        x: ab.cx,
        y: ab.cy,
        scale: Math.min(w / spanX, h / spanY, 0.26),
      };
      setDrawTick((t) => t + 1);
      return;
    }

    if (cameraCmd.kind === "fitBuild") {
      const pts: UiPassiveNode[] = [];
      for (const id of allocated) {
        const n = passiveById.get(id);
        if (n && isVisibleTreeNode(n, activeAscId)) pts.push(n);
      }
      if (pts.length === 0 && startNode) {
        const s = passiveById.get(startNode);
        if (s) pts.push(s);
      }
      if (pts.length > 0) {
        let minX = Infinity;
        let maxX = -Infinity;
        let minY = Infinity;
        let maxY = -Infinity;
        for (const p of pts) {
          if (p.x < minX) minX = p.x;
          if (p.x > maxX) maxX = p.x;
          if (p.y < minY) minY = p.y;
          if (p.y > maxY) maxY = p.y;
        }
        // Keep the selected ascendancy medallion visible alongside allocated nodes
        if (graph.ascBounds) {
          minX = Math.min(minX, graph.ascBounds.minX - 600);
          maxX = Math.max(maxX, graph.ascBounds.maxX + 600);
          minY = Math.min(minY, graph.ascBounds.minY - 600);
          maxY = Math.max(maxY, graph.ascBounds.maxY + 600);
        }
        const pad = pts.length === 1 ? 2600 : 1400;
        const spanX = Math.max(2400, maxX - minX + pad * 2);
        const spanY = Math.max(2400, maxY - minY + pad * 2);
        cameraRef.current = {
          x: (minX + maxX) / 2,
          y: (minY + maxY) / 2,
          scale: Math.max(0.025, Math.min(w / spanX, h / spanY, 0.24)),
        };
        setDrawTick((t) => t + 1);
        return;
      }
    }

    const b = graph.bounds;
    const spanX = Math.max(1, b.maxX - b.minX + 2200);
    const spanY = Math.max(1, b.maxY - b.minY + 2200);
    cameraRef.current = {
      x: (b.minX + b.maxX) / 2,
      y: (b.minY + b.maxY) / 2,
      scale: Math.min(w / spanX, h / spanY),
    };
    setDrawTick((t) => t + 1);
  }, [cameraCmd, graph.bounds, graph.ascBounds, allocated, passiveById, startNode, size, activeAscId]);

  // Native non-passive wheel zoom around cursor
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      cancelAnimationFrame(animation.current);
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;
      const cam = cameraRef.current;
      const worldX = (mx - rect.width / 2) / cam.scale + cam.x;
      const worldY = (my - rect.height / 2) / cam.scale + cam.y;
      const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
      const nextScale = Math.max(0.025, Math.min(0.65, cam.scale * factor));
      cameraRef.current = {
        scale: nextScale,
        x: worldX - (mx - rect.width / 2) / nextScale,
        y: worldY - (my - rect.height / 2) / nextScale,
      };
      setDrawTick((t) => t + 1);
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", onWheel);
  }, []);

  // Main Canvas2D render loop
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(size.w * dpr);
    canvas.height = Math.round(size.h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Deep obsidian PoE2 background
    const bgGrad = ctx.createRadialGradient(
      size.w * 0.5,
      size.h * 0.5,
      size.w * 0.08,
      size.w * 0.5,
      size.h * 0.5,
      Math.max(size.w, size.h) * 0.72,
    );
    bgGrad.addColorStop(0, "#14161a");
    bgGrad.addColorStop(1, "#0a0b0d");
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, size.w, size.h);

    const cam = cameraRef.current;
    const halfW = size.w / 2 / cam.scale;
    const halfH = size.h / 2 / cam.scale;
    const visMinX = cam.x - halfW - 350;
    const visMaxX = cam.x + halfW + 350;
    const visMinY = cam.y - halfH - 350;
    const visMaxY = cam.y + halfH + 350;

    ctx.save();
    ctx.translate(size.w / 2, size.h / 2);
    ctx.scale(cam.scale, cam.scale);
    ctx.translate(-cam.x, -cam.y);

    // 1. Center Class Portrait & MainCircle + Active Ascendancy Disc Art
    const bgs = manifest?.tree?.backgrounds;
    if (manifest && bgs) {
      const drawBgSprite = (
        key: string,
        cx: number,
        cy: number,
        diameter: number,
        alpha = 0.88,
      ) => {
        const frame = bgs[key];
        if (!frame) return;
        const img = getSheetImage(manifest, frame.sheet);
        if (!img) return;
        ctx.save();
        ctx.globalAlpha = alpha;
        ctx.drawImage(
          img,
          frame.x,
          frame.y,
          frame.w,
          frame.h,
          cx - diameter / 2,
          cy - diameter / 2,
          diameter,
          diameter,
        );
        ctx.restore();
      };

      // Circular center class portrait + MainCircle ring
      if (className) {
        const clsFrame = bgs[`class${className}:Class0`];
        if (clsFrame) {
          const img = getSheetImage(manifest, clsFrame.sheet);
          if (img) {
            ctx.save();
            ctx.globalAlpha = 0.88;
            ctx.beginPath();
            ctx.arc(0, 0, 1240, 0, Math.PI * 2);
            ctx.clip();
            ctx.drawImage(
              img,
              clsFrame.x,
              clsFrame.y,
              clsFrame.w,
              clsFrame.h,
              -1275,
              -1275,
              2550,
              2550,
            );
            ctx.restore();
          }
        }
      }
      drawBgSprite("MainCircle", 0, 0, 3100, 0.9);

      // Selected Ascendancy circular portrait medallion (clipped + vignette + antique gold rim)
      const ascKey = resolveAscBackgroundKey(className, activeAscId);
      if (graph.ascBounds && ascKey) {
        const ab = graph.ascBounds;
        const ar = Math.max(1550, ab.radius * 1.25);
        const ascFrame = bgs[ascKey];
        if (ascFrame) {
          const img = getSheetImage(manifest, ascFrame.sheet);
          if (img) {
            ctx.save();
            ctx.globalAlpha = 0.85;
            ctx.beginPath();
            ctx.arc(ab.cx, ab.cy, ar, 0, Math.PI * 2);
            ctx.clip();
            ctx.drawImage(
              img,
              ascFrame.x,
              ascFrame.y,
              ascFrame.w,
              ascFrame.h,
              ab.cx - ar * 1.06,
              ab.cy - ar * 1.06,
              ar * 2.12,
              ar * 2.12,
            );
            ctx.restore();
          }
        }
        // Subtle vignette + crisp gold medallion rim so the disc always reads clearly
        const vig = ctx.createRadialGradient(
          ab.cx,
          ab.cy,
          ar * 0.35,
          ab.cx,
          ab.cy,
          ar,
        );
        vig.addColorStop(0, "rgba(8, 10, 14, 0.14)");
        vig.addColorStop(1, "rgba(8, 10, 14, 0.58)");
        ctx.fillStyle = vig;
        ctx.beginPath();
        ctx.arc(ab.cx, ab.cy, ar, 0, Math.PI * 2);
        ctx.fill();

        ctx.strokeStyle = "rgba(216, 182, 111, 0.55)";
        ctx.lineWidth = Math.max(24, 2 / cam.scale);
        ctx.beginPath();
        ctx.arc(ab.cx, ab.cy, ar, 0, Math.PI * 2);
        ctx.stroke();
      }
    }

    const drawCircle = ({ center, radius, inner }: JewelCircle, hypothetical: boolean) => {
      ctx.save();
      ctx.beginPath();
      ctx.arc(center.x, center.y, radius, 0, Math.PI * 2);
      if (inner) {
        ctx.moveTo(center.x + inner, center.y);
        ctx.arc(center.x, center.y, inner, 0, Math.PI * 2, true);
      }
      ctx.fillStyle = hypothetical ? "rgba(255, 213, 115, .08)" : "rgba(167, 139, 250, .09)";
      ctx.fill();
      ctx.strokeStyle = hypothetical ? "#ffd573" : "#b9a2ff";
      ctx.lineWidth = 1.7 / cam.scale;
      if (hypothetical) ctx.setLineDash([8 / cam.scale, 5 / cam.scale]);
      ctx.stroke();
      ctx.restore();
    };
    for (const area of circles.values()) drawCircle(area, false);
    if (comparison) drawCircle(comparison, true);

    // 2. Edges (main plane & active ascendancy plane only — ZERO spiderwebs!)
    const hoverPath = hoverPathRef.current;
    const hoverPathSet = new Set(hoverPath);
    // Exact preview edge keys along the shortest path (entry from allocated -> hoverPath[0], then consecutive pairs)
    const hoverEdgeKeys = new Set<string>();
    const edgeKey = (u: number, v: number) => (u < v ? `${u}:${v}` : `${v}:${u}`);
    if (hoverPath.length > 0) {
      const first = passiveById.get(hoverPath[0]!);
      if (first?.out) {
        const entry = first.out.find((oid) => allocated.has(oid));
        if (entry !== undefined) hoverEdgeKeys.add(edgeKey(entry, first.id));
      }
      for (let i = 0; i + 1 < hoverPath.length; i++) {
        hoverEdgeKeys.add(edgeKey(hoverPath[i]!, hoverPath[i + 1]!));
      }
    }
    const maxPower = Math.max(0.0001, ...powerScores.values());
    const invScale = 1 / Math.max(cam.scale, 0.01);

    ctx.lineCap = "round";
    for (const [a, b] of graph.edges) {
      if (
        (a.x < visMinX && b.x < visMinX) ||
        (a.x > visMaxX && b.x > visMaxX) ||
        (a.y < visMinY && b.y < visMinY) ||
        (a.y > visMaxY && b.y > visMaxY)
      ) {
        continue;
      }

      const bothVisAlloc =
        weaponView.visibleAllocated.has(a.id) &&
        weaponView.visibleAllocated.has(b.id);
      const ownerA = weaponView.visibleOwner.get(a.id);
      const ownerB = weaponView.visibleOwner.get(b.id);
      const crossSet =
        ownerA !== undefined && ownerB !== undefined && ownerA !== ownerB;
      const wsSet = !crossSet ? (ownerA ?? ownerB) : undefined;
      const onHover = hoverEdgeKeys.has(edgeKey(a.id, b.id));
      const onRefund = bothVisAlloc && (refunded.has(a.id) || refunded.has(b.id));
      const onPlan =
        !refunded.has(a.id) && !refunded.has(b.id) &&
        (plannedSet.has(a.id) || allocated.has(a.id)) &&
        (plannedSet.has(b.id) || allocated.has(b.id)) &&
        (plannedSet.has(a.id) || plannedSet.has(b.id));

      ctx.setLineDash([]);
      if (onHover) {
        // High-contrast cyan dashed preview path so new hover paths clearly separate from solid gold allocated lines
        ctx.strokeStyle = "#22d3ee";
        ctx.lineWidth = Math.max(17, 3.3 / cam.scale);
        ctx.lineCap = "butt";
        ctx.setLineDash([Math.max(30, 7 * invScale), Math.max(18, 4.5 * invScale)]);
      } else if (onRefund) {
        ctx.strokeStyle = "#ffb454";
        ctx.lineWidth = Math.max(14, 3 * invScale);
        ctx.setLineDash([6 * invScale, 5 * invScale]);
      } else if (onPlan) {
        ctx.strokeStyle = "#34d399";
        ctx.lineWidth = Math.max(15, 3.0 / cam.scale);
      } else if (bothVisAlloc && wsSet !== undefined) {
        const st = WEAPON_SET_STYLES[wsSet];
        ctx.strokeStyle = st.color;
        ctx.lineWidth = Math.max(16, 3.1 / cam.scale);
        if (st.dash.length > 0) {
          ctx.lineCap = "butt";
          ctx.setLineDash(
            st.dash.map((w, i) =>
              Math.max(w, (st.minScreenDash[i] ?? 0) * invScale),
            ),
          );
        }
      } else if (bothVisAlloc && !crossSet) {
        ctx.strokeStyle = weaponView.dimShared
          ? "rgba(216, 182, 111, 0.34)"
          : "#d8b66f";
        ctx.lineWidth = weaponView.dimShared
          ? Math.max(9, 1.6 / cam.scale)
          : Math.max(13, 2.5 / cam.scale);
      } else {
        ctx.strokeStyle = "rgba(126, 134, 152, 0.25)";
        ctx.lineWidth = Math.max(6, 1.0 / cam.scale);
      }

      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
      ctx.lineCap = "round";
    }
    ctx.setLineDash([]);

    // 3. Nodes
    const showIcons = cam.scale >= 0.045;
    for (const n of graph.visibleNodes) {
      if (n.x < visMinX || n.x > visMaxX || n.y < visMinY || n.y > visMaxY) {
        continue;
      }
      const r = nodeRadius(n.kind);
      const isRawAlloc = allocated.has(n.id);
      const wsOwner = weaponView.visibleOwner.get(n.id);
      const isAlloc = weaponView.visibleAllocated.has(n.id);
      const isDimShared =
        isAlloc && wsOwner === undefined && weaponView.dimShared;
      const isHiddenSet = isRawAlloc && !isAlloc;
      const isCan = canAllocate.has(n.id);
      const isHovered = hoverNodeRef.current?.id === n.id;
      const isOnHoverPath = hoverPathSet.has(n.id);
      const isOnPlan = plannedSet.has(n.id);
      const isMatched = searchMatches.size > 0 && searchMatches.has(n.id);
      const power = powerScores.get(n.id);
      const powerRank = topPowerRanks?.get(n.id);

      // Colorblind-safe Viridis/Cividis Node Power heatmap glow (Cyan-Blue -> Vivid Yellow, zero red-green!)
      if (power !== undefined && power > 0) {
        const norm = Math.min(1, power / maxPower);
        const hr = r * (1.85 + norm * 1.35);
        const hiColor =
          norm >= 0.65
            ? `rgba(253, 224, 71, ${0.38 + norm * 0.45})`
            : `rgba(56, 189, 248, ${0.28 + norm * 0.45})`;
        const grad = ctx.createRadialGradient(n.x, n.y, r * 0.35, n.x, n.y, hr);
        grad.addColorStop(0, hiColor);
        grad.addColorStop(1, "rgba(56, 189, 248, 0)");
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(n.x, n.y, hr, 0, Math.PI * 2);
        ctx.fill();

        ctx.strokeStyle = norm >= 0.65 ? "#fde047" : "#38bdf8";
        ctx.lineWidth = Math.max(11, (2.2 + norm * 1.4) / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * (1.28 + norm * 0.25), 0, Math.PI * 2);
        ctx.stroke();
      }

      // Colorblind-safe Weapon Set 1 / 2 / 3 node halo
      if (wsOwner !== undefined) {
        const st = WEAPON_SET_STYLES[wsOwner];
        ctx.fillStyle = st.glow;
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.72, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = st.color;
        ctx.lineWidth = Math.max(14, 2.8 / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.32, 0, Math.PI * 2);
        ctx.stroke();
      }

      // Filled Jewel Socket highlight ring
      if (n.kind === "jewel_socket" && filledJewelSockets?.has(n.id)) {
        ctx.strokeStyle = "#60a5fa";
        ctx.lineWidth = Math.max(12, 2.4 / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.36, 0, Math.PI * 2);
        ctx.stroke();
      }

      const isRefund = refunded.has(n.id);
      if (isOnPlan || isRefund) {
        ctx.save();
        ctx.strokeStyle = isRefund ? "#ffb454" : "#4cd6b5";
        if (isRefund) ctx.setLineDash([4 * invScale, 3 * invScale]);
        ctx.lineWidth = Math.max(14, 2.8 / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.48, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }

      // Search match halo
      if (isMatched) {
        ctx.strokeStyle = "#f2c86b";
        ctx.lineWidth = Math.max(16, 3.2 / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.7, 0, Math.PI * 2);
        ctx.stroke();
      }

      // Hover preview ring (distinct cyan for new preview path vs subtle white-gold on already-allocated node)
      if (isOnHoverPath) {
        ctx.fillStyle = "rgba(34, 211, 238, 0.24)";
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.68, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = isHovered ? "#67e8f9" : "#22d3ee";
        ctx.lineWidth = Math.max(14, 2.8 / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.4, 0, Math.PI * 2);
        ctx.stroke();
      } else if (isHovered) {
        ctx.strokeStyle = "#f8fafc";
        ctx.lineWidth = Math.max(12, 2.4 / cam.scale);
        ctx.beginPath();
        ctx.arc(n.x, n.y, r * 1.38, 0, Math.PI * 2);
        ctx.stroke();
      }

      // Node base fill
      ctx.fillStyle = isAlloc
        ? "#2a2315"
        : isOnHoverPath
          ? "#0d2a36"
          : isOnPlan
            ? "#132924"
            : isCan
              ? "#1f232c"
              : "#131519";
      ctx.beginPath();
      ctx.arc(n.x, n.y, r, 0, Math.PI * 2);
      ctx.fill();

      // WebP passive icon clipped to circle
      let drewIcon = false;
      if (showIcons && manifest && n.icon) {
        const iconFrame = resolveTreeIcon(manifest, n.icon, isAlloc || isCan || isOnPlan);
        if (iconFrame) {
          const img = getSheetImage(manifest, iconFrame.sheet);
          if (img) {
            ctx.save();
            ctx.beginPath();
            ctx.arc(n.x, n.y, r * 0.88, 0, Math.PI * 2);
            ctx.clip();
            ctx.drawImage(
              img,
              iconFrame.x,
              iconFrame.y,
              iconFrame.w,
              iconFrame.h,
              n.x - r * 0.9,
              n.y - r * 0.9,
              r * 1.8,
              r * 1.8,
            );
            ctx.restore();
            drewIcon = true;
          }
        }
      }

      // Ornamental WebP frame or clean crisp stroke fallback
      let drewFrame = false;
      if (showIcons && manifest) {
        const state = isAlloc ? "allocated" : isCan ? "can" : "unallocated";
        const frame = resolveTreeFrame(manifest, n.kind, state, Boolean(n.asc));
        if (frame) {
          const img = getSheetImage(manifest, frame.sheet);
          if (img) {
            const fd = r * (n.kind === "keystone" ? 2.5 : n.kind === "notable" ? 2.45 : 2.35);
            ctx.drawImage(
              img,
              frame.x,
              frame.y,
              frame.w,
              frame.h,
              n.x - fd / 2,
              n.y - fd / 2,
              fd,
              fd,
            );
            drewFrame = true;
          }
        }
      }

      if (!drewFrame) {
        ctx.strokeStyle =
          wsOwner !== undefined
            ? WEAPON_SET_STYLES[wsOwner].color
            : isAlloc
              ? isDimShared
                ? "rgba(216, 182, 111, 0.45)"
                : "#d8b66f"
              : isOnPlan
                ? "#38bdf8"
                : isHiddenSet
                  ? "rgba(120, 128, 145, 0.35)"
                  : isCan
                    ? "#9ba3b4"
                    : "#3e424c";
        ctx.lineWidth = wsOwner !== undefined || isAlloc || isOnPlan ? 9 : 5;
        ctx.beginPath();
        ctx.arc(n.x, n.y, r, 0, Math.PI * 2);
        ctx.stroke();
      }

      // Weapon-set numeric pill badge (`1` / `2` / `3`) so colorblind players identify sets without color
      if (wsOwner !== undefined) {
        const st = WEAPON_SET_STYLES[wsOwner];
        const br = Math.max(r * 0.55, 8.5 / cam.scale);
        const bx = n.x + r * 0.9;
        const by = n.y - r * 0.9;
        ctx.fillStyle = "#0a0c10";
        ctx.beginPath();
        ctx.arc(bx, by, br, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = st.color;
        ctx.lineWidth = Math.max(5, 1.4 / cam.scale);
        ctx.stroke();
        ctx.fillStyle = st.color;
        ctx.font = `bold ${Math.round(br * 1.25)}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(String(wsOwner), bx, by + br * 0.04);
      }

      // Top-5 heatmap rank badge (`#1`..`#5`) for colorblind-friendly power readability
      if (powerRank !== undefined && powerRank <= 5) {
        const br = Math.max(r * 0.58, 9.5 / cam.scale);
        const bx = n.x - r * 0.95;
        const by = n.y - r * 0.95;
        ctx.fillStyle = "#0b0d12";
        ctx.beginPath();
        ctx.arc(bx, by, br, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = "#fde047";
        ctx.lineWidth = Math.max(5, 1.5 / cam.scale);
        ctx.stroke();
        ctx.fillStyle = "#fde047";
        ctx.font = `bold ${Math.round(br * 1.05)}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(String(powerRank), bx, by + br * 0.04);
      }

      if (isOnPlan || isRefund) {
        const br = Math.max(7 * invScale, r * 0.5);
        const x = n.x + r;
        const y = n.y + r;
        ctx.fillStyle = isRefund ? "#ffb454" : "#4cd6b5";
        ctx.fillRect(x - br, y - br, br * 2, br * 2);
        ctx.fillStyle = "#101318";
        ctx.font = `bold ${br * 1.8}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(isRefund ? "−" : "+", x, y);
      }

      // Attribute node localized badge when zoomed in
      if (n.is_attr && isAlloc && cam.scale >= 0.08) {
        const ch = (attrChoiceMap.get(n.id) ?? "str").toLowerCase();
        const badgeText =
          ch === "dex"
            ? attrBadges[1]
            : ch === "int"
              ? attrBadges[2]
              : attrBadges[0];
        ctx.fillStyle =
          ch === "dex" ? "#6bc482" : ch === "int" ? "#75b9ef" : "#ef7a68";
        ctx.font = `bold ${Math.round(r * 0.92)}px sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(badgeText, n.x, n.y + (drewIcon ? r * 1.35 : 0));
      }
    }

    ctx.restore();
  }, [
    size,
    graph,
    manifest,
    sheetRev,
    allocated,
    canAllocate,
    attrChoiceMap,
    searchMatches,
    powerScores,
    topPowerRanks,
    plannedSet,
    refunded,
    circles,
    comparison,
    weaponView,
    filledJewelSockets,
    attrBadges,
    className,
    activeAscId,
    drawTick,
  ]);

  const hitTest = (clientX: number, clientY: number): UiPassiveNode | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const cam = cameraRef.current;
    const wx = (clientX - rect.left - rect.width / 2) / cam.scale + cam.x;
    const wy = (clientY - rect.top - rect.height / 2) / cam.scale + cam.y;
    const cx = Math.floor(wx / CELL_SIZE);
    const cy = Math.floor(wy / CELL_SIZE);

    let best: UiPassiveNode | null = null;
    let bestDist = Infinity;
    for (let dx = -1; dx <= 1; dx++) {
      for (let dy = -1; dy <= 1; dy++) {
        const bucket = graph.grid.get(`${cx + dx},${cy + dy}`);
        if (!bucket) continue;
        for (const n of bucket) {
          const r = Math.max(nodeRadius(n.kind) * 1.25, 16 / cam.scale);
          const d = Math.hypot(n.x - wx, n.y - wy);
          if (d <= r && d < bestDist) {
            best = n;
            bestDist = d;
          }
        }
      }
    }
    return best;
  };

  const handlePointerDown = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    cancelAnimationFrame(animation.current);
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      active: true,
      moved: false,
      startX: e.clientX,
      startY: e.clientY,
      camX: cameraRef.current.x,
      camY: cameraRef.current.y,
    };
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    if (drag.active) {
      const dx = e.clientX - drag.startX;
      const dy = e.clientY - drag.startY;
      if (Math.hypot(dx, dy) > 4) drag.moved = true;
      cameraRef.current = {
        ...cameraRef.current,
        x: drag.camX - dx / cameraRef.current.scale,
        y: drag.camY - dy / cameraRef.current.scale,
      };
      setDrawTick((t) => t + 1);
      return;
    }

    const hit = hitTest(e.clientX, e.clientY);
    if (hit?.id !== hoverNodeRef.current?.id) {
      hoverNodeRef.current = hit;
      if (hit && !allocated.has(hit.id) && hit.kind !== "class_start" && hit.kind !== "ascendancy_start") {
        hoverPathRef.current = findScopedPassivePath(
          passiveById,
          allocated,
          hit.id,
          activeAscId,
          startNode,
        );
      } else {
        hoverPathRef.current = [];
      }
      setDrawTick((t) => t + 1);
      if (hit) {
        const rect = e.currentTarget.getBoundingClientRect();
        onHoverChange({
          node: hit,
          path: hoverPathRef.current,
          x: e.clientX - rect.left,
          y: e.clientY - rect.top,
        });
      } else {
        onHoverChange(null);
      }
    }
  };

  const handlePointerUp = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    drag.active = false;
    if (drag.moved) return;

    const hit = hitTest(e.clientX, e.clientY);
    if (!hit) return;
    if (hit.kind === "class_start" || hit.kind === "ascendancy_start") return;

    if (allocated.has(hit.id) && (hit.is_attr || hit.kind === "jewel_socket")) {
      onSelectSpecial?.(hit);
      return;
    }
    const path = allocated.has(hit.id)
      ? [hit.id]
      : findScopedPassivePath(
          passiveById,
          allocated,
          hit.id,
          activeAscId,
          startNode,
        );
    onToggleNode(hit, path);
  };

  return (
    <div
      ref={containerRef}
      className="w-full h-full relative overflow-hidden select-none cursor-grab active:cursor-grabbing"
    >
      <canvas
        ref={canvasRef}
        className="block w-full h-full"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={() => {
          dragRef.current.active = false;
          if (hoverNodeRef.current) {
            hoverNodeRef.current = null;
            hoverPathRef.current = [];
            onHoverChange(null);
            setDrawTick((t) => t + 1);
          }
        }}
      />
    </div>
  );
}

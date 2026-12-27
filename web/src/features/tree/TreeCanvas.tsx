import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { isSameTreePlane } from "../../engine/passiveGraph";
import type { JewelCircle } from "../../engine/jewelRadius";
import type { TreePreview } from "./TreeOptimizer";
import type { UiClass, UiPassiveNode } from "../../engine/types";
import {
  getSheetImage,
  resolveTreeFrame,
  resolveTreeIcon,
  useArtManifest,
  useArtSheetRevision,
  type SpriteFrame,
} from "../../lib/artAtlas";

export type TreeCameraCommand =
  | { kind: "fitBuild" | "reset" | "focusAsc" }
  | { kind: "focusNode"; nodeId: number; radius?: number };

export const WEAPON_SETS = [1, 2, 3] as const;
type WeaponSet = (typeof WEAPON_SETS)[number];
export type TreeWeaponViewMode = "all" | "shared" | WeaponSet;

export const WEAPON_SET_STYLES: Record<
  WeaponSet,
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
  x: number;
  y: number;
}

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
  visibleNodes: readonly UiPassiveNode[];
  passiveById: ReadonlyMap<number, UiPassiveNode>;
  allocated: ReadonlySet<number>;
  paths?: Record<number, number[]>;
  hover: TreeHoverState | null;
  hoverPath: number[];
  attributeFor: (id: number) => { short: string; color: string };
  searchMatches: ReadonlySet<number>;
  heatmap?: { scores: ReadonlyMap<number, number>; ranks: ReadonlyMap<number, number> };
  preview: TreePreview | null;
  circles: ReadonlyMap<number, JewelCircle>;
  comparison: JewelCircle | null;
  weaponSetNodes: readonly [readonly number[], readonly number[], readonly number[]];
  weaponViewMode: TreeWeaponViewMode;
  exclusiveOnly: boolean;
  filledSockets: ReadonlyMap<number, unknown>;
  activeClass?: UiClass;
  activeAscId?: string;
  cameraCmd: TreeCameraCommand;
  onSelect: (node: UiPassiveNode) => void;
  onHoverChange: (hover: TreeHoverState | null) => void;
}

const CELL_SIZE = 450;

const radii: Record<UiPassiveNode["kind"], number> = {
  class_start: 84,
  keystone: 64,
  notable: 48,
  ascendancy_start: 46,
  jewel_socket: 44,
  normal: 28,
};

function bounds(
  nodes: readonly UiPassiveNode[],
  asc?: { minX: number; minY: number; maxX: number; maxY: number } | null,
) {
  // Fit the ascendancy medallion alongside the allocated nodes.
  let minX = asc ? asc.minX - 600 : Infinity;
  let minY = asc ? asc.minY - 600 : Infinity;
  let maxX = asc ? asc.maxX + 600 : -Infinity;
  let maxY = asc ? asc.maxY + 600 : -Infinity;
  for (const { x, y } of nodes) {
    minX = Math.min(minX, x);
    minY = Math.min(minY, y);
    maxX = Math.max(maxX, x);
    maxY = Math.max(maxY, y);
  }
  return {
    minX, minY, maxX, maxY,
    x: (minX + maxX) / 2,
    y: (minY + maxY) / 2,
    width: maxX - minX,
    height: maxY - minY,
  };
}

export function TreeCanvas({
  visibleNodes, passiveById, allocated, paths, hover, hoverPath, attributeFor, searchMatches,
  heatmap, preview, circles, comparison, weaponSetNodes, weaponViewMode,
  exclusiveOnly, filledSockets, activeClass, activeAscId, cameraCmd, onSelect, onHoverChange,
}: TreeCanvasProps) {
  const className = activeClass?.name;
  const startNode = activeClass?.start_node;
  const manifest = useArtManifest();
  const sheetRev = useArtSheetRevision();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const [size, setSize] = useState({ w: 960, h: 680 });
  const cameraRef = useRef({ x: 0, y: 0, scale: 0.065 });
  const manualView = useRef<TreeCameraCommand | null>(null);
  const dragRef = useRef<{
    pointerId: number;
    moved: boolean;
    startX: number;
    startY: number;
    camX: number;
    camY: number;
  } | null>(null);
  const [drawTick, setDrawTick] = useState(0);

  const plannedSet = useMemo(() => new Set(preview?.added), [preview]);
  const refunded = useMemo(() => new Set(preview?.removed), [preview]);
  const animation = useRef(0);

  const weaponView = useMemo(() => {
    const shared = weaponViewMode === "shared" || !exclusiveOnly;
    const visibleAllocated = new Set(shared ? allocated : []);
    const visibleOwner = new Map<number, WeaponSet>();
    for (const set of WEAPON_SETS) {
      for (const id of weaponSetNodes[set - 1]) {
        visibleAllocated.delete(id);
        if (weaponViewMode === "all" || weaponViewMode === set) visibleOwner.set(id, set);
      }
    }
    for (const id of visibleOwner.keys()) visibleAllocated.add(id);
    return { visibleOwner, visibleAllocated, dimShared: shared && visibleOwner.size > 0 };
  }, [allocated, weaponSetNodes, weaponViewMode, exclusiveOnly]);

  const graph = useMemo(() => {
    const edges: Array<[UiPassiveNode, UiPassiveNode]> = [];
    const grid = new Map<string, UiPassiveNode[]>();
    for (const n of visibleNodes) {
      const key = `${Math.floor(n.x / CELL_SIZE)},${Math.floor(n.y / CELL_SIZE)}`;
      const bucket = grid.get(key);
      if (bucket) bucket.push(n);
      else grid.set(key, [n]);

      for (const id of n.out ?? []) {
        if (id <= n.id) continue;
        const target = passiveById.get(id);
        if (target && isSameTreePlane(n, target, activeAscId)) edges.push([n, target]);
      }
    }
    const ascendancy = visibleNodes.filter((n) => n.asc);
    return {
      edges, grid,
      bounds: visibleNodes.length ? bounds(visibleNodes) : { x: 0, y: 0, width: 16000, height: 16000 },
      ascBounds: ascendancy.length ? bounds(ascendancy) : null,
    };
  }, [visibleNodes, passiveById, activeAscId]);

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
    // Panning or zooming overrides the last command until the player requests another view.
    if (manualView.current === cameraCmd) return;
    const { w, h } = size;
    if (cameraCmd.kind === "focusNode") {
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

    let { x, y, width, height } = graph.bounds;
    let scale = Math.min(w / (width + 2200), h / (height + 2200));
    if (cameraCmd.kind === "focusAsc" && graph.ascBounds) {
      ({ x, y, width, height } = graph.ascBounds);
      scale = Math.min(w / Math.max(1200, width + 900), h / Math.max(1200, height + 900), 0.26);
    } else if (cameraCmd.kind === "fitBuild") {
      const points = visibleNodes.filter((n) => allocated.has(n.id));
      const start = startNode && passiveById.get(startNode);
      if (!points.length && start) points.push(start);
      if (points.length) {
        ({ x, y, width, height } = bounds(points, graph.ascBounds));
        const padding = points.length === 1 ? 5200 : 2800;
        scale = Math.max(0.025, Math.min(w / (width + padding), h / (height + padding), 0.24));
      }
    }
    cameraRef.current = { x, y, scale };
    setDrawTick((t) => t + 1);
  }, [cameraCmd, graph, visibleNodes, allocated, passiveById, startNode, size]);

  // Native non-passive wheel zoom around cursor
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      manualView.current = cameraCmd;
      cancelAnimationFrame(animation.current);
      const rect = canvas.getBoundingClientRect();
      const cam = cameraRef.current;
      const scale = Math.max(0.025, Math.min(0.65, cam.scale * (e.deltaY < 0 ? 1.18 : 1 / 1.18)));
      const shift = 1 / cam.scale - 1 / scale;
      cameraRef.current = {
        scale,
        x: cam.x + (e.clientX - rect.left - rect.width / 2) * shift,
        y: cam.y + (e.clientY - rect.top - rect.height / 2) * shift,
      };
      setDrawTick((t) => t + 1);
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", onWheel);
  }, [cameraCmd]);

  const hoverEdges = useMemo(() => {
    const edges = new Map<number, number | undefined>();
    let previous = passiveById.get(hoverPath[0])?.out?.find((id) => allocated.has(id));
    for (const id of hoverPath) {
      edges.set(id, previous);
      previous = id;
    }
    return edges;
  }, [hoverPath, passiveById, allocated]);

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

    const circle = (x: number, y: number, radius: number) => {
      ctx.beginPath();
      ctx.arc(x, y, radius, 0, Math.PI * 2);
    };
    const fill = (node: UiPassiveNode, radius: number, color: string | CanvasGradient) => {
      ctx.fillStyle = color;
      circle(node.x, node.y, radius);
      ctx.fill();
    };
    const ring = (node: UiPassiveNode, radius: number, color: string, width: number) => {
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      circle(node.x, node.y, radius);
      ctx.stroke();
    };
    const sprite = (
      frame: SpriteFrame | null | undefined,
      x: number,
      y: number,
      diameter: number,
      clip?: number,
      alpha = 1,
    ) => {
      if (!manifest || !frame) return false;
      const image = getSheetImage(manifest, frame.sheet);
      if (!image) return false;
      ctx.save();
      ctx.globalAlpha = alpha;
      if (clip) {
        circle(x, y, clip);
        ctx.clip();
      }
      ctx.drawImage(
        image, frame.x, frame.y, frame.w, frame.h,
        x - diameter / 2, y - diameter / 2, diameter, diameter,
      );
      ctx.restore();
      return true;
    };

    const bgs = manifest?.tree?.backgrounds;
    if (bgs) {
      if (className) sprite(bgs[`class${className}:Class0`], 0, 0, 2550, 1240, 0.88);
      sprite(bgs.MainCircle, 0, 0, 3100, undefined, 0.9);

      const ascKey = resolveAscBackgroundKey(className, activeAscId);
      if (graph.ascBounds && ascKey) {
        const { x, y, width, height } = graph.ascBounds;
        const radius = Math.max(1550, Math.max(width, height) * 0.62 * 1.25);
        sprite(bgs[ascKey], x, y, radius * 2.12, radius, 0.85);
        const vignette = ctx.createRadialGradient(x, y, radius * 0.35, x, y, radius);
        vignette.addColorStop(0, "rgba(8, 10, 14, 0.14)");
        vignette.addColorStop(1, "rgba(8, 10, 14, 0.58)");
        ctx.fillStyle = vignette;
        circle(x, y, radius);
        ctx.fill();
        ctx.strokeStyle = "rgba(216, 182, 111, 0.55)";
        ctx.lineWidth = Math.max(24, 2 / cam.scale);
        ctx.stroke();
      }
    }

    const drawCircle = ({ center, radius, inner }: JewelCircle, hypothetical: boolean) => {
      ctx.save();
      circle(center.x, center.y, radius);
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

    const maxPower = heatmap ? Math.max(0.0001, ...heatmap.scores.values()) : 1;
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
      const onHover = hoverEdges.get(a.id) === b.id || hoverEdges.get(b.id) === a.id;
      const onRefund = bothVisAlloc && (refunded.has(a.id) || refunded.has(b.id));
      const onPlan =
        !refunded.has(a.id) && !refunded.has(b.id) &&
        (plannedSet.has(a.id) || allocated.has(a.id)) &&
        (plannedSet.has(b.id) || allocated.has(b.id)) &&
        (plannedSet.has(a.id) || plannedSet.has(b.id));

      ctx.setLineDash([]);
      if (onHover) {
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

    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    const badge = (x: number, y: number, r: number, value: number, color: string, rank = false) => {
      ctx.fillStyle = rank ? "#0b0d12" : "#0a0c10";
      circle(x, y, r);
      ctx.fill();
      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(5, (rank ? 1.5 : 1.4) / cam.scale);
      ctx.stroke();
      ctx.fillStyle = color;
      ctx.font = `bold ${Math.round(r * (rank ? 1.05 : 1.25))}px sans-serif`;
      ctx.fillText(String(value), x, y + r * 0.04);
    };

    const showIcons = cam.scale >= 0.045;
    for (const n of visibleNodes) {
      if (n.x < visMinX || n.x > visMaxX || n.y < visMinY || n.y > visMaxY) {
        continue;
      }
      const r = radii[n.kind];
      const wsOwner = weaponView.visibleOwner.get(n.id);
      const ws = wsOwner && WEAPON_SET_STYLES[wsOwner];
      const isAlloc = weaponView.visibleAllocated.has(n.id);
      const isCan = paths?.[n.id]?.length === 1;
      const isHovered = hover?.node.id === n.id;
      const isOnHoverPath = hoverEdges.has(n.id);
      const isOnPlan = plannedSet.has(n.id);
      const power = heatmap?.scores.get(n.id);
      const powerRank = heatmap?.ranks.get(n.id);

      if (power !== undefined) {
        const norm = Math.min(1, power / maxPower);
        const hr = r * (1.85 + norm * 1.35);
        const hiColor =
          norm >= 0.65
            ? `rgba(253, 224, 71, ${0.38 + norm * 0.45})`
            : `rgba(56, 189, 248, ${0.28 + norm * 0.45})`;
        const grad = ctx.createRadialGradient(n.x, n.y, r * 0.35, n.x, n.y, hr);
        grad.addColorStop(0, hiColor);
        grad.addColorStop(1, "rgba(56, 189, 248, 0)");
        fill(n, hr, grad);
        ring(n, r * (1.28 + norm * 0.25), norm >= 0.65 ? "#fde047" : "#38bdf8",
          Math.max(11, (2.2 + norm * 1.4) / cam.scale));
      }

      if (ws) {
        fill(n, r * 1.72, ws.glow);
        ring(n, r * 1.32, ws.color, Math.max(14, 2.8 / cam.scale));
      }
      if (n.kind === "jewel_socket" && filledSockets.has(n.id)) {
        ring(n, r * 1.36, "#60a5fa", Math.max(12, 2.4 / cam.scale));
      }
      const isRefund = refunded.has(n.id);
      const planColor = isRefund ? "#ffb454" : "#4cd6b5";
      if (isOnPlan || isRefund) {
        if (isRefund) ctx.setLineDash([4 * invScale, 3 * invScale]);
        ring(n, r * 1.48, planColor, Math.max(14, 2.8 / cam.scale));
        if (isRefund) ctx.setLineDash([]);
      }
      if (searchMatches.has(n.id)) {
        ring(n, r * 1.7, "#f2c86b", Math.max(16, 3.2 / cam.scale));
      }
      if (isOnHoverPath) {
        fill(n, r * 1.68, "rgba(34, 211, 238, 0.24)");
        ring(n, r * 1.4, isHovered ? "#67e8f9" : "#22d3ee", Math.max(14, 2.8 / cam.scale));
      } else if (isHovered) {
        ring(n, r * 1.38, "#f8fafc", Math.max(12, 2.4 / cam.scale));
      }

      const base = isAlloc ? "#2a2315"
        : isOnHoverPath ? "#0d2a36"
        : isOnPlan ? "#132924"
        : isCan ? "#1f232c"
        : "#131519";
      fill(n, r, base);

      const drewIcon = showIcons && n.icon && sprite(
        resolveTreeIcon(manifest, n.icon, isAlloc || isCan || isOnPlan),
        n.x, n.y, r * 1.8, r * 0.88,
      );
      const state = isAlloc ? "allocated" : isCan ? "can" : "unallocated";
      const drewFrame = showIcons && sprite(
        resolveTreeFrame(manifest, n.kind, state, Boolean(n.asc)),
        n.x, n.y, r * (n.kind === "keystone" ? 2.5 : n.kind === "notable" ? 2.45 : 2.35),
      );

      if (!drewFrame) {
        const color = ws ? ws.color
          : isAlloc ? (weaponView.dimShared ? "rgba(216, 182, 111, 0.45)" : "#d8b66f")
          : isOnPlan ? "#38bdf8"
          : allocated.has(n.id) ? "rgba(120, 128, 145, 0.35)"
          : isCan ? "#9ba3b4"
          : "#3e424c";
        ring(n, r, color, ws || isAlloc || isOnPlan ? 9 : 5);
      }

      if (ws) {
        badge(n.x + r * 0.9, n.y - r * 0.9, Math.max(r * 0.55, 8.5 / cam.scale), wsOwner, ws.color);
      }
      if (powerRank !== undefined) {
        badge(n.x - r * 0.95, n.y - r * 0.95, Math.max(r * 0.58, 9.5 / cam.scale),
          powerRank, "#fde047", true);
      }

      if (isOnPlan || isRefund) {
        const br = Math.max(7 * invScale, r * 0.5);
        const x = n.x + r;
        const y = n.y + r;
        ctx.fillStyle = planColor;
        ctx.fillRect(x - br, y - br, br * 2, br * 2);
        ctx.fillStyle = "#101318";
        ctx.font = `bold ${br * 1.8}px sans-serif`;
        ctx.fillText(isRefund ? "−" : "+", x, y);
      }

      if (n.is_attr && isAlloc && cam.scale >= 0.08) {
        const { color, short } = attributeFor(n.id);
        ctx.fillStyle = color;
        ctx.font = `bold ${Math.round(r * 0.92)}px sans-serif`;
        ctx.fillText(short, n.x, n.y + (drewIcon ? r * 1.35 : 0));
      }
    }

    ctx.restore();
  }, [
    size,
    graph,
    visibleNodes,
    manifest,
    sheetRev,
    allocated,
    paths,
    hover,
    hoverEdges,
    attributeFor,
    searchMatches,
    heatmap,
    plannedSet,
    refunded,
    circles,
    comparison,
    weaponView,
    filledSockets,
    className,
    activeAscId,
    drawTick,
  ]);

  const hitTest = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const cam = cameraRef.current;
    const wx = (x - rect.width / 2) / cam.scale + cam.x;
    const wy = (y - rect.height / 2) / cam.scale + cam.y;
    const cx = Math.floor(wx / CELL_SIZE);
    const cy = Math.floor(wy / CELL_SIZE);

    let best: UiPassiveNode | null = null;
    let bestDist = Infinity;
    for (let dx = -1; dx <= 1; dx++) {
      for (let dy = -1; dy <= 1; dy++) {
        const bucket = graph.grid.get(`${cx + dx},${cy + dy}`);
        if (!bucket) continue;
        for (const n of bucket) {
          const r = Math.max(radii[n.kind] * 1.25, 16 / cam.scale);
          const d = Math.hypot(n.x - wx, n.y - wy);
          if (d <= r && d < bestDist) {
            best = n;
            bestDist = d;
          }
        }
      }
    }
    return best ? { node: best, x, y } : null;
  };

  const handlePointerDown = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (e.button !== 0 || !e.isPrimary || dragRef.current) return;
    cancelAnimationFrame(animation.current);
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      pointerId: e.pointerId,
      moved: false,
      startX: e.clientX,
      startY: e.clientY,
      camX: cameraRef.current.x,
      camY: cameraRef.current.y,
    };
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    if (!drag) {
      const hit = hitTest(e);
      if (hit?.node.id !== hover?.node.id) onHoverChange(hit);
      return;
    }
    if (drag.pointerId !== e.pointerId) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (!drag.moved && Math.hypot(dx, dy) <= 4) return;
    if (!drag.moved) {
      manualView.current = cameraCmd;
      onHoverChange(null);
    }
    drag.moved = true;
    const { scale } = cameraRef.current;
    cameraRef.current = { x: drag.camX - dx / scale, y: drag.camY - dy / scale, scale };
    setDrawTick((t) => t + 1);
  };

  const endDrag = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    if (drag?.pointerId !== e.pointerId) return;
    dragRef.current = null;
    if (e.type !== "pointerup" || drag.moved || e.button !== 0) return;
    if (Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) > 4) return;
    const hit = hitTest(e);
    if (hit) onSelect(hit.node);
  };

  return (
    <div
      ref={containerRef}
      className="w-full h-full relative overflow-hidden select-none cursor-grab active:cursor-grabbing"
    >
      <canvas
        ref={canvasRef}
        className="block w-full h-full touch-pinch-zoom"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={endDrag}
        onPointerLeave={() => onHoverChange(null)}
      />
    </div>
  );
}

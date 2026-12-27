import {
  useEffect,
  useEffectEvent,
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

// Each dash segment pairs its tree length with a minimum screen length in pixels.
export const WEAPON_SETS = [
  { id: 1, color: "#38bdf8", glow: "rgba(56, 189, 248, 0.32)", dash: [], svgDash: undefined },
  {
    id: 2,
    color: "#fb923c",
    glow: "rgba(251, 146, 60, 0.32)",
    dash: [[46, 8], [32, 5.5]],
    svgDash: "5 3",
  },
  {
    id: 3,
    color: "#f8fafc",
    glow: "rgba(248, 250, 252, 0.34)",
    dash: [[18, 3.2], [28, 5]],
    svgDash: "2 2.5",
  },
] as const;
type WeaponSet = (typeof WEAPON_SETS)[number];
export type TreeWeaponViewMode = "all" | "shared" | WeaponSet["id"];

export interface TreeHoverState {
  node: UiPassiveNode;
  x: number;
  y: number;
}

export function observeSize(element: Element | null, update: (size: DOMRectReadOnly) => void) {
  if (!element || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(([entry]) => update(entry.contentRect));
  observer.observe(element);
  return () => observer.disconnect();
}

function resolveAscBackgroundKey(className?: string, ascId?: string) {
  if (!ascId) return;
  if (ascId === "Witch3b") return "classWitch:Class4";
  const m = /^([A-Za-z]+)(\d+)$/.exec(ascId);
  if (m) return `class${m[1]}:Class${m[2]}`;
  if (className) return `class${className}:Class1`;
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

  const [size, setSize] = useState({ w: 960, h: 680 });
  const [camera, setCamera] = useState({ x: 0, y: 0, scale: 0.065 });
  const manualView = useRef<TreeCameraCommand | null>(null);
  const dragRef = useRef<{ start: PointerEvent; camera: typeof camera; moved: boolean } | null>(null);
  const animation = useRef(0);

  const plannedSet = useMemo(() => new Set(preview?.added), [preview]);
  const refunded = useMemo(() => new Set(preview?.removed), [preview]);

  const weaponView = useMemo(() => {
    const shared = weaponViewMode === "shared" || !exclusiveOnly;
    const visibleAllocated = new Set(shared ? allocated : []);
    const visibleOwner = new Map<number, WeaponSet>();
    for (const set of WEAPON_SETS) {
      for (const id of weaponSetNodes[set.id - 1]) {
        visibleAllocated.delete(id);
        if (weaponViewMode === "all" || weaponViewMode === set.id) visibleOwner.set(id, set);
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

  // Sample the starting view once so animation frames cannot restart their own transition.
  const moveCamera = useEffectEvent((x: number, y: number, scale = Math.max(camera.scale, 0.2)) => {
    if (camera.x === x && camera.y === y && camera.scale === scale) return;
    const animate = cameraCmd.kind === "focusNode" && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const start = performance.now();
    const move = (now: number) => {
      const t = animate ? Math.min(1, Math.max(0, (now - start) / 300)) : 1;
      const eased = 1 - (1 - t) ** 3;
      setCamera({
        x: camera.x + (x - camera.x) * eased,
        y: camera.y + (y - camera.y) * eased,
        scale: camera.scale + (scale - camera.scale) * eased,
      });
      if (t < 1) animation.current = requestAnimationFrame(move);
      else onHoverChange(null);
    };
    animation.current = requestAnimationFrame(move);
    return () => cancelAnimationFrame(animation.current);
  });

  useEffect(() => {
    onHoverChange(null);
    // Panning or zooming overrides the last command until the player requests another view.
    if (manualView.current === cameraCmd) return;
    const { w, h } = size;
    if (cameraCmd.kind === "focusNode") {
      const { nodeId, radius } = cameraCmd;
      const node = passiveById.get(nodeId);
      const focusScale = radius ? Math.max(0.025, Math.min(0.35, Math.min(w - 48, h - 220) / (2 * radius))) : undefined;
      return node && moveCamera(node.x, node.y, focusScale);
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
    return moveCamera(x, y, scale);
  }, [cameraCmd, graph, visibleNodes, allocated, passiveById, startNode, size, onHoverChange]);

  const zoom = useEffectEvent((event: WheelEvent) => {
    if (!event.deltaY) return;
    event.preventDefault();
    manualView.current = cameraCmd;
    cancelAnimationFrame(animation.current);
    dragRef.current = null;
    onHoverChange(null);
    const dx = event.offsetX - size.w / 2;
    const dy = event.offsetY - size.h / 2;
    const factor = event.deltaY < 0 ? 1.18 : 1 / 1.18;
    setCamera((from) => {
      const scale = Math.max(0.025, Math.min(0.65, from.scale * factor));
      const shift = 1 / from.scale - 1 / scale;
      return { x: from.x + dx * shift, y: from.y + dy * shift, scale };
    });
  });

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const disconnect = observeSize(canvas, ({ width, height }) => {
      if (width > 0 && height > 0) setSize({ w: Math.round(width), h: Math.round(height) });
    });
    canvas.addEventListener("wheel", zoom, { passive: false });
    return () => {
      disconnect?.();
      canvas.removeEventListener("wheel", zoom);
    };
  }, []);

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
    const pixelWidth = Math.round(size.w * dpr);
    const pixelHeight = Math.round(size.h * dpr);
    if (canvas.width !== pixelWidth) canvas.width = pixelWidth;
    if (canvas.height !== pixelHeight) canvas.height = pixelHeight;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const gradient = (x: number, y: number, inner: number, outer: number, from: string, to: string) => {
      const paint = ctx.createRadialGradient(x, y, inner, x, y, outer);
      paint.addColorStop(0, from);
      paint.addColorStop(1, to);
      return paint;
    };
    const centerX = size.w / 2;
    const centerY = size.h / 2;
    ctx.fillStyle = gradient(centerX, centerY, size.w * 0.08, Math.max(size.w, size.h) * 0.72, "#14161a", "#0a0b0d");
    ctx.fillRect(0, 0, size.w, size.h);

    const { scale } = camera;
    const minPixels = (units: number, pixels: number) => Math.max(units, pixels / scale);
    const halfW = centerX / scale + 350;
    const halfH = centerY / scale + 350;
    const outside = (a: UiPassiveNode, b = a) =>
      (a.x < camera.x - halfW && b.x < camera.x - halfW) ||
      (a.x > camera.x + halfW && b.x > camera.x + halfW) ||
      (a.y < camera.y - halfH && b.y < camera.y - halfH) ||
      (a.y > camera.y + halfH && b.y > camera.y + halfH);

    ctx.save();
    ctx.translate(centerX, centerY);
    ctx.scale(scale, scale);
    ctx.translate(-camera.x, -camera.y);

    const circle = (x: number, y: number, radius: number) => {
      ctx.beginPath();
      ctx.arc(x, y, radius, 0, Math.PI * 2);
    };
    const fill = (node: UiPassiveNode, radius: number, color: string | CanvasGradient) => {
      ctx.fillStyle = color;
      circle(node.x, node.y, radius);
      ctx.fill();
    };
    const stroke = (color: string, width: number, dash?: number[], cap: CanvasLineCap = "butt") => {
      if (dash?.length) {
        ctx.save();
        ctx.setLineDash(dash);
        ctx.lineCap = cap;
      }
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.stroke();
      if (dash?.length) ctx.restore();
    };
    const ring = (node: UiPassiveNode, radius: number, color: string, width: number, dash?: number[]) => {
      circle(node.x, node.y, radius);
      stroke(color, width, dash, "round");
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
        ctx.fillStyle = gradient(x, y, radius * 0.35, radius, "rgba(8, 10, 14, 0.14)", "rgba(8, 10, 14, 0.58)");
        circle(x, y, radius);
        ctx.fill();
        stroke("rgba(216, 182, 111, 0.55)", minPixels(24, 2));
      }
    }

    const drawCircle = ({ center, radius, inner }: JewelCircle, hypothetical: boolean) => {
      circle(center.x, center.y, radius);
      if (inner) {
        ctx.moveTo(center.x + inner, center.y);
        ctx.arc(center.x, center.y, inner, 0, Math.PI * 2, true);
      }
      ctx.fillStyle = hypothetical ? "rgba(255, 213, 115, .08)" : "rgba(167, 139, 250, .09)";
      ctx.fill();
      stroke(hypothetical ? "#ffd573" : "#b9a2ff", 1.7 / scale, hypothetical ? [8 / scale, 5 / scale] : undefined);
    };
    for (const area of circles.values()) drawCircle(area, false);
    if (comparison) drawCircle(comparison, true);

    const maxPower = heatmap ? Math.max(0.0001, ...heatmap.scores.values()) : 1;
    const invScale = 1 / Math.max(scale, 0.01);
    const dashes = WEAPON_SETS.map(({ dash }) => dash.map(([length, min]) => Math.max(length, min * invScale)));

    ctx.lineCap = "round";
    const { visibleAllocated, visibleOwner, dimShared } = weaponView;
    for (const [a, b] of graph.edges) {
      if (outside(a, b)) continue;

      const bothAllocated = visibleAllocated.has(a.id) && visibleAllocated.has(b.id);
      const ownerA = visibleOwner.get(a.id);
      const ownerB = visibleOwner.get(b.id);
      const crossSet = ownerA && ownerB && ownerA.id !== ownerB.id;
      const owner = crossSet ? undefined : ownerA ?? ownerB;
      const onHover = hoverEdges.get(a.id) === b.id || hoverEdges.get(b.id) === a.id;
      const removing = refunded.has(a.id) || refunded.has(b.id);
      const addA = plannedSet.has(a.id);
      const addB = plannedSet.has(b.id);
      const adding = !removing && (addA || addB) && (addA || allocated.has(a.id)) && (addB || allocated.has(b.id));

      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      if (onHover) {
        stroke("#22d3ee", minPixels(17, 3.3), [Math.max(30, 7 * invScale), Math.max(18, 4.5 * invScale)]);
      } else if (bothAllocated && removing) {
        stroke("#ffb454", Math.max(14, 3 * invScale), [6 * invScale, 5 * invScale], "round");
      } else if (adding) {
        stroke("#34d399", minPixels(15, 3));
      } else if (bothAllocated && owner) {
        stroke(owner.color, minPixels(16, 3.1), dashes[owner.id - 1]);
      } else if (bothAllocated && !crossSet) {
        if (dimShared) stroke("rgba(216, 182, 111, 0.34)", minPixels(9, 1.6));
        else stroke("#d8b66f", minPixels(13, 2.5));
      } else {
        stroke("rgba(126, 134, 152, 0.25)", minPixels(6, 1));
      }
    }

    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    const badge = (x: number, y: number, r: number, value: number, color: string, rank = false) => {
      ctx.fillStyle = rank ? "#0b0d12" : "#0a0c10";
      circle(x, y, r);
      ctx.fill();
      stroke(color, minPixels(5, rank ? 1.5 : 1.4));
      ctx.fillStyle = color;
      ctx.font = `bold ${Math.round(r * (rank ? 1.05 : 1.25))}px sans-serif`;
      ctx.fillText(String(value), x, y + r * 0.04);
    };

    const showIcons = scale >= 0.045;
    for (const n of visibleNodes) {
      if (outside(n)) continue;
      const r = radii[n.kind];
      const ws = visibleOwner.get(n.id);
      const isAlloc = visibleAllocated.has(n.id);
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
        fill(n, hr, gradient(n.x, n.y, r * 0.35, hr, hiColor, "rgba(56, 189, 248, 0)"));
        ring(n, r * (1.28 + norm * 0.25), norm >= 0.65 ? "#fde047" : "#38bdf8",
          minPixels(11, 2.2 + norm * 1.4));
      }

      if (ws) {
        fill(n, r * 1.72, ws.glow);
        ring(n, r * 1.32, ws.color, minPixels(14, 2.8));
      }
      if (n.kind === "jewel_socket" && filledSockets.has(n.id)) {
        ring(n, r * 1.36, "#60a5fa", minPixels(12, 2.4));
      }
      const isRefund = refunded.has(n.id);
      const planColor = isRefund ? "#ffb454" : "#4cd6b5";
      if (isOnPlan || isRefund) {
        ring(n, r * 1.48, planColor, minPixels(14, 2.8), isRefund ? [4 * invScale, 3 * invScale] : undefined);
      }
      if (searchMatches.has(n.id)) {
        ring(n, r * 1.7, "#f2c86b", minPixels(16, 3.2));
      }
      if (isOnHoverPath) {
        fill(n, r * 1.68, "rgba(34, 211, 238, 0.24)");
        ring(n, r * 1.4, isHovered ? "#67e8f9" : "#22d3ee", minPixels(14, 2.8));
      } else if (isHovered) {
        ring(n, r * 1.38, "#f8fafc", minPixels(12, 2.4));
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
          : isAlloc ? (dimShared ? "rgba(216, 182, 111, 0.45)" : "#d8b66f")
          : isOnPlan ? "#38bdf8"
          : allocated.has(n.id) ? "rgba(120, 128, 145, 0.35)"
          : isCan ? "#9ba3b4"
          : "#3e424c";
        ring(n, r, color, ws || isAlloc || isOnPlan ? 9 : 5);
      }

      if (ws) {
        badge(n.x + r * 0.9, n.y - r * 0.9, minPixels(r * 0.55, 8.5), ws.id, ws.color);
      }
      if (powerRank !== undefined) {
        badge(n.x - r * 0.95, n.y - r * 0.95, minPixels(r * 0.58, 9.5),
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

      if (n.is_attr && isAlloc && scale >= 0.08) {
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
    camera,
  ]);

  const hitTest = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const { offsetX: x, offsetY: y } = e.nativeEvent;
    const wx = (x - size.w / 2) / camera.scale + camera.x;
    const wy = (y - size.h / 2) / camera.scale + camera.y;
    const cx = Math.floor(wx / CELL_SIZE);
    const cy = Math.floor(wy / CELL_SIZE);

    let best: UiPassiveNode | null = null;
    let bestDist = Infinity;
    for (let dx = -1; dx <= 1; dx++) {
      for (let dy = -1; dy <= 1; dy++) {
        const bucket = graph.grid.get(`${cx + dx},${cy + dy}`);
        if (!bucket) continue;
        for (const n of bucket) {
          const r = Math.max(radii[n.kind] * 1.25, 16 / camera.scale);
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
    if (!e.isPrimary) {
      // A second touch cancels the tap even if the browser never starts pinch zoom.
      if (e.pointerType === "touch") dragRef.current = null;
      return;
    }
    if (e.button !== 0 || dragRef.current) return;
    cancelAnimationFrame(animation.current);
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = { start: e.nativeEvent, camera, moved: false };
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    if (!drag) {
      if (!e.isPrimary || e.pointerType === "touch" || e.buttons) return;
      const hit = hitTest(e);
      if (hit?.node.id !== hover?.node.id) onHoverChange(hit);
      return;
    }
    if (drag.start.pointerId !== e.pointerId) return;
    const dx = e.clientX - drag.start.clientX;
    const dy = e.clientY - drag.start.clientY;
    if (!drag.moved) {
      if (Math.hypot(dx, dy) <= 4) return;
      drag.moved = true;
      manualView.current = cameraCmd;
      onHoverChange(null);
    }
    const { x, y, scale } = drag.camera;
    setCamera({ x: x - dx / scale, y: y - dy / scale, scale });
  };

  const endDrag = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    if (drag?.start.pointerId !== e.pointerId) return;
    dragRef.current = null;
    if (e.type !== "pointerup" || drag.moved || e.button !== 0) return;
    if (Math.hypot(e.clientX - drag.start.clientX, e.clientY - drag.start.clientY) > 4) return;
    const hit = hitTest(e);
    if (hit) onSelect(hit.node);
  };

  return (
    <canvas
      ref={canvasRef}
      className="block w-full h-full select-none cursor-grab active:cursor-grabbing touch-pinch-zoom"
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
      onPointerLeave={() => onHoverChange(null)}
    />
  );
}

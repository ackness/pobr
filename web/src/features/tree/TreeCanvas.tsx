import {
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { ASC_RADIUS, CELL_SIZE, bounds, radii, treeLayout } from "./treeLayout";
import { evaluateUnlockConstraint } from "./nodeConstraints";
import { formatPct } from "../../engine/format";
import type { JewelCircle } from "../../engine/jewelRadius";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import type { RadiusHighlight } from "./JewelCoverage";
import type { TreePreview } from "./TreeOptimizer";
import type { UiClass, UiPassiveNode } from "../../engine/types";
import {
  getSheetImage,
  resolveAscBackgroundKey,
  resolveSocketSprite,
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
  rect: DOMRect;
}

export function observeSize(element: Element | null, update: (size: DOMRectReadOnly) => void) {
  if (!element || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(([entry]) => update(entry.contentRect));
  observer.observe(element);
  return () => observer.disconnect();
}

export interface TreeCompareOverlaySets {
  added: ReadonlySet<number>;
  removed: ReadonlySet<number>;
}

interface TreeCanvasProps {
  visibleNodes: readonly UiPassiveNode[];
  allocated: ReadonlySet<number>;
  paths?: Record<number, number[]>;
  hover: TreeHoverState | null;
  hoverPath: number[];
  attributeFor: (id: number) => { short: string; color: string };
  searchMatches: ReadonlySet<number>;
  heatmap?: {
    scores: ReadonlyMap<number, number>;
    ranks: ReadonlyMap<number, number>;
    pcts: ReadonlyMap<number, number>;
  };
  preview: TreePreview | null;
  compareOverlay?: TreeCompareOverlaySets | null;
  circles: ReadonlyMap<number, JewelCircle>;
  comparison: JewelCircle | null;
  radiusHighlight?: RadiusHighlight | null;
  bridges?: ReadonlySet<number>;
  weaponSetNodes: readonly [readonly number[], readonly number[], readonly number[]];
  weaponViewMode: TreeWeaponViewMode;
  exclusiveOnly: boolean;
  filledSockets: ReadonlyMap<number, ParsedItemMeta | null>;
  annotatedNodes?: ReadonlySet<number>;
  activeClass?: UiClass;
  activeAscId?: string;
  cameraCmd: TreeCameraCommand;
  onSelect: (node: UiPassiveNode) => void;
  onHoverChange: (hover: TreeHoverState | null) => void;
  onNodeContextMenu?: (node: UiPassiveNode) => void;
}

export function TreeCanvas({
  visibleNodes: nodes, allocated: spent, paths, hover, hoverPath, attributeFor, searchMatches,
  heatmap, preview, compareOverlay, circles, comparison, radiusHighlight, bridges, weaponSetNodes, weaponViewMode,
  exclusiveOnly, filledSockets, annotatedNodes, activeClass, activeAscId, cameraCmd, onSelect, onHoverChange,
  onNodeContextMenu,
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

  const graph = useMemo(() => treeLayout(nodes, activeAscId), [nodes, activeAscId]);
  const { visibleNodes, passiveById, ascStart } = graph;
  // Imports omit free starts. They still anchor allocated links and the first hover segment.
  const allocated = useMemo(() => {
    const ids = new Set(spent);
    if (startNode != null) ids.add(startNode);
    if (ascStart != null) ids.add(ascStart);
    return ids;
  }, [spent, startNode, ascStart]);
  const plannedSet = useMemo(() => new Set(preview?.added), [preview]);
  const refunded = useMemo(() => new Set(preview?.removed), [preview]);
  const lockedNodes = useMemo(() => {
    const set = new Set<number>();
    for (const node of visibleNodes) {
      if (!allocated.has(node.id) && evaluateUnlockConstraint(node, activeAscId, allocated).locked) {
        set.add(node.id);
      }
    }
    return set;
  }, [visibleNodes, activeAscId, allocated]);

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
    return { visibleOwner, visibleAllocated };
  }, [allocated, weaponSetNodes, weaponViewMode, exclusiveOnly]);

  // Sample the starting view once so animation frames cannot restart their own transition.
  const moveCamera = useEffectEvent((x: number, y: number, scale = Math.max(camera.scale, 0.22)) => {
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
    if (cameraCmd.kind === "focusAsc" && ascStart != null) {
      const room = Math.min(w - 40, h - 156);
      return moveCamera(0, 0, Math.max(0.025, Math.min(0.38, room / (2 * ASC_RADIUS))));
    }
    if (cameraCmd.kind === "fitBuild") {
      const points = visibleNodes.filter((n) => allocated.has(n.id));
      if (points.length) {
        ({ x, y, width, height } = bounds(points, ascStart == null ? 0 : ASC_RADIUS));
        const padding = points.length === 1 ? 5200 : 2800;
        scale = Math.max(0.025, Math.min(w / (width + padding), h / (height + padding), 0.24));
      }
    }
    return moveCamera(x, y, scale);
  }, [cameraCmd, graph, visibleNodes, allocated, passiveById, ascStart, size, onHoverChange]);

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

  const highlightNodes = useMemo(
    () => new Set(radiusHighlight?.nodeIds ?? []),
    [radiusHighlight],
  );
  const highlightPathEdges = useMemo(() => {
    const edges = new Map<number, number | undefined>();
    const list = radiusHighlight?.path;
    if (!list?.length) return edges;
    let previous = passiveById.get(list[0]!)?.out?.find((id) => allocated.has(id));
    for (const id of list) {
      edges.set(id, previous);
      previous = id;
    }
    return edges;
  }, [radiusHighlight, passiveById, allocated]);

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
    const ascKey = resolveAscBackgroundKey(className, activeAscId);
    const portrait = ascKey && ascStart != null ? bgs?.[ascKey] : undefined;
    if (portrait) {
      sprite(portrait, 0, 0, ASC_RADIUS * 2.12, ASC_RADIUS, 0.82);
      ctx.fillStyle = gradient(0, 0, 320, ASC_RADIUS, "rgba(8, 10, 14, 0.26)", "rgba(8, 10, 14, 0.58)");
      circle(0, 0, ASC_RADIUS);
      ctx.fill();
      stroke("rgba(216, 182, 111, 0.72)", minPixels(12, 1.8));
    } else if (className) {
      sprite(bgs?.[`class${className}:Class0`], 0, 0, 2550, ASC_RADIUS, 0.88);
    }
    sprite(bgs?.MainCircle, 0, 0, 3100, undefined, 0.9);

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
    if (radiusHighlight?.circle && radiusHighlight.circle !== comparison) {
      drawCircle(radiusHighlight.circle, true);
    }

    const maxPower = heatmap ? Math.max(0.0001, ...heatmap.scores.values()) : 1;
    const invScale = 1 / Math.max(scale, 0.01);
    const dashes = WEAPON_SETS.map(({ dash }) => dash.map(([length, min]) => Math.max(length, min * invScale)));

    ctx.lineCap = "round";
    const { visibleAllocated, visibleOwner } = weaponView;
    for (const [a, b] of graph.edges) {
      if (outside(a, b)) continue;

      const bothAllocated = visibleAllocated.has(a.id) && visibleAllocated.has(b.id);
      const ownerA = visibleOwner.get(a.id);
      const ownerB = visibleOwner.get(b.id);
      const crossSet = ownerA && ownerB && ownerA.id !== ownerB.id;
      const owner = crossSet ? undefined : ownerA ?? ownerB;
      const onHover = hoverEdges.get(a.id) === b.id || hoverEdges.get(b.id) === a.id;
      const onHighlightPath = highlightPathEdges.get(a.id) === b.id || highlightPathEdges.get(b.id) === a.id;
      const removing = refunded.has(a.id) || refunded.has(b.id);
      const addA = plannedSet.has(a.id);
      const addB = plannedSet.has(b.id);
      const adding = !removing && (addA || addB) && (addA || allocated.has(a.id)) && (addB || allocated.has(b.id));

      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      if (a.asc) stroke("rgba(8, 10, 14, 0.82)", minPixels(bothAllocated ? 21 : 12, bothAllocated ? 5 : 3.5));
      if (onHover) {
        stroke("#22c55e", minPixels(18, 3.4), [Math.max(30, 7 * invScale), Math.max(16, 4 * invScale)]);
      } else if (onHighlightPath) {
        stroke("#c084fc", minPixels(16, 3.1), [Math.max(26, 6 * invScale), Math.max(16, 4 * invScale)]);
      } else if (bothAllocated && removing) {
        stroke("#ffb454", Math.max(14, 3 * invScale), [6 * invScale, 5 * invScale], "round");
      } else if (adding) {
        stroke("#34d399", minPixels(15, 3));
      } else if (bothAllocated && owner) {
        stroke(owner.color, minPixels(16, 3.1), dashes[owner.id - 1]);
      } else if (bothAllocated && !crossSet) {
        stroke("#e5c27b", minPixels(13, 2.65));
      } else if (a.asc) {
        stroke("#aca89e", minPixels(6, 1.5));
      } else if (lockedNodes.has(a.id) || lockedNodes.has(b.id)) {
        stroke("rgba(126, 134, 152, 0.14)", minPixels(6, 1));
      } else {
        stroke("rgba(126, 134, 152, 0.31)", minPixels(6, 1));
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
      const jewel = n.kind === "jewel_socket" ? filledSockets.get(n.id) : undefined;
      const r = jewel !== undefined ? minPixels(radii.jewel_socket, 5) : radii[n.kind];
      const ws = visibleOwner.get(n.id);
      const isAlloc = visibleAllocated.has(n.id);
      const isCan = paths?.[n.id]?.length === 1;
      const isHovered = hover?.node.id === n.id;
      const isOnHoverPath = hoverEdges.has(n.id);
      const isOnPlan = plannedSet.has(n.id);
      const isLocked = lockedNodes.has(n.id);
      const isLockedHighlighted =
        isLocked && (isHovered || isOnHoverPath || searchMatches.has(n.id) || highlightNodes.has(n.id));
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
      if (jewel !== undefined) {
        ring(n, r * 1.36, "#60a5fa", minPixels(12, 2.4));
      }
      const isRefund = refunded.has(n.id);
      const planColor = isRefund ? "#ffb454" : "#4cd6b5";
      if (isOnPlan || isRefund) {
        ring(n, r * 1.48, planColor, minPixels(14, 2.8), isRefund ? [4 * invScale, 3 * invScale] : undefined);
      }
      if (compareOverlay?.added.has(n.id)) {
        fill(n, r * 1.76, "rgba(16, 185, 129, 0.22)");
        ring(n, r * 1.56, "#10b981", minPixels(15, 3));
      } else if (compareOverlay?.removed.has(n.id)) {
        fill(n, r * 1.76, "rgba(244, 63, 94, 0.20)");
        ring(n, r * 1.56, "#f43f5e", minPixels(15, 3), [6 * invScale, 4 * invScale]);
      }
      if (searchMatches.has(n.id)) {
        ring(n, r * 1.7, "#f2c86b", minPixels(16, 3.2));
      }
      if (highlightNodes.has(n.id)) {
        fill(n, r * 1.72, "rgba(192, 132, 252, 0.24)");
        ring(n, r * 1.46, "#c084fc", minPixels(14, 2.8));
      }
      if (isOnHoverPath) {
        fill(n, r * 1.72, "rgba(34, 197, 94, 0.24)");
        ring(n, r * 1.44, isHovered ? "#4ade80" : "#22c55e", minPixels(14, 2.8));
      } else if (isHovered && isAlloc && n.kind !== "class_start" && n.kind !== "ascendancy_start") {
        const isBridge = bridges?.has(n.id) ?? false;
        fill(n, r * 1.72, isBridge ? "rgba(245, 158, 11, 0.22)" : "rgba(239, 68, 68, 0.26)");
        ring(
          n,
          r * 1.44,
          isBridge ? "#f59e0b" : "#ef4444",
          minPixels(14, 2.9),
          isBridge ? [5 * invScale, 4 * invScale] : undefined,
        );
      } else if (isHovered) {
        ring(n, r * 1.38, "#f8fafc", minPixels(12, 2.4));
      }

      if (isLockedHighlighted) {
        ring(n, r * 1.44, "rgba(245, 158, 11, 0.85)", minPixels(11, 2.2), [5 * invScale, 4 * invScale]);
      }

      const base = isAlloc ? "#2a2315"
        : isOnHoverPath ? "#0d2a36"
        : isOnPlan ? "#132924"
        : isCan ? "#1f232c"
        : "#131519";
      if (isLocked) {
        ctx.save();
        ctx.globalAlpha = isLockedHighlighted ? 0.82 : 0.42;
      }
      fill(n, r, base);

      const drewIcon = showIcons && n.kind !== "ascendancy_start" && n.icon && sprite(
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
          : isAlloc ? "#e5c27b"
          : isOnPlan ? "#38bdf8"
          : allocated.has(n.id) ? "rgba(120, 128, 145, 0.35)"
          : isCan ? "#9ba3b4"
          : "#3e424c";
        ring(n, r, color, ws || isAlloc || isOnPlan ? 9 : 5);
      }
      if (isLocked) ctx.restore();

      if (jewel !== undefined) {
        const frame = jewel && resolveSocketSprite(manifest, jewel);
        if (!sprite(frame, n.x, n.y, r * 2.35, r * 0.85)) {
          fill(n, r * 0.58, "#93c5fd");
        }
      } else if (isAlloc && !ws && n.asc) {
        ring(n, r, "#f5d485", minPixels(6, 1.5));
      }

      if (ws) {
        badge(n.x + r * 0.9, n.y - r * 0.9, minPixels(r * 0.55, 8.5), ws.id, ws.color);
      }
      if (powerRank !== undefined) {
        badge(n.x - r * 0.95, n.y - r * 0.95, minPixels(r * 0.58, 9.5),
          powerRank, "#fde047", true);
      }
      if (annotatedNodes?.has(n.id)) {
        const nr = minPixels(r * 0.34, 4.5);
        const nx = n.x - r * 0.85;
        const ny = n.y + r * 0.85;
        ctx.fillStyle = "#fbbf24";
        circle(nx, ny, nr);
        ctx.fill();
        stroke("#0a0c10", minPixels(5, 1.5));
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

    // Floating +X.X% Node Power pills rendered above nodes with screen-space collision avoidance
    // so high-impact clusters stand out cleanly even when zoomed out.
    if (heatmap && scale >= 0.022) {
      const fontPx = (scale >= 0.05 ? 12 : 11) * invScale;
      const padX = 5.5 * invScale;
      const pillH = (scale >= 0.05 ? 19 : 17) * invScale;
      const cornerR = 4.5 * invScale;
      const gap = 4 * invScale;
      ctx.font = `700 ${fontPx}px ui-sans-serif, system-ui, sans-serif`;

      const candidates: Array<{ node: UiPassiveNode; pct: number; priority: number }> = [];
      for (const n of visibleNodes) {
        if (outside(n)) continue;
        const pct = heatmap.pcts.get(n.id);
        if (pct == null || Math.abs(pct) < 0.05) continue;
        const isHover = hover?.node.id === n.id;
        const isRanked = heatmap.ranks.has(n.id);
        if (!isHover && !isRanked && Math.abs(pct) < 0.5) continue;
        candidates.push({
          node: n,
          pct,
          priority: isHover ? 1e9 : (isRanked ? 1e6 : 0) + Math.abs(pct),
        });
      }
      candidates.sort((a, b) => b.priority - a.priority);

      const placed: Array<[number, number, number, number]> = [];
      for (const { node: n, pct } of candidates) {
        const label = formatPct(pct);
        const textW = ctx.measureText(label).width;
        const pillW = textW + padX * 2;
        const r = radii[n.kind];
        const px = n.x - pillW / 2;
        const py = n.y - r * 1.45 - pillH - 3.5 * invScale;
        const isHover = hover?.node.id === n.id;
        if (
          !isHover &&
          placed.some(
            ([x1, y1, x2, y2]) =>
              px - gap < x2 && px + pillW + gap > x1 && py - gap < y2 && py + pillH + gap > y1,
          )
        ) {
          continue;
        }
        placed.push([px, py, px + pillW, py + pillH]);
        const positive = pct >= 0;

        ctx.beginPath();
        if (typeof ctx.roundRect === "function") ctx.roundRect(px, py, pillW, pillH, cornerR);
        else ctx.rect(px, py, pillW, pillH);
        ctx.fillStyle = "rgba(9, 12, 16, 0.92)";
        ctx.fill();
        stroke(
          positive
            ? isHover ? "#86efac" : "rgba(74, 222, 128, 0.9)"
            : isHover ? "#fca5a5" : "rgba(248, 113, 113, 0.9)",
          (isHover ? 1.6 : 1.25) * invScale,
        );
        ctx.fillStyle = positive ? "#4ade80" : "#f87171";
        ctx.fillText(label, n.x, py + pillH * 0.54);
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
    lockedNodes,
    paths,
    hover,
    hoverEdges,
    highlightNodes,
    highlightPathEdges,
    attributeFor,
    searchMatches,
    heatmap,
    plannedSet,
    refunded,
    compareOverlay,
    circles,
    comparison,
    radiusHighlight,
    bridges,
    weaponView,
    filledSockets,
    annotatedNodes,
    className,
    activeAscId,
    ascStart,
    camera,
  ]);

  const hitTest = (e: ReactMouseEvent<HTMLCanvasElement> | ReactPointerEvent<HTMLCanvasElement>) => {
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
    if (!best) return null;
    const r = Math.max(8, radii[best.kind] * camera.scale * 1.4);
    const cxPx = e.clientX + (best.x - wx) * camera.scale;
    const cyPx = e.clientY + (best.y - wy) * camera.scale;
    return { node: best, x, y, rect: new DOMRect(cxPx - r, cyPx - r, 2 * r, 2 * r) };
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
    if (hit) {
      onHoverChange(null);
      onSelect(hit.node);
    }
  };

  const handleContextMenu = (e: ReactMouseEvent<HTMLCanvasElement>) => {
    if (!onNodeContextMenu) return;
    const hit = hitTest(e);
    if (!hit || hit.node.kind === "class_start" || hit.node.kind === "ascendancy_start") return;
    e.preventDefault();
    onHoverChange(null);
    onNodeContextMenu(hit.node);
  };

  return (
    <canvas
      ref={canvasRef}
      className={`block w-full h-full select-none active:cursor-grabbing touch-pinch-zoom ${
        hover?.node.kind === "jewel_socket" ? "cursor-pointer" : "cursor-grab"
      }`}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
      onPointerLeave={() => onHoverChange(null)}
      onContextMenu={handleContextMenu}
    />
  );
}

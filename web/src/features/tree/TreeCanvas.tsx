import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { findPassivePath } from "../../engine/catalog";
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
  kind: "fitBuild" | "reset" | "focusNode";
  nodeId?: number;
}

export interface TreeHoverState {
  node: UiPassiveNode;
  path: number[];
  x: number;
  y: number;
}

interface TreeCanvasProps {
  nodes: readonly UiPassiveNode[];
  passiveById: ReadonlyMap<number, UiPassiveNode>;
  allocated: ReadonlySet<number>;
  attrChoiceMap: ReadonlyMap<number, string>;
  searchMatches: ReadonlySet<number>;
  powerScores: ReadonlyMap<number, number>;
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
      return 62;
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

  const [size, setSize] = useState({ w: 800, h: 560 });
  const cameraRef = useRef({ x: 0, y: 0, scale: 0.08 });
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

  // Deduplicated edges + spatial hash grid for O(1) hit-testing.
  const graph = useMemo(() => {
    const edges: Array<[UiPassiveNode, UiPassiveNode]> = [];
    const grid = new Map<string, UiPassiveNode[]>();
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;

    for (const n of nodes) {
      if (n.x < minX) minX = n.x;
      if (n.x > maxX) maxX = n.x;
      if (n.y < minY) minY = n.y;
      if (n.y > maxY) maxY = n.y;
      const key = `${Math.floor(n.x / CELL_SIZE)},${Math.floor(n.y / CELL_SIZE)}`;
      const bucket = grid.get(key);
      if (bucket) bucket.push(n);
      else grid.set(key, [n]);

      if (n.out) {
        for (const toId of n.out) {
          if (n.id < toId) {
            const target = passiveById.get(toId);
            if (target) edges.push([n, target]);
          }
        }
      }
    }
    return {
      edges,
      grid,
      bounds: {
        minX: Number.isFinite(minX) ? minX : -8000,
        maxX: Number.isFinite(maxX) ? maxX : 8000,
        minY: Number.isFinite(minY) ? minY : -8000,
        maxY: Number.isFinite(maxY) ? maxY : 8000,
      },
    };
  }, [nodes, passiveById]);

  // Adjacent unallocated nodes ("can allocate")
  const canAllocate = useMemo(() => {
    const set = new Set<number>();
    for (const id of allocated) {
      const n = passiveById.get(id);
      if (!n?.out) continue;
      for (const o of n.out) {
        if (!allocated.has(o)) set.add(o);
      }
    }
    if (set.size === 0 && startNode) set.add(startNode);
    return set;
  }, [allocated, passiveById, startNode]);

  // Resize observer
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

  // Camera commands (fitBuild, reset, focusNode)
  useEffect(() => {
    const { w, h } = size;
    if (cameraCmd.kind === "focusNode" && cameraCmd.nodeId !== undefined) {
      const node = passiveById.get(cameraCmd.nodeId);
      if (node) {
        cameraRef.current = { x: node.x, y: node.y, scale: Math.max(cameraRef.current.scale, 0.18) };
        setDrawTick((t) => t + 1);
      }
      return;
    }

    if (cameraCmd.kind === "fitBuild") {
      const pts: UiPassiveNode[] = [];
      for (const id of allocated) {
        const n = passiveById.get(id);
        if (n) pts.push(n);
      }
      if (pts.length === 0 && startNode) {
        const sn = passiveById.get(startNode);
        if (sn) pts.push(sn);
      }
      if (pts.length > 0) {
        let x0 = Infinity;
        let x1 = -Infinity;
        let y0 = Infinity;
        let y1 = -Infinity;
        for (const p of pts) {
          if (p.x < x0) x0 = p.x;
          if (p.x > x1) x1 = p.x;
          if (p.y < y0) y0 = p.y;
          if (p.y > y1) y1 = p.y;
        }
        const spanX = Math.max(2200, x1 - x0 + 1600);
        const spanY = Math.max(1600, y1 - y0 + 1400);
        const scale = Math.max(0.04, Math.min(0.22, Math.min(w / spanX, h / spanY)));
        cameraRef.current = { x: (x0 + x1) / 2, y: (y0 + y1) / 2, scale };
        setDrawTick((t) => t + 1);
        return;
      }
    }

    // Center whole main tree (around origin)
    const scale = Math.max(0.03, Math.min(0.075, Math.min(w / 16000, h / 14000)));
    cameraRef.current = { x: 0, y: 0, scale };
    setDrawTick((t) => t + 1);
  }, [cameraCmd, allocated, passiveById, startNode, size]);

  // Native non-passive wheel listener for smooth zoom toward pointer
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = canvas.getBoundingClientRect();
      const sx = e.clientX - rect.left;
      const sy = e.clientY - rect.top;
      const cam = cameraRef.current;
      const worldX = (sx - rect.width / 2) / cam.scale + cam.x;
      const worldY = (sy - rect.height / 2) / cam.scale + cam.y;
      const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
      const nextScale = Math.max(0.025, Math.min(0.65, cam.scale * factor));
      cameraRef.current = {
        x: worldX - (sx - rect.width / 2) / nextScale,
        y: worldY - (sy - rect.height / 2) / nextScale,
        scale: nextScale,
      };
      setDrawTick((t) => t + 1);
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", onWheel);
  }, []);

  // Hit test in world coordinates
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
    let bestDistSq = Infinity;

    for (let dx = -1; dx <= 1; dx++) {
      for (let dy = -1; dy <= 1; dy++) {
        const bucket = graph.grid.get(`${cx + dx},${cy + dy}`);
        if (!bucket) continue;
        for (const n of bucket) {
          const r = nodeRadius(n.kind) + 18 / Math.max(0.08, cam.scale * 3);
          const ddx = wx - n.x;
          const ddy = wy - n.y;
          const d2 = ddx * ddx + ddy * ddy;
          if (d2 <= r * r && d2 < bestDistSq) {
            best = n;
            bestDistSq = d2;
          }
        }
      }
    }
    return best;
  };

  // Main Canvas2D render pass
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(size.w * dpr);
    canvas.height = Math.round(size.h * dpr);

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    // Deep PoE2 forge slate backdrop
    ctx.fillStyle = "#0e1116";
    ctx.fillRect(0, 0, size.w, size.h);

    const cam = cameraRef.current;
    const halfW = size.w / 2 / cam.scale + 220;
    const halfH = size.h / 2 / cam.scale + 220;
    const vx0 = cam.x - halfW;
    const vx1 = cam.x + halfW;
    const vy0 = cam.y - halfH;
    const vy1 = cam.y + halfH;

    ctx.save();
    ctx.translate(size.w / 2, size.h / 2);
    ctx.scale(cam.scale, cam.scale);
    ctx.translate(-cam.x, -cam.y);

    // Subtle radial focus glow behind main tree center
    const grad = ctx.createRadialGradient(0, 0, 100, 0, 0, 7500);
    grad.addColorStop(0, "rgba(212, 162, 89, 0.055)");
    grad.addColorStop(1, "rgba(0, 0, 0, 0)");
    ctx.fillStyle = grad;
    ctx.fillRect(vx0, vy0, vx1 - vx0, vy1 - vy0);

    const hoverPathSet = new Set(hoverPathRef.current);

    // 1. Edges pass (batched by visual state for 60fps)
    ctx.lineCap = "round";
    ctx.strokeStyle = "rgba(125, 138, 158, 0.28)";
    ctx.lineWidth = Math.max(8, 1.35 / cam.scale);
    ctx.beginPath();
    for (const [a, b] of graph.edges) {
      if (
        (a.x < vx0 && b.x < vx0) ||
        (a.x > vx1 && b.x > vx1) ||
        (a.y < vy0 && b.y < vy0) ||
        (a.y > vy1 && b.y > vy1)
      ) {
        continue;
      }
      if (allocated.has(a.id) && allocated.has(b.id)) continue;
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
    }
    ctx.stroke();

    // Allocated edges
    ctx.strokeStyle = "#e0a952";
    ctx.lineWidth = Math.max(18, 2.8 / cam.scale);
    ctx.beginPath();
    for (const [a, b] of graph.edges) {
      if (!allocated.has(a.id) || !allocated.has(b.id)) continue;
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
    }
    ctx.stroke();

    // Hover shortest-path preview edges
    if (hoverPathRef.current.length > 0) {
      ctx.strokeStyle = "#38bdf8";
      ctx.lineWidth = Math.max(20, 3.0 / cam.scale);
      ctx.beginPath();
      for (const [a, b] of graph.edges) {
        const aIn = hoverPathSet.has(a.id) || allocated.has(a.id);
        const bIn = hoverPathSet.has(b.id) || allocated.has(b.id);
        if (aIn && bIn && (hoverPathSet.has(a.id) || hoverPathSet.has(b.id))) {
          ctx.moveTo(a.x, a.y);
          ctx.lineTo(b.x, b.y);
        }
      }
      ctx.stroke();
    }

    // 2. Nodes pass
    const drawSprites = cam.scale >= 0.055 && manifest !== null;
    const maxPower = powerScores.size > 0 ? Math.max(...powerScores.values(), 1) : 1;

    for (const n of nodes) {
      if (n.x < vx0 || n.x > vx1 || n.y < vy0 || n.y > vy1) continue;
      const isAlloc = allocated.has(n.id);
      const isCan = canAllocate.has(n.id);
      const isHover = hoverNodeRef.current?.id === n.id;
      const isPath = hoverPathSet.has(n.id);
      const isSearch = searchMatches.has(n.id);
      const power = powerScores.get(n.id);
      const r = nodeRadius(n.kind);

      // Search match halo
      if (isSearch) {
        ctx.beginPath();
        ctx.arc(n.x, n.y, r + 32, 0, Math.PI * 2);
        ctx.fillStyle = "rgba(250, 204, 21, 0.28)";
        ctx.fill();
        ctx.strokeStyle = "#facc15";
        ctx.lineWidth = Math.max(10, 2 / cam.scale);
        ctx.stroke();
      }

      // Node power optimizer heatmap halo
      if (power !== undefined && power > 0 && !isAlloc) {
        const intensity = Math.max(0.22, Math.min(0.85, power / maxPower));
        ctx.beginPath();
        ctx.arc(n.x, n.y, r + 26, 0, Math.PI * 2);
        ctx.fillStyle = `rgba(34, 197, 94, ${intensity * 0.45})`;
        ctx.fill();
        ctx.strokeStyle = `rgba(74, 222, 128, ${intensity})`;
        ctx.lineWidth = Math.max(10, 2 / cam.scale);
        ctx.stroke();
      }

      // Hover or path halo
      if (isHover || isPath) {
        ctx.beginPath();
        ctx.arc(n.x, n.y, r + 18, 0, Math.PI * 2);
        ctx.strokeStyle = isHover ? "#f8fafc" : "#38bdf8";
        ctx.lineWidth = Math.max(12, 2.2 / cam.scale);
        ctx.stroke();
      }

      let drewSprite = false;
      if (drawSprites) {
        const iconFrame = resolveTreeIcon(manifest, n.icon, isAlloc || isPath);
        const frameSprite = resolveTreeFrame(
          manifest,
          n.kind,
          isAlloc ? "allocated" : isCan || isPath ? "can" : "unallocated",
          Boolean(n.asc),
        );
        const iconImg = iconFrame ? getSheetImage(manifest, iconFrame.sheet) : null;
        const frameImg = frameSprite ? getSheetImage(manifest, frameSprite.sheet) : null;

        if (iconFrame && iconImg) {
          ctx.save();
          ctx.beginPath();
          ctx.arc(n.x, n.y, r * 0.92, 0, Math.PI * 2);
          ctx.clip();
          ctx.drawImage(
            iconImg,
            iconFrame.x,
            iconFrame.y,
            iconFrame.w,
            iconFrame.h,
            n.x - r,
            n.y - r,
            r * 2,
            r * 2,
          );
          ctx.restore();
          drewSprite = true;
        }
        if (frameSprite && frameImg) {
          const fr = r * 1.38;
          ctx.drawImage(
            frameImg,
            frameSprite.x,
            frameSprite.y,
            frameSprite.w,
            frameSprite.h,
            n.x - fr,
            n.y - fr,
            fr * 2,
            fr * 2,
          );
          drewSprite = true;
        }
      }

      if (!drewSprite) {
        ctx.beginPath();
        ctx.arc(n.x, n.y, r, 0, Math.PI * 2);
        ctx.fillStyle = isAlloc
          ? n.kind === "keystone"
            ? "#f59e0b"
            : n.kind === "notable"
              ? "#d97706"
              : "#ca8a04"
          : isPath
            ? "#0ea5e9"
            : n.kind === "keystone"
              ? "#334155"
              : n.kind === "notable"
                ? "#273244"
                : "#1b2230";
        ctx.fill();
        ctx.strokeStyle = isAlloc
          ? "#fde68a"
          : isCan
            ? "#94a3b8"
            : "#475569";
        ctx.lineWidth = Math.max(6, 1.4 / cam.scale);
        ctx.stroke();
      }

      // Attribute travel node S/D/I tag when zoomed in
      if (isAlloc && n.is_attr && cam.scale >= 0.08) {
        const attr = (attrChoiceMap.get(n.id) ?? "str").toLowerCase();
        const badgeColor =
          attr === "dex" ? "#22c55e" : attr === "int" ? "#3b82f6" : "#ef4444";
        ctx.fillStyle = badgeColor;
        ctx.beginPath();
        ctx.arc(n.x + r * 0.72, n.y + r * 0.72, r * 0.48, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = "#ffffff";
        ctx.font = `700 ${Math.round(r * 0.6)}px ui-monospace, monospace`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(attr[0]!.toUpperCase(), n.x + r * 0.72, n.y + r * 0.74);
      }
    }

    ctx.restore();
  }, [
    size,
    graph,
    nodes,
    allocated,
    canAllocate,
    attrChoiceMap,
    searchMatches,
    powerScores,
    manifest,
    sheetRev,
    drawTick,
  ]);

  const handlePointerDown = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (e.button !== 0) return;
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
      if (Math.abs(dx) > 5 || Math.abs(dy) > 5) drag.moved = true;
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
      hoverPathRef.current =
        hit && !allocated.has(hit.id)
          ? findPassivePath(passiveById, allocated, hit.id, startNode)
          : [];
      setDrawTick((t) => t + 1);
    }
    const rect = canvasRef.current?.getBoundingClientRect();
    if (hit && rect) {
      onHoverChange({
        node: hit,
        path: hoverPathRef.current,
        x: e.clientX - rect.left,
        y: e.clientY - rect.top,
      });
    } else {
      onHoverChange(null);
    }
  };

  const handlePointerUp = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const drag = dragRef.current;
    drag.active = false;
    if (!drag.moved) {
      const hit = hitTest(e.clientX, e.clientY);
      if (hit) {
        const path = allocated.has(hit.id)
          ? []
          : findPassivePath(passiveById, allocated, hit.id, startNode);
        onToggleNode(hit, path);
        if (hit.is_attr || hit.kind === "jewel_socket") {
          onSelectSpecial?.(hit);
        }
      }
    }
  };

  const handlePointerLeave = () => {
    dragRef.current.active = false;
    if (hoverNodeRef.current) {
      hoverNodeRef.current = null;
      hoverPathRef.current = [];
      setDrawTick((t) => t + 1);
    }
    onHoverChange(null);
  };

  return (
    <div
      ref={containerRef}
      className="relative w-full h-[min(68vh,42rem)] min-h-[24rem] overflow-hidden rounded-app border border-border bg-[#0e1116] select-none"
    >
      <canvas
        ref={canvasRef}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={handlePointerLeave}
        className="w-full h-full block cursor-grab active:cursor-grabbing touch-none"
      />
    </div>
  );
}

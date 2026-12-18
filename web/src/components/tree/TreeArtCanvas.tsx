import { memo, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, type Ref } from 'react';
import type { PassiveNode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import {
  getCircularMaskedSheet,
  getLoadedSheetImage,
  resolveClassBackgroundFrame,
  resolveJewelSocketArt,
  resolveMasteryEffectFrame,
  resolvePassiveIconFrame,
  resolvePassiveNodeFrame,
  subscribeArtSheets,
  type ArtManifest,
  type SpriteFrame,
} from '../../lib/artAtlas';
import { passiveTreeEdges, type ViewBox } from '../../lib/treeGeometry';

export interface TreeArtCanvasHandle {
  /** Imperatively apply live drag offset (world units) in sync with SVG scene translation. */
  setPanOffset: (tx: number, ty: number) => void;
}

interface Props {
  ref?: Ref<TreeArtCanvasHandle>;
  manifest: ArtManifest;
  placed: readonly PassiveNode[];
  allocated: ReadonlySet<number>;
  jewels: BuildSession['jewels'];
  owner: ReadonlyMap<number, number>;
  view: ViewBox;
  canvasSize: { width: number; height: number };
  className?: string;
  ascendancyId?: string | null;
  ascExtent: ViewBox | null;
  heatmapActive: boolean;
}

/** Overscan margin (CSS px) around the viewport so short drags and wheel zooms run purely on the GPU. */
const OVERSCAN_PX = 160;
const GPU_PAN_LIMIT_PX = 145;
const GPU_ZOOM_MIN = 0.72;
const GPU_ZOOM_MAX = 1.85;
const ZOOM_REBAKE_MS = 100;

const WEAPON_EDGE_COLOURS: Record<number, string> = {
  1: '#64b5f6',
  2: '#ce93d8',
  3: '#fb923c',
};

/** World-unit icon & frame diameters calibrated to PoE2's passive tree spacing (min neighbor ~127, median ~284). */
const NODE_VISUAL_SIZES: Record<PassiveNode['kind'], { icon: number; frame: number }> = {
  normal: { icon: 74, frame: 108 },
  notable: { icon: 108, frame: 162 },
  keystone: { icon: 158, frame: 236 },
  jewel_socket: { icon: 132, frame: 154 },
  ascendancy_start: { icon: 0, frame: 124 },
  mastery: { icon: 0, frame: 0 },
};

interface ResolvedNodeSpec {
  skill: number;
  kind: PassiveNode['kind'];
  x: number;
  y: number;
  iconSize: number;
  frameSize: number;
  iconActive: SpriteFrame | null;
  iconDisabled: SpriteFrame | null;
  frameUnalloc: SpriteFrame | null;
  frameCanAlloc: SpriteFrame | null;
  frameAlloc: SpriteFrame | null;
}

interface ResolvedMasterySpec {
  x: number;
  y: number;
  group: number | undefined;
  active: SpriteFrame | null;
  disabled: SpriteFrame | null;
}

function drawFrame(
  ctx: CanvasRenderingContext2D,
  img: CanvasImageSource | null,
  frame: SpriteFrame | null,
  cx: number,
  cy: number,
  drawW: number,
  drawH: number,
) {
  if (!img || !frame) return;
  ctx.drawImage(img, frame.x, frame.y, frame.w, frame.h, cx - drawW / 2, cy - drawH / 2, drawW, drawH);
}

function drawAspectFrame(
  ctx: CanvasRenderingContext2D,
  img: CanvasImageSource | null,
  frame: SpriteFrame | null,
  cx: number,
  cy: number,
  size: number,
) {
  if (!img || !frame) return;
  const aspect = frame.w > 0 && frame.h > 0 ? frame.w / frame.h : 1;
  const fw = aspect >= 1 ? size : size * aspect;
  const fh = aspect >= 1 ? size / aspect : size;
  ctx.drawImage(img, frame.x, frame.y, frame.w, frame.h, cx - fw / 2, cy - fh / 2, fw, fh);
}

/**
 * High-FPS HTML5 2D Canvas layer rendering PoE2 passive tree artwork underneath the interactive SVG hit layer:
 * - Pre-resolved flat sprite tables (zero per-frame lookup/string churn)
 * - Pre-masked circular skill icon atlases (zero per-node `ctx.clip()` calls)
 * - Overview LOD batching + weapon-set batched edges
 * - 160px overscan GPU `translate3d` live panning for locked 60 FPS drag responsiveness
 */
export const TreeArtCanvas = memo(function TreeArtCanvas({
  ref,
  manifest,
  placed,
  allocated,
  jewels,
  owner,
  view,
  canvasSize,
  className,
  ascendancyId,
  ascExtent,
  heatmapActive,
}: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const renderedViewRef = useRef<ViewBox | null>(null);
  const renderedSceneRef = useRef<object | null>(null);
  const renderedPanRef = useRef<{ tx: number; ty: number }>({ tx: 0, ty: 0 });
  const scaleRef = useRef<number>(1);
  const offsetBaseRef = useRef<{ ox: number; oy: number }>({ ox: 0, oy: 0 });
  const rafRef = useRef<number | null>(null);
  const zoomRebakeRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const edges = useMemo(() => passiveTreeEdges(placed as PassiveNode[]), [placed]);

  // Treat the chosen ascendancy's implicit start medallion as visually active whenever ascendancy nodes exist,
  // so edges rising from the bottom ascendancy root light up even when importers (e.g. WeGame) omit the start hash.
  const visualAllocated = useMemo(() => {
    let ascStart: number | null = null;
    for (const node of placed) {
      if (node.kind === 'ascendancy_start') {
        ascStart = node.skill;
        break;
      }
    }
    if (ascStart === null || allocated.has(ascStart)) return allocated;
    const next = new Set(allocated);
    next.add(ascStart);
    return next;
  }, [placed, allocated]);

  const { nodeSpecs, masterySpecs } = useMemo(() => {
    const nodesOut: ResolvedNodeSpec[] = [];
    const masteriesOut: ResolvedMasterySpec[] = [];
    for (const node of placed) {
      if (node.x === undefined || node.y === undefined) continue;
      if (node.kind === 'mastery') {
        const active = resolveMasteryEffectFrame(manifest, node.skill, true);
        const disabled = resolveMasteryEffectFrame(manifest, node.skill, false);
        if (active || disabled) {
          masteriesOut.push({ x: node.x, y: node.y, group: node.group, active, disabled });
        }
        continue;
      }
      const sizes = NODE_VISUAL_SIZES[node.kind];
      nodesOut.push({
        skill: node.skill,
        kind: node.kind,
        x: node.x,
        y: node.y,
        iconSize: sizes.icon,
        frameSize: sizes.frame,
        iconActive: resolvePassiveIconFrame(manifest, node, true),
        iconDisabled: resolvePassiveIconFrame(manifest, node, false),
        frameUnalloc: resolvePassiveNodeFrame(manifest, node, 'unallocated'),
        frameCanAlloc: resolvePassiveNodeFrame(manifest, node, 'canAllocate'),
        frameAlloc: resolvePassiveNodeFrame(manifest, node, 'allocated'),
      });
    }
    return { nodeSpecs: nodesOut, masterySpecs: masteriesOut };
  }, [manifest, placed]);

  /** Nodes adjacent to at least one allocated node (rendered in PoE2's "CanAllocate" frame state). */
  const reachable = useMemo(() => {
    const adj = new Set<number>();
    for (const node of placed) {
      if (!allocated.has(node.skill)) continue;
      for (const next of node.connections ?? []) {
        if (!allocated.has(next)) adj.add(next);
      }
    }
    for (const edge of edges) {
      if (allocated.has(edge.from) && !allocated.has(edge.to)) adj.add(edge.to);
      if (allocated.has(edge.to) && !allocated.has(edge.from)) adj.add(edge.from);
    }
    return adj;
  }, [placed, allocated, edges]);

  const activeGroups = useMemo(() => {
    const groups = new Set<number>();
    for (const node of placed) {
      if (node.group !== undefined && allocated.has(node.skill)) groups.add(node.group);
    }
    return groups;
  }, [placed, allocated]);

  const jewelFrameBySocket = useMemo(() => {
    const map = new Map<number, SpriteFrame>();
    for (const jewel of jewels) {
      const frame = resolveJewelSocketArt(manifest, jewel.text);
      if (frame) map.set(jewel.socket_node, frame);
    }
    return map;
  }, [manifest, jewels]);

  const sceneVersion = useMemo(
    () => ({}),
    [manifest, nodeSpecs, masterySpecs, allocated, reachable, activeGroups, jewelFrameBySocket, edges, owner, canvasSize, className, ascendancyId, ascExtent, heatmapActive],
  );

  const draw = useCallback((panTx = renderedPanRef.current.tx, panTy = renderedPanRef.current.ty) => {
    const canvas = canvasRef.current;
    if (!canvas || canvasSize.width <= 0 || canvasSize.height <= 0) return;

    const fullCssW = canvasSize.width + OVERSCAN_PX * 2;
    const fullCssH = canvasSize.height + OVERSCAN_PX * 2;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const targetW = Math.round(fullCssW * dpr);
    const targetH = Math.round(fullCssH * dpr);
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    // Exact mirror of SVG `viewBox` (`preserveAspectRatio="xMidYMid meet"`) shifted by OVERSCAN_PX + rendered pan.
    const scale = Math.min(canvasSize.width / view.w, canvasSize.height / view.h);
    const ox = (canvasSize.width - view.w * scale) / 2;
    const oy = (canvasSize.height - view.h * scale) / 2;
    scaleRef.current = scale;
    offsetBaseRef.current = { ox, oy };
    renderedViewRef.current = view;
    renderedPanRef.current = { tx: panTx, ty: panTy };
    const offsetX = OVERSCAN_PX + ox - (view.x - panTx) * scale;
    const offsetY = OVERSCAN_PX + oy - (view.y - panTy) * scale;

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    // Keep canvas transparent: `.tree-canvas.has-tree-art` renders the radial obsidian cosmos backdrop on the GPU.
    ctx.clearRect(0, 0, fullCssW, fullCssH);

    ctx.save();
    ctx.translate(offsetX, offsetY);
    ctx.scale(scale, scale);

    // Visible world rectangle covering the full overscan buffer
    const invScale = 1 / Math.max(scale, 1e-6);
    const pad = 260;
    const visMinX = -offsetX * invScale - pad;
    const visMaxX = (fullCssW - offsetX) * invScale + pad;
    const visMinY = -offsetY * invScale - pad;
    const visMaxY = (fullCssH - offsetY) * invScale + pad;
    const inView = (x: number, y: number, r = 0) =>
      x + r >= visMinX && x - r <= visMaxX && y + r >= visMinY && y - r <= visMaxY;

    // 1. Center hub: class illustration & PoE2 MainCircle ring at (0, 0)
    if (inView(0, 0, 1750)) {
      const classBg = resolveClassBackgroundFrame(manifest, className, null);
      if (classBg) {
        const img = getLoadedSheetImage(manifest, classBg.sheet);
        if (img) {
          ctx.save();
          ctx.globalAlpha = 0.88;
          ctx.beginPath();
          ctx.arc(0, 0, 1240, 0, Math.PI * 2);
          ctx.clip();
          drawFrame(ctx, img, classBg, 0, 0, 2550, 2550);
          ctx.restore();
        }
      }
      const mainCircle = manifest.tree.backgrounds.MainCircle ?? null;
      if (mainCircle) {
        const img = getLoadedSheetImage(manifest, mainCircle.sheet);
        if (img) {
          ctx.save();
          ctx.globalAlpha = 0.92;
          drawFrame(ctx, img, mainCircle, 0, 0, 3120, 3120);
          ctx.restore();
        }
      }
    }

    // 2. Selected Ascendancy circular portrait medallion
    if (ascExtent && ascendancyId) {
      const acx = ascExtent.x + ascExtent.w / 2;
      const acy = ascExtent.y + ascExtent.h / 2;
      const ar = Math.max(ascExtent.w, ascExtent.h) / 2;
      if (inView(acx, acy, ar + 200)) {
        const ascBg = resolveClassBackgroundFrame(manifest, className, ascendancyId);
        if (ascBg) {
          const img = getLoadedSheetImage(manifest, ascBg.sheet);
          if (img) {
            ctx.save();
            ctx.globalAlpha = 0.82;
            ctx.beginPath();
            ctx.arc(acx, acy, ar * 1.02, 0, Math.PI * 2);
            ctx.clip();
            drawFrame(ctx, img, ascBg, acx, acy, ar * 2.15, ar * 2.15);
            ctx.restore();
            const vig = ctx.createRadialGradient(acx, acy, ar * 0.35, acx, acy, ar * 1.02);
            vig.addColorStop(0, 'rgba(8, 10, 14, 0.16)');
            vig.addColorStop(1, 'rgba(8, 10, 14, 0.62)');
            ctx.fillStyle = vig;
            ctx.beginPath();
            ctx.arc(acx, acy, ar * 1.02, 0, Math.PI * 2);
            ctx.fill();
          }
        }
      }
    }

    // 3. Mastery / Cluster decorative background patterns (skip at tiny overview scale to keep canvas crisp)
    const showMasteries = scale * 760 >= 14;
    if (showMasteries) {
      for (const m of masterySpecs) {
        if (!inView(m.x, m.y, 420)) continue;
        const isActive = m.group !== undefined && activeGroups.has(m.group);
        const effectFrame = isActive ? m.active : m.disabled;
        if (!effectFrame) continue;
        const img = getLoadedSheetImage(manifest, effectFrame.sheet);
        if (!img) continue;
        ctx.save();
        ctx.globalAlpha = isActive ? 0.82 : 0.24;
        drawFrame(ctx, img, effectFrame, m.x, m.y, 760, 760);
        ctx.restore();
      }
    }

    // 4. Connections (inactive in 1 stroke pass, active glow in 1 stroke pass, active coloured edges batched by colour)
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.strokeStyle = '#333844';
    ctx.lineWidth = 14;
    const activeByColor = new Map<string, typeof edges>();
    for (const e of edges) {
      if (Math.max(e.x1, e.x2) < visMinX || Math.min(e.x1, e.x2) > visMaxX) continue;
      if (Math.max(e.y1, e.y2) < visMinY || Math.min(e.y1, e.y2) > visMaxY) continue;
      if (visualAllocated.has(e.from) && visualAllocated.has(e.to)) {
        const ws = owner.get(e.from) ?? owner.get(e.to);
        const col = (ws && WEAPON_EDGE_COLOURS[ws]) || '#e3c37b';
        let list = activeByColor.get(col);
        if (!list) { list = []; activeByColor.set(col, list); }
        list.push(e);
      } else {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      }
    }
    ctx.stroke();

    if (activeByColor.size > 0) {
      ctx.beginPath();
      ctx.strokeStyle = 'rgba(216, 182, 111, 0.28)';
      ctx.lineWidth = 44;
      for (const list of activeByColor.values()) {
        for (const e of list) {
          ctx.moveTo(e.x1, e.y1);
          ctx.lineTo(e.x2, e.y2);
        }
      }
      ctx.stroke();

      ctx.lineWidth = 24;
      for (const [col, list] of activeByColor) {
        ctx.beginPath();
        ctx.strokeStyle = col;
        for (const e of list) {
          ctx.moveTo(e.x1, e.y1);
          ctx.lineTo(e.x2, e.y2);
        }
        ctx.stroke();
      }
    }

    // 5. Passive Node Icons, Ornate Frames, and Socketed Jewels (with overview LOD batching!)
    if (!heatmapActive) {
      const detailedNodes = scale * 108 >= 11;
      const showNodeIcons = scale * 74 >= 6.5;

      // Fast-path LOD at far overview zoom: batch 4,500+ tiny unallocated normal/notable dots in 1 path (fill + stroke)!
      if (!detailedNodes) {
        ctx.beginPath();
        for (const spec of nodeSpecs) {
          if (spec.kind !== 'normal' && spec.kind !== 'notable') continue;
          if (allocated.has(spec.skill)) continue;
          if (!inView(spec.x, spec.y, spec.frameSize)) continue;
          const r = spec.kind === 'notable' ? 62 : 40;
          ctx.moveTo(spec.x + r, spec.y);
          ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
        }
        ctx.fillStyle = '#1c202a';
        ctx.fill();
        ctx.strokeStyle = '#474c5a';
        ctx.lineWidth = 10;
        ctx.stroke();
      }

      // Hoist per-draw sheet lookups & batch dark icon backings in 2 path flushes (instead of 1,500+ individual fills).
      const sheetImgCache = new Map<string, HTMLImageElement | null>();
      const maskedImgCache = new Map<string, CanvasImageSource | null>();
      const sheetImg = (sheetId: string) => {
        let hit = sheetImgCache.get(sheetId);
        if (hit === undefined) {
          hit = getLoadedSheetImage(manifest, sheetId);
          sheetImgCache.set(sheetId, hit);
        }
        return hit;
      };
      const maskedImg = (sheetId: string) => {
        let hit = maskedImgCache.get(sheetId);
        if (hit === undefined) {
          hit = getCircularMaskedSheet(manifest, sheetId);
          maskedImgCache.set(sheetId, hit);
        }
        return hit;
      };

      const visibleSpecs: ResolvedNodeSpec[] = [];
      for (const spec of nodeSpecs) {
        const isAlloc = visualAllocated.has(spec.skill);
        if (!detailedNodes && !isAlloc && (spec.kind === 'normal' || spec.kind === 'notable')) {
          continue;
        }
        if (!inView(spec.x, spec.y, spec.frameSize)) continue;
        visibleSpecs.push(spec);
      }

      // Batched circular dark icon backings (unallocated, then allocated)
      ctx.beginPath();
      for (const spec of visibleSpecs) {
        if (spec.kind === 'jewel_socket' || spec.iconSize <= 0 || visualAllocated.has(spec.skill)) continue;
        const r = spec.iconSize * 0.5;
        ctx.moveTo(spec.x + r, spec.y);
        ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
      }
      ctx.fillStyle = '#0f1218';
      ctx.fill();

      ctx.beginPath();
      for (const spec of visibleSpecs) {
        if (spec.kind === 'jewel_socket' || spec.iconSize <= 0 || !visualAllocated.has(spec.skill)) continue;
        const r = spec.iconSize * 0.5;
        ctx.moveTo(spec.x + r, spec.y);
        ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
      }
      ctx.fillStyle = '#1a150c';
      ctx.fill();

      // Draw crisp sprites for all visible detailed nodes (and keystones, jewel sockets, allocated nodes at overview)
      for (const spec of visibleSpecs) {
        const isAlloc = visualAllocated.has(spec.skill);
        const isReachable = !isAlloc && reachable.has(spec.skill);
        const frame = isAlloc ? spec.frameAlloc : isReachable ? spec.frameCanAlloc : spec.frameUnalloc;

        if (spec.kind === 'jewel_socket') {
          if (frame) {
            drawAspectFrame(ctx, sheetImg(frame.sheet), frame, spec.x, spec.y, spec.frameSize);
          }
          const jewelFrame = jewelFrameBySocket.get(spec.skill);
          if (jewelFrame) {
            drawFrame(ctx, sheetImg(jewelFrame.sheet), jewelFrame, spec.x, spec.y, spec.iconSize, spec.iconSize);
          }
          continue;
        }

        if (spec.iconSize > 0 && showNodeIcons) {
          const iconFrame = isAlloc ? spec.iconActive : spec.iconDisabled;
          if (iconFrame) {
            const img = maskedImg(iconFrame.sheet);
            if (img) {
              drawFrame(ctx, img, iconFrame, spec.x, spec.y, spec.iconSize, spec.iconSize);
            }
          }
        }

        if (frame) {
          drawAspectFrame(ctx, sheetImg(frame.sheet), frame, spec.x, spec.y, spec.frameSize);
        }
      }
    }

    ctx.restore();
  }, [manifest, nodeSpecs, masterySpecs, allocated, visualAllocated, reachable, activeGroups, jewelFrameBySocket, edges, owner, view, canvasSize, className, ascendancyId, ascExtent, heatmapActive]);

  const scheduleDraw = useCallback(() => {
    if (rafRef.current !== null) return;
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = null;
      if (zoomRebakeRef.current !== null) {
        clearTimeout(zoomRebakeRef.current);
        zoomRebakeRef.current = null;
        if (canvasRef.current) canvasRef.current.style.transform = '';
      }
      draw(renderedPanRef.current.tx, renderedPanRef.current.ty);
    });
  }, [draw]);

  useImperativeHandle(ref, () => ({
    setPanOffset(tx: number, ty: number) {
      const canvas = canvasRef.current;
      if (!canvas) return;
      if (zoomRebakeRef.current !== null) {
        clearTimeout(zoomRebakeRef.current);
        zoomRebakeRef.current = null;
        canvas.style.transform = '';
        draw(tx, ty);
        return;
      }
      if (tx === 0 && ty === 0) {
        canvas.style.transform = '';
        if (renderedPanRef.current.tx !== 0 || renderedPanRef.current.ty !== 0) {
          draw(0, 0);
        }
        return;
      }
      const dxPx = (tx - renderedPanRef.current.tx) * scaleRef.current;
      const dyPx = (ty - renderedPanRef.current.ty) * scaleRef.current;
      if (Math.abs(dxPx) < GPU_PAN_LIMIT_PX && Math.abs(dyPx) < GPU_PAN_LIMIT_PX) {
        canvas.style.transform = `translate3d(${dxPx}px, ${dyPx}px, 0)`;
      } else {
        canvas.style.transform = '';
        draw(tx, ty);
      }
    },
  }), [draw]);

  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const sameScene = renderedSceneRef.current === sceneVersion;
    const baked = renderedViewRef.current;
    const panBaked = renderedPanRef.current;

    // GPU scale + translate fast path for pure wheel zoom: keeps the overscan Canvas pixel-locked to SVG at 60 FPS
    // and rebakes crisp once zoom stops (100 ms) or crosses the crisp scale / overscan coverage boundary.
    if (
      sameScene
      && baked
      && panBaked.tx === 0
      && panBaked.ty === 0
      && view.w > 0
      && view.h > 0
      && baked.w > 0
      && baked.h > 0
      && Math.abs(baked.w / baked.h - view.w / view.h) < 1e-4
    ) {
      const k = baked.w / view.w;
      if (Math.abs(k - 1) > 1e-4 && k >= GPU_ZOOM_MIN && k <= GPU_ZOOM_MAX) {
        const cw = canvasSize.width;
        const ch = canvasSize.height;
        const s0 = scaleRef.current;
        const { ox, oy } = offsetBaseRef.current;
        const txPx = (baked.x - view.x) * k * s0 + (ox + OVERSCAN_PX) * (1 - k);
        const tyPx = (baked.y - view.y) * k * s0 + (oy + OVERSCAN_PX) * (1 - k);
        const fullCssW = cw + OVERSCAN_PX * 2;
        const fullCssH = ch + OVERSCAN_PX * 2;
        const left = txPx - OVERSCAN_PX;
        const top = tyPx - OVERSCAN_PX;
        const right = txPx + fullCssW * k - OVERSCAN_PX;
        const bottom = tyPx + fullCssH * k - OVERSCAN_PX;
        if (left <= 0 && top <= 0 && right >= cw && bottom >= ch) {
          canvas.style.transform = `translate3d(${txPx}px, ${tyPx}px, 0) scale(${k})`;
          if (zoomRebakeRef.current !== null) clearTimeout(zoomRebakeRef.current);
          zoomRebakeRef.current = setTimeout(() => {
            zoomRebakeRef.current = null;
            if (canvasRef.current) canvasRef.current.style.transform = '';
            draw(0, 0);
          }, ZOOM_REBAKE_MS);
          return;
        }
      }
    }

    if (zoomRebakeRef.current !== null) {
      clearTimeout(zoomRebakeRef.current);
      zoomRebakeRef.current = null;
    }
    canvas.style.transform = '';
    renderedSceneRef.current = sceneVersion;
    draw(0, 0);
  }, [draw, sceneVersion, view, canvasSize]);

  useEffect(() => subscribeArtSheets(scheduleDraw), [scheduleDraw]);

  useEffect(() => () => {
    if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
    if (zoomRebakeRef.current !== null) clearTimeout(zoomRebakeRef.current);
  }, []);

  return <canvas ref={canvasRef} className="tree-art-canvas" aria-hidden="true" />;
});

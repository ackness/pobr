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
import type { passiveTreeEdges, ViewBox } from '../../lib/treeGeometry';
import type { WeaponSetNumber } from '../../lib/weaponSets';
import {
  buildTreeWeaponView,
  classifyTreeEdge,
  scaledWeaponDash,
  WEAPON_SET_STYLES,
  type TreeWeaponViewState,
} from './weaponSetView';

export interface TreeArtCanvasHandle {
  /** Imperatively apply live drag offset (world units) in sync with SVG scene translation. */
  setPanOffset: (tx: number, ty: number) => void;
}

interface Props {
  ref?: Ref<TreeArtCanvasHandle>;
  manifest: ArtManifest;
  placed: readonly PassiveNode[];
  edges: ReturnType<typeof passiveTreeEdges>;
  allocated: ReadonlySet<number>;
  visualAllocated: ReadonlySet<number>;
  jewels: BuildSession['jewels'];
  owner: ReadonlyMap<number, number>;
  weaponView?: TreeWeaponViewState;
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

const DIMMED_NODE_ALPHA = 0.42;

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
 * - Overview LOD batching + weapon-set batched edges with colorblind-safe dash/halo/badge encoding
 * - 160px overscan GPU `translate3d` live panning for locked 60 FPS drag responsiveness
 */
export const TreeArtCanvas = memo(function TreeArtCanvas({
  ref,
  manifest,
  placed,
  edges,
  allocated,
  visualAllocated,
  jewels,
  owner,
  weaponView,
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

  const fallbackView = useMemo<TreeWeaponViewState>(() => {
    if (weaponView) return weaponView;
    const base = buildTreeWeaponView(placed, allocated, undefined, 1, 'all', false);
    const visibleOwner = new Map<number, WeaponSetNumber>();
    for (const [skill, set] of owner) {
      if ((set === 1 || set === 2 || set === 3) && visualAllocated.has(skill)) {
        visibleOwner.set(skill, set);
      }
    }
    return {
      ...base,
      allOwner: visibleOwner,
      visibleOwner,
      visibleAllocated: visualAllocated,
      highlightedNodes: new Set(visibleOwner.keys()),
      dimmedNodes: new Set<number>(),
      dimShared: false,
    };
  }, [weaponView, placed, allocated, owner, visualAllocated]);

  const effectiveView = weaponView ?? fallbackView;
  const visibleAllocated = effectiveView.visibleAllocated;
  const dimmedNodes = effectiveView.dimmedNodes;
  const visibleOwner = effectiveView.visibleOwner;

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

  /** Nodes adjacent to at least one visible allocated node (suppressed in exclusive-only isolation). */
  const reachable = useMemo(() => {
    const adj = new Set<number>();
    if (effectiveView.exclusiveOnly) return adj;
    for (const node of placed) {
      if (!visibleAllocated.has(node.skill)) continue;
      for (const next of node.connections ?? []) {
        if (!visibleAllocated.has(next)) adj.add(next);
      }
    }
    for (const edge of edges) {
      if (visibleAllocated.has(edge.from) && !visibleAllocated.has(edge.to)) adj.add(edge.to);
      if (visibleAllocated.has(edge.to) && !visibleAllocated.has(edge.from)) adj.add(edge.from);
    }
    return adj;
  }, [placed, visibleAllocated, edges, effectiveView.exclusiveOnly]);

  const activeGroups = useMemo(() => {
    const groups = new Set<number>();
    for (const node of placed) {
      if (node.group !== undefined && visibleAllocated.has(node.skill)) groups.add(node.group);
    }
    return groups;
  }, [placed, visibleAllocated]);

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
    [manifest, nodeSpecs, masterySpecs, effectiveView, reachable, activeGroups, jewelFrameBySocket, edges, canvasSize, className, ascendancyId, ascExtent, heatmapActive],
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
        ctx.globalAlpha = isActive ? (effectiveView.dimShared ? 0.38 : 0.82) : 0.24;
        drawFrame(ctx, img, effectFrame, m.x, m.y, 760, 760);
        ctx.restore();
      }
    }

    // 4. Connections: inactive -> dimmed shared -> bright shared -> highlighted weapon-set branches
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.strokeStyle = '#333844';
    ctx.lineWidth = 14;
    const sharedBrightEdges: typeof edges = [];
    const sharedDimEdges: typeof edges = [];
    const weaponEdges: Record<WeaponSetNumber, typeof edges> = { 1: [], 2: [], 3: [] };
    for (const e of edges) {
      if (Math.max(e.x1, e.x2) < visMinX || Math.min(e.x1, e.x2) > visMaxX) continue;
      if (Math.max(e.y1, e.y2) < visMinY || Math.min(e.y1, e.y2) > visMaxY) continue;
      const kind = classifyTreeEdge(e.from, e.to, effectiveView);
      if (kind.kind === 'inactive') {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      } else if (kind.kind === 'shared') {
        (kind.dimmed ? sharedDimEdges : sharedBrightEdges).push(e);
      } else {
        weaponEdges[kind.set].push(e);
      }
    }
    ctx.stroke();

    if (sharedDimEdges.length > 0) {
      ctx.beginPath();
      ctx.strokeStyle = 'rgba(182, 158, 112, 0.38)';
      ctx.lineWidth = 16;
      for (const e of sharedDimEdges) {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      }
      ctx.stroke();
    }

    if (sharedBrightEdges.length > 0) {
      ctx.beginPath();
      ctx.strokeStyle = 'rgba(216, 182, 111, 0.28)';
      ctx.lineWidth = 44;
      for (const e of sharedBrightEdges) {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      }
      ctx.stroke();

      ctx.beginPath();
      ctx.strokeStyle = '#e3c37b';
      ctx.lineWidth = 24;
      for (const e of sharedBrightEdges) {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      }
      ctx.stroke();
    }

    for (const set of [1, 2, 3] as const) {
      const list = weaponEdges[set];
      if (list.length === 0) continue;
      const style = WEAPON_SET_STYLES[set];
      ctx.beginPath();
      ctx.strokeStyle = style.glow;
      ctx.lineWidth = Math.max(38, 5 * invScale);
      for (const e of list) {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      }
      ctx.stroke();

      ctx.beginPath();
      ctx.strokeStyle = style.color;
      ctx.lineWidth = Math.max(24, 2.8 * invScale);
      const hasDash = style.dash.length > 0 && typeof ctx.setLineDash === 'function';
      if (hasDash) {
        // Butt caps prevent dash endpoints from bridging gaps when zoomed out.
        ctx.lineCap = 'butt';
        ctx.setLineDash(scaledWeaponDash(style, invScale));
      }
      for (const e of list) {
        ctx.moveTo(e.x1, e.y1);
        ctx.lineTo(e.x2, e.y2);
      }
      ctx.stroke();
      if (hasDash) {
        ctx.setLineDash([]);
        ctx.lineCap = 'round';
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
          if (visibleAllocated.has(spec.skill)) continue;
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
      const highlightedSpecs: { spec: ResolvedNodeSpec; set: WeaponSetNumber }[] = [];
      for (const spec of nodeSpecs) {
        const isAlloc = visibleAllocated.has(spec.skill);
        if (!detailedNodes && !isAlloc && (spec.kind === 'normal' || spec.kind === 'notable')) {
          continue;
        }
        if (!inView(spec.x, spec.y, spec.frameSize)) continue;
        visibleSpecs.push(spec);
        const ws = visibleOwner.get(spec.skill);
        if (ws !== undefined) highlightedSpecs.push({ spec, set: ws });
      }

      // Batched circular dark icon backings (unallocated, then allocated)
      ctx.beginPath();
      for (const spec of visibleSpecs) {
        if (spec.kind === 'jewel_socket' || spec.iconSize <= 0 || visibleAllocated.has(spec.skill)) continue;
        const r = spec.iconSize * 0.5;
        ctx.moveTo(spec.x + r, spec.y);
        ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
      }
      ctx.fillStyle = '#0f1218';
      ctx.fill();

      ctx.beginPath();
      for (const spec of visibleSpecs) {
        if (spec.kind === 'jewel_socket' || spec.iconSize <= 0 || !visibleAllocated.has(spec.skill)) continue;
        const r = spec.iconSize * 0.5;
        ctx.moveTo(spec.x + r, spec.y);
        ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
      }
      ctx.fillStyle = '#1a150c';
      ctx.fill();

      // Draw crisp sprites for all visible detailed nodes (and keystones, jewel sockets, allocated nodes at overview)
      for (const spec of visibleSpecs) {
        const isAlloc = visibleAllocated.has(spec.skill);
        const isDimmed = isAlloc && dimmedNodes.has(spec.skill);
        const isReachable = !isAlloc && reachable.has(spec.skill);
        const frame = isAlloc ? spec.frameAlloc : isReachable ? spec.frameCanAlloc : spec.frameUnalloc;

        if (isDimmed) {
          ctx.save();
          ctx.globalAlpha = DIMMED_NODE_ALPHA;
        }

        if (spec.kind === 'jewel_socket') {
          if (frame) {
            drawAspectFrame(ctx, sheetImg(frame.sheet), frame, spec.x, spec.y, spec.frameSize);
          }
          const jewelFrame = jewelFrameBySocket.get(spec.skill);
          if (jewelFrame) {
            drawFrame(ctx, sheetImg(jewelFrame.sheet), jewelFrame, spec.x, spec.y, spec.iconSize, spec.iconSize);
          }
          if (isDimmed) ctx.restore();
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

        if (isDimmed) ctx.restore();
      }

      // 6. High-contrast weapon-set exclusive beacons + numeric badges (`1` / `2` / `3`)
      if (highlightedSpecs.length > 0) {
        const minGlowRadius = 6.2 * invScale;
        const minRingRadius = 5.6 * invScale;
        const haloLine = Math.max(24, 4.2 * invScale);
        const ringLine = Math.max(15, 2.2 * invScale);
        for (const set of [1, 2, 3] as const) {
          const style = WEAPON_SET_STYLES[set];
          const entries = highlightedSpecs.filter(entry => entry.set === set);
          if (entries.length === 0) continue;

          ctx.beginPath();
          for (const { spec } of entries) {
            const r = Math.max(spec.frameSize * 0.56, minGlowRadius);
            ctx.moveTo(spec.x + r, spec.y);
            ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
          }
          ctx.strokeStyle = style.glow;
          ctx.lineWidth = haloLine;
          ctx.stroke();

          ctx.beginPath();
          for (const { spec } of entries) {
            const r = Math.max(spec.frameSize * 0.53, minRingRadius);
            ctx.moveTo(spec.x + r, spec.y);
            ctx.arc(spec.x, spec.y, r, 0, Math.PI * 2);
          }
          ctx.strokeStyle = style.color;
          ctx.lineWidth = ringLine;
          const hasDash = style.dash.length > 0 && typeof ctx.setLineDash === 'function';
          if (hasDash) {
            ctx.lineCap = 'butt';
            ctx.setLineDash(scaledWeaponDash(style, invScale, 0.65));
          }
          ctx.stroke();
          if (hasDash) {
            ctx.setLineDash([]);
            ctx.lineCap = 'round';
          }
        }

        const badgeAllNodes = scale * 108 >= 9.5;
        const badgeNotableNodes = scale * 108 >= 4.2;
        if (badgeNotableNodes && typeof ctx.fillText === 'function') {
          let badgeTargets = badgeAllNodes
            ? highlightedSpecs
            : highlightedSpecs.filter(({ spec }) => spec.kind === 'notable' || spec.kind === 'keystone');
          // Ensure every visible weapon set shows at least one badge even if its branch has only normal nodes.
          if (!badgeAllNodes) {
            const badgedSets = new Set(badgeTargets.map(entry => entry.set));
            const fallback: typeof highlightedSpecs = [];
            for (const set of [1, 2, 3] as const) {
              if (badgedSets.has(set)) continue;
              const first = highlightedSpecs.find(entry => entry.set === set);
              if (first) fallback.push(first);
            }
            if (fallback.length > 0) badgeTargets = [...badgeTargets, ...fallback];
          }
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          for (const { spec, set } of badgeTargets) {
            const style = WEAPON_SET_STYLES[set];
            const badgeR = Math.max(spec.frameSize * 0.27, 7.5 * invScale);
            const offset = Math.max(spec.frameSize * 0.45, 7.5 * invScale);
            const bx = spec.x + offset;
            const by = spec.y - offset;

            ctx.beginPath();
            ctx.arc(bx, by, badgeR, 0, Math.PI * 2);
            ctx.fillStyle = '#090c12';
            ctx.fill();
            ctx.strokeStyle = style.color;
            ctx.lineWidth = Math.max(10, 1.8 * invScale);
            ctx.stroke();

            ctx.fillStyle = style.color;
            ctx.font = `700 ${Math.round(badgeR * 1.35)}px system-ui, -apple-system, sans-serif`;
            ctx.fillText(String(set), bx, by + badgeR * 0.06);
          }
        }
      }
    }

    ctx.restore();
  }, [manifest, nodeSpecs, masterySpecs, effectiveView, visibleAllocated, dimmedNodes, visibleOwner, reachable, activeGroups, jewelFrameBySocket, edges, view, canvasSize, className, ascendancyId, ascExtent, heatmapActive]);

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

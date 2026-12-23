import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ArtManifest } from '../../lib/artAtlas';
import { setArtManifestForTest } from '../../lib/artAtlas';
import type { ViewBox } from '../../lib/treeGeometry';

const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({
    refs: true,
    memo: 'deps',
    callback: 'deps',
    effects: { comparison: 'objectIs', cleanup: 'previous' },
    layoutEffect: 'effect',
  });
});

const handleHolder = vi.hoisted(() => ({ current: null as { setPanOffset: (tx: number, ty: number) => void } | null }));
const sheetSubscribers = vi.hoisted(() => new Set<() => void>());

vi.mock('react', async original => {
  const actual = await original<typeof import('react')>();
  const mocked = hooks.mockReact(actual);
  return {
    ...mocked,
    memo: (fn: unknown) => fn,
    useImperativeHandle: (_ref: unknown, factory: () => { setPanOffset: (tx: number, ty: number) => void }) => {
      handleHolder.current = factory();
    },
  };
});

vi.mock('../../lib/artAtlas', async original => {
  const actual = await original<typeof import('../../lib/artAtlas')>();
  return {
    ...actual,
    subscribeArtSheets: (listener: () => void) => {
      sheetSubscribers.add(listener);
      return () => { sheetSubscribers.delete(listener); };
    },
  };
});

import { TreeArtCanvas } from './TreeArtCanvas';
import { buildTreeWeaponView } from './weaponSetView';

const MANIFEST: ArtManifest = {
  schema: 'repoe-art-manifest/v1',
  game: 'poe2',
  game_patch: '1.0.0.5',
  realm: 'international',
  sheets: {},
  items: {},
  items_by_name: {},
  uniques: {},
  jewel_sockets: {},
  tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
  ui: {},
};

function makeFakeCanvas() {
  const translateCalls: [number, number][] = [];
  const dashStrokes: { dash: number[]; lineCap: string; lineWidth: number; strokeStyle: string }[] = [];
  let currentDash: number[] = [];
  const ctx = {
    setTransform: vi.fn(),
    clearRect: vi.fn(),
    save: vi.fn(),
    restore: vi.fn(),
    translate: vi.fn((x: number, y: number) => { translateCalls.push([x, y]); }),
    scale: vi.fn(),
    beginPath: vi.fn(),
    moveTo: vi.fn(),
    lineTo: vi.fn(),
    arc: vi.fn(),
    clip: vi.fn(),
    fill: vi.fn(),
    stroke: vi.fn(() => {
      if (currentDash.length > 0) {
        dashStrokes.push({
          dash: [...currentDash],
          lineCap: ctx.lineCap,
          lineWidth: ctx.lineWidth,
          strokeStyle: ctx.strokeStyle,
        });
      }
    }),
    drawImage: vi.fn(),
    setLineDash: vi.fn((dash: number[]) => { currentDash = dash; }),
    fillText: vi.fn(),
    lineCap: 'round',
    strokeStyle: '',
    fillStyle: '',
    lineWidth: 1,
    globalAlpha: 1,
    textAlign: 'center',
    textBaseline: 'middle',
    font: '',
  };
  const canvas = {
    width: 0,
    height: 0,
    style: { transform: '' },
    getContext: vi.fn(() => ctx),
  };
  return { canvas, ctx, translateCalls, dashStrokes };
}

describe('TreeArtCanvas', () => {
  const rafQueue: FrameRequestCallback[] = [];

  beforeEach(() => {
    hooks.reset();
    handleHolder.current = null;
    sheetSubscribers.clear();
    rafQueue.length = 0;
    vi.stubGlobal('window', { devicePixelRatio: 1 });
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());
  });

  afterEach(() => {
    setArtManifestForTest(null);
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  const baseProps = {
    manifest: MANIFEST,
    placed: [],
    edges: [],
    allocated: new Set<number>(),
    visualAllocated: new Set<number>(),
    jewels: [],
    owner: new Map<number, number>(),
    canvasSize: { width: 800, height: 600 },
    ascExtent: null,
    heatmapActive: false,
  };

  function renderArt(view: ViewBox, canvas: ReturnType<typeof makeFakeCanvas>['canvas']) {
    hooks.beginRender();
    const el = (TreeArtCanvas as unknown as (p: unknown) => unknown)({ ...baseProps, view });
    // First ref slot in TreeArtCanvas is canvasRef.
    const canvasRefSlot = hooks.slots[0] as { current: unknown };
    canvasRefSlot.current = canvas;
    hooks.runEffects();
    return el;
  }

  it('skips GPU zoom fast path when aspect ratio changes and uses it for same-aspect wheel zoom', () => {
    vi.useFakeTimers();
    const { canvas, ctx } = makeFakeCanvas();

    renderArt({ x: 0, y: 0, w: 2000, h: 1500 }, canvas);
    expect(ctx.clearRect).toHaveBeenCalledTimes(1);
    expect(canvas.style.transform).toBe('');

    // Same aspect ratio (4:3) zoom-in by ~1.15x uses GPU transform fast path without redrawing immediately.
    renderArt({ x: 100, y: 75, w: 1740, h: 1305 }, canvas);
    expect(ctx.clearRect).toHaveBeenCalledTimes(1);
    expect(canvas.style.transform).toContain('scale(');

    // Let rebake timer settle so baked view matches (1740x1305).
    vi.advanceTimersByTime(150);
    expect(ctx.clearRect).toHaveBeenCalledTimes(2);
    expect(canvas.style.transform).toBe('');

    // Switching to a different aspect ratio (1:1 square, e.g. Focus Ascendancy) bypasses GPU zoom fast path and redraws directly.
    renderArt({ x: 200, y: 200, w: 1500, h: 1500 }, canvas);
    expect(ctx.clearRect).toHaveBeenCalledTimes(3);
    expect(canvas.style.transform).toBe('');
  });

  it('preserves active drag pan offset when scheduleDraw fires mid-drag', () => {
    const { canvas, translateCalls } = makeFakeCanvas();
    const view: ViewBox = { x: 0, y: 0, w: 2000, h: 1500 };

    renderArt(view, canvas);
    expect(translateCalls).toHaveLength(1);
    const initialTranslate = translateCalls[0];

    // Large drag (> GPU_PAN_LIMIT_PX) rebakes at pan (500, 250).
    handleHolder.current!.setPanOffset(500, 250);
    expect(translateCalls).toHaveLength(2);
    const draggedTranslate = translateCalls[1];
    expect(draggedTranslate).not.toEqual(initialTranslate);

    // Additional short drag applies GPU translate3d on top of (500, 250).
    handleHolder.current!.setPanOffset(550, 275);
    expect(canvas.style.transform).toContain('translate3d(');
    const gpuTransformBeforeSheetLoad = canvas.style.transform;

    // A sheet finishing decode mid-drag redraws at (500, 250) and preserves the GPU translate3d instead of snapping to (0, 0).
    for (const listener of sheetSubscribers) listener();
    expect(rafQueue).toHaveLength(1);
    rafQueue.shift()!(0);

    expect(translateCalls).toHaveLength(3);
    expect(translateCalls[2]).toEqual(draggedTranslate);
    expect(canvas.style.transform).toBe(gpuTransformBeforeSheetLoad);
  });

  it('draws butt-capped dashed/dotted edges with visible gaps at overview zoom and hides inactive badges', () => {
    const { canvas, ctx, dashStrokes } = makeFakeCanvas();
    const placed = [
      { skill: 1, id: 's', name: 'Shared', kind: 'normal' as const, x: 0, y: 0, connections: [2, 3] },
      { skill: 2, id: 'w2', name: 'Set 2', kind: 'notable' as const, x: 200, y: 0, connections: [1] },
      { skill: 3, id: 'w3', name: 'Set 3', kind: 'notable' as const, x: -200, y: 0, connections: [1] },
    ];
    const edges = [
      { from: 1, to: 2, x1: 0, y1: 0, x2: 200, y2: 0 },
      { from: 1, to: 3, x1: 0, y1: 0, x2: -200, y2: 0 },
    ];
    const swap = {
      active: 2 as const,
      alternate_items: [],
      third_items: [],
      exclusive_nodes: [[], [2]] as [number[], number[]],
      third_exclusive_nodes: [3],
    };
    const activeSet2View = buildTreeWeaponView(placed, new Set([1, 2]), swap, 2, 'active', false);

    // Zoomed-in view: Set 2 draws butt-capped dashed edge & badge "2"; hidden Set 3 badge "3" is omitted.
    hooks.beginRender();
    (TreeArtCanvas as unknown as (p: unknown) => unknown)({
      ...baseProps,
      placed,
      edges,
      allocated: new Set([1, 2]),
      visualAllocated: activeSet2View.visibleAllocated,
      owner: activeSet2View.allOwner,
      weaponView: activeSet2View,
      view: { x: -400, y: -300, w: 800, h: 600 },
    });
    const canvasRefSlot = hooks.slots[0] as { current: unknown };
    canvasRefSlot.current = canvas;
    hooks.runEffects();

    expect(dashStrokes.some(s => s.lineCap === 'butt' && s.dash[0] === 46 && s.dash[1] === 32)).toBe(true);
    expect(ctx.lineCap).toBe('round');
    expect(ctx.fillText).toHaveBeenCalledWith('2', expect.any(Number), expect.any(Number));
    expect(ctx.fillText).not.toHaveBeenCalledWith('3', expect.any(Number), expect.any(Number));

    // Overview zoom (scale = 0.05) in Merged view: both Set 2 and Set 3 keep butt caps and gaps > stroke width.
    dashStrokes.length = 0;
    const mergedView = buildTreeWeaponView(placed, new Set([1, 2]), swap, 2, 'all', false);
    hooks.beginRender();
    (TreeArtCanvas as unknown as (p: unknown) => unknown)({
      ...baseProps,
      placed,
      edges,
      allocated: new Set([1, 2]),
      visualAllocated: mergedView.visibleAllocated,
      owner: mergedView.allOwner,
      weaponView: mergedView,
      view: { x: -8000, y: -6000, w: 16000, h: 12000 },
    });
    hooks.runEffects();

    const set2Edge = dashStrokes.find(s => s.strokeStyle === '#fb923c');
    const set3Edge = dashStrokes.find(s => s.strokeStyle === '#f8fafc');
    expect(set2Edge?.lineCap).toBe('butt');
    expect(set2Edge!.dash[1]).toBeGreaterThan(set2Edge!.lineWidth);
    expect(set3Edge?.lineCap).toBe('butt');
    expect(set3Edge!.dash[1]).toBeGreaterThan(set3Edge!.lineWidth);
  });
});

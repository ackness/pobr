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
    stroke: vi.fn(),
    drawImage: vi.fn(),
    lineCap: 'round',
    strokeStyle: '',
    fillStyle: '',
    lineWidth: 1,
    globalAlpha: 1,
  };
  const canvas = {
    width: 0,
    height: 0,
    style: { transform: '' },
    getContext: vi.fn(() => ctx),
  };
  return { canvas, ctx, translateCalls };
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
});

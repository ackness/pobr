import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ViewBox } from '../../lib/treeGeometry';

const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({
    refs: true,
    callback: 'deps',
    effects: { comparison: 'objectIs', cleanup: 'previous' },
    layoutEffect: 'ignore',
  });
});

vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('./pixelSize', () => ({ fitToParentInPixels: () => () => {} }));

import { useTreePanZoom } from './useTreePanZoom';

describe('useTreePanZoom', () => {
  const rafQueue: FrameRequestCallback[] = [];

  beforeEach(() => {
    hooks.reset();
    rafQueue.length = 0;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());
    vi.stubGlobal('DOMPoint', class FakeDOMPoint {
      constructor(public x: number, public y: number) {}
      matrixTransform() {
        return { x: this.x, y: this.y };
      }
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('ignores wheel events with deltaY === 0 (horizontal trackpad scroll) and zooms on non-zero deltaY', () => {
    const fullExtent: ViewBox = { x: 0, y: 0, w: 4000, h: 3000 };
    const setViewBox = vi.fn();

    hooks.beginRender();
    const api = useTreePanZoom([], fullExtent, fullExtent, setViewBox, vi.fn());
    api.svgRef.current = {
      getScreenCTM: () => ({ inverse: () => ({}) }),
    } as unknown as SVGSVGElement;

    // Horizontal trackpad scroll (deltaX !== 0, deltaY === 0) must not zoom or queue rAF.
    api.onWheel({ deltaX: 40, deltaY: 0, clientX: 500, clientY: 400 } as unknown as React.WheelEvent<SVGSVGElement>);
    expect(rafQueue).toHaveLength(0);
    expect(setViewBox).not.toHaveBeenCalled();

    // Vertical scroll zooms normally.
    api.onWheel({ deltaX: 0, deltaY: -100, clientX: 500, clientY: 400 } as unknown as React.WheelEvent<SVGSVGElement>);
    expect(rafQueue).toHaveLength(1);
    rafQueue.shift()!(0);
    expect(setViewBox).toHaveBeenCalledTimes(1);
    expect(setViewBox.mock.calls[0][0].w).toBeLessThan(fullExtent.w);
  });
});

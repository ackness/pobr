import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ArtManifest, SpriteFrame } from '../../lib/artAtlas';

const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({
    refs: true,
    effects: { comparison: 'objectIs', cleanup: 'previous' },
  });
});

vi.mock('react', async original => {
  const actual = await original<typeof import('react')>();
  return {
    ...hooks.mockReact(actual),
    useId: () => ':r1:',
  };
});

import { ArtSprite } from './ArtSprite';

const MANIFEST: ArtManifest = {
  schema: 'repoe-art-manifest/v1',
  game: 'poe2',
  game_patch: '1.0.0.5',
  realm: 'international',
  sheets: {
    'items-0': { file: 'sheets/items-0.webp', url: '/data/h/1234567890abcdef/art/items-0.webp', width: 512, height: 512, bytes: 1000, sha256: 'a'.repeat(64) },
  },
  items: {},
  items_by_name: {},
  uniques: {},
  jewel_sockets: {},
  tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
  ui: {},
};

const FRAME: SpriteFrame = { sheet: 'items-0', x: 0, y: 0, w: 64, h: 64 };

describe('ArtSprite lazy observation', () => {
  let observerCallback: IntersectionObserverCallback | null = null;
  let observed: Element[] = [];
  const fakeSvgElement = { tagName: 'svg' } as unknown as SVGSVGElement;

  beforeEach(() => {
    hooks.reset();
    observerCallback = null;
    observed = [];
    class FakeIntersectionObserver {
      constructor(cb: IntersectionObserverCallback) {
        observerCallback = cb;
      }
      observe(el: Element) {
        observed.push(el);
      }
      unobserve(el: Element) {
        observed = observed.filter(item => item !== el);
      }
      disconnect() {
        observed = [];
      }
    }
    vi.stubGlobal('IntersectionObserver', FakeIntersectionObserver);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  function renderSprite(manifest: ArtManifest | null, frame: SpriteFrame | null, attachSvg = false) {
    hooks.beginRender();
    const html = renderToStaticMarkup(<ArtSprite manifest={manifest} frame={frame} lazy />);
    if (attachSvg) {
      // First ref slot in ArtSprite is svgRef.
      (hooks.slots[0] as { current: SVGSVGElement | null }).current = fakeSvgElement;
    }
    hooks.runEffects();
    return html;
  }

  it('registers IntersectionObserver when manifest arrives after initial lazy render', () => {
    // Render 1: manifest not yet loaded -> returns null, svgRef stays null, observer not attached.
    expect(renderSprite(null, FRAME, false)).toBe('');
    expect(observed).toHaveLength(0);

    // Render 2: manifest arrives -> <svg> mounts, effect re-runs because hasSprite flipped true -> observes svgRef.
    const hiddenHtml = renderSprite(MANIFEST, FRAME, true);
    expect(hiddenHtml).toContain('<svg');
    expect(hiddenHtml).not.toContain('<image');
    expect(observed).toEqual([fakeSvgElement]);

    // Intersection fires -> sets visible = true -> next render mounts <image href>.
    observerCallback?.(
      [{ target: fakeSvgElement, isIntersecting: true } as unknown as IntersectionObserverEntry],
      {} as IntersectionObserver,
    );
    const visibleHtml = renderSprite(MANIFEST, FRAME, true);
    expect(visibleHtml).toContain('<image');
    expect(visibleHtml).toContain(MANIFEST.sheets['items-0'].url);
  });

  it('ignores prototype keys on manifest.sheets lookup', () => {
    const html = renderSprite(MANIFEST, { ...FRAME, sheet: 'toString' }, false);
    expect(html).toBe('');
  });
});

import { useEffect, useId, useRef, useState, type CSSProperties } from 'react';
import type { ArtManifest, SpriteFrame } from '../../lib/artAtlas';

interface Props {
  manifest: ArtManifest | null;
  frame: SpriteFrame | null;
  className?: string;
  style?: CSSProperties;
  /** Default `'xMidYMid meet'` preserves natural artwork aspect ratio; use `'none'` for stretchable UI slices/separators. */
  preserveAspectRatio?: string;
  /** Default `true` adds `size-full` so button SVG utility rules (`size-4`) never shrink artwork. Set `false` for auto-width caps. */
  fill?: boolean;
  /** Defer mounting `<image href>` until near the viewport (for long scrollable catalogs/stashes). */
  lazy?: boolean;
  alt?: string;
}

const lazyCallbacks = new WeakMap<Element, () => void>();
let sharedObserver: IntersectionObserver | null = null;

function observeLazy(el: Element, onVisible: () => void): () => void {
  if (typeof IntersectionObserver === 'undefined') {
    onVisible();
    return () => {};
  }
  if (!sharedObserver) {
    sharedObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const cb = lazyCallbacks.get(entry.target);
          if (cb) {
            lazyCallbacks.delete(entry.target);
            sharedObserver?.unobserve(entry.target);
            cb();
          }
        }
      },
      { rootMargin: '160px' },
    );
  }
  lazyCallbacks.set(el, onVisible);
  sharedObserver.observe(el);
  return () => {
    lazyCallbacks.delete(el);
    sharedObserver?.unobserve(el);
  };
}

/**
 * Renders a single cropped frame from a content-addressed WebP sprite sheet.
 * Places the full sheet `<image>` inside `<defs><pattern>` so neighboring sprites never bleed
 * into letterboxed margins AND the rendered `<rect>` bounding box stays strictly within the frame.
 */
export function ArtSprite({
  manifest,
  frame,
  className,
  style,
  preserveAspectRatio = 'xMidYMid meet',
  fill = true,
  lazy = false,
  alt,
}: Props) {
  const patternId = useId();
  const svgRef = useRef<SVGSVGElement | null>(null);
  const [visible, setVisible] = useState(!lazy || typeof IntersectionObserver === 'undefined');
  const sheet = manifest && frame && Object.hasOwn(manifest.sheets, frame.sheet)
    ? manifest.sheets[frame.sheet]
    : undefined;
  const hasSprite = Boolean(sheet);

  useEffect(() => {
    if (!lazy || visible || !hasSprite) return;
    const el = svgRef.current;
    if (!el) return;
    return observeLazy(el, () => setVisible(true));
  }, [lazy, visible, hasSprite]);

  if (!manifest || !frame || !sheet) return null;
  const showImage = !lazy || visible;
  const classes = [fill ? 'size-full' : '', className ?? ''].filter(Boolean).join(' ') || undefined;
  return (
    <svg
      ref={lazy ? svgRef : undefined}
      className={classes}
      style={style}
      viewBox={`0 0 ${frame.w} ${frame.h}`}
      preserveAspectRatio={preserveAspectRatio}
      overflow="hidden"
      aria-hidden={alt ? undefined : 'true'}
      role={alt ? 'img' : undefined}
      aria-label={alt || undefined}
      focusable="false"
    >
      {showImage && (
        <>
          <defs>
            <pattern
              id={patternId}
              patternUnits="userSpaceOnUse"
              x="0"
              y="0"
              width={frame.w}
              height={frame.h}
            >
              <image
                href={sheet.url}
                x={-frame.x}
                y={-frame.y}
                width={sheet.width}
                height={sheet.height}
              />
            </pattern>
          </defs>
          <rect x="0" y="0" width={frame.w} height={frame.h} fill={`url(#${patternId})`} />
        </>
      )}
    </svg>
  );
}

import { useCallback, useLayoutEffect, useRef, useState } from 'react';
import type { PassiveNode } from '../../api/types';
import { clampView, type ViewBox } from '../../lib/treeGeometry';
import { fitToParentInPixels } from './pixelSize';

export function useTreePanZoom(nodes: PassiveNode[] | null, fullExtent: ViewBox | null,
  cameraView: ViewBox | null, setViewBox: (view: ViewBox) => void, clearHover: () => void,
  onPanOffset?: (tx: number, ty: number) => void) {
  const view = cameraView ?? fullExtent;
  const [canvasSize, setCanvasSize] = useState({ width: 0, height: 0 });
  const dragRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    origin: DOMPoint;
    inverse: DOMMatrix;
    view: ViewBox;
    next: ViewBox;
    moved: boolean;
  } | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);
  // Size the SVG in pixels: a percentage size made every layout beside the canvas lay out the whole tree again.
  const attachSvg = useCallback((svg: SVGSVGElement | null) => {
    svgRef.current = svg;
    if (!svg) return;
    const stop = fitToParentInPixels(svg, size => {
      setCanvasSize(prev => prev.width === size.width && prev.height === size.height ? prev : size);
    });
    return () => { stop(); svgRef.current = null; };
  }, []);
  const sceneRef = useRef<SVGGElement | null>(null);
  const dragRafRef = useRef<number | null>(null);
  const suppressClickRef = useRef(false);
  const clickResetRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** Coalesced rAF target viewBox for wheel zoom (commits at most once per frame). */
  const wheelPendingRef = useRef<ViewBox | null>(null);
  const wheelRafRef = useRef<number | null>(null);
  /** Clear the scene offset in the same commit as the final viewBox. */
  const transformResetRef = useRef(false);
  useLayoutEffect(() => {
    if (!transformResetRef.current) return;
    transformResetRef.current = false;
    const svg = svgRef.current;
    if (svg) {
      sceneRef.current?.removeAttribute('transform');
      svg.classList.remove('is-dragging');
      onPanOffset?.(0, 0);
    }
  }, [cameraView, onPanOffset]);

  useLayoutEffect(() => () => {
    if (wheelRafRef.current !== null) cancelAnimationFrame(wheelRafRef.current);
    if (dragRafRef.current !== null) cancelAnimationFrame(dragRafRef.current);
    if (clickResetRef.current !== null) clearTimeout(clickResetRef.current);
    dragRef.current = null;
    wheelPendingRef.current = null;
  }, []);

  useLayoutEffect(() => {
    const svg = svgRef.current;
    if (!svg) return;
    // React's delegated wheel listener is passive. Consume scrolling only over
    // the tree, so zooming does not also move the surrounding page.
    // The listener sits on the canvas, so the drag shield that covers the SVG during a pan consumes it too.
    const target = svg.closest('.tree-canvas') ?? svg;
    const consume = (event: Event) => event.preventDefault();
    target.addEventListener('wheel', consume, { passive: false });
    return () => target.removeEventListener('wheel', consume);
  }, [nodes]);

  // Keep the SVG viewport fixed: translating the already clipped root layer
  // exposes blank edges. Pan its scene once per animation frame instead, without
  // reconciling the memoized node/edge subtrees. Commit the viewBox on release.

  const onWheel = (e: React.WheelEvent<SVGSVGElement>) => {
    if (!view || dragRef.current || e.deltaY === 0) return;
    const matrix = svgRef.current?.getScreenCTM();
    if (!matrix) return;
    const factor = e.deltaY > 0 ? 1.15 : 1 / 1.15;
    const point = new DOMPoint(e.clientX, e.clientY).matrixTransform(matrix.inverse());
    const tx = (point.x - view.x) / view.w;
    const ty = (point.y - view.y) / view.h;
    const base = wheelPendingRef.current ?? view;
    const px = base.x + tx * base.w;
    const py = base.y + ty * base.h;
    const w = Math.min(Math.max(base.w * factor, 800), (fullExtent?.w ?? 1) * 2);
    const h = (w / base.w) * base.h;
    wheelPendingRef.current = {
      x: px - tx * w,
      y: py - ty * h,
      w,
      h,
    };
    if (wheelRafRef.current === null) {
      wheelRafRef.current = requestAnimationFrame(() => {
        wheelRafRef.current = null;
        if (wheelPendingRef.current) {
          setViewBox(fullExtent ? clampView(wheelPendingRef.current, fullExtent) : wheelPendingRef.current);
          wheelPendingRef.current = null;
        }
      });
    }
  };

  const onPointerDown = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!view || e.button !== 0 || !e.isPrimary || dragRef.current) return;
    const svg = svgRef.current!;
    const base = wheelPendingRef.current ?? view;
    if (wheelRafRef.current !== null) cancelAnimationFrame(wheelRafRef.current);
    wheelRafRef.current = null;
    if (wheelPendingRef.current) {
      const pending = fullExtent ? clampView(base, fullExtent) : base;
      svg.setAttribute('viewBox', `${pending.x} ${pending.y} ${pending.w} ${pending.h}`);
      setViewBox(pending);
      wheelPendingRef.current = null;
    }
    const matrix = svg.getScreenCTM();
    if (!matrix) return;
    const inverse = matrix.inverse();
    const committed = svg.viewBox.baseVal;
    const start = { x: committed.x, y: committed.y, w: committed.width, h: committed.height };
    dragRef.current = { pointerId: e.pointerId, startX: e.clientX, startY: e.clientY,
      inverse, origin: new DOMPoint(e.clientX, e.clientY).matrixTransform(inverse), view: start, next: start, moved: false };
    if (clickResetRef.current !== null) clearTimeout(clickResetRef.current);
    suppressClickRef.current = false;
    // Keep node clicks targeted at the original circle until a drag is confirmed.
    (e.target as Element).setPointerCapture?.(e.pointerId);
  };

  const panAt = (drag: NonNullable<typeof dragRef.current>, x: number, y: number) => {
    const point = new DOMPoint(x, y).matrixTransform(drag.inverse);
    const next = { ...drag.view, x: drag.view.x - point.x + drag.origin.x, y: drag.view.y - point.y + drag.origin.y };
    return fullExtent ? clampView(next, fullExtent) : next;
  };

  const onPointerMove = (e: React.PointerEvent<Element>) => {
    const drag = dragRef.current;
    const svg = svgRef.current;
    if (!drag || !svg || e.pointerId !== drag.pointerId) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (!drag.moved && Math.abs(dx) + Math.abs(dy) > 3) {
      drag.moved = true;
      // A confirmed drag shows .tree-drag-shield over the SVG, so moves no longer hit-test the
      // ~4900 circles. The circles then get no leave event, so clear the hover tooltip here.
      svg.classList.add('is-dragging');
      clearHover();
    }
    if (drag.moved) {
      drag.next = panAt(drag, e.clientX, e.clientY);
      if (dragRafRef.current === null) dragRafRef.current = requestAnimationFrame(() => {
        dragRafRef.current = null;
        if (dragRef.current === drag) {
          const tx = drag.view.x - drag.next.x;
          const ty = drag.view.y - drag.next.y;
          sceneRef.current?.setAttribute('transform', `translate(${tx} ${ty})`);
          onPanOffset?.(tx, ty);
        }
      });
    }
  };

  const finishDrag = (e: React.PointerEvent<Element>, cancelled = false) => {
    const drag = dragRef.current;
    const svg = svgRef.current;
    if (!drag || e.pointerId !== drag.pointerId) return;
    if (dragRafRef.current !== null) cancelAnimationFrame(dragRafRef.current);
    dragRafRef.current = null;
    dragRef.current = null;
    if (drag?.moved && svg) {
      if (cancelled) {
        sceneRef.current?.removeAttribute('transform');
        svg.classList.remove('is-dragging');
        onPanOffset?.(0, 0);
      } else {
        transformResetRef.current = true;
        setViewBox(panAt(drag, e.clientX, e.clientY));
      }
      suppressClickRef.current = true;
      clickResetRef.current = setTimeout(() => { suppressClickRef.current = false; clickResetRef.current = null; }, 0);
    }
  };

  return { view, canvasSize, dragRef, svgRef, attachSvg, sceneRef, suppressClickRef,
    onWheel, onPointerDown, onPointerMove, finishDrag };
}

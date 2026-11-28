import { useCallback, useEffect, useRef, useState, type PointerEvent, type RefObject } from "react";

const MAX = 8;
export const ZOOM_EVENT = "viewer-zoom";

export function useZoom(stage: RefObject<HTMLDivElement | null>, video: RefObject<HTMLVideoElement | null>) {
  const view = useRef({ k: 1, x: 0, y: 0 });
  const drag = useRef<{ x: number; y: number; vx: number; vy: number; moved: boolean } | null>(null);
  const dragged = useRef(false);
  const [scale, setScale] = useState(1);
  const [dragging, setDragging] = useState(false);

  const apply = useCallback(() => {
    const s = stage.current;
    const v = video.current;
    const z = view.current;
    if (s) {
      const r = s.getBoundingClientRect();
      if (z.k <= 1.001) Object.assign(z, { k: 1, x: 0, y: 0 });
      z.x = Math.min(0, Math.max(r.width - r.width * z.k, z.x));
      z.y = Math.min(0, Math.max(r.height - r.height * z.k, z.y));
    }
    if (v) {
      v.style.transformOrigin = "0 0";
      v.style.transform = z.k === 1 ? "" : `translate(${z.x}px, ${z.y}px) scale(${z.k})`;
    }
    setScale(z.k);
    window.dispatchEvent(new Event(ZOOM_EVENT));
  }, [stage, video]);

  const reset = useCallback(() => {
    view.current = { k: 1, x: 0, y: 0 };
    apply();
  }, [apply]);

  const zoomAt = useCallback(
    (factor: number, px: number, py: number) => {
      const z = view.current;
      const next = Math.min(MAX, Math.max(1, z.k * factor));
      z.x = px - (px - z.x) * (next / z.k);
      z.y = py - (py - z.y) * (next / z.k);
      z.k = next;
      apply();
    },
    [apply],
  );

  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const delta = e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
      zoomAt(Math.exp(-delta * 0.0018), e.clientX - r.left, e.clientY - r.top);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    const size = new ResizeObserver(() => {
      if (view.current.k !== 1) reset();
    });
    size.observe(el);
    return () => {
      el.removeEventListener("wheel", onWheel);
      size.disconnect();
    };
  }, [stage, zoomAt, reset]);

  const handlers = {
    onPointerDown: (e: PointerEvent<HTMLDivElement>) => {
      dragged.current = false;
      if (view.current.k === 1 || e.button !== 0) return;
      const z = view.current;
      drag.current = { x: e.clientX, y: e.clientY, vx: z.x, vy: z.y, moved: false };
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerMove: (e: PointerEvent<HTMLDivElement>) => {
      const d = drag.current;
      if (!d) return;
      const dx = e.clientX - d.x;
      const dy = e.clientY - d.y;
      if (!d.moved && Math.hypot(dx, dy) < 4) return;
      if (!d.moved) setDragging(true);
      d.moved = true;
      view.current.x = d.vx + dx;
      view.current.y = d.vy + dy;
      apply();
    },
    onPointerUp: () => {
      dragged.current = drag.current?.moved ?? false;
      drag.current = null;
      setDragging(false);
    },
  };

  const wasDrag = () => {
    const d = dragged.current;
    dragged.current = false;
    return d;
  };

  const zoomCenter = (factor: number) => {
    const r = stage.current?.getBoundingClientRect();
    if (r) zoomAt(factor, r.width / 2, r.height / 2);
  };

  return { scale, dragging, reset, zoomCenter, handlers, wasDrag };
}

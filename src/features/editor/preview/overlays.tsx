import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { cn } from "@/lib/cn";
import { clamp } from "@/lib/format";
import { ContextMenu } from "@/components/ui/menu";
import { fadeLevel } from "../model/layout";
import { useEditor, usePlayback } from "../model/store";
import type { ImageOverlay } from "../model/types";
import { frameAt, loadPicture, type Picture } from "./picture";

/** Lines shown while a dragged item lines up with the frame's centre or edges. */
export interface Guides {
  x: number | null;
  y: number | null;
}

/** How close, in screen pixels, an edge or centre has to come to snap. */
const SNAP_PX = 7;

/**
 * Moves one axis of a box so its centre lands on the middle of the frame or
 * one of its sides lands on an edge, whichever is nearest within `reach`.
 */
function snapAxis(centre: number, half: number, reach: number): [number, number | null] {
  const options: [number, number][] = [
    [0.5 - centre, 0.5],
    [0 - (centre - half), 0],
    [1 - (centre + half), 1],
  ];
  let best: [number, number] | null = null;
  for (const o of options) {
    if (Math.abs(o[0]) <= reach && (!best || Math.abs(o[0]) < Math.abs(best[0]))) best = o;
  }
  return best ? [centre + best[0], best[1]] : [centre, null];
}

/**
 * Where a box with centre (x, y) and size (w, h), all as shares of the
 * frame, ends up after snapping. Alt held down turns snapping off.
 */
export function snapBox(
  x: number,
  y: number,
  w: number,
  h: number,
  frame: { width: number; height: number },
  off: boolean,
): { x: number; y: number; guides: Guides } {
  if (off) return { x, y, guides: { x: null, y: null } };
  const [sx, gx] = snapAxis(x, w / 2, SNAP_PX / Math.max(1, frame.width));
  const [sy, gy] = snapAxis(y, h / 2, SNAP_PX / Math.max(1, frame.height));
  return { x: sx, y: sy, guides: { x: gx, y: gy } };
}

export function GuideLines({ guides }: { guides: Guides | null }) {
  if (!guides) return null;
  const line = "pointer-events-none absolute z-20 bg-accent-fg/70";
  return (
    <>
      {guides.x !== null && (
        <div
          className={line}
          style={{ left: `calc(${guides.x * 100}% - ${guides.x >= 1 ? 1 : guides.x <= 0 ? 0 : 0.5}px)`, top: 0, bottom: 0, width: 1 }}
        />
      )}
      {guides.y !== null && (
        <div
          className={line}
          style={{ top: `calc(${guides.y * 100}% - ${guides.y >= 1 ? 1 : guides.y <= 0 ? 0 : 0.5}px)`, left: 0, right: 0, height: 1 }}
        />
      )}
    </>
  );
}

const CORNERS = [
  { key: "nw", sx: -1, sy: -1, cursor: "cursor-nwse-resize", place: "-top-1.5 -left-1.5" },
  { key: "ne", sx: 1, sy: -1, cursor: "cursor-nesw-resize", place: "-top-1.5 -right-1.5" },
  { key: "sw", sx: -1, sy: 1, cursor: "cursor-nesw-resize", place: "-bottom-1.5 -left-1.5" },
  { key: "se", sx: 1, sy: 1, cursor: "cursor-nwse-resize", place: "-bottom-1.5 -right-1.5" },
] as const;

/** A picture or animated GIF on the preview, in step with the playhead. */
export function ImageLayer({
  image,
  width,
  height,
  onGuides,
}: {
  image: ImageOverlay;
  width: number;
  height: number;
  onGuides: (g: Guides | null) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const selected = useEditor((s) => s.selection?.kind === "image" && s.selection.id === image.id);
  const select = useEditor((s) => s.select);
  const updateImage = useEditor((s) => s.updateImage);
  const [picture, setPicture] = useState<Picture | null>(null);
  const [failed, setFailed] = useState(false);
  const dpr = window.devicePixelRatio || 1;

  useEffect(() => {
    let live = true;
    setFailed(false);
    loadPicture(image.path).then(
      (p) => live && setPicture(p),
      () => live && setFailed(true),
    );
    return () => {
      live = false;
    };
  }, [image.path]);

  const pw = image.size * width;
  const ph = pw / (image.aspect || 1);

  // Draws the frame for the playhead and shows the picture only during its item.
  useLayoutEffect(() => {
    const el = box.current;
    const c = canvas.current;
    if (!el || !c) return;
    const g = c.getContext("2d");
    const cw = Math.max(1, Math.round(Math.min(pw * dpr, picture?.width ?? pw * dpr)));
    const ch = Math.max(1, Math.round(cw / (image.aspect || 1)));
    if (c.width !== cw || c.height !== ch) {
      c.width = cw;
      c.height = ch;
    }
    let shown = -1;
    const apply = (t: number) => {
      const local = t - image.start;
      const on = local >= 0 && local < image.duration;
      el.style.visibility = on ? "visible" : "hidden";
      if (!on) return;
      // Fade only the picture, so a selected one keeps its outline and handles at the start of a fade.
      c.style.opacity = String(image.opacity * fadeLevel(local, image.duration, image.fade, image.fade));
      if (!picture || !g) return;
      const index = frameAt(picture, image.in + local);
      if (index === shown) return;
      shown = index;
      g.clearRect(0, 0, cw, ch);
      g.imageSmoothingQuality = "high";
      g.drawImage(picture.frames[index].image, 0, 0, cw, ch);
    };
    apply(usePlayback.getState().time);
    return usePlayback.subscribe((s, before) => {
      if (s.time !== before.time) apply(s.time);
    });
  }, [picture, image.start, image.duration, image.in, image.fade, image.opacity, image.aspect, pw, dpr]);

  const drag = (e: PointerEvent<HTMLElement>, onMove: (ev: globalThis.PointerEvent) => void) => {
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const move = (ev: globalThis.PointerEvent) => onMove(ev);
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      onGuides(null);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  const onMoveStart = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    select({ kind: "image", id: image.id });
    const from = { px: e.clientX, py: e.clientY, x: image.x, y: image.y };
    const w = pw / width;
    const h = ph / height;
    drag(e, (ev) => {
      const x = clamp(from.x + (ev.clientX - from.px) / width, -w / 2 + 0.02, 1 + w / 2 - 0.02);
      const y = clamp(from.y + (ev.clientY - from.py) / height, -h / 2 + 0.02, 1 + h / 2 - 0.02);
      const s = snapBox(x, y, w, h, { width, height }, ev.altKey);
      onGuides(s.guides);
      updateImage(image.id, { x: s.x, y: s.y }, `move-image-${image.id}`);
    });
  };

  // Resizing keeps the opposite corner still and the picture's shape the same.
  const onResizeStart = (e: PointerEvent<HTMLSpanElement>, sx: number, sy: number) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    const stage = box.current?.parentElement?.getBoundingClientRect();
    if (!stage) return;
    const ax = (image.x * width - (sx * pw) / 2) / width;
    const ay = (image.y * height - (sy * ph) / 2) / height;
    const ratio = image.aspect || 1;
    drag(e, (ev) => {
      const px = (ev.clientX - stage.left) / width;
      const py = (ev.clientY - stage.top) / height;
      // The wider of the two pointer distances sets the size.
      const byX = Math.max(0, (px - ax) * sx);
      const byY = Math.max(0, ((py - ay) * sy * height * ratio) / width);
      let size = clamp(Math.max(byX, byY), 24 / width, 4);
      let guides: Guides = { x: null, y: null };
      if (!ev.altKey) {
        // The moving side lines up with the frame's edge or centre.
        const edge = ax + sx * size;
        for (const target of [0, 0.5, 1]) {
          if (Math.abs(edge - target) <= SNAP_PX / width && (target - ax) * sx > 24 / width) {
            size = (target - ax) * sx;
            guides = { x: target, y: null };
            break;
          }
        }
      }
      const hh = (size * width) / ratio / height;
      onGuides(guides);
      updateImage(
        image.id,
        { size, x: ax + (sx * size) / 2, y: ay + (sy * hh) / 2 },
        `size-image-${image.id}`,
      );
    });
  };

  const { duplicateSelection, removeSelection, edit } = useEditor.getState();
  const reorder = (to: "front" | "back") =>
    edit((d) => {
      const rest = d.images.filter((i) => i.id !== image.id);
      const me = d.images.find((i) => i.id === image.id);
      if (!me) return d;
      return { ...d, images: to === "front" ? [...rest, me] : [me, ...rest] };
    });

  return (
    <ContextMenu
      items={[
        { label: "Centre", onSelect: () => updateImage(image.id, { x: 0.5, y: 0.5 }) },
        {
          label: "Fill the width",
          onSelect: () => updateImage(image.id, { size: 1, x: 0.5 }),
        },
        { label: "Bring to front", onSelect: () => reorder("front") },
        { label: "Send to back", onSelect: () => reorder("back") },
        "separator",
        { label: "Duplicate", shortcut: "Ctrl+D", onSelect: duplicateSelection },
        { label: "Delete", shortcut: "Del", danger: true, onSelect: removeSelection },
      ]}
    >
      <div
        ref={box}
        onContextMenu={() => select({ kind: "image", id: image.id })}
        onPointerDown={onMoveStart}
        onClick={(e) => e.stopPropagation()}
        className={cn(
          "absolute z-10 cursor-move touch-none",
          selected && "outline-2 outline-offset-2 outline-accent-fg",
        )}
        style={{
          left: image.x * width - pw / 2,
          top: image.y * height - ph / 2,
          width: pw,
          height: ph,
        }}
      >
        <canvas ref={canvas} className="pointer-events-none size-full" />
        {failed && (
          <div className="absolute inset-0 grid place-items-center bg-black/50 text-center text-xs text-[#f5b84b]">
            Picture missing
          </div>
        )}
        {selected &&
          CORNERS.map((c) => (
            <span
              key={c.key}
              onPointerDown={(e) => onResizeStart(e, c.sx, c.sy)}
              className={cn("absolute size-3 rounded-[3px] bg-white shadow-sm shadow-black/40", c.place, c.cursor)}
            />
          ))}
      </div>
    </ContextMenu>
  );
}

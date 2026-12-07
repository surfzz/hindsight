import { useEffect, useRef, useState } from "react";
import { api, media, on } from "@/lib/api";
import { duration } from "@/lib/format";
import type { Clip } from "@/lib/types";
import { effectiveDuration } from "./actions";

export type DragPhase = "idle" | "pressed" | "dragging" | "dropped" | "cancelled";

const W = 208;
const H = 117;
const PAD = 18;

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

function picture(img: HTMLImageElement | null, clip: Clip, count: number) {
  const k = Math.min(2, window.devicePixelRatio || 1);
  const canvas = document.createElement("canvas");
  canvas.width = Math.round((W + PAD * 2) * k);
  canvas.height = Math.round((H + PAD * 2) * k);
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  ctx.scale(k, k);
  ctx.save();
  ctx.shadowColor = "rgba(0, 0, 0, 0.5)";
  ctx.shadowBlur = 16;
  ctx.shadowOffsetY = 6;
  roundRect(ctx, PAD, PAD, W, H, 11);
  ctx.fillStyle = "#0b0c0e";
  ctx.fill();
  ctx.restore();
  ctx.save();
  roundRect(ctx, PAD, PAD, W, H, 11);
  ctx.clip();
  if (img && img.complete && img.naturalWidth > 0) {
    const s = Math.max(W / img.naturalWidth, H / img.naturalHeight);
    const dw = img.naturalWidth * s;
    const dh = img.naturalHeight * s;
    ctx.drawImage(img, PAD + (W - dw) / 2, PAD + (H - dh) / 2, dw, dh);
  }
  const fade = ctx.createLinearGradient(0, PAD + H * 0.55, 0, PAD + H);
  fade.addColorStop(0, "rgba(0,0,0,0)");
  fade.addColorStop(1, "rgba(0,0,0,0.55)");
  ctx.fillStyle = fade;
  ctx.fillRect(PAD, PAD, W, H);
  ctx.restore();
  roundRect(ctx, PAD + 0.5, PAD + 0.5, W - 1, H - 1, 10.5);
  ctx.strokeStyle = "rgba(255,255,255,0.22)";
  ctx.lineWidth = 1;
  ctx.stroke();
  ctx.font = "600 11px 'Geist Variable', 'Segoe UI', sans-serif";
  const label = duration(effectiveDuration(clip));
  const tw = ctx.measureText(label).width;
  roundRect(ctx, PAD + W - tw - 18, PAD + H - 25, tw + 12, 18, 5);
  ctx.fillStyle = "rgba(0,0,0,0.72)";
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.textBaseline = "middle";
  ctx.fillText(label, PAD + W - tw - 12, PAD + H - 16);
  if (count > 1) {
    const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#4c7dff";
    ctx.beginPath();
    ctx.arc(PAD + W - 4, PAD + 4, 13, 0, Math.PI * 2);
    ctx.fillStyle = accent;
    ctx.fill();
    ctx.fillStyle = "#ffffff";
    ctx.textAlign = "center";
    ctx.font = "700 12px 'Geist Variable', 'Segoe UI', sans-serif";
    ctx.fillText(String(count), PAD + W - 4, PAD + 4.5);
  }
  try {
    const data = canvas.toDataURL("image/png").split(",")[1];
    return { data, grab: [Math.round((PAD + W / 2) * k), Math.round((PAD + H * 0.42) * k)] as [number, number] };
  } catch {
    return null;
  }
}

export function useDragOut(clips: () => Clip[]) {
  const [phase, setPhase] = useState<DragPhase>("idle");
  const start = useRef<{ x: number; y: number } | null>(null);
  const img = useRef<HTMLImageElement | null>(null);
  const dragged = useRef(0);
  const timer = useRef<number>(undefined);
  const stop = useRef<(() => void) | null>(null);

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      stop.current?.();
    },
    [],
  );

  const settle = (next: DragPhase, ms: number) => {
    setPhase(next);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setPhase("idle"), ms);
  };

  return {
    phase,
    handlers: {
      onPointerDown: (e: React.PointerEvent) => {
        if (e.button !== 0) return;
        start.current = { x: e.clientX, y: e.clientY };
        const first = clips()[0];
        if (first) {
          const i = new Image();
          i.crossOrigin = "anonymous";
          i.src = media.thumb(first.token);
          img.current = i;
        }
        setPhase("pressed");
      },
      onPointerMove: (e: React.PointerEvent) => {
        const s = start.current;
        if (!s) return;
        if ((e.buttons & 1) === 0) {
          start.current = null;
          setPhase("idle");
          return;
        }
        if (Math.hypot(e.clientX - s.x, e.clientY - s.y) < 8) return;
        start.current = null;
        dragged.current = Date.now();
        const list = clips();
        const ids = list.map((c) => c.id);
        const pic = list[0] ? picture(img.current, list[0], list.length) : null;
        setPhase("dragging");
        stop.current?.();
        stop.current = on("drag-end", (end) => {
          if (!end.ids.some((id) => ids.includes(id))) return;
          stop.current?.();
          stop.current = null;
          dragged.current = Date.now();
          settle(end.dropped ? "dropped" : "cancelled", end.dropped ? 1100 : 380);
        });
        api.dragClips(ids, pic?.data ?? null, pic?.grab ?? null).catch(() => {
          stop.current?.();
          stop.current = null;
          setPhase("idle");
        });
      },
      onPointerUp: () => {
        start.current = null;
        setPhase((p) => (p === "pressed" ? "idle" : p));
      },
      onPointerLeave: () => {
        setPhase((p) => (p === "pressed" && !start.current ? "idle" : p));
      },
      onDragStart: (e: React.DragEvent) => e.preventDefault(),
    },
    wasDragged: () => Date.now() - dragged.current < 800,
  };
}

import type { Aspect, Doc, TimelineClip } from "./types";

export interface Placed {
  clip: TimelineClip;
  index: number;
  start: number;
  end: number;
  duration: number;
  overlap: number;
}

export interface Layout {
  items: Placed[];
  duration: number;
}

export function clipDuration(c: TimelineClip) {
  return Math.max(0, (c.out - c.in) / Math.max(0.05, c.speed));
}

export function transitionOverlap(a: TimelineClip | undefined, b: TimelineClip) {
  if (!a || b.transition.type === "none") return 0;
  const limit = Math.min(clipDuration(a), clipDuration(b)) / 2;
  return Math.max(0, Math.min(b.transition.duration, limit));
}

const cache = new WeakMap<TimelineClip[], Layout>();

export function layout(doc: Doc): Layout {
  const known = cache.get(doc.clips);
  if (known) return known;
  const items: Placed[] = [];
  let t = 0;
  doc.clips.forEach((clip, index) => {
    const duration = clipDuration(clip);
    const overlap = transitionOverlap(doc.clips[index - 1], clip);
    const start = Math.max(0, t - overlap);
    items.push({ clip, index, start, end: start + duration, duration, overlap });
    t = start + duration;
  });
  const result = { items, duration: t };
  cache.set(doc.clips, result);
  return result;
}

export function projectDuration(doc: Doc) {
  return layout(doc).duration;
}

export function activeIndex(l: Layout, t: number) {
  if (l.items.length === 0) return -1;
  for (const it of l.items) if (t < it.end - 1e-6) return it.index;
  return l.items.length - 1;
}

export function aspectRatio(a: Aspect) {
  return a === "9:16" ? 9 / 16 : a === "1:1" ? 1 : 16 / 9;
}

export function frameSize(a: Aspect, resolution: number): [number, number] {
  const long = Math.round((resolution * 16) / 9 / 2) * 2;
  if (a === "9:16") return [resolution, long];
  if (a === "1:1") return [resolution, resolution];
  return [long, resolution];
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function placement(c: TimelineClip, ratio: number): Rect {
  const fw = ratio;
  const fh = 1;
  const sw = Math.max(1e-3, c.width * c.crop.w);
  const sh = Math.max(1e-3, c.height * c.crop.h);
  let kx = fw / sw;
  let ky = fh / sh;
  if (c.fit === "fit") kx = ky = Math.min(kx, ky);
  if (c.fit === "fill") kx = ky = Math.max(kx, ky);
  const w = (sw * kx * c.scale) / fw;
  const h = (sh * ky * c.scale) / fh;
  return { x: (1 - w) / 2 + c.offsetX, y: (1 - h) / 2 + c.offsetY, w, h };
}

export function covers(r: Rect) {
  return r.x <= 0.001 && r.y <= 0.001 && r.x + r.w >= 0.999 && r.y + r.h >= 0.999;
}

export function fadeLevel(local: number, duration: number, fadeIn: number, fadeOut: number) {
  const a = Math.min(fadeIn, duration / 2);
  const b = Math.min(fadeOut, duration / 2);
  let k = 1;
  if (a > 0.01) k = Math.min(k, local / a);
  if (b > 0.01) k = Math.min(k, (duration - local) / b);
  return Math.max(0, Math.min(1, k));
}

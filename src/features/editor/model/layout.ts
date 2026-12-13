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
  /** Where the last video clip ends. */
  videoEnd: number;
  /** Where the last item on any track ends: clips, text or music. */
  duration: number;
}

export function clipDuration(c: TimelineClip) {
  return Math.max(0, (c.out - c.in) / Math.max(0.05, c.speed));
}

/** Empty time before a clip; tiny leftovers count as none, like the export. */
export function clipGap(c: TimelineClip) {
  return c.gap > 0.0005 ? c.gap : 0;
}

export function transitionOverlap(a: TimelineClip | undefined, b: TimelineClip) {
  if (!a || b.transition.type === "none" || clipGap(b) > 0) return 0;
  const limit = Math.min(clipDuration(a), clipDuration(b)) / 2;
  return Math.max(0, Math.min(b.transition.duration, limit));
}

const clipCache = new WeakMap<TimelineClip[], { items: Placed[]; videoEnd: number }>();
const docCache = new WeakMap<Doc, Layout>();

/** Where each clip sits; the timeline uses it to show a drag before it is dropped. */
export function placeClips(clips: TimelineClip[]) {
  const known = clipCache.get(clips);
  if (known) return known;
  const items: Placed[] = [];
  let t = 0;
  clips.forEach((clip, index) => {
    const duration = clipDuration(clip);
    const overlap = transitionOverlap(clips[index - 1], clip);
    const start = Math.max(0, t + clipGap(clip) - overlap);
    items.push({ clip, index, start, end: start + duration, duration, overlap });
    t = start + duration;
  });
  const result = { items, videoEnd: t };
  clipCache.set(clips, result);
  return result;
}

export function layout(doc: Doc): Layout {
  const known = docCache.get(doc);
  if (known) return known;
  const { items, videoEnd } = placeClips(doc.clips);
  let duration = videoEnd;
  for (const t of doc.texts) duration = Math.max(duration, t.start + t.duration);
  for (const m of doc.music) duration = Math.max(duration, m.start + m.duration);
  for (const i of doc.images ?? []) duration = Math.max(duration, i.start + i.duration);
  const result = { items, videoEnd, duration };
  docCache.set(doc, result);
  return result;
}

export function projectDuration(doc: Doc) {
  return layout(doc).duration;
}

/**
 * The clip on screen at time t, or -1 in a gap or after the last clip.
 * The very end of a clip still shows that clip, so a paused playhead
 * parked on the end does not flash to black.
 */
export function activeIndex(l: Layout, t: number) {
  let last = -1;
  for (const it of l.items) {
    if (t < it.start - 1e-6) break;
    if (t < it.end - 1e-6) return it.index;
    last = it.index;
  }
  if (last >= 0 && t <= l.items[last].end + 1e-3) {
    const next = l.items[last + 1];
    if (!next || next.start > l.items[last].end + 1e-3) return last;
  }
  return -1;
}

/**
 * Moves the clips in `ids` by `delta` seconds and keeps every other clip
 * where it was. Clips are ordered by where they now sit (a moved clip goes
 * before a clip when it lands on that clip's first half), the space between
 * them becomes gaps, and a clip that would overlap the one before it is
 * pushed right. Gaps are never closed on their own.
 */
export function arrange(clips: TimelineClip[], ids: Set<string>, delta: number): TimelineClip[] {
  const items = placeClips(clips).items;
  const moved = items.filter((i) => ids.has(i.clip.id));
  if (moved.length === 0) return clips;
  const d = Math.max(delta, -Math.min(...moved.map((i) => i.start)));
  const entries = items.map((i) => {
    const mine = ids.has(i.clip.id);
    const want = mine ? i.start + d : i.start;
    return { clip: i.clip, want, key: mine ? want : i.start + i.duration / 2, index: i.index };
  });
  entries.sort((a, b) => a.key - b.key || a.index - b.index);
  const out: TimelineClip[] = [];
  let t = 0;
  for (const e of entries) {
    const room = e.want - t;
    const gap = room > 0.0005 ? room : 0;
    const clip = e.clip.gap === gap ? e.clip : { ...e.clip, gap };
    const start = Math.max(0, t + gap - transitionOverlap(out[out.length - 1], clip));
    out.push(clip);
    t = start + clipDuration(clip);
  }
  return out.every((c, i) => c === clips[i]) ? clips : out;
}

/** The first clip that starts after time t, used to preload across gaps. */
export function nextIndex(l: Layout, t: number) {
  for (const it of l.items) if (it.start > t + 1e-6) return it.index;
  return -1;
}

export function aspectRatio(a: Aspect) {
  return a === "9:16" ? 9 / 16 : a === "1:1" ? 1 : 16 / 9;
}

/**
 * The short side that keeps the clips' own detail, mirroring the export's
 * `original_resolution`: a 2560x1440 recording gives 1440 in 16:9.
 */
export function originalResolution(doc: Doc) {
  let best = 0;
  for (const c of doc.clips) {
    const w = Math.max(0, c.width);
    const h = Math.max(0, c.height);
    if (w < 16 || h < 16) continue;
    const side =
      doc.aspect === "9:16" ? (h * 9) / 16 : doc.aspect === "1:1" ? h : Math.max(h, (w * 9) / 16);
    best = Math.max(best, side);
  }
  if (best < 16) return 1080;
  return Math.min(4320, Math.max(240, Math.round(best / 2) * 2));
}

/** Frame size for a short side; 0 means "original". */
export function frameSize(a: Aspect, resolution: number, doc?: Doc): [number, number] {
  if (resolution <= 0) resolution = doc ? originalResolution({ ...doc, aspect: a }) : 1080;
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

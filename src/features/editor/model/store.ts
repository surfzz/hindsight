import { create } from "zustand";
import { useApp } from "@/app/store";
import { api, errorText } from "@/lib/api";
import { clamp } from "@/lib/format";
import type { Clip, PreparedMedia } from "@/lib/types";
import { arrange, layout, projectDuration } from "./layout";
import {
  emptyDoc,
  FULL_CROP,
  MIN_CLIP,
  normalize,
  uid,
  type Doc,
  type ImageOverlay,
  type MusicClip,
  type TextOverlay,
  type TimelineClip, NO_COLOR } from "./types";
import { loadPicture } from "../preview/picture";

export type Selection = { kind: "clip" | "text" | "music" | "image"; id: string } | null;

/** Frame width over height for each project shape. */
const FRAME_ASPECT = { "16:9": 16 / 9, "9:16": 9 / 16, "1:1": 1 } as const;

/** How a click changes the selection: one item, add or remove one (Ctrl), or a run of clips (Shift). */
export type SelectMode = "only" | "toggle" | "range";

/** The selection plus the clips picked with it, always kept together. */
function only(selection: Selection) {
  return { selection, picked: selection?.kind === "clip" ? [selection.id] : [] };
}

export type MediaEntry =
  | { state: "loading" }
  | { state: "ready"; media: PreparedMedia }
  | { state: "error"; message: string };

interface EditorStore {
  project: { id: number; name: string } | null;
  doc: Doc;
  past: Doc[];
  future: Doc[];
  selection: Selection;
  /** Every selected clip, in timeline order. The inspector shows `selection`. */
  picked: string[];
  media: Record<string, MediaEntry>;
  zoom: number;
  saved: boolean;
  drag: { clips: Clip[]; x: number; y: number } | null;

  openProject: (id: number) => Promise<void>;
  newProject: (name?: string) => Promise<void>;
  closeProject: () => Promise<void>;
  renameProject: (name: string) => Promise<void>;
  flush: () => Promise<void>;

  edit: (recipe: (d: Doc) => Doc, merge?: string) => void;
  undo: () => void;
  redo: () => void;
  select: (s: Selection, mode?: SelectMode) => void;
  selectAllClips: () => void;
  setZoom: (z: number) => void;
  setDrag: (d: EditorStore["drag"]) => void;
  prepare: (path: string) => Promise<PreparedMedia | null>;

  addFromLibrary: (clips: Clip[], index?: number, gap?: number) => Promise<true>;
  updateClip: (id: string, patch: Partial<TimelineClip>, merge?: string) => void;
  moveClip: (id: string, to: number) => void;
  /** Moves clips by `delta` seconds; the rest stay where they are unless they are in the way. */
  placeClips: (ids: string[], delta: number) => void;
  closeGap: (id: string) => void;
  splitAt: (t: number) => void;
  duplicateSelection: () => void;
  removeSelection: () => void;
  addText: (t: number) => void;
  updateText: (id: string, patch: Partial<TextOverlay>, merge?: string) => void;
  addMusic: (path: string, t: number) => Promise<void>;
  updateMusic: (id: string, patch: Partial<MusicClip>, merge?: string) => void;
  /** Puts a picture or animated GIF on top of the video at `t`, centred unless `at` says where. */
  addImage: (path: string, t: number, at?: { x: number; y: number }) => Promise<void>;
  updateImage: (id: string, patch: Partial<ImageOverlay>, merge?: string) => void;
}

const HISTORY = 200;
let mergeKey: string | undefined;
let mergeAt = 0;
let saveTimer: number | undefined;

export const useEditor = create<EditorStore>((set, get) => {
  const scheduleSave = () => {
    set({ saved: false });
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => void get().flush(), 700);
  };

  const loadMedia = (doc: Doc) => {
    const paths = new Set([...doc.clips.map((c) => c.path), ...doc.music.map((m) => m.path)]);
    for (const p of paths) void get().prepare(p);
    for (const i of doc.images) void loadPicture(i.path).catch(() => undefined);
  };

  return {
    project: null,
    doc: emptyDoc(),
    past: [],
    future: [],
    selection: null,
    picked: [],
    media: {},
    zoom: 60,
    saved: true,
    drag: null,

    openProject: async (id) => {
      await get().flush();
      const p = await api.project(id);
      if (!p) throw new Error("The project no longer exists.");
      const doc = normalize(p.doc);
      set({
        project: { id: p.id, name: p.name },
        doc,
        past: [],
        future: [],
        ...only(null),
        saved: true,
      });
      loadMedia(doc);
    },

    newProject: async (name) => {
      await get().flush();
      const doc = emptyDoc();
      const title =
        name ??
        `Project ${new Date().toLocaleDateString(undefined, { month: "short", day: "numeric" })}`;
      const id = await api.createProject(title, doc);
      set({
        project: { id, name: title },
        doc,
        past: [],
        future: [],
        ...only(null),
        saved: true,
      });
    },

    closeProject: async () => {
      await get().flush();
      set({ project: null, doc: emptyDoc(), past: [], future: [], ...only(null) });
    },

    renameProject: async (name) => {
      const p = get().project;
      if (!p) return;
      await api.renameProject(p.id, name);
      set({ project: { ...p, name } });
    },

    flush: async () => {
      window.clearTimeout(saveTimer);
      const { project, doc, saved } = get();
      if (!project || saved) return;
      set({ saved: true });
      try {
        await api.saveProject(
          project.id,
          doc,
          Math.round(projectDuration(doc) * 1000),
          doc.clips.length,
          doc.clips[0]?.mediaId ?? null,
        );
      } catch (e) {
        set({ saved: false });
        useApp.getState().toast({
          level: "error",
          title: "The project could not be saved",
          detail: errorText(e),
        });
      }
    },

    edit: (recipe, merge) => {
      const { doc, past } = get();
      const next = recipe(doc);
      if (next === doc) return;
      const now = performance.now();
      const joins = merge !== undefined && merge === mergeKey && now - mergeAt < 900;
      mergeKey = merge;
      mergeAt = now;
      set({
        doc: next,
        past: joins ? past : [...past.slice(-HISTORY + 1), doc],
        future: [],
      });
      scheduleSave();
    },

    undo: () => {
      const { past, future, doc } = get();
      const previous = past[past.length - 1];
      if (!previous) return;
      mergeKey = undefined;
      set({ doc: previous, past: past.slice(0, -1), future: [doc, ...future] });
      scheduleSave();
    },

    redo: () => {
      const { past, future, doc } = get();
      const next = future[0];
      if (!next) return;
      mergeKey = undefined;
      set({ doc: next, past: [...past, doc], future: future.slice(1) });
      scheduleSave();
    },

    select: (selection, mode = "only") => {
      if (!selection || selection.kind !== "clip" || mode === "only") {
        set(only(selection));
        return;
      }
      const { doc, picked, selection: current } = get();
      const order = doc.clips.map((c) => c.id);
      const sorted = (ids: Set<string>) => order.filter((id) => ids.has(id));
      if (mode === "toggle") {
        const next = new Set(picked);
        if (next.has(selection.id)) {
          next.delete(selection.id);
          const list = sorted(next);
          const keep = current?.kind === "clip" && next.has(current.id) ? current.id : list[list.length - 1];
          set({ picked: list, selection: keep ? { kind: "clip", id: keep } : null });
        } else {
          next.add(selection.id);
          set({ picked: sorted(next), selection });
        }
        return;
      }
      const anchor = current?.kind === "clip" ? order.indexOf(current.id) : -1;
      const at = order.indexOf(selection.id);
      if (anchor < 0 || at < 0) {
        set(only(selection));
        return;
      }
      const [a, b] = anchor < at ? [anchor, at] : [at, anchor];
      // Keep the anchor as the shown clip so a second Shift+click measures from it.
      set({ picked: order.slice(a, b + 1), selection: current });
    },

    selectAllClips: () => {
      const { doc } = get();
      const last = doc.clips[doc.clips.length - 1];
      set({ picked: doc.clips.map((c) => c.id), selection: last ? { kind: "clip", id: last.id } : null });
    },
    setZoom: (z) => set({ zoom: clamp(z, 2, 600) }),
    setDrag: (drag) => set({ drag }),

    prepare: async (path) => {
      const known = get().media[path];
      if (known?.state === "ready") return known.media;
      if (known?.state === "loading") return null;
      set((s) => ({ media: { ...s.media, [path]: { state: "loading" } } }));
      try {
        const m = await api.prepareMedia(path);
        set((s) => ({ media: { ...s.media, [path]: { state: "ready", media: m } } }));
        return m;
      } catch (e) {
        set((s) => ({ media: { ...s.media, [path]: { state: "error", message: errorText(e) } } }));
        return null;
      }
    },

    addFromLibrary: async (clips, index, gap = 0) => {
      if (!get().project) await get().newProject(clips.length === 1 ? clips[0].name : undefined);
      const added: TimelineClip[] = clips
        .filter((c) => c.durationMs > 100)
        .map((c) => {
          const full = c.durationMs / 1000;
          return {
            id: uid(),
            mediaId: c.id,
            path: c.path,
            name: c.name,
            sourceDuration: full,
            width: c.width || 1920,
            height: c.height || 1080,
            fps: c.fps || 60,
            audioTracks: c.audioTracks,
            in: (c.trimInMs ?? 0) / 1000,
            out: (c.trimOutMs ?? c.durationMs) / 1000,
            speed: 1,
            volume: 1,
            muted: false,
            gameVolume: 1,
            micVolume: 1,
            fadeIn: 0,
            fadeOut: 0,
            crop: FULL_CROP,
            fit: "fit",
            scale: 1,
            offsetX: 0,
            offsetY: 0,
            transition: { type: "none", duration: 0.5 },
            color: NO_COLOR,
            lut: "",
            lutStrength: 1,
            gap: 0,
          };
        });
      if (added.length === 0) throw new Error("The clip is empty or still being recorded.");
      // A drop past the end can leave room before the new clips.
      if (gap > 0) added[0] = { ...added[0], gap };
      get().edit((d) => {
        const list = [...d.clips];
        list.splice(index ?? list.length, 0, ...added);
        return { ...d, clips: list };
      });
      set(only({ kind: "clip", id: added[added.length - 1].id }));
      for (const c of added) void get().prepare(c.path);
      return true;
    },

    updateClip: (id, patch, merge) =>
      get().edit(
        (d) => ({ ...d, clips: d.clips.map((c) => (c.id === id ? { ...c, ...patch } : c)) }),
        merge,
      ),

    moveClip: (id, to) =>
      get().edit((d) => {
        const from = d.clips.findIndex((c) => c.id === id);
        if (from < 0) return d;
        const list = [...d.clips];
        const [clip] = list.splice(from, 1);
        const at = clamp(to > from ? to - 1 : to, 0, list.length);
        if (at === from) return d;
        list.splice(at, 0, clip);
        return { ...d, clips: list };
      }),

    placeClips: (ids, delta) =>
      get().edit((d) => {
        const clips = arrange(d.clips, new Set(ids), delta);
        return clips === d.clips ? d : { ...d, clips };
      }),

    closeGap: (id) =>
      get().edit((d) => ({ ...d, clips: d.clips.map((c) => (c.id === id ? { ...c, gap: 0 } : c)) })),

    splitAt: (t) => {
      const { doc, selection } = get();
      if (selection?.kind === "text") {
        const x = doc.texts.find((v) => v.id === selection.id);
        if (x && t > x.start + MIN_CLIP && t < x.start + x.duration - MIN_CLIP) {
          const b = { ...x, id: uid(), start: t, duration: x.start + x.duration - t };
          get().edit((d) => ({
            ...d,
            texts: d.texts.flatMap((v) => (v.id === x.id ? [{ ...x, duration: t - x.start }, b] : [v])),
          }));
          return;
        }
      }
      if (selection?.kind === "music") {
        const x = doc.music.find((v) => v.id === selection.id);
        if (x && t > x.start + MIN_CLIP && t < x.start + x.duration - MIN_CLIP) {
          const local = t - x.start;
          const b = { ...x, id: uid(), start: t, in: x.in + local, duration: x.duration - local, fadeIn: 0 };
          get().edit((d) => ({
            ...d,
            music: d.music.flatMap((v) =>
              v.id === x.id ? [{ ...x, duration: local, fadeOut: 0 }, b] : [v],
            ),
          }));
          return;
        }
      }
      if (selection?.kind === "image") {
        const x = doc.images.find((v) => v.id === selection.id);
        if (x && t > x.start + MIN_CLIP && t < x.start + x.duration - MIN_CLIP) {
          const local = t - x.start;
          const b = { ...x, id: uid(), start: t, in: x.in + local, duration: x.duration - local };
          get().edit((d) => ({
            ...d,
            images: d.images.flatMap((v) => (v.id === x.id ? [{ ...x, duration: local }, b] : [v])),
          }));
          set(only({ kind: "image", id: b.id }));
          return;
        }
      }
      const items = layout(doc).items;
      const hit =
        items.find((i) => i.clip.id === selection?.id && t > i.start && t < i.end) ??
        items.find((i) => t > i.start && t < i.end);
      if (!hit) return;
      const { clip } = hit;
      const cut = clip.in + (t - hit.start) * clip.speed;
      if (cut - clip.in < MIN_CLIP || clip.out - cut < MIN_CLIP) return;
      const left: TimelineClip = { ...clip, out: cut, fadeOut: 0 };
      const right: TimelineClip = {
        ...clip,
        id: uid(),
        in: cut,
        fadeIn: 0,
        transition: { type: "none", duration: 0.5 },
        gap: 0,
      };
      get().edit((d) => ({
        ...d,
        clips: d.clips.flatMap((c) => (c.id === clip.id ? [left, right] : [c])),
      }));
      set(only({ kind: "clip", id: right.id }));
    },

    duplicateSelection: () => {
      const { selection, doc, picked } = get();
      if (!selection) return;
      const id = uid();
      if (selection.kind === "clip") {
        // Copies of every picked clip go right after the last one, in the same order and spacing.
        const chosen = new Set(picked.length ? picked : [selection.id]);
        const originals = doc.clips.filter((c) => chosen.has(c.id));
        if (originals.length === 0) return;
        const copies = originals.map((c, i) => ({
          ...c,
          id: i === originals.length - 1 ? id : uid(),
          gap: i === 0 ? 0 : c.gap,
          transition: i === 0 ? { type: "none" as const, duration: 0.5 } : c.transition,
        }));
        const last = originals[originals.length - 1].id;
        get().edit((d) => ({ ...d, clips: d.clips.flatMap((c) => (c.id === last ? [c, ...copies] : [c])) }));
        set({ picked: copies.map((c) => c.id), selection: { kind: "clip", id } });
        return;
      } else if (selection.kind === "text") {
        const x = doc.texts.find((t) => t.id === selection.id);
        if (!x) return;
        get().edit((d) => ({ ...d, texts: [...d.texts, { ...x, id, start: x.start + x.duration }] }));
      } else if (selection.kind === "image") {
        const x = doc.images.find((i) => i.id === selection.id);
        if (!x) return;
        get().edit((d) => ({ ...d, images: [...d.images, { ...x, id, start: x.start + x.duration }] }));
      } else {
        const x = doc.music.find((m) => m.id === selection.id);
        if (!x) return;
        get().edit((d) => ({ ...d, music: [...d.music, { ...x, id, start: x.start + x.duration }] }));
      }
      set(only({ kind: selection.kind, id }));
    },

    removeSelection: () => {
      const { selection, doc, picked } = get();
      if (!selection) return;
      const { id, kind } = selection;
      let next: Selection = null;
      const gone = new Set(kind === "clip" ? (picked.length ? picked : [id]) : [id]);
      if (kind === "clip") {
        const last = doc.clips.reduce((at, c, i) => (gone.has(c.id) ? i : at), -1);
        const first = doc.clips.findIndex((c) => gone.has(c.id));
        const neighbour =
          doc.clips.slice(last + 1).find((c) => !gone.has(c.id)) ??
          doc.clips.slice(0, Math.max(0, first)).reverse().find((c) => !gone.has(c.id));
        if (neighbour) next = { kind: "clip", id: neighbour.id };
      }
      get().edit((d) => ({
        ...d,
        clips: kind === "clip" ? d.clips.filter((c) => !gone.has(c.id)) : d.clips,
        texts: kind === "text" ? d.texts.filter((t) => t.id !== id) : d.texts,
        music: kind === "music" ? d.music.filter((m) => m.id !== id) : d.music,
        images: kind === "image" ? d.images.filter((i) => i.id !== id) : d.images,
      }));
      set(only(next));
    },

    addText: (t) => {
      const id = uid();
      const total = projectDuration(get().doc);
      const start = total > 1 ? Math.min(t, Math.max(0, total - 1)) : 0;
      const text: TextOverlay = {
        id,
        text: "Your text",
        start,
        duration: total > 0 ? Math.min(3, Math.max(1, total - start)) : 3,
        x: 0.5,
        y: 0.82,
        size: 0.075,
        font: "sans",
        bold: true,
        color: "#ffffff",
        background: null,
        outline: true,
        align: "center",
        fade: 0.2,
      };
      get().edit((d) => ({ ...d, texts: [...d.texts, text] }));
      set(only({ kind: "text", id }));
    },

    updateText: (id, patch, merge) =>
      get().edit(
        (d) => ({ ...d, texts: d.texts.map((t) => (t.id === id ? { ...t, ...patch } : t)) }),
        merge,
      ),

    addMusic: async (path, t) => {
      const m = await get().prepare(path);
      if (!m) {
        const entry = get().media[path];
        throw new Error(entry?.state === "error" ? entry.message : "The file could not be read.");
      }
      if (!m.info.audioCodec) throw new Error("The file contains no audio.");
      const id = uid();
      const source = m.info.durationMs / 1000;
      const total = projectDuration(get().doc);
      const start = Math.min(t, Math.max(0, total - 0.5));
      const music: MusicClip = {
        id,
        path,
        name: m.name,
        start,
        in: 0,
        duration: total > 0 ? Math.min(source, total - start) : source,
        sourceDuration: source,
        volume: 0.5,
        fadeIn: 0.5,
        fadeOut: 1.5,
      };
      get().edit((d) => ({ ...d, music: [...d.music, music] }));
      set(only({ kind: "music", id }));
    },

    updateMusic: (id, patch, merge) =>
      get().edit(
        (d) => ({ ...d, music: d.music.map((m) => (m.id === id ? { ...m, ...patch } : m)) }),
        merge,
      ),

    addImage: async (path, t, at) => {
      if (!get().project) await get().newProject();
      const picture = await loadPicture(path);
      const id = uid();
      const total = projectDuration(get().doc);
      const start = total > 1 ? clamp(t, 0, Math.max(0, total - 1)) : 0;
      // A still stays 4 s; an animation plays whole passes until it lasts 3 s or more.
      const natural = picture.animated
        ? Math.min(30, picture.loop * Math.max(1, Math.ceil(3 / Math.max(0.05, picture.loop))))
        : 4;
      const room = total - start;
      const duration = room >= 1 ? Math.min(natural, room) : natural;
      const aspect = picture.width / Math.max(1, picture.height) || 1;
      const frame = FRAME_ASPECT[get().doc.aspect] ?? 16 / 9;
      // Tall pictures are kept to under half the frame height.
      const size = clamp(Math.min(0.3, (0.45 * aspect) / frame), 0.04, 1);
      const name = path.split(/[\\/]/).pop() ?? "Picture";
      const image: ImageOverlay = {
        id,
        path,
        name,
        start,
        duration,
        in: 0,
        x: clamp(at?.x ?? 0.5, 0, 1),
        y: clamp(at?.y ?? 0.5, 0, 1),
        size,
        aspect,
        opacity: 1,
        fade: 0,
        animated: picture.animated,
        loop: picture.loop,
      };
      get().edit((d) => ({ ...d, images: [...d.images, image] }));
      set(only({ kind: "image", id }));
    },

    updateImage: (id, patch, merge) =>
      get().edit(
        (d) => ({ ...d, images: d.images.map((i) => (i.id === id ? { ...i, ...patch } : i)) }),
        merge,
      ),
  };
});

interface Playback {
  time: number;
  playing: boolean;
  rate: number;
  volume: number;
  buffering: boolean;
}

export const usePlayback = create<Playback>(() => ({
  time: 0,
  playing: false,
  rate: 1,
  volume: 1,
  buffering: false,
}));

export function useSelectedClip() {
  return useEditor((s) =>
    s.selection?.kind === "clip" ? (s.doc.clips.find((c) => c.id === s.selection?.id) ?? null) : null,
  );
}

window.addEventListener("blur", () => void useEditor.getState().flush());
window.addEventListener("beforeunload", () => void useEditor.getState().flush());

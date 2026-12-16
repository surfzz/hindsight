import {
  Copy,
  ImageIcon,
  Maximize2,
  Minus,
  Music,
  Plus,
  Scissors,
  Trash2,
  Type,
  Video,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { Slider } from "@/components/ui/form";
import { Kbd } from "@/components/ui/misc";
import { Tip } from "@/components/ui/tooltip";
import { cn } from "@/lib/cn";
import { clamp } from "@/lib/format";
import { isTyping, useLatest, useSize } from "@/lib/hooks";
import { pickMusic, pickPictures } from "../model/add";
import { arrange, clipGap, layout, placeClips, type Placed } from "../model/layout";
import { useEditor, usePlayback } from "../model/store";
import type { PreviewEngine } from "../preview/engine";
import { ClipBlock, GapMark, ImageBlock, MusicBlock, TextBlock, track, type Snap } from "./blocks";
import { LANE } from "./constants";

/** The track names on the left. */
const HEAD = 84;
const RULER = 26;
const GAP = 6;

function rows<T extends { id: string; start: number; duration: number }>(items: T[]) {
  const ends: number[] = [];
  const out = new Map<string, number>();
  for (const it of [...items].sort((a, b) => a.start - b.start)) {
    let row = ends.findIndex((e) => e <= it.start + 0.001);
    if (row < 0) row = ends.push(0) - 1;
    ends[row] = it.start + it.duration;
    out.set(it.id, row);
  }
  return { of: out, count: Math.max(1, ends.length) };
}

export function Timeline({ engineRef }: { engineRef: RefObject<PreviewEngine | null> }) {
  const doc = useEditor((s) => s.doc);
  const zoom = useEditor((s) => s.zoom);
  const setZoom = useEditor((s) => s.setZoom);
  const selection = useEditor((s) => s.selection);
  const picked = useEditor((s) => s.picked);
  const select = useEditor((s) => s.select);
  const drag = useEditor((s) => s.drag);
  const [outer, size] = useSize<HTMLDivElement>();
  const scroller = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState(0);
  const [drop, setDrop] = useState<{ index: number; gap: number } | null>(null);
  const [hold, setHold] = useState<{ index: number; px: number } | null>(null);
  // Clips being dragged and how far, in seconds. The lane shows where they would land.
  const [moving, setMoving] = useState<{ ids: string[]; delta: number } | null>(null);
  const l = layout(doc);
  const shown = useMemo(
    () => (moving ? placeClips(arrange(doc.clips, new Set(moving.ids), moving.delta)).items : l.items),
    [moving, doc.clips, l.items],
  );
  const lifted = useMemo(() => new Set(moving?.ids ?? []), [moving]);
  const chosen = useMemo(() => new Set(picked), [picked]);
  const view = Math.max(0, size.width - HEAD);
  const end = Math.max(l.duration, shown.length ? shown[shown.length - 1].end : 0);
  const width = Math.max(view, end * zoom + view * 0.4);
  const textRows = useMemo(() => rows(doc.texts), [doc.texts]);
  const musicRows = useMemo(() => rows(doc.music), [doc.music]);
  const images = doc.images ?? [];
  const imageRows = useMemo(() => rows(images), [images]);
  const textH = textRows.count * (LANE.text + 3) - 3;
  const imageH = imageRows.count * (LANE.image + 3) - 3;
  const musicH = musicRows.count * (LANE.music + 3) - 3;

  const fit = useCallback(() => {
    if (l.duration > 0 && view > 0) {
      setZoom((view - 40) / l.duration);
      if (scroller.current) scroller.current.scrollLeft = 0;
    }
  }, [l.duration, view, setZoom]);

  const project = useEditor((s) => s.project?.id);
  const fitted = useRef<number | undefined>(undefined);
  useEffect(() => {
    if (project !== undefined && fitted.current !== project && l.duration > 0 && view > 0) {
      fitted.current = project;
      fit();
    }
  }, [project, l.duration, view, fit]);

  const before = useRef({ count: doc.clips.length, duration: l.duration });
  useEffect(() => {
    const was = before.current;
    before.current = { count: doc.clips.length, duration: l.duration };
    const added = doc.clips.length > was.count && l.duration > was.duration + 0.1;
    if (added && l.duration * useEditor.getState().zoom > view - 20) fit();
  }, [doc.clips.length, l.duration, view, fit]);

  const zoomAt = useCallback(
    (next: number, anchorX: number) => {
      const el = scroller.current;
      if (!el) return;
      const before = useEditor.getState().zoom;
      const t = (el.scrollLeft + anchorX) / before;
      setZoom(next);
      const z = useEditor.getState().zoom;
      requestAnimationFrame(() => {
        el.scrollLeft = t * z - anchorX;
      });
    },
    [setZoom],
  );

  const zoomCentered = useCallback(
    (factor: number) => {
      const el = scroller.current;
      const t = usePlayback.getState().time;
      const z = useEditor.getState().zoom;
      const x = el ? t * z - el.scrollLeft : 0;
      zoomAt(z * factor, x >= 0 && x <= view ? x : view / 2);
    },
    [zoomAt, view],
  );

  // The zoom shortcuts shown in the toolbar's tooltips.
  const keys = useLatest({ fit, zoomCentered });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || isTyping(e) || useApp.getState().viewer) return;
      if (document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')) return;
      const k = keys.current;
      if (e.shiftKey && e.code === "KeyZ") k.fit();
      else if (e.key === "-" || e.key === "_" || e.code === "NumpadSubtract") k.zoomCentered(1 / 1.4);
      else if (e.key === "+" || e.key === "=" || e.code === "NumpadAdd") k.zoomCentered(1.4);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [keys]);

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.altKey) {
        e.preventDefault();
        const x = e.clientX - el.getBoundingClientRect().left;
        zoomAt(useEditor.getState().zoom * Math.exp(-e.deltaY * 0.0016), x);
      } else if (!e.shiftKey && Math.abs(e.deltaY) > Math.abs(e.deltaX) && el.scrollHeight <= el.clientHeight) {
        e.preventDefault();
        el.scrollLeft += e.deltaY;
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [zoomAt]);

  const timeAt = useCallback((clientX: number) => {
    const r = content.current?.getBoundingClientRect();
    return r ? Math.max(0, (clientX - r.left) / useEditor.getState().zoom) : 0;
  }, []);

  const scrub = (e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const engine = engineRef.current;
    if (usePlayback.getState().playing) engine?.pause();
    engine?.seek(timeAt(e.clientX));
    const move = (ev: globalThis.PointerEvent) => engine?.seek(timeAt(ev.clientX));
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };

  const snapper = useCallback((ignore: string | Set<string>, beforeIndex = Infinity, reach = 7): Snap => {
    const { doc: d } = useEditor.getState();
    const all = layout(d);
    const skip = typeof ignore === "string" ? new Set([ignore]) : ignore;
    const points = [0, usePlayback.getState().time];
    for (const i of all.items) {
      if (!skip.has(i.clip.id) && i.index < beforeIndex) points.push(i.start, i.end);
    }
    for (const x of [...d.texts, ...(d.images ?? []), ...d.music]) {
      if (!skip.has(x.id)) points.push(x.start, x.start + x.duration);
    }
    return (t) => {
      let best = t;
      let distance = reach / useEditor.getState().zoom;
      for (const p of points) {
        if (Math.abs(p - t) < distance) {
          distance = Math.abs(p - t);
          best = p;
        }
      }
      return best;
    };
  }, []);

  /** Where a clip from the library would go: between clips, or at a free spot after the last one. */
  const dropTarget = useCallback(
    (clientX: number) => {
      const t = timeAt(clientX);
      const all = layout(useEditor.getState().doc);
      const i = all.items.findIndex((x) => t < x.start + x.duration / 2);
      if (i >= 0) return { index: i, gap: 0 };
      const at = snapper(new Set<string>(), Infinity, 10)(t);
      const gap = at - all.videoEnd;
      return { index: all.items.length, gap: gap * useEditor.getState().zoom > 12 ? gap : 0 };
    },
    [timeAt, snapper],
  );

  const dropAt = useLatest(drop);
  useEffect(() => {
    if (!drag) {
      setDrop(null);
      return;
    }
    const over = (x: number, y: number) => {
      const r = scroller.current?.getBoundingClientRect();
      return !!r && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    };
    const move = (e: globalThis.PointerEvent) => {
      const inside = over(e.clientX, e.clientY);
      setDrop(inside ? dropTarget(e.clientX) : null);
      useEditor.getState().setDrag({ ...drag, x: e.clientX, y: e.clientY });
    };
    const up = () => {
      const target = dropAt.current;
      useEditor.getState().setDrag(null);
      if (target !== null) {
        void attempt("Could not add the clip", () =>
          useEditor.getState().addFromLibrary(drag.clips, target.index, target.gap),
        );
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up, { once: true });
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
  }, [drag, dropTarget, dropAt]);

  const dropX =
    drop === null
      ? null
      : (drop.index < l.items.length ? l.items[drop.index].start : l.videoEnd + drop.gap) * zoom;

  /**
   * Press on a clip: a plain click picks it, Ctrl adds or removes it, Shift
   * picks every clip from the last one. Dragging moves all picked clips and
   * snaps their start or end to nearby edges and the playhead.
   */
  const grab = useCallback(
    (e: PointerEvent<HTMLElement>, item: Placed) => {
      const s = useEditor.getState();
      const id = item.clip.id;
      if (e.ctrlKey || e.metaKey) {
        s.select({ kind: "clip", id }, "toggle");
        return;
      }
      if (e.shiftKey) {
        s.select({ kind: "clip", id }, "range");
        return;
      }
      const group = s.picked.includes(id) && s.picked.length > 1 ? s.picked : [id];
      // Pressing a clip that is already picked keeps the group, so it can be dragged together.
      if (group.length === 1) s.select({ kind: "clip", id });
      else useEditor.setState({ selection: { kind: "clip", id } });
      const ids = new Set(group);
      const items = layout(s.doc).items.filter((i) => ids.has(i.clip.id));
      const from = Math.min(...items.map((i) => i.start));
      const to = Math.max(...items.map((i) => i.end));
      const snap = snapper(ids, Infinity, 9);
      let delta = 0;
      track(
        e,
        (dx) => {
          const raw = Math.max(0, from + dx / s.zoom);
          const a = snap(raw);
          const b = snap(raw + (to - from)) - (to - from);
          const startSnaps = a !== raw;
          const endSnaps = b !== raw;
          const useEnd = endSnaps && (!startSnaps || Math.abs(b - raw) < Math.abs(a - raw));
          delta = Math.max(0, useEnd ? b : a) - from;
          setMoving({ ids: group, delta });
        },
        (moved) => {
          setMoving(null);
          if (moved && Math.abs(delta) > 1e-4) useEditor.getState().placeClips(group, delta);
          else if (!moved && group.length > 1) useEditor.getState().select({ kind: "clip", id });
        },
      );
    },
    [snapper],
  );

  return (
    <section className="flex h-full min-h-0 flex-col panel-fill" aria-label="Timeline">
      <Toolbar
        engineRef={engineRef}
        onFit={fit}
        onZoom={(f) => zoomCentered(f)}
        zoom={zoom}
        onZoomTo={(z) => zoomCentered(z / useEditor.getState().zoom)}
      />
      <div ref={outer} className="relative min-h-0 flex-1">
        <div className="absolute inset-0 flex">
          <div
            className="flex shrink-0 flex-col border-r border-line"
            style={{ width: HEAD, paddingTop: RULER + GAP, gap: GAP }}
          >
            <LaneName height={textH} icon={<Type />}>
              Text
            </LaneName>
            <LaneName height={imageH} icon={<ImageIcon />}>
              Pictures
            </LaneName>
            <LaneName height={LANE.video} icon={<Video />}>
              Video
            </LaneName>
            <LaneName height={musicH} icon={<Music />}>
              Music
            </LaneName>
          </div>
          <div
            ref={scroller}
            className="relative min-w-0 flex-1 overflow-auto"
            onScroll={(e) => setScroll(e.currentTarget.scrollLeft)}
            onPointerDown={(e) => {
              if ((e.target as HTMLElement).closest("[data-block]")) return;
              select(null);
              scrub(e);
            }}
          >
            <div ref={content} data-timeline className="relative min-h-full" style={{ width }}>
              <Ruler zoom={zoom} scroll={scroll} width={view} />
              <div className="flex flex-col" style={{ gap: GAP, paddingTop: GAP }}>
                <div className="relative rounded-md bg-tint/4" style={{ height: textH }}>
                  {doc.texts.length === 0 && (
                    <LaneHint left={scroll}>
                      <HintButton icon={<Plus />} onClick={() => useEditor.getState().addText(usePlayback.getState().time)}>
                        Add text
                      </HintButton>
                      <span className="text-xs text-dim">
                        or press <Kbd>T</Kbd>
                      </span>
                    </LaneHint>
                  )}
                  {doc.texts.map((t) => (
                    <TextBlock
                      key={t.id}
                      text={t}
                      zoom={zoom}
                      row={textRows.of.get(t.id) ?? 0}
                      selected={selection?.kind === "text" && selection.id === t.id}
                      snapper={snapper}
                    />
                  ))}
                </div>
                <div className="relative rounded-md bg-tint/4" style={{ height: imageH }}>
                  {images.length === 0 && (
                    <LaneHint left={scroll}>
                      <HintButton icon={<Plus />} onClick={() => void pickPictures()}>
                        Add picture or GIF
                      </HintButton>
                      <span className="text-xs text-dim">
                        or press <Kbd>P</Kbd>, or drop one from Explorer
                      </span>
                    </LaneHint>
                  )}
                  {images.map((im) => (
                    <ImageBlock
                      key={im.id}
                      image={im}
                      zoom={zoom}
                      row={imageRows.of.get(im.id) ?? 0}
                      selected={selection?.kind === "image" && selection.id === im.id}
                      snapper={snapper}
                    />
                  ))}
                </div>
                <div className="relative rounded-md bg-field" style={{ height: LANE.video }}>
                  {!moving &&
                    l.items.map((it) => {
                      if (clipGap(it.clip) === 0) return null;
                      const before = it.index > 0 ? l.items[it.index - 1].end : 0;
                      const push = (i: number) => (hold && i >= hold.index ? hold.px : 0);
                      return (
                        <GapMark
                          key={`gap-${it.clip.id}`}
                          id={it.clip.id}
                          from={before * zoom + push(it.index - 1)}
                          to={it.start * zoom + push(it.index)}
                          seconds={it.start - before}
                        />
                      );
                    })}
                  {shown.map((it) => (
                    <ClipBlock
                      key={it.clip.id}
                      item={it}
                      zoom={zoom}
                      selected={chosen.has(it.clip.id)}
                      lifted={lifted.has(it.clip.id)}
                      dragging={moving !== null}
                      engineRef={engineRef}
                      snapper={snapper}
                      onGrab={grab}
                      shift={hold && it.index >= hold.index ? hold.px : 0}
                      settled={hold === null}
                      onHold={setHold}
                    />
                  ))}
                  {l.items.length === 0 && (
                    <EmptyVideoLane left={scroll} width={view} dragging={drag !== null} />
                  )}
                  {dropX !== null && (
                    <div
                      className="pointer-events-none absolute -inset-y-1 z-20 w-1 -translate-x-1/2 rounded-full bg-accent-fg"
                      style={{ left: dropX }}
                    />
                  )}
                </div>
                <div className="relative rounded-md bg-tint/4" style={{ height: musicH }}>
                  {doc.music.length === 0 && (
                    <LaneHint left={scroll}>
                      <HintButton icon={<Plus />} onClick={() => void pickMusic()}>
                        Add music
                      </HintButton>
                      <span className="text-xs text-dim">Starts at the playhead</span>
                    </LaneHint>
                  )}
                  {doc.music.map((m) => (
                    <MusicBlock
                      key={m.id}
                      music={m}
                      zoom={zoom}
                      row={musicRows.of.get(m.id) ?? 0}
                      selected={selection?.kind === "music" && selection.id === m.id}
                      snapper={snapper}
                    />
                  ))}
                </div>
              </div>
              <Playhead zoom={zoom} scroller={scroller} view={view} onScrub={scrub} />
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function LaneName({ height, icon, children }: { height: number; icon: ReactNode; children: ReactNode }) {
  return (
    <div
      className="flex shrink-0 items-center gap-2 px-3 text-xs font-medium text-dim [&_svg]:size-4 [&_svg]:shrink-0"
      style={{ height }}
    >
      {icon}
      {children}
    </div>
  );
}

/** A hint at the visible start of an empty track. It moves with the scroll so it stays in view. */
function LaneHint({ left, children }: { left: number; children: ReactNode }) {
  return (
    <div
      className="absolute inset-y-0 flex items-center gap-2 whitespace-nowrap"
      style={{ left: left + 6 }}
    >
      {children}
    </div>
  );
}

function HintButton({ icon, onClick, children }: { icon: ReactNode; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      data-block
      onClick={onClick}
      className="flex h-6 items-center gap-1 rounded-md border border-dashed border-line-strong px-2 text-xs font-medium text-ink transition-colors hover:border-solid hover:bg-tint/8 [&_svg]:size-3.5"
    >
      {icon}
      {children}
    </button>
  );
}

function EmptyVideoLane({ left, width, dragging }: { left: number; width: number; dragging: boolean }) {
  return (
    <div
      className={cn(
        "pointer-events-none absolute inset-y-0 flex items-center justify-center gap-3 rounded-md border-2 border-dashed px-4 text-sm transition-colors",
        dragging ? "border-accent-fg bg-accent-soft text-ink" : "border-line-strong text-dim",
      )}
      style={{ left, width: Math.max(0, width - 2) }}
    >
      <span className="truncate">
        {dragging ? "Drop to add the clip here" : "Drag clips here from the Clips panel"}
      </span>
    </div>
  );
}

function Toolbar({
  engineRef,
  onFit,
  onZoom,
  onZoomTo,
  zoom,
}: {
  engineRef: RefObject<PreviewEngine | null>;
  onFit: () => void;
  onZoom: (factor: number) => void;
  onZoomTo: (zoom: number) => void;
  zoom: number;
}) {
  const selection = useEditor((s) => s.selection);
  const split = useEditor((s) => s.splitAt);
  const remove = useEditor((s) => s.removeSelection);
  const duplicate = useEditor((s) => s.duplicateSelection);
  const addText = useEditor((s) => s.addText);
  const empty = useEditor((s) => s.doc.clips.length === 0);
  return (
    // Three columns: the edit tools sit in the middle, the zoom controls on the right.
    <div className="@container grid h-12 shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-2 border-b border-line px-2">
      <div />
      <div className="flex items-center gap-1 rounded-lg bg-tint/6 p-1">
        <Tool
          label="Split at playhead"
          name="Split"
          shortcut="S"
          icon={<Scissors />}
          disabled={empty}
          onClick={() => {
            engineRef.current?.pause();
            split(usePlayback.getState().time);
          }}
        />
        <Tool
          label="Duplicate"
          name="Duplicate"
          shortcut="Ctrl+D"
          icon={<Copy />}
          disabled={!selection}
          onClick={duplicate}
        />
        <Tool label="Delete" name="Delete" shortcut="Del" icon={<Trash2 />} disabled={!selection} onClick={remove} />
        <span className="mx-1 h-5 w-px bg-line-strong" />
        <Tool
          label="Add text"
          name="Text"
          shortcut="T"
          icon={<Type />}
          onClick={() => addText(usePlayback.getState().time)}
        />
        <Tool label="Add picture or GIF" name="Picture" shortcut="P" icon={<ImageIcon />} onClick={() => void pickPictures()} />
      </div>
      <div className="flex items-center justify-self-end gap-0.5">
      <IconButton label="Fit timeline" shortcut="Shift+Z" size="sm" onClick={onFit}>
        <Maximize2 />
      </IconButton>
      <IconButton label="Zoom out" shortcut="-" size="sm" onClick={() => onZoom(1 / 1.4)}>
        <Minus />
      </IconButton>
      <Slider
        label="Timeline zoom"
        className="w-26"
        min={Math.log(2)}
        max={Math.log(600)}
        step={0.01}
        value={Math.log(zoom)}
        onChange={(v) => onZoomTo(Math.exp(v))}
      />
      <IconButton label="Zoom in" shortcut="+" size="sm" onClick={() => onZoom(1.4)}>
        <Plus />
      </IconButton>
      </div>
    </div>
  );
}

/** A main edit tool: larger than the zoom buttons, in full ink, with its name when there is room. */
function Tool({
  label,
  name,
  shortcut,
  icon,
  disabled,
  onClick,
}: {
  label: string;
  name: string;
  shortcut: string;
  icon: ReactNode;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <Tip label={label} shortcut={shortcut}>
      <Button
        variant="ghost"
        aria-label={label}
        icon={icon}
        disabled={disabled}
        onClick={onClick}
        className="h-9 gap-1.5 px-2.5 text-ink hover:bg-tint/12 [&_svg]:size-[18px] @[720px]:pr-3.5"
      >
        <span className="hidden @[720px]:inline">{name}</span>
      </Button>
    </Tip>
  );
}

const STEPS = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800];

function Ruler({ zoom, scroll, width }: { zoom: number; scroll: number; width: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const canvas = ref.current;
    const g = canvas?.getContext("2d");
    if (!canvas || !g || width <= 0) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(RULER * dpr);
    g.scale(dpr, dpr);
    g.clearRect(0, 0, width, RULER);
    const css = getComputedStyle(document.documentElement);
    const step = STEPS.find((s) => s * zoom >= 76) ?? STEPS[STEPS.length - 1];
    const minor = step / 5;
    g.font = '10.5px "Geist Mono Variable", monospace';
    g.textBaseline = "middle";
    const first = Math.floor(scroll / zoom / minor);
    const last = Math.ceil((scroll + width) / zoom / minor);
    for (let i = first; i <= last; i++) {
      const t = i * minor;
      const x = Math.round(t * zoom - scroll) + 0.5;
      const major = i % 5 === 0;
      g.strokeStyle = css.getPropertyValue("--line-strong");
      g.beginPath();
      g.moveTo(x, RULER - (major ? 9 : 5));
      g.lineTo(x, RULER);
      g.stroke();
      if (major) {
        g.fillStyle = css.getPropertyValue("--faint");
        const m = Math.floor(t / 60);
        const s = t - m * 60;
        const label = `${m}:${step < 1 ? s.toFixed(step < 0.2 ? 1 : 2).padStart(step < 0.2 ? 4 : 5, "0") : String(Math.round(s)).padStart(2, "0")}`;
        g.fillText(label, x + 4, 9);
      }
    }
  }, [zoom, scroll, width]);
  return (
    <div className="sticky top-0 z-10 cursor-pointer border-b border-line panel-fill" style={{ height: RULER }}>
      <canvas ref={ref} className="sticky left-0 block" style={{ width, height: RULER }} />
    </div>
  );
}

function Playhead({
  zoom,
  scroller,
  view,
  onScrub,
}: {
  zoom: number;
  scroller: RefObject<HTMLDivElement | null>;
  view: number;
  onScrub: (e: PointerEvent<HTMLElement>) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const apply = (t: number, playing: boolean) => {
      const x = t * zoom;
      if (ref.current) ref.current.style.transform = `translateX(${x}px)`;
      const el = scroller.current;
      if (playing && el && view > 0 && (x < el.scrollLeft || x > el.scrollLeft + view - 24)) {
        el.scrollLeft = clamp(x - view * 0.08, 0, el.scrollWidth);
      }
    };
    const s = usePlayback.getState();
    apply(s.time, false);
    return usePlayback.subscribe((next, before) => {
      if (next.time !== before.time) apply(next.time, next.playing);
    });
  }, [zoom, scroller, view]);
  return (
    <div
      ref={ref}
      data-l="playhead"
      className="pointer-events-none absolute inset-y-0 left-0 z-20 w-px bg-ink will-change-transform"
    >
      <div
        data-block
        onPointerDown={(e) => {
          e.stopPropagation();
          onScrub(e);
        }}
        className={cn(
          "pointer-events-auto absolute top-0 left-1/2 h-4.5 w-3 -translate-x-1/2 cursor-ew-resize rounded-b-sm rounded-t-[3px] bg-ink",
        )}
        style={{ clipPath: "polygon(0 0, 100% 0, 100% 60%, 50% 100%, 0 60%)" }}
      />
    </div>
  );
}

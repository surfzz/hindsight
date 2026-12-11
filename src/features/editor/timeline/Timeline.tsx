import {
  Copy,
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
  type RefObject,
} from "react";
import { attempt } from "@/app/store";
import { IconButton } from "@/components/ui/button";
import { Slider } from "@/components/ui/form";
import { cn } from "@/lib/cn";
import { clamp } from "@/lib/format";
import { useLatest, useSize } from "@/lib/hooks";
import { layout } from "../model/layout";
import { useEditor, usePlayback } from "../model/store";
import type { PreviewEngine } from "../preview/engine";
import { ClipBlock, MusicBlock, TextBlock, type Snap } from "./blocks";
import { LANE } from "./constants";

const HEAD = 44;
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
  const select = useEditor((s) => s.select);
  const drag = useEditor((s) => s.drag);
  const [outer, size] = useSize<HTMLDivElement>();
  const scroller = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState(0);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const [hold, setHold] = useState<{ index: number; px: number } | null>(null);
  const l = layout(doc);
  const view = Math.max(0, size.width - HEAD);
  const end = Math.max(
    l.duration,
    ...doc.texts.map((t) => t.start + t.duration),
    ...doc.music.map((m) => m.start + m.duration),
  );
  const width = Math.max(view, end * zoom + view * 0.4);
  const textRows = useMemo(() => rows(doc.texts), [doc.texts]);
  const musicRows = useMemo(() => rows(doc.music), [doc.music]);
  const textH = textRows.count * (LANE.text + 3) - 3;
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

  const snapper = useCallback((ignore: string, beforeIndex = Infinity): Snap => {
    const { doc: d } = useEditor.getState();
    const all = layout(d);
    const points = [0, usePlayback.getState().time];
    if (beforeIndex === Infinity) points.push(all.duration);
    for (const i of all.items) {
      if (i.clip.id !== ignore && i.index < beforeIndex) points.push(i.start, i.end);
    }
    for (const x of [...d.texts, ...d.music]) {
      if (x.id !== ignore) points.push(x.start, x.start + x.duration);
    }
    return (t) => {
      let best = t;
      let distance = 7 / useEditor.getState().zoom;
      for (const p of points) {
        if (Math.abs(p - t) < distance) {
          distance = Math.abs(p - t);
          best = p;
        }
      }
      return best;
    };
  }, []);

  const indexAt = useCallback(
    (clientX: number) => {
      const t = timeAt(clientX);
      const items = layout(useEditor.getState().doc).items;
      const i = items.findIndex((x) => t < x.start + x.duration / 2);
      return i < 0 ? items.length : i;
    },
    [timeAt],
  );

  const dropAt = useLatest(dropIndex);
  useEffect(() => {
    if (!drag) {
      setDropIndex(null);
      return;
    }
    const over = (x: number, y: number) => {
      const r = scroller.current?.getBoundingClientRect();
      return !!r && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    };
    const move = (e: globalThis.PointerEvent) => {
      const inside = over(e.clientX, e.clientY);
      setDropIndex(inside ? indexAt(e.clientX) : null);
      useEditor.getState().setDrag({ ...drag, x: e.clientX, y: e.clientY });
    };
    const up = () => {
      const index = dropAt.current;
      useEditor.getState().setDrag(null);
      if (index !== null) {
        void attempt("Could not add the clip", () =>
          useEditor.getState().addFromLibrary(drag.clips, index),
        );
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up, { once: true });
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
  }, [drag, indexAt, dropAt]);

  const dropX =
    dropIndex === null
      ? null
      : (dropIndex < l.items.length ? l.items[dropIndex].start : l.duration) * zoom;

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
            className="flex shrink-0 flex-col items-center border-r border-line text-faint"
            style={{ width: HEAD, paddingTop: RULER + GAP, gap: GAP }}
          >
            <LaneIcon height={textH}>
              <Type />
            </LaneIcon>
            <LaneIcon height={LANE.video}>
              <Video />
            </LaneIcon>
            <LaneIcon height={musicH}>
              <Music />
            </LaneIcon>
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
            <div ref={content} className="relative min-h-full" style={{ width }}>
              <Ruler zoom={zoom} scroll={scroll} width={view} />
              <div className="flex flex-col" style={{ gap: GAP, paddingTop: GAP }}>
                <div className="relative" style={{ height: textH }}>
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
                <div className="relative rounded-md bg-field" style={{ height: LANE.video }}>
                  {l.items.map((it) => (
                    <ClipBlock
                      key={it.clip.id}
                      item={it}
                      zoom={zoom}
                      selected={selection?.kind === "clip" && selection.id === it.clip.id}
                      engineRef={engineRef}
                      snapper={snapper}
                      indexAt={indexAt}
                      onDropIndex={setDropIndex}
                      shift={hold && it.index >= hold.index ? hold.px : 0}
                      settled={hold === null}
                      onHold={setHold}
                    />
                  ))}
                  {dropX !== null && (
                    <div
                      className="pointer-events-none absolute -inset-y-1 z-20 w-1 -translate-x-1/2 rounded-full bg-accent-fg"
                      style={{ left: dropX }}
                    />
                  )}
                </div>
                <div className="relative" style={{ height: musicH }}>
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

function LaneIcon({ height, children }: { height: number; children: React.ReactNode }) {
  return (
    <div className="grid w-full shrink-0 place-items-center [&_svg]:size-4" style={{ height }}>
      {children}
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
    <div className="grid h-12 shrink-0 grid-cols-[1fr_auto_1fr] items-center border-b border-line px-2">
      <div />
      <div className="flex items-center gap-1 rounded-lg bg-tint/6 p-1">
        <IconButton
          label="Split at playhead"
          shortcut="S"
          className={EDIT_TOOL}
          disabled={empty}
          onClick={() => {
            engineRef.current?.pause();
            split(usePlayback.getState().time);
          }}
        >
          <Scissors />
        </IconButton>
        <IconButton
          label="Duplicate"
          shortcut="Ctrl+D"
          className={EDIT_TOOL}
          disabled={!selection}
          onClick={duplicate}
        >
          <Copy />
        </IconButton>
        <IconButton label="Delete" shortcut="Del" className={EDIT_TOOL} disabled={!selection} onClick={remove}>
          <Trash2 />
        </IconButton>
        <span className="mx-1 h-5 w-px bg-line-strong" />
        <IconButton
          label="Add text"
          shortcut="T"
          className={EDIT_TOOL}
          onClick={() => addText(usePlayback.getState().time)}
        >
          <Type />
        </IconButton>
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

/** The main edit tools: larger than the zoom buttons and in full ink, so they read at a glance. */
const EDIT_TOOL = "size-9 text-ink hover:bg-tint/12 [&_svg]:size-[18px]";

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

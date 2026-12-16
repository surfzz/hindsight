import {
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  Film,
  Import,
  Maximize,
  Minimize2,
  Pause,
  Play,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent, type RefObject } from "react";
import { Button, IconButton } from "@/components/ui/button";
import { Segmented, Select, Slider } from "@/components/ui/form";
import { EmptyState, Spinner } from "@/components/ui/misc";
import { cn } from "@/lib/cn";
import { clamp, timecode } from "@/lib/format";
import { toggleFullscreen, useFullscreen } from "@/lib/fullscreen";
import { useSize } from "@/lib/hooks";
import { importToTimeline } from "../model/add";
import { activeIndex, aspectRatio, fadeLevel, layout } from "../model/layout";
import { useEditor, usePlayback } from "../model/store";
import type { TextOverlay } from "../model/types";
import { PreviewEngine } from "./engine";
import { GuideLines, ImageLayer, snapBox, type Guides } from "./overlays";
import { drawText } from "./text";

export function Preview({ engineRef }: { engineRef: RefObject<PreviewEngine | null> }) {
  const [area, size] = useSize<HTMLDivElement>();
  const shell = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const doc = useEditor((s) => s.doc);
  const media = useEditor((s) => s.media);
  const select = useEditor((s) => s.select);
  const buffering = usePlayback((s) => s.buffering);
  const playing = usePlayback((s) => s.playing);
  const fs = useFullscreen(shell, playing);
  const full = fs.full;
  const [guides, setGuides] = useState<Guides | null>(null);
  const ratio = aspectRatio(doc.aspect);

  useLayoutEffect(() => {
    if (!stage.current) return;
    const engine = new PreviewEngine(stage.current);
    engineRef.current = engine;
    const { doc: d, media: m } = useEditor.getState();
    engine.update(d, m);
    return () => {
      engine.destroy();
      engineRef.current = null;
    };
  }, [engineRef]);

  useEffect(() => {
    engineRef.current?.update(doc, media);
  }, [doc, media, engineRef]);

  useEffect(() => {
    if (!full) return;
    const onKey = (e: KeyboardEvent) => {
      if ([" ", "k", "K", "ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) {
        fs.showControls();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full, fs]);

  // A small margin around the picture: more of the space goes to the video in a small window.
  const pad = full ? 0 : Math.round(clamp(Math.min(size.width, size.height) * 0.04, 10, 20));
  const maxW = Math.max(0, size.width - pad * 2);
  const maxH = Math.max(0, size.height - pad * 2);
  const w = Math.floor(Math.min(maxW, maxH * ratio));
  const h = Math.floor(w / ratio);
  const broken = Object.values(media).some((m) => m.state === "error");
  const empty = doc.clips.length === 0;
  return (
    <div
      ref={shell}
      data-preview-shell
      className="relative flex min-h-0 flex-1 flex-col bg-stage"
      style={{ cursor: full && !fs.visible ? "none" : undefined }}
      onPointerMove={full ? fs.showControls : undefined}
      onPointerDown={full ? fs.showControls : undefined}
    >
      <div
        ref={area}
        className="relative grid min-h-0 flex-1 place-items-center overflow-hidden"
        onPointerDown={(e) => e.target === e.currentTarget && select(null)}
      >
        <div
          data-frame
          className={cn(
            "relative overflow-hidden bg-black shadow-xl shadow-shade/50",
            !full && "rounded-md",
            empty && "invisible",
          )}
          style={{ width: w, height: h }}
          onClick={() => engineRef.current?.toggle()}
        >
          <div ref={stage} className="absolute inset-0" style={{ containerType: "size" }} />
          {doc.images.map((i) => (
            <ImageLayer key={i.id} image={i} width={w} height={h} onGuides={setGuides} />
          ))}
          {doc.texts.map((t) => (
            <TextLayer key={t.id} text={t} width={w} height={h} onGuides={setGuides} />
          ))}
          <GuideLines guides={guides} />
        </div>
        {empty && (
          <div className="absolute inset-0 overflow-y-auto">
            <EmptyState
              icon={<Film />}
              title="Add your first clip"
              action={
                <Button variant="primary" icon={<Import />} onClick={() => void importToTimeline()}>
                  Import videos
                </Button>
              }
            >
              Drag a clip from the Clips panel onto the timeline below, or press + on a clip.
            </EmptyState>
          </div>
        )}
        {buffering && (
          <div className="pointer-events-none absolute">
            <Spinner className="size-7 text-white/80" />
          </div>
        )}
        {broken && (
          <p className="absolute top-2 left-1/2 -translate-x-1/2 rounded-md bg-black/70 px-2.5 py-1 text-xs text-[#f5b84b]">
            Some source files are missing or unreadable
          </p>
        )}
      </div>
      <Transport
        engineRef={engineRef}
        shell={shell}
        full={full}
        visible={fs.visible}
        onHovering={fs.setHovering}
      />
    </div>
  );
}

const RATES = [0.25, 0.5, 1, 2];

function Transport({
  engineRef,
  shell,
  full,
  visible,
  onHovering,
}: {
  engineRef: RefObject<PreviewEngine | null>;
  shell: RefObject<HTMLDivElement | null>;
  full: boolean;
  visible: boolean;
  onHovering: (h: boolean) => void;
}) {
  const playing = usePlayback((s) => s.playing);
  const rate = usePlayback((s) => s.rate);
  const volume = usePlayback((s) => s.volume);
  const doc = useEditor((s) => s.doc);
  const total = layout(doc).duration;
  const empty = total <= 0;
  const engine = () => engineRef.current;
  return (
    <div
      data-preview-transport
      onPointerEnter={() => full && onHovering(true)}
      onPointerLeave={() => full && onHovering(false)}
      onClick={(e) => full && e.stopPropagation()}
      onPointerDown={(e) => full && e.stopPropagation()}
      className={cn(
        full
          ? "absolute inset-x-0 bottom-0 z-20 bg-gradient-to-t from-black/90 via-black/65 to-transparent px-6 pt-10 pb-4 text-white transition-opacity duration-200"
          : "border-t border-line panel-fill px-3",
        full && !visible && "pointer-events-none opacity-0",
      )}
    >
      {full && <EditorSeekBar total={total} disabled={empty} onSeek={(t) => engine()?.seek(t)} />}
      <div className={cn("@container grid grid-cols-[1fr_auto_1fr] items-center gap-2", full ? "mt-2.5" : "h-12 shrink-0")}>
      <div className="flex min-w-0 items-center">
        <Clock total={total} full={full} />
      </div>
      <div className="flex items-center gap-0.5">
        <IconButton label="Go to start" shortcut="Home" disabled={empty} onClick={() => engine()?.seek(0)}>
          <ChevronsLeft />
        </IconButton>
        <IconButton
          label="Previous frame"
          shortcut="←"
          disabled={empty}
          onClick={() => stepFrame(engine(), -1)}
        >
          <ChevronLeft />
        </IconButton>
        <IconButton
          label={playing ? "Pause" : "Play"}
          shortcut="Space"
          disabled={empty}
          className="mx-1 size-9 text-ink [&_svg]:size-5"
          onClick={() => engine()?.toggle()}
        >
          <PlayPauseIcon playing={playing} />
        </IconButton>
        <IconButton
          label="Next frame"
          shortcut="→"
          disabled={empty}
          onClick={() => stepFrame(engine(), 1)}
        >
          <ChevronRight />
        </IconButton>
        <IconButton
          label="Go to end"
          shortcut="End"
          disabled={empty}
          onClick={() => engine()?.seek(total)}
        >
          <ChevronsRight />
        </IconButton>
      </div>
      <div className="flex items-center justify-end gap-1">
        <Segmented
          label="Preview speed"
          size="sm"
          className="hidden @[760px]:inline-flex"
          value={rate}
          onChange={(v) => usePlayback.setState({ rate: v })}
          options={RATES.map((v) => ({ value: v, label: `${v}×` }))}
        />
        <Select
          label="Preview speed"
          className="w-19 shrink-0 @[760px]:hidden"
          value={String(rate)}
          onChange={(v) => usePlayback.setState({ rate: Number(v) })}
          options={RATES.map((v) => ({ value: String(v), label: `${v}×` }))}
        />
        <IconButton
          label={volume === 0 ? "Unmute preview" : "Mute preview"}
          onClick={() => usePlayback.setState({ volume: volume === 0 ? 1 : 0 })}
        >
          {volume === 0 ? <VolumeX /> : <Volume2 />}
        </IconButton>
        <Slider
          label="Preview volume"
          className="hidden w-18 @[620px]:flex"
          min={0}
          max={1}
          step={0.01}
          value={volume}
          onChange={(v) => usePlayback.setState({ volume: v })}
        />
        <IconButton
          label={full ? "Exit fullscreen" : "Fullscreen"}
          shortcut="F"
          onClick={() => void toggleFullscreen(shell.current)}
        >
          {full ? <Minimize2 /> : <Maximize />}
        </IconButton>
      </div>
      </div>
    </div>
  );
}

export { toggleFullscreen };

function EditorSeekBar({
  total,
  disabled,
  onSeek,
}: {
  total: number;
  disabled: boolean;
  onSeek: (t: number) => void;
}) {
  const time = usePlayback((s) => s.time);
  const bar = useRef<HTMLDivElement>(null);
  const seekAt = (e: PointerEvent<HTMLDivElement> | globalThis.PointerEvent) => {
    const r = bar.current!.getBoundingClientRect();
    onSeek(clamp((e.clientX - r.left) / r.width, 0, 1) * total);
  };
  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (disabled || e.button !== 0) return;
    e.stopPropagation();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    seekAt(e);
    const move = (ev: globalThis.PointerEvent) => seekAt(ev);
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  const pct = `${clamp(time / Math.max(total, 0.001), 0, 1) * 100}%`;
  return (
    <div
      ref={bar}
      role="slider"
      aria-label="Seek"
      aria-valuemin={0}
      aria-valuemax={total}
      aria-valuenow={time}
      data-preview-seek
      onPointerDown={onPointerDown}
      className={cn(
        "group/seek relative flex h-5 touch-none items-center",
        disabled ? "opacity-40" : "cursor-pointer",
      )}
    >
      <div className="relative h-1.5 w-full overflow-hidden rounded-full bg-white/25 transition-[height] group-hover/seek:h-2">
        <div className="accent-fill absolute inset-y-0 left-0 rounded-full" style={{ width: pct }} />
      </div>
      <div
        className="pointer-events-none absolute top-1/2 size-3.5 -translate-1/2 rounded-full bg-white shadow shadow-black/60 transition-transform group-hover/seek:scale-115"
        style={{ left: pct }}
      />
    </div>
  );
}

/**
 * Play and Pause stacked in one box, crossfading with a small turn and scale whenever playback
 * starts or stops (click, Space, K, or the end of the video). Reduced motion keeps only the fade.
 */
function PlayPauseIcon({ playing }: { playing: boolean }) {
  const icon =
    "col-start-1 row-start-1 transition-[opacity,scale,rotate] duration-200 ease-out motion-reduce:scale-100 motion-reduce:rotate-0 motion-reduce:duration-100";
  return (
    <span className="grid place-items-center">
      <Play
        fill="currentColor"
        className={cn(icon, "translate-x-px", playing ? "-rotate-90 scale-50 opacity-0" : "rotate-0 scale-100 opacity-100")}
      />
      <Pause
        fill="currentColor"
        className={cn(icon, playing ? "rotate-0 scale-100 opacity-100" : "rotate-90 scale-50 opacity-0")}
      />
    </span>
  );
}

export function stepFrame(engine: PreviewEngine | null, direction: 1 | -1, frames = 1) {
  if (!engine) return;
  engine.pause();
  const { doc } = useEditor.getState();
  const { time } = usePlayback.getState();
  const l = layout(doc);
  const item = l.items[activeIndex(l, time)];
  const fps = item ? item.clip.fps / item.clip.speed : 60;
  const step = 1 / Math.max(1, Math.min(fps, 240));
  engine.seek((Math.floor(time / step + 1e-4) + direction * frames + 0.5) * step);
}

function Clock({ total, full }: { total: number; full?: boolean }) {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const write = (t: number) => {
      if (ref.current) ref.current.textContent = timecode(t);
    };
    write(usePlayback.getState().time);
    return usePlayback.subscribe((s, before) => {
      if (s.time !== before.time) write(s.time);
    });
  }, []);
  return (
    <span className="num text-sm whitespace-nowrap">
      <span ref={ref} className={cn("text-base font-medium", full ? "text-white" : "text-ink")} />
      <span className={cn("hidden @[480px]:inline", full ? "text-white/60" : "text-faint")}>
        {" "}
        / {timecode(total)}
      </span>
    </span>
  );
}

function TextLayer({
  text,
  width,
  height,
  onGuides,
}: {
  text: TextOverlay;
  width: number;
  height: number;
  onGuides: (g: Guides | null) => void;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const selected = useEditor((s) => s.selection?.kind === "text" && s.selection.id === text.id);
  const select = useEditor((s) => s.select);
  const updateText = useEditor((s) => s.updateText);
  const [box, setBox] = useState({ x: 0, y: 0, w: 0, h: 0 });
  const dpr = window.devicePixelRatio || 1;

  useLayoutEffect(() => {
    if (!ref.current || width <= 0) return;
    const d = drawText(text, width * dpr, height * dpr, ref.current);
    setBox({ x: d.x, y: d.y, w: d.w, h: d.h });
  }, [text, width, height, dpr]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const apply = (t: number) => {
      const local = t - text.start;
      const on = local >= 0 && local < text.duration;
      el.style.visibility = on ? "visible" : "hidden";
      if (on) el.style.opacity = String(fadeLevel(local, text.duration, text.fade, text.fade));
    };
    apply(usePlayback.getState().time);
    return usePlayback.subscribe((s, before) => {
      if (s.time !== before.time) apply(s.time);
    });
  }, [text.start, text.duration, text.fade]);

  const onPointerDown = (e: PointerEvent<HTMLCanvasElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    select({ kind: "text", id: text.id });
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const from = { px: e.clientX, py: e.clientY, x: text.x, y: text.y };
    const move = (ev: globalThis.PointerEvent) => {
      const x = Math.min(1, Math.max(0, from.x + (ev.clientX - from.px) / width));
      const y = Math.min(1, Math.max(0, from.y + (ev.clientY - from.py) / height));
      // The text's box snaps by its centre or its sides to the frame's centre and edges.
      const s = snapBox(x, y, box.w, box.h, { width, height }, ev.altKey);
      onGuides(s.guides);
      updateText(text.id, { x: s.x, y: s.y }, `move-${text.id}`);
    };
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

  return (
    <canvas
      ref={ref}
      onPointerDown={onPointerDown}
      onClick={(e) => e.stopPropagation()}
      className={cn(
        "absolute z-10 cursor-move touch-none",
        selected && "outline-2 outline-offset-2 outline-accent-fg",
      )}
      style={{
        left: `${box.x * 100}%`,
        top: `${box.y * 100}%`,
        width: `${box.w * 100}%`,
        height: `${box.h * 100}%`,
      }}
    />
  );
}

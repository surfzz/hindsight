import {
  ArrowLeftToLine,
  Blend,
  ChevronsLeftRight,
  Copy,
  FileWarning,
  FolderOpen,
  MoveHorizontal,
  Gauge,
  Music,
  Plus,
  Scissors,
  Trash2,
  Type,
  Volume2,
  VolumeX,
} from "lucide-react";
import {
  memo,
  useEffect,
  useRef,
  type ButtonHTMLAttributes,
  type PointerEvent,
  type ReactNode,
  type Ref,
  type RefObject,
} from "react";
import { ContextMenu, Menu, type MenuEntry } from "@/components/ui/menu";
import { Tip } from "@/components/ui/tooltip";
import { media as mediaUrl } from "@/lib/api";
import { cn } from "@/lib/cn";
import { clamp, duration as formatDuration, timecode } from "@/lib/format";
import { clipGap, layout, type Placed } from "../model/layout";
import { useEditor, usePlayback } from "../model/store";
import { MIN_CLIP, TRANSITIONS, type ImageOverlay, type MusicClip, type TextOverlay } from "../model/types";
import type { PreviewEngine } from "../preview/engine";
import { revealSource } from "../panels/MediaPanel";
import { loadPicture } from "../preview/picture";
import { LANE } from "./constants";
import { Waveform } from "./Waveform";

export type Snap = (t: number) => number;
type Snapper = (ignore: string | Set<string>, beforeIndex?: number, reach?: number) => Snap;

export function track(
  e: PointerEvent<HTMLElement>,
  onMove: (dx: number, ev: globalThis.PointerEvent) => void,
  onEnd?: (moved: boolean) => void,
) {
  const el = e.currentTarget;
  el.setPointerCapture(e.pointerId);
  const x0 = e.clientX;
  let moved = false;
  const move = (ev: globalThis.PointerEvent) => {
    const dx = ev.clientX - x0;
    if (!moved && Math.abs(dx) < 4) return;
    moved = true;
    onMove(dx, ev);
  };
  const up = () => {
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
    el.removeEventListener("pointercancel", up);
    onEnd?.(moved);
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
}

/** The right-click menu of a timeline item. `extra` goes between the edit actions and Delete. */
function editMenu(select: () => void, extra: MenuEntry[] = []): MenuEntry[] {
  const s = useEditor.getState();
  return [
    {
      label: "Split at playhead",
      icon: <Scissors />,
      shortcut: "S",
      onSelect: () => {
        select();
        s.splitAt(usePlayback.getState().time);
      },
    },
    {
      label: "Duplicate",
      icon: <Copy />,
      shortcut: "Ctrl+D",
      onSelect: () => {
        select();
        s.duplicateSelection();
      },
    },
    ...(extra.length ? (["separator", ...extra] as MenuEntry[]) : []),
    "separator",
    {
      label: "Delete",
      icon: <Trash2 />,
      danger: true,
      shortcut: "Del",
      onSelect: () => {
        select();
        s.removeSelection();
      },
    },
  ];
}

function Edge({
  side,
  label,
  onPointerDown,
  visible,
}: {
  side: "left" | "right";
  label: string;
  onPointerDown: (e: PointerEvent<HTMLElement>) => void;
  visible: boolean;
}) {
  return (
    <div
      role="slider"
      aria-label={label}
      aria-valuenow={0}
      title={`${label}: drag to trim`}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        onPointerDown(e);
      }}
      className={cn(
        "absolute inset-y-0 z-10 flex w-3 cursor-ew-resize touch-none items-center justify-center gap-px accent-fill opacity-0 transition-opacity group-hover:opacity-100",
        side === "left" ? "left-0 rounded-l-[4px]" : "right-0 rounded-r-[4px]",
        visible && "opacity-100",
      )}
    >
      <span className="h-3.5 w-px rounded-full bg-accent-ink/85" />
      <span className="h-3.5 w-px rounded-full bg-accent-ink/85" />
    </div>
  );
}

export const ClipBlock = memo(function ClipBlock({
  item,
  zoom,
  selected,
  lifted,
  dragging,
  engineRef,
  snapper,
  onGrab,
  shift,
  settled,
  onHold,
}: {
  item: Placed;
  zoom: number;
  selected: boolean;
  /** Being dragged right now. */
  lifted: boolean;
  /** Any clip is being dragged. */
  dragging: boolean;
  engineRef: RefObject<PreviewEngine | null>;
  snapper: Snapper;
  onGrab: (e: PointerEvent<HTMLElement>, item: Placed) => void;
  shift: number;
  settled: boolean;
  onHold: (hold: { index: number; px: number } | null) => void;
}) {
  const { clip, start, duration, overlap } = item;
  const entry = useEditor((s) => s.media[clip.path]);
  const select = useEditor((s) => s.select);
  const update = useEditor((s) => s.updateClip);
  const token = entry?.state === "ready" ? entry.media.token : null;
  const width = Math.max(3, duration * zoom);
  const full = (clip.sourceDuration / clip.speed) * zoom;
  const frames = Math.round(clamp(clip.sourceDuration, 8, 60) / 4) * 4;
  const pick = () => select({ kind: "clip", id: clip.id });

  const trim = (side: "in" | "out") => (e: PointerEvent<HTMLElement>) => {
    pick();
    const engine = engineRef.current;
    engine?.pause();
    const from = { in: clip.in, out: clip.out, start, end: start + duration };
    const snap = snapper(clip.id, item.index);
    track(
      e,
      (dx) => {
        if (side === "in") {
          const edge = snap(from.start + dx / zoom);
          const next = clamp(
            from.in + (edge - from.start) * clip.speed,
            0,
            from.out - MIN_CLIP * clip.speed,
          );
          update(clip.id, { in: next }, `trim-in-${clip.id}`);
          onHold({ index: item.index, px: ((next - from.in) / clip.speed) * zoom });
          engine?.seek(from.start + overlap + 0.001);
        } else {
          const edge = snap(from.end + dx / zoom);
          const next = clamp(
            from.out + (edge - from.end) * clip.speed,
            from.in + MIN_CLIP * clip.speed,
            clip.sourceDuration,
          );
          update(clip.id, { out: next }, `trim-out-${clip.id}`);
          engine?.seek(from.start + (next - from.in) / clip.speed - 1 / clip.fps);
        }
      },
      () => onHold(null),
    );
  };

  const drag = (e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    onGrab(e, item);
  };

  const fadeIn = Math.min(clip.fadeIn, duration / 2) * zoom;
  const fadeOut = Math.min(clip.fadeOut, duration / 2) * zoom;
  const wave = 26;
  return (
    <>
      <ContextMenu
        items={editMenu(() => !selected && pick(), [
          {
            label: clip.muted ? "Unmute" : "Mute",
            icon: clip.muted ? <Volume2 /> : <VolumeX />,
            shortcut: "M",
            onSelect: () => update(clip.id, { muted: !clip.muted }),
          },
          { label: "Show source file", icon: <FolderOpen />, onSelect: () => void revealSource(clip.path) },
        ])}
      >
        <div
          data-block
          onPointerDown={drag}
          className={cn(
            "group absolute inset-y-0 touch-none overflow-hidden rounded-md border-2 bg-raised",
            selected ? "border-accent-fg" : "border-transparent hover:border-tint/40",
            lifted && "z-30 cursor-grabbing opacity-90",
            settled && !lifted && "transition-[left] duration-150 ease-out",
          )}
          style={{ left: start * zoom + shift, width }}
        >
          {token && (
            <div
              className="absolute inset-x-0 top-0 bg-repeat-x opacity-95"
              style={{
                bottom: wave,
                backgroundImage: `url("${mediaUrl.strip(token, frames)}")`,
                backgroundSize: `${full}px 100%`,
                backgroundPositionX: -(clip.in / clip.speed) * zoom,
              }}
            />
          )}
          <div
            data-l={clip.muted ? undefined : "wave"}
            className={cn("absolute inset-x-0 bottom-0 bg-[#17324f]", clip.muted && "bg-[#2a2d33]")}
            style={{ height: wave }}
          >
            {token && clip.audioTracks > 0 && !clip.muted && (
              <Waveform
                token={token}
                track={clip.audioTracks === 2 ? "both" : 0}
                from={clip.in}
                to={clip.out}
                width={width}
                height={wave}
                level={Math.min(1.4, clip.volume)}
                color="rgba(122, 190, 255, 0.9)"
              />
            )}
          </div>
          {entry?.state === "loading" && (
            <div className="absolute inset-0 animate-pulse bg-white/5" />
          )}
          {entry?.state === "error" && (
            <div className="absolute inset-0 grid place-items-center bg-rec-soft text-rec">
              <FileWarning className="size-5" />
            </div>
          )}
          {fadeIn > 2 && <Fade side="left" width={fadeIn} />}
          {fadeOut > 2 && <Fade side="right" width={fadeOut} />}
          <div className="pointer-events-none absolute inset-x-2.5 top-1 flex items-center gap-1 text-xs text-white">
            <span className="min-w-0 truncate rounded-sm bg-black/65 px-1.5 py-px font-medium">{clip.name}</span>
            {clip.speed !== 1 && (
              <span className="num flex shrink-0 items-center gap-0.5 rounded-sm bg-black/60 px-1 py-0.5">
                <Gauge className="size-3" />
                {clip.speed}×
              </span>
            )}
            {clip.muted && (
              <span className="shrink-0 rounded-sm bg-black/60 p-0.5">
                <VolumeX className="size-3" />
              </span>
            )}
          </div>
          {width > 90 && (
            <span className="num pointer-events-none absolute right-2 bottom-1 rounded-sm bg-black/55 px-1 text-2xs text-white/85">
              {timecode(duration)}
            </span>
          )}
          <Edge side="left" label="Trim start" visible={selected} onPointerDown={trim("in")} />
          <Edge side="right" label="Trim end" visible={selected} onPointerDown={trim("out")} />
        </div>
      </ContextMenu>
      {item.index > 0 && !dragging && clipGap(clip) === 0 && <Junction item={item} zoom={zoom} shift={shift} />}
    </>
  );
});

/**
 * Empty time before a clip. The lane stays plain; on hover a small button
 * closes the gap, which pulls this clip and the ones after it left.
 */
export function GapMark({ id, from, to, seconds }: { id: string; from: number; to: number; seconds: number }) {
  const close = useEditor((s) => s.closeGap);
  const width = to - from;
  if (width < 4) return null;
  return (
    <div className="group/gap absolute inset-y-0 flex items-center justify-center" style={{ left: from, width }}>
      {width > 26 && (
        <TipButton
          tip={`Close the ${formatDuration(seconds)} gap`}
          data-block
          aria-label="Close the gap"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => close(id)}
          className="grid size-6 place-items-center rounded-full bg-raised text-dim opacity-0 transition-opacity group-hover/gap:opacity-100 hover:text-ink focus-visible:opacity-100 [&_svg]:size-3.5"
        >
          <ArrowLeftToLine />
        </TipButton>
      )}
    </div>
  );
}

function Fade({ side, width }: { side: "left" | "right"; width: number }) {
  return (
    <div
      className="pointer-events-none absolute inset-y-0 bg-black/60"
      style={{
        [side]: 0,
        width,
        clipPath:
          side === "left" ? "polygon(0 0, 100% 0, 0 100%)" : "polygon(0 0, 100% 0, 100% 100%)",
      }}
    />
  );
}

function Junction({ item, zoom, shift }: { item: Placed; zoom: number; shift: number }) {
  const update = useEditor((s) => s.updateClip);
  const select = useEditor((s) => s.select);
  const { clip, start, overlap } = item;
  const type = clip.transition.type;
  const label = TRANSITIONS.find((t) => t.value === type)?.label ?? "Cut";
  return (
    <>
      {overlap > 0 && (
        <div
          className="pointer-events-none absolute inset-y-0 z-10 bg-accent-fg/35"
          style={{ left: start * zoom + shift, width: overlap * zoom }}
        />
      )}
      <Menu
        align="center"
        items={TRANSITIONS.map((t) => ({
          label: t.label,
          checked: t.value === type,
          onSelect: () => {
            update(clip.id, {
              transition: { type: t.value, duration: clip.transition.duration || 0.5 },
            });
            select({ kind: "clip", id: clip.id });
          },
        }))}
      >
        <TipButton
          tip={type === "none" ? "Add a transition" : `Transition: ${label}`}
          data-block
          aria-label={type === "none" ? "Add a transition" : `Transition: ${label}`}
          onPointerDown={(e) => e.stopPropagation()}
          className={cn(
            "absolute top-[68%] z-20 grid size-6 -translate-1/2 place-items-center rounded-full border shadow-md shadow-shade/40 transition-[opacity,scale,background-color] hover:scale-110 [&_svg]:size-3.5",
            type === "none"
              ? "border-line-strong bg-raised text-ink opacity-80 hover:opacity-100"
              : "accent-fill border-accent-edge",
          )}
          style={{ left: (start + overlap / 2) * zoom + shift }}
        >
          {type === "none" ? <Plus /> : <Blend />}
        </TipButton>
      </Menu>
    </>
  );
}

/** A plain button with a tooltip that passes its props on, so a menu can open from it. */
function TipButton({ tip, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { tip: string; ref?: Ref<HTMLButtonElement>; "data-block"?: boolean }) {
  return (
    <Tip label={tip}>
      <button type="button" {...props} />
    </Tip>
  );
}

function FreeBlock({
  id,
  kind,
  start,
  duration,
  row,
  height,
  zoom,
  selected,
  snapper,
  minDuration,
  maxDuration,
  onMove,
  onTrim,
  className,
  children,
  menu = [],
}: {
  id: string;
  kind: "text" | "music" | "image";
  start: number;
  duration: number;
  row: number;
  height: number;
  zoom: number;
  selected: boolean;
  snapper: Snapper;
  minDuration: number;
  maxDuration?: number;
  onMove: (start: number) => void;
  onTrim: (side: "start" | "end", start: number, duration: number) => void;
  className: string;
  children: ReactNode;
  /** More right-click actions for this kind of item. */
  menu?: MenuEntry[];
}) {
  const select = useEditor((s) => s.select);
  const pick = () => select({ kind, id });
  const drag = (e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    pick();
    const snap = snapper(id);
    track(e, (dx) => {
      const raw = Math.max(0, start + dx / zoom);
      const a = snap(raw);
      const b = snap(raw + duration) - duration;
      const startSnaps = a !== raw;
      const endSnaps = b !== raw;
      const useEnd = endSnaps && (!startSnaps || Math.abs(b - raw) < Math.abs(a - raw));
      onMove(Math.max(0, useEnd ? b : a));
    });
  };
  const trim = (side: "start" | "end") => (e: PointerEvent<HTMLElement>) => {
    pick();
    const snap = snapper(id);
    track(e, (dx) => {
      if (side === "start") {
        const edge = clamp(snap(start + dx / zoom), 0, start + duration - minDuration);
        onTrim("start", edge, start + duration - edge);
      } else {
        const edge = Math.max(start + minDuration, snap(start + duration + dx / zoom));
        onTrim("end", start, Math.min(edge - start, maxDuration ?? Infinity));
      }
    });
  };
  return (
    <ContextMenu
      items={editMenu(pick, [
        {
          label: "Move to playhead",
          icon: <MoveHorizontal />,
          onSelect: () => onMove(usePlayback.getState().time),
        },
        ...menu,
      ])}
    >
      <div
        data-block
        onPointerDown={drag}
        className={cn(
          "group absolute touch-none overflow-hidden rounded-md border-2",
          className,
          selected ? "border-accent-fg" : "border-transparent hover:border-white/35",
        )}
        style={{
          left: start * zoom,
          width: Math.max(6, duration * zoom),
          top: row * (height + 3),
          height,
        }}
      >
        {children}
        <Edge side="left" label="Start" visible={selected} onPointerDown={trim("start")} />
        <Edge side="right" label="End" visible={selected} onPointerDown={trim("end")} />
      </div>
    </ContextMenu>
  );
}

export const TextBlock = memo(function TextBlock({
  text,
  zoom,
  row,
  selected,
  snapper,
}: {
  text: TextOverlay;
  zoom: number;
  row: number;
  selected: boolean;
  snapper: Snapper;
}) {
  const update = useEditor((s) => s.updateText);
  return (
    <FreeBlock
      id={text.id}
      kind="text"
      start={text.start}
      duration={text.duration}
      row={row}
      height={LANE.text}
      zoom={zoom}
      selected={selected}
      snapper={snapper}
      minDuration={0.2}
      onMove={(start) => update(text.id, { start }, `move-${text.id}`)}
      onTrim={(_, start, duration) => update(text.id, { start, duration }, `trim-${text.id}`)}
      className="bg-[#4a3a12]"
    >
      <span className="pointer-events-none flex h-full items-center gap-1.5 truncate px-3 text-xs text-[#ffdf8f]">
        <Type className="size-3 shrink-0" />
        <span className="truncate">{text.text.replace(/\n/g, " ") || "Empty text"}</span>
      </span>
    </FreeBlock>
  );
});

export const MusicBlock = memo(function MusicBlock({
  music,
  zoom,
  row,
  selected,
  snapper,
}: {
  music: MusicClip;
  zoom: number;
  row: number;
  selected: boolean;
  snapper: Snapper;
}) {
  const update = useEditor((s) => s.updateMusic);
  const entry = useEditor((s) => s.media[music.path]);
  const token = entry?.state === "ready" ? entry.media.token : null;
  const loops = music.in + music.duration > music.sourceDuration + 0.05;
  return (
    <FreeBlock
      id={music.id}
      kind="music"
      start={music.start}
      duration={music.duration}
      row={row}
      height={LANE.music}
      zoom={zoom}
      selected={selected}
      snapper={snapper}
      minDuration={0.3}
      onMove={(start) => update(music.id, { start }, `move-${music.id}`)}
      onTrim={(side, start, duration) => {
        if (side === "end") update(music.id, { duration }, `trim-${music.id}`);
        else {
          const offset = music.in + (start - music.start);
          if (offset < 0) return;
          update(music.id, { start, duration, in: offset }, `trim-${music.id}`);
        }
      }}
      className="bg-[#123d2f]"
      menu={[{ label: "Show source file", icon: <FolderOpen />, onSelect: () => void revealSource(music.path) }]}
    >
      <div className="pointer-events-none absolute inset-x-0 bottom-0">
        {token && (
          <Waveform
            token={token}
            from={music.in}
            to={music.in + music.duration}
            width={Math.max(6, music.duration * zoom)}
            height={LANE.music - 4}
            level={Math.min(1.2, music.volume)}
            color="rgba(98, 220, 165, 0.75)"
            loop={loops ? music.sourceDuration : undefined}
          />
        )}
      </div>
      <span className="pointer-events-none relative flex items-center gap-1.5 truncate px-3 pt-1 text-2xs text-[#c5f7e0]">
        <Music className="size-3 shrink-0" />
        <span className="truncate">{music.name}</span>
        {loops && <span className="opacity-70">loops</span>}
        <span className="num opacity-60">{formatDuration(music.duration)}</span>
      </span>
    </FreeBlock>
  );
});

/** The first frame of a picture, small, for its timeline block. */
function PictureThumb({ path, height }: { path: string; height: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let live = true;
    loadPicture(path).then(
      (p) => {
        const c = ref.current;
        const g = c?.getContext("2d");
        if (!live || !c || !g) return;
        const dpr = window.devicePixelRatio || 1;
        c.height = Math.round(height * dpr);
        c.width = Math.max(1, Math.round((c.height * p.width) / Math.max(1, p.height)));
        c.style.width = `${c.width / dpr}px`;
        g.drawImage(p.frames[0].image, 0, 0, c.width, c.height);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [path, height]);
  return <canvas ref={ref} className="shrink-0 rounded-[3px]" style={{ height, maxWidth: height * 2 }} />;
}

export const ImageBlock = memo(function ImageBlock({
  image,
  zoom,
  row,
  selected,
  snapper,
}: {
  image: ImageOverlay;
  zoom: number;
  row: number;
  selected: boolean;
  snapper: Snapper;
}) {
  const update = useEditor((s) => s.updateImage);
  const loops = image.animated && image.loop > 0 && image.in + image.duration > image.loop + 0.05;
  return (
    <FreeBlock
      id={image.id}
      kind="image"
      start={image.start}
      duration={image.duration}
      row={row}
      height={LANE.image}
      zoom={zoom}
      selected={selected}
      snapper={snapper}
      minDuration={0.2}
      onMove={(start) => update(image.id, { start }, `move-${image.id}`)}
      onTrim={(side, start, duration) => {
        if (side === "end") update(image.id, { duration }, `trim-${image.id}`);
        else {
          // Trimming the front moves where the animation starts, wrapping round its loop.
          const raw = image.in + (start - image.start);
          const offset = image.loop > 0 ? ((raw % image.loop) + image.loop) % image.loop : 0;
          update(image.id, { start, duration, in: offset }, `trim-${image.id}`);
        }
      }}
      className="bg-[#2c2550]"
      menu={[
        {
          label: "Show for the whole video",
          icon: <ChevronsLeftRight />,
          onSelect: () => {
            const total = layout(useEditor.getState().doc).videoEnd;
            if (total > 0) update(image.id, { start: 0, duration: total });
          },
        },
        { label: "Show source file", icon: <FolderOpen />, onSelect: () => void revealSource(image.path) },
      ]}
    >
      <span className="pointer-events-none flex h-full items-center gap-1.5 truncate pr-3 pl-1 text-2xs text-[#d9d2ff]">
        <PictureThumb path={image.path} height={LANE.image - 10} />
        <span className="truncate">{image.name}</span>
        {image.animated && <span className="opacity-70">{loops ? "GIF · loops" : "GIF"}</span>}
        <span className="num opacity-60">{formatDuration(image.duration)}</span>
      </span>
    </FreeBlock>
  );
});

import { Check, Clapperboard, Ellipsis, FileWarning, FolderOpen, Gamepad2, Star, Trash2 } from "lucide-react";
import { memo, useEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { attempt } from "@/app/store";
import { ContextMenu, Menu } from "@/components/ui/menu";
import { Skeleton } from "@/components/ui/misc";
import { Tip } from "@/components/ui/tooltip";
import { api, media } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bytes, clamp, duration, fullDate, relativeDate, resolutionLabel } from "@/lib/format";
import type { Clip } from "@/lib/types";
import { clipMenu, deleteClips, editClips, effectiveDuration, setFavorite, trashLabel } from "./actions";
import { useDragOut } from "./dragOut";

/**
 * The clip's picture. Resting the pointer on it plays a muted preview; moving
 * the pointer across it scrubs through the clip, left edge to right edge.
 */
export function Thumb({ clip, className, preview = true }: { clip: Clip; className?: string; preview?: boolean }) {
  const [hover, setHover] = useState(false);
  const [broken, setBroken] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [scrub, setScrub] = useState<number | null>(null);
  const timer = useRef<number>(undefined);
  const video = useRef<HTMLVideoElement>(null);
  const wanted = useRef<number | null>(null);
  const entered = useRef({ x: 0, at: 0 });
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const start = (clip.trimInMs ?? 0) / 1000;
  const length = effectiveDuration(clip);
  // Seeks one at a time: the newest wanted time waits until the last seek lands.
  const seek = () => {
    const v = video.current;
    const t = wanted.current;
    if (!v || t === null || v.seeking || v.readyState < 1) return;
    wanted.current = null;
    v.currentTime = t;
  };
  const canPreview = preview && !clip.missing;
  return (
    <div
      className={cn(
        "relative aspect-video overflow-hidden",
        loaded || broken || clip.missing ? "checker" : "skeleton",
        className,
      )}
      onPointerEnter={(e) => {
        entered.current = { x: e.clientX, at: performance.now() };
        if (!canPreview) return;
        timer.current = window.setTimeout(() => setHover(true), 180);
      }}
      onPointerMove={(e) => {
        if (!canPreview || e.pointerType === "touch" || length <= 0) return;
        const r = e.currentTarget.getBoundingClientRect();
        const share = clamp((e.clientX - r.left) / Math.max(1, r.width), 0, 1);
        // Resting on the card plays the preview. Scrubbing starts once the pointer
        // moves sideways on purpose, not while it just passes over on the way elsewhere.
        const { x, at } = entered.current;
        if (scrub === null && (Math.abs(e.clientX - x) < 10 || performance.now() - at < 120)) return;
        window.clearTimeout(timer.current);
        setHover(true);
        setScrub(share);
        video.current?.pause();
        wanted.current = start + share * Math.max(0, length - 0.05);
        seek();
      }}
      onPointerLeave={() => {
        window.clearTimeout(timer.current);
        setHover(false);
        setScrub(null);
        wanted.current = null;
      }}
    >
      {clip.missing || broken ? (
        <div className="grid size-full place-items-center text-faint">
          <FileWarning className="size-6" />
        </div>
      ) : (
        <img
          src={`${media.thumb(clip.token)}?v=${clip.size}`}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          onLoad={() => setLoaded(true)}
          onError={() => setBroken(true)}
          className={cn(
            "size-full object-contain transition-opacity duration-200",
            loaded ? "opacity-100" : "opacity-0",
          )}
        />
      )}
      {hover && (
        <video
          ref={video}
          src={`${media.play(clip.token)}#t=${start}`}
          muted
          autoPlay={scrub === null}
          loop
          playsInline
          preload="auto"
          disablePictureInPicture
          onLoadedMetadata={seek}
          onSeeked={seek}
          className="absolute inset-0 size-full animate-fade object-contain"
        />
      )}
      {scrub !== null && (
        <span className="pointer-events-none absolute inset-x-0 bottom-0 h-0.75 bg-black/40">
          <span className="block h-full bg-white" style={{ width: `${scrub * 100}%` }} />
        </span>
      )}
    </div>
  );
}

/** When Hindsight started: clips saved since then, in the last few hours, get a "New" badge. */
const OPENED = Date.now();
const FRESH_MS = 3 * 3_600_000;

export function isNew(clip: Clip) {
  return (
    (clip.kind === "clip" || clip.kind === "recording") &&
    clip.createdAt >= OPENED &&
    Date.now() - clip.createdAt < FRESH_MS
  );
}

/** One round button of the toolbar that appears over a thumbnail on hover. */
function ThumbAction({
  label,
  onClick,
  danger,
  children,
}: {
  label: string;
  onClick?: () => void;
  danger?: boolean;
  children: ReactNode;
}) {
  return (
    <Tip label={label} side="bottom">
      <button
        type="button"
        aria-label={label}
        tabIndex={-1}
        onClick={(e) => {
          e.stopPropagation();
          onClick?.();
        }}
        className={cn(
          "grid size-7 place-items-center rounded-md bg-black/65 text-white backdrop-blur-sm transition-colors [&_svg]:size-3.75",
          danger ? "hover:bg-rec" : "hover:bg-black/85",
        )}
      >
        {children}
      </button>
    </Tip>
  );
}

export const ClipCard = memo(function ClipCard({
  clip,
  selected,
  selecting,
  onOpen,
  onToggle,
}: {
  clip: Clip;
  selected?: boolean;
  selecting?: boolean;
  onOpen: (clip: Clip) => void;
  onToggle?: (clip: Clip, e: MouseEvent) => void;
}) {
  const menu = clipMenu(clip, () => onOpen(clip));
  const drag = useDragOut(() => [clip]);
  const phase = drag.phase;
  return (
    <ContextMenu items={menu}>
      <article
        {...drag.handlers}
        data-drag={phase}
        data-clip={clip.id}
        className={cn(
          "glass group relative cursor-pointer overflow-hidden rounded-xl border bg-card p-1.5 transition-[border-color,background-color,transform,translate,scale,opacity,box-shadow] duration-150",
          selected
            ? "border-accent-fg bg-accent-soft shadow-[0_0_0_1px_var(--accent-fg)]"
            : "border-line hover:-translate-y-0.5 hover:border-line-strong hover:bg-raised hover:shadow-[0_16px_32px_-18px_rgb(0_0_0/0.65)]",
          phase === "pressed" && "scale-[0.985]",
          phase === "dragging" &&
            "scale-[0.96] border-accent-fg opacity-45 shadow-[0_0_0_2px_var(--accent-fg)] duration-200",
          phase === "cancelled" && "duration-300 ease-[cubic-bezier(0.34,1.56,0.64,1)]",
          phase === "dropped" && "border-accent-fg shadow-[0_0_0_2px_var(--accent-fg)] duration-300",
        )}
        onClick={(e) => {
          if (drag.wasDragged()) return;
          if (selecting && onToggle) onToggle(clip, e);
          else if (e.ctrlKey && onToggle) onToggle(clip, e);
          else onOpen(clip);
        }}
      >
        {/* Keyboard way in: Enter or Space clicks this button, the click reaches the card's handler above.
            It lets the mouse through (pointer-events-none), so hover previews and drag keep working. */}
        <button
          type="button"
          aria-label={`Open ${clip.name}`}
          data-open
          className="pointer-events-none absolute inset-0 z-10 rounded-xl focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-fg"
        />
        <div data-l="thumb" className="relative overflow-hidden rounded-lg">
          <Thumb clip={clip} />
          <span data-l="dur" className="num pointer-events-none absolute right-2 bottom-2 rounded-md bg-black/75 px-1.5 py-0.5 text-xs text-white">
            {duration(effectiveDuration(clip))}
          </span>
        </div>
        {phase === "dropped" && (
          <span className="pointer-events-none absolute inset-x-1.5 top-1.5 grid aspect-video place-items-center rounded-lg bg-black/35 animate-fade">
            <span className="accent-fill grid size-11 place-items-center rounded-full shadow-lg animate-pop">
              <Check className="size-5.5" strokeWidth={3} />
            </span>
          </span>
        )}
        {!selecting && (
          <div data-l="actions" className="absolute top-3 right-3 flex translate-y-[-2px] items-center gap-1 opacity-0 transition-[opacity,translate] duration-150 group-focus-within:translate-y-0 group-focus-within:opacity-100 group-hover:translate-y-0 group-hover:opacity-100 has-[[data-state=open]]:translate-y-0 has-[[data-state=open]]:opacity-100">
            <ThumbAction
              label={clip.favorite ? "Remove from favorites" : "Add to favorites"}
              onClick={() => void setFavorite([clip], !clip.favorite)}
            >
              <Star className={cn(clip.favorite && "fill-warn-dot text-warn-dot")} />
            </ThumbAction>
            {!clip.missing && (
              <>
                <ThumbAction label="Edit" onClick={() => void editClips([clip])}>
                  <Clapperboard />
                </ThumbAction>
                <ThumbAction
                  label="Show in folder"
                  onClick={() => void attempt("Could not open the folder", () => api.revealClip(clip.id))}
                >
                  <FolderOpen />
                </ThumbAction>
              </>
            )}
            <ThumbAction label={trashLabel(clip)} danger onClick={() => void deleteClips([clip])}>
              <Trash2 />
            </ThumbAction>
            <Menu items={menu}>
              <button
                type="button"
                aria-label={`More actions for ${clip.name}`}
                onClick={(e) => e.stopPropagation()}
                className="grid size-7 place-items-center rounded-md bg-black/65 text-white backdrop-blur-sm transition-colors hover:bg-black/85 data-[state=open]:bg-black/85"
              >
                <Ellipsis className="size-4" />
              </button>
            </Menu>
          </div>
        )}
        {clip.favorite && (
          <Star
            className={cn(
              "pointer-events-none absolute top-3.5 size-4 fill-warn-dot text-warn-dot drop-shadow",
              selecting ? "right-3.5" : "left-3.5 group-hover:opacity-0",
            )}
          />
        )}
        {onToggle && (
          <button
            type="button"
            aria-label={selected ? `Deselect ${clip.name}` : `Select ${clip.name}`}
            aria-pressed={selected}
            onClick={(e) => {
              e.stopPropagation();
              onToggle(clip, e);
            }}
            className={cn(
              "absolute top-3 left-3 grid size-5.5 place-items-center rounded-md border transition-opacity",
              selected
                ? "accent-fill border-accent-fg"
                : "border-white/40 bg-black/55 text-transparent hover:border-white",
              selected || selecting ? "opacity-100" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100",
            )}
          >
            <Check className="size-3.5" strokeWidth={3} />
          </button>
        )}
        <div className="px-1.5 pt-2 pb-0.5">
          <p className="flex min-w-0 items-center gap-1.5 text-sm font-semibold">
            <span className="truncate" title={clip.name}>
              {clip.name}
            </span>
            {isNew(clip) && (
              <span className="shrink-0 rounded-sm bg-accent-soft px-1.5 text-2xs leading-4 font-medium text-ink">
                New
              </span>
            )}
          </p>
          <p className="mt-1 flex min-w-0 items-center gap-1.5 text-xs text-dim">
            {/* The game gets a tag; without one, the kind is plain text in the line, not another chip. */}
            {clip.game ? (
              <span
                data-l="game"
                className="inline-flex h-4 min-w-0 items-center gap-1 rounded-sm bg-tint/7 px-1.5"
                title={clip.game}
              >
                <Gamepad2 className="size-3 shrink-0" />
                <span className="truncate">{clip.game}</span>
              </span>
            ) : (
              <span className="shrink-0">{kindLabel(clip)} ·</span>
            )}
            <span className="shrink-0" title={fullDate(clip.createdAt)}>
              {relativeDate(clip.createdAt)}
            </span>
          </p>
          <p className="num mt-1 truncate text-xs text-faint">
            {clip.missing
              ? "File missing"
              : [resolutionLabel(clip.width, clip.height), `${Math.round(clip.fps)} fps`, bytes(clip.size)]
                  .filter((x) => x && x !== "0 fps")
                  .join(" · ")}
          </p>
        </div>
      </article>
    </ContextMenu>
  );
});

/** Stands in for a clip card while the clips load: same size, so nothing moves when they arrive. */
export function ClipCardSkeleton() {
  return (
    <div aria-hidden="true" className="overflow-hidden rounded-xl border border-line bg-card p-1.5">
      <Skeleton className="aspect-video rounded-lg" />
      <div className="flex h-[67px] flex-col justify-center gap-2.5 px-1.5">
        <Skeleton className="h-3 w-3/5" />
        <Skeleton className="h-2.5 w-2/5" />
        <Skeleton className="h-2.5 w-1/2" />
      </div>
    </div>
  );
}

export function kindLabel(clip: Clip) {
  return { clip: "Clip", recording: "Recording", import: "Imported", export: "Exported video" }[clip.kind];
}

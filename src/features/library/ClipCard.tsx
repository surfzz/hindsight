import { Check, Ellipsis, FileWarning, Star, Trash2 } from "lucide-react";
import { memo, useEffect, useRef, useState, type MouseEvent } from "react";
import { ContextMenu, Menu } from "@/components/ui/menu";
import { api, media } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bytes, duration, fullDate, relativeDate, resolutionLabel } from "@/lib/format";
import type { Clip } from "@/lib/types";
import { clipMenu, deleteClips, effectiveDuration, trashLabel } from "./actions";

export function Thumb({ clip, className, preview = true }: { clip: Clip; className?: string; preview?: boolean }) {
  const [hover, setHover] = useState(false);
  const [broken, setBroken] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const timer = useRef<number>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const start = (clip.trimInMs ?? 0) / 1000;
  return (
    <div
      className={cn("relative aspect-video overflow-hidden checker", className)}
      onPointerEnter={() => {
        if (!preview || clip.missing) return;
        timer.current = window.setTimeout(() => setHover(true), 280);
      }}
      onPointerLeave={() => {
        window.clearTimeout(timer.current);
        setHover(false);
      }}
    >
      {clip.missing || broken ? (
        <div className="grid size-full place-items-center text-faint">
          <FileWarning className="size-6" />
        </div>
      ) : (
        <img
          src={media.thumb(clip.token)}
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
          src={`${media.play(clip.token)}#t=${start}`}
          muted
          autoPlay
          loop
          playsInline
          disablePictureInPicture
          className="absolute inset-0 size-full animate-fade object-contain"
        />
      )}
    </div>
  );
}

export function useDragOut(ids: () => number[]) {
  const start = useRef<{ x: number; y: number } | null>(null);
  const dragged = useRef(0);
  return {
    onPointerDown: (e: React.PointerEvent) => {
      start.current = e.button === 0 ? { x: e.clientX, y: e.clientY } : null;
    },
    onPointerMove: (e: React.PointerEvent) => {
      const s = start.current;
      if (!s || (e.buttons & 1) === 0) {
        start.current = null;
        return;
      }
      if (Math.hypot(e.clientX - s.x, e.clientY - s.y) < 8) return;
      start.current = null;
      dragged.current = Date.now();
      void api.dragClips(ids()).catch(() => {});
    },
    onPointerUp: () => {
      start.current = null;
    },
    onDragStart: (e: React.DragEvent) => e.preventDefault(),
    wasDragged: () => Date.now() - dragged.current < 800,
  };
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
  const drag = useDragOut(() => [clip.id]);
  return (
    <ContextMenu items={menu}>
      <article
        onPointerDown={drag.onPointerDown}
        onPointerMove={drag.onPointerMove}
        onPointerUp={drag.onPointerUp}
        onDragStart={drag.onDragStart}
        className={cn(
          "group relative overflow-hidden rounded-lg border bg-card transition-[border-color,background-color,transform] duration-150",
          selected
            ? "border-accent-fg bg-accent-soft"
            : "border-line hover:border-line-strong hover:bg-raised",
        )}
        onClick={(e) => {
          if (drag.wasDragged()) return;
          if (selecting && onToggle) onToggle(clip, e);
          else if (e.ctrlKey && onToggle) onToggle(clip, e);
          else onOpen(clip);
        }}
      >
        <Thumb clip={clip} />
        <span className="num pointer-events-none absolute top-0 right-0 m-2 rounded-sm bg-black/75 px-1.5 py-0.5 text-xs text-white">
          {duration(effectiveDuration(clip))}
        </span>
        {clip.favorite && (
          <Star className="pointer-events-none absolute top-2.5 left-2.5 size-4 fill-warn text-warn drop-shadow group-hover:opacity-0" />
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
              "absolute top-2 left-2 grid size-5.5 place-items-center rounded-md border transition-opacity",
              selected
                ? "accent-fill border-accent-fg"
                : "border-white/40 bg-black/55 text-transparent hover:border-white",
              selected || selecting ? "opacity-100" : "opacity-0 group-hover:opacity-100",
            )}
          >
            <Check className="size-3.5" strokeWidth={3} />
          </button>
        )}
        <div className="flex items-start gap-1 py-2 pr-1.5 pl-3">
          <div className="min-w-0 flex-1">
            <p className="truncate text-sm font-medium" title={clip.name}>
              {clip.name}
            </p>
            <p className="mt-0.5 flex min-w-0 items-center gap-1.5 text-xs text-dim">
              <span className="truncate">{clip.game ?? kindLabel(clip)}</span>
              <span className="text-faint">·</span>
              <span className="shrink-0" title={fullDate(clip.createdAt)}>
                {relativeDate(clip.createdAt)}
              </span>
            </p>
            <p className="num mt-0.5 truncate text-xs text-faint">
              {clip.missing
                ? "File missing"
                : [resolutionLabel(clip.width, clip.height), `${Math.round(clip.fps)} fps`, bytes(clip.size)]
                    .filter((x) => x && x !== "0 fps")
                    .join(" · ")}
            </p>
          </div>
          <div className="flex shrink-0 flex-col items-center gap-0.5">
            <Menu items={menu}>
              <button
                type="button"
                aria-label={`Actions for ${clip.name}`}
                onClick={(e) => e.stopPropagation()}
                className="grid size-6 place-items-center rounded-md text-faint opacity-0 transition-opacity group-hover:opacity-100 hover:bg-hover hover:text-ink focus-visible:opacity-100 data-[state=open]:opacity-100"
              >
                <Ellipsis className="size-4" />
              </button>
            </Menu>
            <button
              type="button"
              aria-label={`${trashLabel(clip)}: ${clip.name}`}
              title={trashLabel(clip)}
              onClick={(e) => {
                e.stopPropagation();
                void deleteClips([clip]);
              }}
              className="grid size-6 place-items-center rounded-md text-faint transition-colors hover:bg-rec-soft hover:text-rec"
            >
              <Trash2 className="size-3.75" />
            </button>
          </div>
        </div>
      </article>
    </ContextMenu>
  );
});

export function kindLabel(clip: Clip) {
  return { clip: "Clip", recording: "Recording", import: "Imported", export: "Exported video" }[clip.kind];
}

import {
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  Clapperboard,
  FolderOpen,
  Maximize,
  Minimize2,
  Pause,
  Play,
  RotateCcw,
  ScanText,
  ZoomIn,
  Scissors,
  SkipBack,
  SkipForward,
  Star,
  Trash2,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { confirm, Dialog } from "@/components/ui/dialog";
import { Segmented, Slider, Switch } from "@/components/ui/form";
import { Badge, Spinner } from "@/components/ui/misc";
import { useEditor } from "@/features/editor/model/store";
import { api, media, on } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bytes, clamp, duration, fpsLabel, fullDate, plural, resolutionLabel, timecode } from "@/lib/format";
import { useFullscreen } from "@/lib/fullscreen";
import { isTyping, useLatest, useSize } from "@/lib/hooks";
import type { Clip } from "@/lib/types";
import { changeGame, deleteClips, editClips, renameClip, setFavorite, trashLabel } from "./actions";
import { kindLabel } from "./ClipCard";
import { useExtraTrack } from "./extraTrack";
import { Position, useFollow, usePosition } from "./position";
import { AreaOutline, AreaPicker, readArea, TextCard, type Area, type Reading } from "./ReadText";
import { useZoom } from "./zoom";

const STRIP = 24;

export function ClipViewer() {
  const viewer = useApp((s) => s.viewer);
  const close = useApp((s) => s.closeViewer);
  const openViewer = useApp((s) => s.openViewer);
  const id = viewer?.id ?? 0;
  const { data: clip } = useQuery({
    queryKey: ["clips", "one", id],
    queryFn: () => api.clip(id),
    enabled: id > 0,
  });
  const list = viewer?.list ?? [];
  const index = list.indexOf(id);
  const step = (d: number) => {
    const next = list[index + d];
    if (next !== undefined) openViewer(next, list);
  };

  useEffect(() => {
    if (clip === null) close();
  }, [clip, close]);

  return (
    <Dialog
      open={viewer !== null}
      onOpenChange={(open) => !open && close()}
      title={clip?.name ?? "Clip"}
      bare
      className="h-[calc(100vh-48px)] max-h-none w-[calc(100vw-48px)] flex-row"
    >
      {clip && (
        <Player
          key={`${clip.id}-${clip.token}`}
          clip={clip}
          onClose={close}
          onPrevious={index > 0 ? () => step(-1) : undefined}
          onNext={index < list.length - 1 ? () => step(1) : undefined}
        />
      )}
    </Dialog>
  );
}

function Player({
  clip,
  onClose,
  onPrevious,
  onNext,
}: {
  clip: Clip;
  onClose: () => void;
  onPrevious?: () => void;
  onNext?: () => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const [playing, setPlaying] = useState(false);
  const [position] = useState(() => new Position((clip.trimInMs ?? 0) / 1000));
  const pending = useRef<number | null>(null);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [rate, setRate] = useState(1);
  const [prepError, setPrepError] = useState<string | null>(null);
  const [src, setSrc] = useState<string | null>(null);
  const [proxy, setProxy] = useState<number | null>(null);
  const full = clip.durationMs / 1000;
  const [range, setRange] = useState<[number, number]>([
    (clip.trimInMs ?? 0) / 1000,
    (clip.trimOutMs ?? clip.durationMs) / 1000,
  ]);
  const [lossless, setLossless] = useState(false);
  const [saving, setSaving] = useState<number | null>(null);
  const [replacing, setReplacing] = useState<number | null>(null);
  const busy = saving !== null || replacing !== null;
  const owned = clip.kind !== "import";
  const [reading, setReading] = useState<Reading | null>(null);
  const frame = 1 / (clip.fps || 60);
  const trimmed = range[0] > 0.02 || range[1] < full - 0.02;
  const dirty =
    Math.abs(range[0] * 1000 - (clip.trimInMs ?? 0)) > 1 ||
    Math.abs(range[1] * 1000 - (clip.trimOutMs ?? clip.durationMs)) > 1;

  useEffect(() => {
    let alive = true;
    const stop = on("proxy-progress", ([token, percent]) => {
      if (token === clip.token) setProxy(percent);
    });
    api
      .prepareMedia(clip.path)
      .then((m) => {
        if (!alive) return;
        setProxy(null);
        setSrc(media.play(m.token));
      })
      .catch((e) => alive && setPrepError(String(e)));
    return () => {
      alive = false;
      stop();
    };
  }, [clip.path, clip.token]);

  const seek = useCallback(
    (t: number) => {
      const v = video.current;
      const next = clamp(t, 0, full);
      position.set(next);
      if (!v) return;
      if (v.seeking) pending.current = next;
      else v.currentTime = next;
    },
    [full, position],
  );

  const toggle = useCallback(() => {
    const v = video.current;
    if (!v) return;
    if (v.paused) {
      if (v.currentTime >= range[1] - 0.05 || v.currentTime < range[0] - 0.05) v.currentTime = range[0];
      void v.play();
    } else v.pause();
  }, [range]);

  const bounds = useLatest(range);
  const stopAtEnd = useCallback(
    (v: HTMLVideoElement) => {
      if (v.currentTime < bounds.current[1] - 0.01) return;
      v.pause();
      v.currentTime = bounds.current[1];
      position.set(bounds.current[1]);
    },
    [bounds, position],
  );
  useFollow(video, playing, position, stopAtEnd);
  useExtraTrack(video, clip.audioTracks === 2 ? media.audio(clip.token, 1) : null, src);

  useEffect(() => {
    const v = video.current;
    if (!v) return;
    v.volume = volume;
    v.muted = muted;
    v.playbackRate = rate;
  }, [volume, muted, rate, src]);

  const startReading = useCallback(() => {
    video.current?.pause();
    setReading({ phase: "select" });
  }, []);
  const pick = (area: Area) => {
    const at = pending.current ?? video.current?.currentTime ?? position.value;
    setReading({ phase: "busy", area });
    void readArea(clip.id, at, area).then((r) =>
      setReading((now) => (now?.phase === "busy" && now.area === area ? r : now)),
    );
  };

  const zoom = useZoom(stage, video);
  const fs = useFullscreen(stage, playing);
  const keys = useLatest({ toggle, seek, range, onPrevious, onNext, startReading, zoom, fs });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (isTyping(e)) return;
      const k = keys.current;
      const t = pending.current ?? video.current?.currentTime ?? position.value;
      const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
      const act: Record<string, () => void> = {
        " ": k.toggle,
        k: k.toggle,
        ",": () => k.seek(t - frame),
        ".": () => k.seek(t + frame),
        ArrowLeft: () => k.seek(t - (e.shiftKey ? 5 : 1)),
        ArrowRight: () => k.seek(t + (e.shiftKey ? 5 : 1)),
        i: () => setRange(([, b]) => [Math.min(t, b - 0.1), b]),
        o: () => setRange(([a]) => [a, Math.max(t, a + 0.1)]),
        f: () => void k.fs.toggle(),
        t: () => k.startReading(),
        "0": () => k.zoom.reset(),
        "=": () => k.zoom.zoomCenter(1.25),
        "+": () => k.zoom.zoomCenter(1.25),
        "-": () => k.zoom.zoomCenter(0.8),
        PageUp: () => k.onPrevious?.(),
        PageDown: () => k.onNext?.(),
      };
      const fn = act[key];
      if (fn && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        fn();
        if (k.fs.full && [" ", "k", ",", ".", "ArrowLeft", "ArrowRight"].includes(key)) {
          k.fs.showControls();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [frame, keys, position]);

  const applyTrim = () =>
    attempt("Could not save the trim", () =>
      trimmed
        ? api.setTrim(clip.id, Math.round(range[0] * 1000), Math.round(range[1] * 1000))
        : api.setTrim(clip.id, null, null),
    );

  const saveCopy = async () => {
    setSaving(0);
    const stop = on("trim-progress", setSaving);
    const made = await attempt("Could not save the trimmed clip", () =>
      api.trimClip(clip.id, Math.round(range[0] * 1000), Math.round(range[1] * 1000), lossless),
    );
    stop();
    setSaving(null);
    if (made) {
      useApp.getState().toast({
        level: "success",
        title: "Saved as a new clip",
        detail: made.name,
        action: { label: "Open it", run: () => useApp.getState().openViewer(made.id) },
      });
    }
  };

  const replaceOriginal = async () => {
    const [from, to] = [Math.round(range[0] * 1000), Math.round(range[1] * 1000)];
    const { toast } = useApp.getState();
    const plan = await attempt("Could not replace the original", () => api.replacePlan(clip.id, from, to));
    if (!plan) return;
    if (plan.blocked) {
      toast({ level: "error", title: "The original can't be replaced", detail: plan.blocked });
      return;
    }
    const ok = await confirm({
      title: "Replace the original clip?",
      danger: true,
      confirm: "Replace original",
      body: (
        <div className="grid gap-2">
          <p>
            Only {timecode(range[0])} to {timecode(range[1])} is kept ({timecode(range[1] - range[0])}
            {lossless ? ", the start moves back to the nearest keyframe" : ""}). The whole original goes to the
            Recycle Bin, so you can still get it back from there.
          </p>
          <p>The name, favorite, collections and game stay as they are.</p>
          {plan.projects.length > 0 && (
            <p>
              {plan.projects.length === 1 ? "The editor project" : `${plural(plan.projects.length, "editor project")}`}{" "}
              {plan.projects.map((n) => `“${n}”`).join(", ")} {plan.projects.length === 1 ? "uses" : "use"} this clip
              and will be moved to match, so nothing in {plan.projects.length === 1 ? "it" : "them"} shifts.
            </p>
          )}
        </div>
      ),
    });
    if (!ok) return;
    await useEditor
      .getState()
      .flush()
      .catch(() => undefined);
    const before = src;
    video.current?.pause();
    setSrc(null);
    setReplacing(0);
    const stop = on("trim-progress", setReplacing);
    const done = await attempt("Could not replace the original", () => api.replaceClip(clip.id, from, to, lossless));
    stop();
    setReplacing(null);
    if (!done) {
      setSrc(before);
      return;
    }
    const editor = useEditor.getState();
    if (editor.media[clip.path]) {
      const known = { ...editor.media };
      delete known[clip.path];
      useEditor.setState({ media: known });
    }
    if (editor.project && done.projects.includes(editor.project.id)) {
      await attempt("Could not reload the editor project", () => editor.openProject(editor.project!.id));
    }
    toast(
      done.keptOriginal
        ? {
            level: "info",
            title: "Original replaced",
            detail: `The old file could not go to the Recycle Bin, so it was kept as ${done.keptOriginal}`,
          }
        : {
            level: "success",
            title: "Original replaced",
            detail:
              done.projects.length > 0
                ? `The old file is in the Recycle Bin. ${plural(done.projects.length, "editor project")} moved to match.`
                : "The old file is in the Recycle Bin.",
          },
    );
  };

  return (
    <>
      <div className="flex min-w-0 flex-1 flex-col bg-black">
        <div
          ref={stage}
          className="group relative min-h-0 flex-1 overflow-hidden bg-black"
          style={{
            cursor:
              fs.full && !fs.visible && zoom.scale === 1
                ? "none"
                : zoom.scale > 1
                  ? zoom.dragging
                    ? "grabbing"
                    : "grab"
                  : undefined,
          }}
          onPointerDown={zoom.handlers.onPointerDown}
          onPointerMove={(e) => {
            zoom.handlers.onPointerMove(e);
            if (fs.full) fs.showControls();
          }}
          onPointerUp={zoom.handlers.onPointerUp}
          onClick={() => {
            if (fs.full) fs.showControls();
            if (!zoom.wasDrag()) toggle();
          }}
          onDoubleClick={() => void fs.toggle()}
        >
          {src && (
            <video
              ref={video}
              src={src}
              className="absolute inset-0 size-full object-contain"
              playsInline
              disablePictureInPicture
              onLoadedMetadata={(e) => {
                e.currentTarget.currentTime = range[0];
                void e.currentTarget.play().catch(() => undefined);
              }}
              onPlay={() => {
                setPlaying(true);
                setReading((r) => (r?.phase === "select" ? null : r));
              }}
              onPause={() => setPlaying(false)}
              onSeeked={(e) => {
                const next = pending.current;
                pending.current = null;
                if (next !== null) e.currentTarget.currentTime = next;
                else position.set(e.currentTarget.currentTime);
              }}
              onError={() => setPrepError("The video could not be played.")}
            />
          )}
          {!src && !prepError && (
            <div className="absolute inset-0 grid place-items-center">
              <div className="flex flex-col items-center gap-3 text-sm text-white/70">
                <Spinner className="size-6" />
                {proxy !== null && `Converting for playback, ${proxy}%`}
              </div>
            </div>
          )}
          {prepError && (
            <div className="absolute inset-0 grid place-items-center p-10 text-center text-sm text-white/70">
              {prepError}
            </div>
          )}
          {reading?.phase === "select" && (
            <AreaPicker video={video} stage={stage} onPick={pick} onCancel={() => setReading(null)} />
          )}
          {reading && reading.phase !== "select" && (
            <>
              <AreaOutline area={reading.area} video={video} stage={stage} />
              <TextCard
                reading={reading}
                onAgain={() => setReading({ phase: "select" })}
                onClose={() => setReading(null)}
              />
            </>
          )}
          {zoom.scale > 1 && (
            <div
              className="absolute bottom-3 left-3 z-10 flex items-center gap-1 rounded-full bg-black/70 py-1 pr-1 pl-3 text-sm text-white"
              onClick={(e) => e.stopPropagation()}
              onPointerDown={(e) => e.stopPropagation()}
              onDoubleClick={(e) => e.stopPropagation()}
            >
              <ZoomIn className="size-3.5 opacity-70" />
              <span className="num w-11">{Math.round(zoom.scale * 100)}%</span>
              <button
                type="button"
                className="rounded-full px-2.5 py-0.5 text-xs font-medium hover:bg-white/15"
                title="Back to the whole picture (0)"
                onClick={zoom.reset}
              >
                Reset
              </button>
            </div>
          )}
          {onPrevious && (!fs.full || fs.visible) && <Arrow side="left" onClick={onPrevious} />}
          {onNext && (!fs.full || fs.visible) && <Arrow side="right" onClick={onNext} />}
          {fs.full && (
            <FullscreenControls
              visible={fs.visible}
              playing={playing}
              duration={full}
              position={position}
              range={range}
              rate={rate}
              volume={volume}
              muted={muted}
              onToggle={toggle}
              onSeek={seek}
              onStep={(delta) => seek((pending.current ?? video.current?.currentTime ?? position.value) + delta)}
              onRate={setRate}
              onVolume={(v) => {
                setVolume(v);
                setMuted(false);
              }}
              onMute={() => setMuted(!muted)}
              onExit={() => void fs.toggle()}
              onHovering={fs.setHovering}
            />
          )}
        </div>

        <div className="bg-panel px-4 pt-3 pb-3.5">
          <TrimBar
            clip={clip}
            duration={full}
            position={position}
            range={range}
            onRange={setRange}
            onSeek={seek}
          />
          <div className="mt-2.5 flex items-center gap-1">
            <IconButton label="Start of selection" onClick={() => seek(range[0])}>
              <SkipBack />
            </IconButton>
            <IconButton
              label={playing ? "Pause" : "Play"}
              shortcut="Space"
              variant="secondary"
              onClick={toggle}
            >
              {playing ? <Pause fill="currentColor" /> : <Play fill="currentColor" />}
            </IconButton>
            <IconButton label="End of selection" onClick={() => seek(range[1] - 0.05)}>
              <SkipForward />
            </IconButton>
            <span className="num ml-2 shrink-0 text-sm whitespace-nowrap">
              <Timecode position={position} />
              <span className="text-faint"> / {timecode(full)}</span>
            </span>
            <div className="flex-1" />
            <Segmented
              label="Speed"
              size="sm"
              value={rate}
              onChange={setRate}
              options={[0.25, 0.5, 1, 1.25, 1.5, 2].map((v) => ({ value: v, label: `${v}×` }))}
            />
            <IconButton
              label={muted ? "Unmute" : "Mute"}
              className="ml-2"
              onClick={() => setMuted(!muted)}
            >
              {muted || volume === 0 ? <VolumeX /> : <Volume2 />}
            </IconButton>
            <Slider
              label="Volume"
              className="w-24"
              min={0}
              max={1}
              step={0.01}
              value={muted ? 0 : volume}
              onChange={(v) => {
                setVolume(v);
                setMuted(false);
              }}
            />
            <IconButton
              label="Read text"
              shortcut="T"
              className="ml-1"
              disabled={!src}
              onClick={startReading}
            >
              <ScanText />
            </IconButton>
            <IconButton
              label="Fullscreen"
              shortcut="F"
              onClick={() => void fs.toggle()}
            >
              <Maximize />
            </IconButton>
          </div>
        </div>
      </div>

      <aside className="flex w-72 shrink-0 flex-col border-l border-line">
        <div className="flex items-start gap-2 p-4 pb-2">
          <button
            type="button"
            className="min-w-0 flex-1 rounded-sm text-left text-lg font-semibold break-words hover:text-accent-fg"
            title="Rename"
            onClick={() => void renameClip(clip)}
          >
            {clip.name}
          </button>
          <IconButton
            label={clip.favorite ? "Remove from favorites" : "Add to favorites"}
            size="sm"
            onClick={() => void setFavorite([clip], !clip.favorite)}
          >
            <Star className={cn(clip.favorite && "fill-warn text-warn")} />
          </IconButton>
          <IconButton label="Close" shortcut="Esc" size="sm" onClick={onClose}>
            <X />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-4">
          <div className="flex flex-wrap gap-1.5">
            <button type="button" title="Change game" onClick={() => void changeGame(clip)}>
              <Badge tone="accent">{clip.game ?? "No game"}</Badge>
            </button>
            <Badge>{kindLabel(clip)}</Badge>
          </div>
          <dl className="mt-4 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
            <Row k="Captured">{fullDate(clip.createdAt)}</Row>
            <Row k="Length">{duration(full)}</Row>
            <Row k="Resolution">
              {clip.width}×{clip.height}
              <span className="text-faint"> {resolutionLabel(clip.width, clip.height)}</span>
            </Row>
            <Row k="Frame rate">{fpsLabel(clip.fps)}</Row>
            <Row k="Size">{bytes(clip.size)}</Row>
            <Row k="Format">
              {[clip.videoCodec, clip.audioCodec].filter(Boolean).join(" + ").toUpperCase() || "Unknown"}
            </Row>
            <Row k="Audio">
              {clip.audioTracks === 0
                ? "None"
                : clip.audioTracks >= 3
                  ? "Mix, game, mic"
                  : clip.audioTracks === 2
                    ? clip.kind === "import"
                      ? "2 tracks"
                      : "Desktop, mic"
                    : "1 track"}
            </Row>
          </dl>

          <div className="mt-5 rounded-lg border border-line bg-card p-3">
            <div className="flex items-center gap-2">
              <Scissors className="size-4 text-accent-fg" />
              <span className="flex-1 text-sm font-medium">Trim</span>
              <span className="num text-sm">{timecode(range[1] - range[0])}</span>
            </div>
            <p className="mt-1.5 text-xs text-dim">
              Drag the handles under the video, or press I and O at the start and end.
            </p>
            <div className="mt-3 grid gap-2">
              <Button variant="primary" disabled={!trimmed || busy} onClick={() => void saveCopy()}>
                {saving !== null ? `Saving ${Math.round(saving * 100)}%` : "Save as new clip"}
              </Button>
              <Button
                disabled={!trimmed || busy || !owned}
                title={
                  owned
                    ? "Cut the clip's own file down to the selection. The original goes to the Recycle Bin."
                    : "Hindsight never changes files you imported. Save the trim as a new clip instead."
                }
                onClick={() => void replaceOriginal()}
              >
                {replacing !== null ? `Replacing ${Math.round(replacing * 100)}%` : "Replace original"}
              </Button>
              <label className="flex items-center justify-between gap-3 text-xs text-dim">
                <span>
                  Keep original quality
                  <span className="block text-faint">Instant. The start snaps to a keyframe.</span>
                </span>
                <Switch label="Keep original quality" checked={lossless} onChange={setLossless} />
              </label>
              <div className="mt-1 flex gap-2">
                <Button className="flex-1" disabled={!dirty} onClick={() => void applyTrim()}>
                  Apply to this clip
                </Button>
                <IconButton
                  label="Reset trim"
                  variant="secondary"
                  disabled={!trimmed && clip.trimInMs === null}
                  onClick={() => {
                    setRange([0, full]);
                    void attempt("Could not reset the trim", () => api.setTrim(clip.id, null, null));
                  }}
                >
                  <RotateCcw />
                </IconButton>
              </div>
              <p className="text-xs text-faint">
                Applying hides the rest without changing the file. Reset brings it back.
                {owned && " Replacing cuts the file itself and sends the original to the Recycle Bin."}
              </p>
            </div>
          </div>
        </div>
        <div className="flex gap-2 border-t border-line p-3.5">
          <Button className="flex-1" icon={<Clapperboard />} onClick={() => void editClips([clip])}>
            Edit
          </Button>
          <IconButton
            label="Show in folder"
            variant="secondary"
            onClick={() => void attempt("Could not open the folder", () => api.revealClip(clip.id))}
          >
            <FolderOpen />
          </IconButton>
          <IconButton
            label={trashLabel(clip)}
            variant="secondary"
            onClick={() => {
              video.current?.pause();
              void deleteClips([clip]).then((ok) => ok && (onNext ? onNext() : onClose()));
            }}
          >
            <Trash2 />
          </IconButton>
        </div>
      </aside>
    </>
  );
}

function Row({ k, children }: { k: string; children: React.ReactNode }) {
  return (
    <>
      <dt className="text-faint">{k}</dt>
      <dd className="min-w-0 text-right break-words">{children}</dd>
    </>
  );
}

function Arrow({ side, onClick }: { side: "left" | "right"; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-label={side === "left" ? "Previous clip" : "Next clip"}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      onDoubleClick={(e) => e.stopPropagation()}
      className={cn(
        "absolute top-1/2 grid size-10 -translate-y-1/2 place-items-center rounded-full bg-black/55 text-white opacity-0 transition-opacity group-hover:opacity-100 hover:bg-black/80 focus-visible:opacity-100",
        side === "left" ? "left-3" : "right-3",
      )}
    >
      {side === "left" ? <ChevronLeft /> : <ChevronRight />}
    </button>
  );
}

function Timecode({ position }: { position: Position }) {
  const ref = useRef<HTMLSpanElement>(null);
  const shown = useRef({ text: "", at: 0 });
  const show = useCallback((t: number) => {
    const now = performance.now();
    const text = timecode(t);
    if (!ref.current || text === shown.current.text) return;
    if (now - shown.current.at < 40) return;
    shown.current = { text, at: now };
    ref.current.textContent = text;
  }, []);
  usePosition(position, show);
  useEffect(() => {
    const t = window.setInterval(() => show(position.value), 120);
    return () => window.clearInterval(t);
  }, [position, show]);
  return <span ref={ref} />;
}

const Playhead = memo(function Playhead({
  position,
  duration: full,
  width,
}: {
  position: Position;
  duration: number;
  width: number;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const show = useCallback(
    (t: number) => {
      const x = (t / Math.max(full, 0.001)) * width;
      if (ref.current) ref.current.style.transform = `translateX(${x - 1}px)`;
    },
    [full, width],
  );
  usePosition(position, show);
  return (
    <div
      ref={ref}
      data-playhead
      className="pointer-events-none absolute -inset-y-1 left-0 w-0.5 rounded-full bg-white shadow shadow-black will-change-transform"
    />
  );
});

function TrimBar({
  clip,
  duration: full,
  position,
  range,
  onRange,
  onSeek,
}: {
  clip: Clip;
  duration: number;
  position: Position;
  range: [number, number];
  onRange: (r: [number, number]) => void;
  onSeek: (t: number) => void;
}) {
  const [bar, size] = useSize<HTMLDivElement>();
  const strip = useMemo(() => `${media.strip(clip.token, STRIP)}?v=${clip.size}`, [clip.token, clip.size]);
  const at = (e: PointerEvent) => {
    const r = bar.current!.getBoundingClientRect();
    return clamp((e.clientX - r.left) / r.width, 0, 1) * full;
  };
  const drag = (mode: "in" | "out" | "seek") => (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const el = e.currentTarget;
    const apply = (ev: globalThis.PointerEvent | PointerEvent) => {
      const t = at(ev as PointerEvent);
      if (mode === "in") {
        const v = Math.min(t, range[1] - 0.1);
        onRange([v, range[1]]);
        onSeek(v);
      } else if (mode === "out") {
        const v = Math.max(t, range[0] + 0.1);
        onRange([range[0], v]);
        onSeek(v);
      } else onSeek(t);
    };
    if (mode === "seek") apply(e);
    const move = (ev: globalThis.PointerEvent) => apply(ev);
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };
  const pct = (t: number) => `${(t / Math.max(full, 0.001)) * 100}%`;
  return (
    <div
      ref={bar}
      className="relative h-12 cursor-pointer touch-none rounded-md bg-card"
      onPointerDown={drag("seek")}
    >
      <div
        className="absolute inset-0 overflow-hidden rounded-md bg-cover"
        style={{ backgroundImage: `url("${strip}")`, backgroundSize: "100% 100%" }}
      />
      <div
        className="absolute inset-y-0 left-0 rounded-l-md bg-black/72"
        style={{ width: pct(range[0]) }}
      />
      <div
        className="absolute inset-y-0 right-0 rounded-r-md bg-black/72"
        style={{ left: pct(range[1]) }}
      />
      <div
        className="pointer-events-none absolute inset-y-0 border-y-2 border-accent-fg"
        style={{ left: pct(range[0]), right: `calc(100% - ${pct(range[1])})` }}
      />
      <Handle label="Start" left={pct(range[0])} side="in" onPointerDown={drag("in")} />
      <Handle label="End" left={pct(range[1])} side="out" onPointerDown={drag("out")} />
      <Playhead position={position} duration={full} width={size.width} />
    </div>
  );
}

function Handle({
  label,
  left,
  side,
  onPointerDown,
}: {
  label: string;
  left: string;
  side: "in" | "out";
  onPointerDown: (e: PointerEvent<HTMLDivElement>) => void;
}) {
  return (
    <div
      role="slider"
      aria-label={`Trim ${label}`}
      aria-valuenow={0}
      onPointerDown={onPointerDown}
      className={cn(
        "absolute inset-y-0 z-1 grid w-3.5 accent-fill cursor-ew-resize place-items-center",
        side === "in" ? "rounded-l-md" : "-translate-x-full rounded-r-md",
      )}
      style={{ left }}
    >
      <span className="h-4 w-0.5 rounded-full bg-accent-ink/80" />
    </div>
  );
}

function FullscreenControls({
  visible,
  playing,
  duration: full,
  position,
  range,
  rate,
  volume,
  muted,
  onToggle,
  onSeek,
  onStep,
  onRate,
  onVolume,
  onMute,
  onExit,
  onHovering,
}: {
  visible: boolean;
  playing: boolean;
  duration: number;
  position: Position;
  range: [number, number];
  rate: number;
  volume: number;
  muted: boolean;
  onToggle: () => void;
  onSeek: (t: number) => void;
  onStep: (delta: number) => void;
  onRate: (r: number) => void;
  onVolume: (v: number) => void;
  onMute: () => void;
  onExit: () => void;
  onHovering: (h: boolean) => void;
}) {
  return (
    <div
      data-fullscreen-controls
      className={cn(
        "absolute inset-x-0 bottom-0 z-20 bg-gradient-to-t from-black/90 via-black/65 to-transparent px-6 pt-12 pb-5 text-white transition-opacity duration-200",
        visible ? "opacity-100" : "pointer-events-none opacity-0",
      )}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onPointerEnter={() => onHovering(true)}
      onPointerLeave={() => onHovering(false)}
    >
      <FullscreenSeekBar duration={full} position={position} range={range} onSeek={onSeek} />
      <div className="mt-3 flex items-center gap-1.5">
        <IconButton label="Rewind 5s" onClick={() => onStep(-5)}>
          <ChevronsLeft />
        </IconButton>
        <IconButton label={playing ? "Pause" : "Play"} shortcut="Space" variant="secondary" onClick={onToggle}>
          {playing ? <Pause fill="currentColor" /> : <Play fill="currentColor" />}
        </IconButton>
        <IconButton label="Forward 5s" onClick={() => onStep(5)}>
          <ChevronsRight />
        </IconButton>
        <span className="num ml-2 shrink-0 text-sm whitespace-nowrap">
          <Timecode position={position} />
          <span className="text-white/60"> / {timecode(full)}</span>
        </span>
        <div className="flex-1" />
        <Segmented
          label="Speed"
          size="sm"
          value={rate}
          onChange={onRate}
          options={[0.25, 0.5, 1, 1.25, 1.5, 2].map((v) => ({ value: v, label: `${v}×` }))}
        />
        <IconButton label={muted ? "Unmute" : "Mute"} className="ml-2" onClick={onMute}>
          {muted || volume === 0 ? <VolumeX /> : <Volume2 />}
        </IconButton>
        <Slider
          label="Volume"
          className="w-24"
          min={0}
          max={1}
          step={0.01}
          value={muted ? 0 : volume}
          onChange={onVolume}
        />
        <IconButton label="Exit fullscreen" shortcut="F" className="ml-1" onClick={onExit}>
          <Minimize2 />
        </IconButton>
      </div>
    </div>
  );
}

function FullscreenSeekBar({
  duration: full,
  position,
  range,
  onSeek,
}: {
  duration: number;
  position: Position;
  range: [number, number];
  onSeek: (t: number) => void;
}) {
  const bar = useRef<HTMLDivElement>(null);
  const fill = useRef<HTMLDivElement>(null);
  const thumb = useRef<HTMLDivElement>(null);

  const show = useCallback(
    (t: number) => {
      const pct = clamp(t / Math.max(full, 0.001), 0, 1) * 100;
      if (fill.current) fill.current.style.width = `${pct}%`;
      if (thumb.current) thumb.current.style.left = `${pct}%`;
    },
    [full],
  );
  usePosition(position, show);

  const seekAt = (e: PointerEvent<HTMLDivElement> | globalThis.PointerEvent) => {
    const r = bar.current!.getBoundingClientRect();
    onSeek(clamp((e.clientX - r.left) / r.width, 0, 1) * full);
  };

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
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

  const pct = (t: number) => `${clamp(t / Math.max(full, 0.001), 0, 1) * 100}%`;
  return (
    <div
      ref={bar}
      role="slider"
      aria-label="Seek"
      aria-valuemin={0}
      aria-valuemax={full}
      aria-valuenow={position.value}
      data-fullscreen-seek
      onPointerDown={onPointerDown}
      className="group/seek relative flex h-5 cursor-pointer touch-none items-center"
    >
      <div className="relative h-1.5 w-full overflow-hidden rounded-full bg-white/25 transition-[height] group-hover/seek:h-2">
        <div
          className="absolute inset-y-0 bg-white/20"
          style={{ left: pct(range[0]), right: `calc(100% - ${pct(range[1])})` }}
        />
        <div ref={fill} className="accent-fill absolute inset-y-0 left-0 rounded-full" />
      </div>
      <div
        ref={thumb}
        className="pointer-events-none absolute top-1/2 size-3.5 -translate-1/2 rounded-full bg-white shadow shadow-black/60 transition-transform group-hover/seek:scale-115"
      />
    </div>
  );
}

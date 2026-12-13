import {
  ArrowDownUp,
  ArrowRight,
  Clapperboard,
  Cpu,
  Ellipsis,
  Film,
  FolderOpen,
  Gamepad2,
  Monitor,
  Pause,
  Play,
  RefreshCw,
  SearchX,
  SlidersHorizontal,
  Square,
  Star,
  TriangleAlert,
  Video,
  Volume2,
} from "lucide-react";
import { memo, useCallback, useMemo, useState, type ReactNode } from "react";
import { attempt, useApp } from "@/app/store";
import { useRecordingClock } from "@/app/status";
import { Button, IconButton } from "@/components/ui/button";
import { SearchInput, Select } from "@/components/ui/form";
import { ContextMenu, Menu } from "@/components/ui/menu";
import { EmptyState, Kbd, Skeleton } from "@/components/ui/misc";
import { PRIMARY, QUIET, Key, summary } from "@/features/home/HomePage";
import { isNew, Thumb } from "@/features/library/ClipCard";
import {
  clipMenu,
  editClips,
  effectiveDuration,
} from "@/features/library/actions";
import { useDragOut } from "@/features/library/dragOut";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import {
  bytes,
  duration,
  fpsLabel,
  fullDate,
  keyLabel,
  relativeDate,
  resolutionLabel,
} from "@/lib/format";
import { useClips, useDebounced, useLive } from "@/lib/hooks";
import type { Clip, ClipSort, Status } from "@/lib/types";

const SORTS: { value: ClipSort; label: string }[] = [
  { value: "newest", label: "Newest" },
  { value: "oldest", label: "Oldest" },
  { value: "longest", label: "Longest" },
  { value: "largest", label: "Largest" },
  { value: "name", label: "Name" },
];

/** Cards are at least this wide; the grid fits as many columns as this allows. */
const GRID = { gridTemplateColumns: "repeat(auto-fill, minmax(264px, 1fr))" };

export function RecordingsPage() {
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState<ClipSort>("newest");
  const term = useDebounced(search, 150);
  const openViewer = useApp((s) => s.openViewer);
  const go = useApp((s) => s.go);
  const writing = useApp((s) => s.status?.recording?.path);
  const recordHotkey = useApp((s) => s.settings?.hotkeys.toggleRecording ?? "");
  const { data, isPending, isError, refetch } = useClips({
    kinds: ["recording"],
    sort,
    search: term,
  });
  // The file of a recording still being written is already in the library: it shows once stopped.
  const list = useMemo(
    () => (data ?? []).filter((c) => c.path !== writing),
    [data, writing],
  );
  const total = list.reduce((n, c) => n + c.size, 0);
  const open = useCallback(
    (clip: Clip) =>
      openViewer(
        clip.id,
        list.map((c) => c.id),
      ),
    [list, openViewer],
  );

  let body: ReactNode;
  if (isError && !data) {
    body = (
      <Dashed>
        <EmptyState
          icon={<TriangleAlert />}
          title="Your recordings could not be loaded"
          action={
            <Button icon={<RefreshCw />} onClick={() => void refetch()}>
              Try again
            </Button>
          }
        >
          Your files are safe. This is usually over in a moment.
        </EmptyState>
      </Dashed>
    );
  } else if (isPending) {
    body = (
      <div className="grid gap-4" style={GRID}>
        {Array.from({ length: 8 }, (_, i) => (
          <CardSkeleton key={i} />
        ))}
      </div>
    );
  } else if (list.length === 0 && term) {
    body = (
      <Dashed>
        <EmptyState
          icon={<SearchX />}
          title="Nothing matches"
          action={<Button onClick={() => setSearch("")}>Clear search</Button>}
        >
          No recordings match “{term}”.
        </EmptyState>
      </Dashed>
    );
  } else if (list.length === 0) {
    body = (
      <Dashed>
        {writing ? (
          <EmptyState icon={<Video />} title="Your recording is on its way">
            It shows up here, ready to play and edit, as soon as you stop
            recording.
          </EmptyState>
        ) : (
          <EmptyState
            icon={<Video />}
            title="No recordings yet"
            action={
              <Button variant="ghost" onClick={() => go("clips")}>
                Replay clips are in My Clips
                <ArrowRight />
              </Button>
            }
          >
            Recordings are full sessions you start and stop yourself. Press
            Start recording above
            {recordHotkey && (
              <>
                , or{" "}
                <Kbd className="mx-0.5 align-middle text-ink">
                  {keyLabel(recordHotkey)}
                </Kbd>{" "}
                in a game
              </>
            )}
            .
          </EmptyState>
        )}
      </Dashed>
    );
  } else if (list.length === 1) {
    body = <Featured clip={list[0]} onOpen={open} />;
  } else {
    body = (
      <div className="grid animate-fade gap-4" style={GRID}>
        {list.map((c) => (
          <RecordingCard key={c.id} clip={c} onOpen={open} />
        ))}
      </div>
    );
  }

  return (
    <div
      className="h-full overflow-y-auto px-6 pt-1 pb-8"
      style={{ scrollbarGutter: "stable" }}
    >
      <div className="mx-auto flex max-w-420 flex-col gap-6">
        <RecordCard />
        <section aria-labelledby="recordings-title">
          <div className="mb-3 flex min-h-8 flex-wrap items-center gap-x-3 gap-y-2">
            <h2 id="recordings-title" className="text-base font-semibold">
              Your recordings
            </h2>
            {data && list.length > 0 && (
              <span className="num -ml-1 rounded-sm bg-tint/7 px-1.5 text-xs leading-5 text-ink">
                {list.length}
              </span>
            )}
            {data && total > 0 && (
              <span className="text-sm text-dim">
                <span className="num">{bytes(total)}</span> on disk
              </span>
            )}
            {(search || list.length > 0) && (
              <div className="ml-auto flex items-center gap-2">
                <SearchInput
                  value={search}
                  onChange={setSearch}
                  placeholder="Search recordings"
                  className="w-56 shrink"
                />
                <Select
                  label="Sort by"
                  value={sort}
                  onChange={setSort}
                  options={SORTS}
                  icon={<ArrowDownUp />}
                  className="w-32 shrink-0"
                />
              </div>
            )}
          </div>
          {body}
        </section>
      </div>
    </div>
  );
}

function Dashed({ children }: { children: ReactNode }) {
  return (
    <div className="rounded-xl border border-dashed border-line-strong py-4">
      {children}
    </div>
  );
}

/* ---------------------------------------------------------------------------------------------- */
/* The record card: what will be captured, the big Start, and the live session while recording.  */

const IDLE: Record<
  Status["state"],
  { label: string; dot: string; breathe?: boolean }
> = {
  off: { label: "Capture off", dot: "bg-faint" },
  waiting: { label: "Standing by", dot: "bg-warn-dot", breathe: true },
  starting: { label: "Starting", dot: "bg-warn-dot", breathe: true },
  buffering: { label: "Ready", dot: "bg-ok" },
  recording: { label: "Recording", dot: "bg-rec" },
  paused: { label: "Paused", dot: "bg-warn-dot" },
  error: { label: "Problem", dot: "bg-rec" },
};

function RecordCard() {
  const status = useApp((s) => s.status);
  const settings = useApp((s) => s.settings);
  const go = useApp((s) => s.go);
  const elapsed = useRecordingClock(status);
  const live = useLive(1000);
  const info = useMemo(
    () => settings && summary(settings, status),
    [settings, status],
  );
  if (!status || !settings || !info) return <RecordCardSkeleton />;

  const rec = status.recording;
  const paused = rec?.paused ?? false;
  const keys = settings.hotkeys;
  const written = bytes(live?.status.recording?.bytes ?? rec?.bytes ?? 0);
  const tone = rec
    ? paused
      ? "var(--warn)"
      : "var(--rec)"
    : "var(--accent-fg)";
  const toggle = () =>
    void attempt(
      rec ? "Could not stop recording" : "Could not start recording",
      () => (rec ? api.stopRecording() : api.startRecording()),
    );
  const what =
    status.target?.name ??
    {
      auto: "your game",
      monitor: "your screen",
      window: settings.recording.window?.title ?? "a window",
    }[settings.recording.mode];
  const pill = rec
    ? {
        label: paused ? "Paused" : "Recording",
        dot: paused ? "bg-warn-dot" : "bg-rec",
        halo: !paused,
      }
    : { ...IDLE[status.state], halo: false };

  return (
    <section
      aria-label="Recording"
      className={cn(
        "glass relative isolate overflow-hidden rounded-xl border bg-card transition-colors duration-200",
        rec ? (paused ? "border-warn/45" : "border-rec/45") : "border-line",
      )}
    >
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 -z-10 transition-[background] duration-300"
        style={{
          background: `radial-gradient(60% 150% at 0% 0%, color-mix(in oklab, ${tone} 13%, transparent), transparent 72%)`,
        }}
      />
      <div className="flex flex-wrap items-center gap-x-5 gap-y-4 p-5">
        <RecordOrb recording={rec !== null} paused={paused} />
        <div className="min-w-0 flex-1 basis-64">
          <span className="inline-flex h-5.5 items-center gap-1.5 rounded-full bg-tint/7 px-2.5 text-2xs font-semibold tracking-wider text-ink uppercase">
            <span
              className={cn(
                "relative size-2 rounded-full",
                pill.dot,
                "breathe" in pill && pill.breathe && "animate-breathe",
              )}
            >
              {pill.halo && (
                <span
                  className={cn(
                    "absolute inset-0 animate-halo rounded-full motion-reduce:hidden",
                    pill.dot,
                  )}
                />
              )}
            </span>
            {pill.label}
          </span>
          {rec ? (
            <>
              <p
                role="timer"
                aria-label={`Recorded ${duration(elapsed)}`}
                className={cn(
                  "num mt-1.5 text-4xl leading-10 font-semibold tracking-tight",
                  paused && "text-warn",
                )}
              >
                {duration(elapsed)}
              </p>
              <p className="mt-0.5 truncate text-sm text-dim">
                {paused
                  ? "Paused. Nothing is written until you resume."
                  : `${status.target?.name ?? "Recording"} · ${written} written · The replay keeps running.`}
              </p>
            </>
          ) : (
            <>
              <h1
                className="mt-2 truncate text-2xl leading-8 font-semibold tracking-tight"
                title={`Record ${what}`}
              >
                Record {what}
              </h1>
              <p className="mt-0.5 line-clamp-2 text-sm text-dim">
                {status.state === "error" && status.message ? (
                  status.message
                ) : (
                  <>
                    Records until you stop it.
                    {keys.toggleRecording && (
                      <>
                        {" "}
                        Press{" "}
                        <Kbd className="mx-0.5 align-middle text-ink">
                          {keyLabel(keys.toggleRecording)}
                        </Kbd>{" "}
                        to start and stop from inside a game.
                      </>
                    )}
                  </>
                )}
              </p>
            </>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          {rec && (
            <Button
              size="lg"
              variant="secondary"
              className={QUIET}
              icon={paused ? <Play /> : <Pause />}
              onClick={() => void attempt("Could not pause", api.togglePause)}
            >
              {paused ? "Resume" : "Pause"}
              <Key combo={keys.pauseRecording} />
            </Button>
          )}
          {rec ? (
            <Button
              size="lg"
              variant="record"
              className="min-w-32"
              icon={<Square fill="currentColor" className="!size-3.5" />}
              onClick={toggle}
            >
              Stop
              <Key combo={keys.toggleRecording} solid />
            </Button>
          ) : (
            <Button
              size="lg"
              variant="primary"
              className={cn("min-w-52", PRIMARY)}
              icon={<span className="size-3 rounded-full bg-current" />}
              onClick={toggle}
            >
              Start recording
              <Key combo={keys.toggleRecording} solid />
            </Button>
          )}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-7 gap-y-2.5 border-t border-line px-5 py-3">
        <Fact
          icon={<Monitor />}
          label="Source"
          value={status.target?.name ?? info.source}
        />
        <Fact icon={<Film />} label="Video" value={info.video} />
        <Fact icon={<Volume2 />} label="Audio" value={info.audio} />
        <Fact icon={<Cpu />} label="Encoder" value={info.encoder} />
        <Button
          size="sm"
          variant="secondary"
          icon={<SlidersHorizontal />}
          className={cn("ml-auto", QUIET)}
          onClick={() => go("settings", "recording")}
        >
          Recording settings
        </Button>
      </div>
    </section>
  );
}

function Fact({
  icon,
  label,
  value,
}: {
  icon: ReactNode;
  label: string;
  value: string;
}) {
  return (
    <div className="flex min-w-0 items-center gap-2 text-sm">
      <span className="text-dim [&_svg]:size-4">{icon}</span>
      <span className="text-dim">{label}</span>
      <span className="max-w-52 truncate font-medium" title={value}>
        {value}
      </span>
    </div>
  );
}

/** The record symbol: a red dot in a ring, which ripples while recording and shows Pause when paused. */
function RecordOrb({
  recording,
  paused,
}: {
  recording: boolean;
  paused: boolean;
}) {
  const color = paused ? "var(--warn)" : "var(--rec)";
  return (
    <div
      aria-hidden="true"
      className="relative grid size-18 shrink-0 place-items-center"
    >
      {recording && !paused && (
        <span
          className="absolute inset-0 animate-ripple rounded-full motion-reduce:hidden"
          style={{ boxShadow: `0 0 0 1.5px ${color}` }}
        />
      )}
      <span
        className="absolute inset-0 rounded-full"
        style={{
          background: `color-mix(in oklab, ${color} ${recording ? 14 : 9}%, transparent)`,
          boxShadow: `inset 0 0 0 ${recording ? 3 : 1.5}px ${recording ? color : "var(--line-strong)"}`,
        }}
      />
      {paused ? (
        <Pause className="relative size-6 text-warn" fill="currentColor" />
      ) : (
        <span
          className={cn(
            "relative size-6 rounded-full bg-rec",
            recording && "animate-breathe",
          )}
          style={{ boxShadow: "0 0 18px -2px var(--rec)" }}
        />
      )}
    </div>
  );
}

function RecordCardSkeleton() {
  return (
    <section
      aria-hidden="true"
      className="overflow-hidden rounded-xl border border-line bg-card"
    >
      <div className="flex h-[122px] items-center gap-5 px-5">
        <Skeleton className="size-18 rounded-full" />
        <div className="flex flex-1 flex-col">
          <Skeleton className="h-5.5 w-20 rounded-full" />
          <Skeleton className="mt-2 h-8 w-1/3" />
          <Skeleton className="mt-0.5 h-5 w-1/2" />
        </div>
        <Skeleton className="h-10 w-52 rounded-lg" />
      </div>
      <div className="h-[53px] border-t border-line" />
    </section>
  );
}

/* ---------------------------------------------------------------------------------------------- */
/* Recordings                                                                                     */

function specs(clip: Clip) {
  return [resolutionLabel(clip.width, clip.height), fpsLabel(clip.fps)]
    .filter(Boolean)
    .join(" · ");
}

function GameTag({ clip }: { clip: Clip }) {
  return (
    <span
      className="inline-flex h-5 min-w-0 items-center gap-1 rounded-sm bg-tint/7 px-1.5 text-xs text-ink"
      title={clip.game ?? undefined}
    >
      {clip.game ? (
        <Gamepad2 className="size-3 shrink-0" />
      ) : (
        <Monitor className="size-3 shrink-0" />
      )}
      <span className="truncate">{clip.game ?? "Desktop"}</span>
    </span>
  );
}

function NewTag() {
  return (
    <span className="shrink-0 rounded-sm bg-accent-soft px-1.5 text-2xs leading-4 font-semibold text-ink">
      New
    </span>
  );
}

function Missing() {
  return (
    <span className="inline-flex h-5 items-center gap-1 rounded-sm bg-warn/10 px-1.5 font-sans text-xs font-medium tracking-normal text-ink ring-1 ring-warn/35 [word-spacing:normal] ring-inset">
      <TriangleAlert aria-hidden="true" className="size-3 shrink-0 text-warn" />
      File missing
    </span>
  );
}

/** The thumbnail with the length on it, and the favorite star. */
function Picture({ clip, className }: { clip: Clip; className?: string }) {
  return (
    <div className={cn("relative overflow-hidden rounded-lg", className)}>
      <Thumb clip={clip} />
      <span className="num pointer-events-none absolute right-2 bottom-2 rounded-md bg-black/75 px-1.5 py-0.5 text-xs text-white">
        {duration(effectiveDuration(clip))}
      </span>
      {clip.favorite && (
        <Star className="pointer-events-none absolute top-2.5 left-2.5 size-4 fill-warn-dot text-warn-dot drop-shadow" />
      )}
    </div>
  );
}

/** A card shell shared by the grid card and the single wide card: click to play, right-click menu,
 * drag out to other apps, and a keyboard way in. */
function useCard(clip: Clip, onOpen: (clip: Clip) => void) {
  const menu = clipMenu(clip, () => onOpen(clip));
  const drag = useDragOut(() => [clip]);
  const phase = drag.phase;
  return {
    menu,
    props: {
      ...drag.handlers,
      "data-drag": phase,
      onClick: () => {
        if (!drag.wasDragged()) onOpen(clip);
      },
    },
    motion: cn(
      phase === "pressed" && "scale-[0.985]",
      phase === "dragging" &&
        "scale-[0.96] border-accent-fg opacity-45 shadow-[0_0_0_2px_var(--accent-fg)] duration-200",
      phase === "cancelled" &&
        "duration-300 ease-[cubic-bezier(0.34,1.56,0.64,1)]",
      phase === "dropped" &&
        "border-accent-fg shadow-[0_0_0_2px_var(--accent-fg)] duration-300",
    ),
    keyboard: (
      <button
        type="button"
        aria-label={`Play ${clip.name}`}
        className="pointer-events-none absolute inset-0 z-10 rounded-xl focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-fg"
      />
    ),
  };
}

/** Buttons on a card: they must not open the player or start a drag. */
function Actions({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn("relative z-20 flex shrink-0 items-center", className)}
      onClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
    >
      {children}
    </div>
  );
}

const RecordingCard = memo(function RecordingCard({
  clip,
  onOpen,
}: {
  clip: Clip;
  onOpen: (clip: Clip) => void;
}) {
  const card = useCard(clip, onOpen);
  return (
    <ContextMenu items={card.menu}>
      <article
        {...card.props}
        className={cn(
          "glass group relative cursor-pointer overflow-hidden rounded-xl border border-line bg-card p-1.5 transition-[border-color,background-color,transform,translate,scale,opacity,box-shadow] duration-150",
          "hover:-translate-y-0.5 hover:border-line-strong hover:bg-raised hover:shadow-[0_16px_32px_-18px_rgb(0_0_0/0.65)]",
          card.motion,
        )}
      >
        {card.keyboard}
        <Picture clip={clip} />
        <div className="flex items-start gap-1.5 pt-2 pb-0.5 pl-1.5">
          <div className="min-w-0 flex-1">
            <p className="flex min-w-0 items-center gap-1.5 text-sm font-semibold">
              <span className="truncate" title={clip.name}>
                {clip.name}
              </span>
              {isNew(clip) && <NewTag />}
            </p>
            <p className="mt-1 flex min-w-0 items-center gap-1.5 text-xs text-dim">
              <GameTag clip={clip} />
              <span className="shrink-0" title={fullDate(clip.createdAt)}>
                {relativeDate(clip.createdAt)}
              </span>
            </p>
            <p className="num mt-1.5 flex min-w-0 items-center gap-1.5 text-xs text-dim">
              {clip.missing ? (
                <Missing />
              ) : (
                <span className="truncate">
                  {[specs(clip), bytes(clip.size)].filter(Boolean).join(" · ")}
                </span>
              )}
            </p>
          </div>
          <Actions className="-mt-0.5 gap-0.5">
            <IconButton
              label="Edit"
              size="sm"
              disabled={clip.missing}
              onClick={() => void editClips([clip])}
            >
              <Clapperboard />
            </IconButton>
            <Menu items={card.menu}>
              <IconButton
                label="More"
                size="sm"
                className="data-[state=open]:bg-raised data-[state=open]:text-ink"
              >
                <Ellipsis />
              </IconButton>
            </Menu>
          </Actions>
        </div>
      </article>
    </ContextMenu>
  );
});

/** A lone recording gets a wide card with its details spelled out, so it does not sit lost in a grid. */
function Featured({
  clip,
  onOpen,
}: {
  clip: Clip;
  onOpen: (clip: Clip) => void;
}) {
  const card = useCard(clip, onOpen);
  return (
    <ContextMenu items={card.menu}>
      <article
        {...card.props}
        className={cn(
          "glass group relative grid animate-fade cursor-pointer grid-cols-[minmax(0,34rem)_minmax(0,1fr)] items-center gap-6 overflow-hidden rounded-xl border border-line bg-card p-2 pr-6 transition-[border-color,background-color,scale,opacity,box-shadow] duration-150 hover:border-line-strong hover:bg-raised",
          card.motion,
        )}
      >
        {card.keyboard}
        <Picture clip={clip} />
        <div className="min-w-0 py-2">
          <p className="flex min-w-0 items-center gap-2">
            <span
              className="truncate text-xl font-semibold tracking-tight"
              title={clip.name}
            >
              {clip.name}
            </span>
            {isNew(clip) && <NewTag />}
          </p>
          <p className="mt-1.5 flex min-w-0 items-center gap-2 text-sm text-dim">
            <GameTag clip={clip} />
            <span className="truncate">{fullDate(clip.createdAt)}</span>
            {clip.missing && <Missing />}
          </p>
          <dl className="mt-5 flex flex-wrap gap-3">
            <Stat label="Length" value={duration(effectiveDuration(clip))} />
            <Stat label="Video" value={specs(clip) || "Unknown"} />
            <Stat label="Size" value={bytes(clip.size)} />
          </dl>
          <Actions className="mt-5 flex-wrap gap-2">
            <Button
              size="lg"
              variant="primary"
              className={PRIMARY}
              icon={<Play fill="currentColor" />}
              disabled={clip.missing}
              onClick={() => onOpen(clip)}
            >
              Play
            </Button>
            <Button
              size="lg"
              variant="secondary"
              className={QUIET}
              icon={<Clapperboard />}
              disabled={clip.missing}
              onClick={() => void editClips([clip])}
            >
              Edit
            </Button>
            <IconButton
              label="Show in folder"
              size="lg"
              variant="secondary"
              className={QUIET}
              disabled={clip.missing}
              onClick={() =>
                void attempt("Could not open the folder", () =>
                  api.revealClip(clip.id),
                )
              }
            >
              <FolderOpen />
            </IconButton>
            <Menu items={card.menu}>
              <IconButton
                label="More"
                size="lg"
                variant="secondary"
                className={QUIET}
              >
                <Ellipsis />
              </IconButton>
            </Menu>
          </Actions>
        </div>
      </article>
    </ContextMenu>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-24 flex-auto rounded-lg bg-tint/5 px-3 py-2">
      <dt className="truncate text-xs text-dim">{label}</dt>
      <dd className="num mt-0.5 font-medium whitespace-nowrap" title={value}>
        {value}
      </dd>
    </div>
  );
}

function CardSkeleton() {
  return (
    <div
      aria-hidden="true"
      className="overflow-hidden rounded-xl border border-line bg-card p-1.5"
    >
      <Skeleton className="aspect-video rounded-lg" />
      <div className="flex h-[78px] flex-col justify-center gap-2.5 px-1.5">
        <Skeleton className="h-3 w-3/5" />
        <Skeleton className="h-2.5 w-2/5" />
        <Skeleton className="h-2.5 w-1/2" />
      </div>
    </div>
  );
}

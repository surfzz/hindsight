import {
  ArrowRight,
  Clapperboard,
  Film,
  FolderOpen,
  HardDrive,
  Keyboard,
  LoaderCircle,
  Pause,
  Play,
  Plus,
  Power,
  RefreshCw,
  RotateCcw,
  SlidersHorizontal,
  Square,
  Star,
  TriangleAlert,
} from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { attempt, useApp } from "@/app/store";
import { useRecordingClock } from "@/app/status";
import { Button, IconButton } from "@/components/ui/button";
import { Segmented } from "@/components/ui/form";
import { ReplayLength } from "@/features/settings/ReplayLength";
import { EmptyState, Kbd, Meter, Skeleton } from "@/components/ui/misc";
import { useEditor } from "@/features/editor/model/store";
import { ClipCard, ClipCardSkeleton } from "@/features/library/ClipCard";
import { ProjectCard, ProjectCardSkeleton } from "@/features/editor/ProjectCard";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bitrate, bytes, duration, keyLabel, plural, resolutionLabel } from "@/lib/format";
import { useClips, useLive, useProjects, useSize, useStorage, useTween } from "@/lib/hooks";
import { layoutMetrics } from "@/lib/layouts";
import type { Clip, Settings, Status } from "@/lib/types";

/** The narrowest clip card and the gap between cards (per layout); the grid fits as many columns as this allows. */

type Filter = "all" | "favorites" | "today";

export function HomePage() {
  const go = useApp((s) => s.go);
  const openViewer = useApp((s) => s.openViewer);
  const settings = useApp((s) => s.settings);
  const [filter, setFilter] = useState<Filter>("all");
  const recent = useClips({ kinds: ["clip", "import"], sort: "newest", limit: 12 });
  const favorites = useClips(
    { kinds: ["clip", "import"], sort: "newest", favorites: true, limit: 12 },
    filter === "favorites",
  );
  const { data: edited } = useClips({ kinds: ["export"], sort: "newest", limit: 6 });
  const { data: storage } = useStorage();
  const [ref, size] = useSize<HTMLDivElement>();
  const { card: CARD, gap: GAP } = layoutMetrics(settings?.general.layout);
  const columns = Math.max(2, Math.floor((size.width + GAP) / (CARD + GAP)));
  const grid = { gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`, gap: GAP };

  const source = filter === "favorites" ? favorites : recent;
  const list = useMemo(() => {
    if (!source.data || filter !== "today") return source.data;
    const start = new Date();
    start.setHours(0, 0, 0, 0);
    return source.data.filter((c) => c.createdAt >= start.getTime());
  }, [source.data, filter]);
  const shown = (list ?? []).slice(0, columns * 2);
  const firstRun = recent.data?.length === 0;
  const open = (ids: number[]) => (clip: Clip) => openViewer(clip.id, ids);

  return (
    <div className="h-full overflow-y-auto px-6 pt-2 pb-8" style={{ scrollbarGutter: "stable" }}>
      <div className="mx-auto flex max-w-420 flex-col gap-6">
        <div className="flex flex-col gap-3">
          <Hero />
          <StartupHint />
        </div>

        <div data-l="cols" className="grid grid-cols-[minmax(0,1fr)_300px] items-start gap-6">
          <div className="flex min-w-0 flex-col gap-8">
            <section>
              <Header
                title="Recent clips"
                action={
                  <Button variant="ghost" size="sm" onClick={() => go("clips")}>
                    All clips
                    <ArrowRight />
                  </Button>
                }
              >
                {!firstRun && recent.data && (
                  <Segmented
                    label="Show"
                    size="sm"
                    value={filter}
                    onChange={setFilter}
                    options={[
                      { value: "all", label: "All" },
                      { value: "favorites", label: "Favorites" },
                      { value: "today", label: "Today" },
                    ]}
                  />
                )}
              </Header>
              <div ref={ref}>
                {source.isError && !list ? (
                  <Dashed>
                    <EmptyState
                      icon={<TriangleAlert />}
                      title="Your clips could not be loaded"
                      action={
                        <Button icon={<RefreshCw />} onClick={() => void source.refetch()}>
                          Try again
                        </Button>
                      }
                    >
                      Your files are safe. This is usually over in a moment.
                    </EmptyState>
                  </Dashed>
                ) : list === undefined ? (
                  <div className="grid" style={grid}>
                    {Array.from({ length: columns * 2 }, (_, i) => (
                      <ClipCardSkeleton key={i} />
                    ))}
                  </div>
                ) : firstRun ? (
                  <Dashed>
                    <FirstRun />
                  </Dashed>
                ) : shown.length === 0 ? (
                  <Dashed>
                    {filter === "favorites" ? (
                      <EmptyState icon={<Star />} title="No favorites yet">
                        Point at a clip and press the star to keep it here.
                      </EmptyState>
                    ) : (
                      <EmptyState icon={<Film />} title="Nothing saved today">
                        Press{" "}
                        <Kbd className="mx-0.5 align-middle">{keyLabel(settings?.hotkeys.saveReplay ?? "")}</Kbd>{" "}
                        right after a good moment.
                      </EmptyState>
                    )}
                  </Dashed>
                ) : (
                  <div className="grid animate-fade" style={grid}>
                    {shown.map((c) => (
                      <ClipCard key={c.id} clip={c} onOpen={open(shown.map((x) => x.id))} />
                    ))}
                  </div>
                )}
              </div>
            </section>

            <section>
              <Header
                title="Recently edited videos"
                count={edited?.length ? storage?.library.exportCount : undefined}
                action={
                  <Button variant="ghost" size="sm" onClick={() => go("editor")}>
                    Open the editor
                    <ArrowRight />
                  </Button>
                }
              />
              {edited === undefined ? (
                <div className="grid" style={grid}>
                  {Array.from({ length: columns }, (_, i) => (
                    <ClipCardSkeleton key={i} />
                  ))}
                </div>
              ) : edited.length === 0 ? (
                <div className="flex animate-fade items-center gap-3.5 rounded-xl border border-dashed border-line-strong px-4 py-3.5">
                  <span className="grid size-10 shrink-0 place-items-center rounded-lg bg-accent-soft text-accent-fg">
                    <Clapperboard className="size-5" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="text-sm font-medium">No edited videos yet</p>
                    <p className="text-sm text-dim">
                      Trim and combine clips in the editor. The videos you export show up here.
                    </p>
                  </div>
                  <Button onClick={() => go("editor")}>Open the editor</Button>
                </div>
              ) : (
                <div className="grid animate-fade" style={grid}>
                  {edited.slice(0, columns).map((c) => (
                    <ClipCard key={c.id} clip={c} onOpen={open(edited.map((x) => x.id))} />
                  ))}
                </div>
              )}
            </section>
          </div>

          <aside className="glass flex min-w-0 flex-col divide-y divide-line rounded-xl border border-line bg-card">
            <ProjectsPanel />
            <StoragePanel />
            <SetupPanel />
          </aside>
        </div>
      </div>
    </div>
  );
}

function Header({
  title,
  count,
  action,
  children,
}: {
  title: string;
  count?: number;
  action?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="mb-3 flex min-h-8 flex-wrap items-center gap-x-3 gap-y-2">
      <h2 data-l="h2" className="text-base font-semibold">{title}</h2>
      {count !== undefined && count > 0 && (
        <span className="num -ml-1 rounded-sm bg-tint/7 px-1.5 text-xs leading-5 text-ink">{count}</span>
      )}
      {children}
      <div className="ml-auto">{action}</div>
    </div>
  );
}

function Dashed({ children }: { children: ReactNode }) {
  return <div className="rounded-xl border border-dashed border-line-strong">{children}</div>;
}

/** `blink`: the one moving thing on the page, the record light, and only while recording. */
const PILL: Record<Status["state"], { label: string; dot: string; blink?: boolean }> = {
  off: { label: "Off", dot: "bg-faint" },
  waiting: { label: "Standing by", dot: "bg-warn-dot" },
  starting: { label: "Starting", dot: "bg-warn-dot" },
  buffering: { label: "Live", dot: "bg-ok" },
  recording: { label: "Recording", dot: "bg-rec", blink: true },
  paused: { label: "Paused", dot: "bg-rec" },
  error: { label: "Problem", dot: "bg-rec" },
};

/** The colour of each state, for the ring around the status. */
const TONE: Record<Status["state"], string> = {
  off: "var(--faint)",
  waiting: "var(--warn-dot)",
  starting: "var(--warn-dot)",
  buffering: "var(--ok)",
  recording: "var(--rec)",
  paused: "var(--rec)",
  error: "var(--rec)",
};

function Hero() {
  const pushed = useApp((s) => s.status);
  const settings = useApp((s) => s.settings);
  const patch = useApp((s) => s.patchSettings);
  const go = useApp((s) => s.go);
  const live = useLive(1000);
  const elapsed = useRecordingClock(pushed);
  if (!pushed || !settings) return <HeroSkeleton />;
  const status: Status = { ...pushed, buffered: live?.status.buffered ?? pushed.buffered };
  const recording = status.recording !== null;
  const replay = settings.recording.replaySeconds;
  const filling = status.state === "buffering" || recording;
  const held = Math.min(replay, Math.floor(status.buffered));
  const title = {
    off: "Capture is off",
    waiting: status.message ? "Ready when you are" : "Waiting for a game",
    starting: "Starting capture",
    buffering: `Capturing ${status.target?.name ?? ""}`,
    recording: `Recording ${status.target?.name ?? ""}`,
    paused: "Recording paused",
    error: "Capture ran into a problem",
  }[status.state];
  const sub = {
    off: "Turn on background capture to save moments after they happen.",
    waiting:
      status.message ??
      "Start a game and the last moments are kept automatically, ready to save.",
    starting: "One moment.",
    buffering:
      held >= 1 ? `The last ${held} s can be saved at any time.` : "The replay is filling. You can save in a moment.",
    recording: status.recording
      ? `${bytes(live?.status.recording?.bytes ?? status.recording.bytes)} written. The replay keeps running.`
      : "",
    paused: "Nothing is written until you resume.",
    error: status.message ?? "",
  }[status.state];
  const pill = PILL[status.state];
  /** The game's name, set apart in the title when the title ends with it. */
  const game = status.state === "buffering" || status.state === "recording" ? status.target?.name : undefined;
  const buffer = filling
    ? `${held} s of ${replay} s ready`
    : { off: "Off", waiting: "Fills when a game starts", starting: "Starting…", error: "Stopped" }[
        status.state as "off" | "waiting" | "starting" | "error"
      ] ?? "";
  const showSave = status.state !== "off" && !(status.state === "error" && status.buffered < 1);
  const canSave = status.buffered >= 1 && !status.saving;
  /** Save is the loud main action only when it can save (or is saving), and capture works. */
  const loudSave = status.state !== "error" && (canSave || status.saving);

  return (
    <section
      data-l="hero"
      data-state={status.state}
      className={cn(
        "glass relative isolate overflow-hidden rounded-xl border bg-card transition-colors duration-200",
        recording ? "border-rec/45" : "border-line",
      )}
    >
      <div className="flex flex-wrap items-center gap-x-5 gap-y-4 p-5">
        <Orb status={status} elapsed={elapsed} />
        <div className="min-w-0 flex-1 basis-64">
          <span className="inline-flex h-5.5 items-center gap-1.5 rounded-full bg-tint/7 px-2.5 text-xs font-medium text-ink">
            <span
              className={cn(
                "size-2 rounded-full",
                pill.dot,
                pill.blink && !status.recording?.paused && "animate-pulse-dot motion-reduce:animate-none",
              )}
            />
            {pill.label}
          </span>
          <h1 className="mt-2 truncate text-2xl leading-8 font-semibold tracking-tight" title={title}>
            {game && title.endsWith(game) ? (
              <>
                <span data-l="verb">{title.slice(0, -game.length)}</span>
                {game}
              </>
            ) : (
              title
            )}
          </h1>
          <p className="mt-0.5 line-clamp-2 text-sm text-dim">{sub}</p>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          {status.state === "off" && (
            <Button
              size="lg"
              variant="primary"
              icon={<Power />}
              className={PRIMARY}
              onClick={() => void attempt("Could not turn capture on", () => api.setBackgroundCapture(true))}
            >
              Turn on capture
            </Button>
          )}
          {status.state === "error" && (
            <Button size="lg" variant="primary" icon={<RefreshCw />} className={PRIMARY} onClick={() => void api.retryCapture()}>
              Try again
            </Button>
          )}
          {showSave && (
            <Button
              size="lg"
              variant={loudSave ? "primary" : "secondary"}
              icon={status.saving ? <LoaderCircle className="animate-spin motion-reduce:animate-none" /> : <RotateCcw />}
              className={cn(
                "min-w-46",
                loudSave ? PRIMARY : QUIET,
                // Nothing to save yet: a quiet, dim button rather than a faded primary.
                !canSave && !status.saving && "text-dim disabled:opacity-100",
              )}
              disabled={!canSave}
              aria-busy={status.saving || undefined}
              onClick={() => void api.saveReplay()}
            >
              {status.saving ? (
                "Saving clip…"
              ) : (
                <span>
                  Save last <Count value={savable(status, replay)} /> s
                </span>
              )}
              <Key combo={settings.hotkeys.saveReplay} solid={loudSave} />
            </Button>
          )}
          {recording && (
            <IconButton
              label={status.recording?.paused ? "Resume" : "Pause"}
              size="lg"
              variant="secondary"
              className={QUIET}
              onClick={() => void attempt("Could not pause", api.togglePause)}
            >
              {status.recording?.paused ? <Play /> : <Pause />}
            </IconButton>
          )}
          <Button
            size="lg"
            data-l={recording ? "stop" : undefined}
            variant={recording ? "record" : "secondary"}
            className={recording ? undefined : QUIET}
            icon={
              recording ? (
                <Square fill="currentColor" className="!size-3.5" />
              ) : (
                <span className="size-2.5 rounded-full bg-rec" />
              )
            }
            onClick={() =>
              void attempt(recording ? "Could not stop recording" : "Could not start recording", () =>
                recording ? api.stopRecording() : api.startRecording(),
              )
            }
          >
            {recording ? "Stop" : "Start recording"}
            <Key combo={settings.hotkeys.toggleRecording} solid={recording} />
          </Button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-8 gap-y-3 border-t border-line px-5 py-3">
        <div className="flex items-center gap-3">
          <span className="text-xs font-medium text-dim">Replay length</span>
          <ReplayLength
            size="sm"
            value={replay}
            bufferMb={settings.storage.bufferMaxMb}
            kbps={status.session?.bitrateKbps}
            onChange={(v) =>
              patch((s) => {
                s.recording.replaySeconds = v;
              })
            }
          />
        </div>
        <div className="flex items-center gap-3">
          <span className="text-xs font-medium text-dim">Buffer</span>
          <Meter
            className="w-32 shrink-0"
            value={status.buffered / Math.max(1, replay)}
            tone={filling ? "ok" : "accent"}
          />
          <span className={cn("text-sm whitespace-nowrap tabular-nums", filling ? "font-medium text-ink" : "text-dim")}>
            {buffer}
          </span>
        </div>
        <Button variant="ghost" size="sm" icon={<Keyboard />} className="ml-auto" onClick={() => go("settings", "hotkeys")}>
          Hotkeys
        </Button>
      </div>
    </section>
  );
}

/** A whole number that counts to each new value, like a tape counter (see `useTween`). */
function Count({ value }: { value: number }) {
  return <span className="tabular-nums">{Math.round(useTween(value))}</span>;
}

/** The main button: the accent fill with a thin edge and top light, and no coloured shadow. The fill
 * stays plain so its text keeps the accent's contrast. `hero-primary` (styles.css) swaps the fill
 * when the accent matches the surface, such as black on a dark theme. */
export const PRIMARY =
  "hero-primary shadow-[inset_0_0_0_1px_var(--accent-edge),inset_0_1px_0_rgb(255_255_255/0.16)]";
/** The other buttons: a quiet see-through fill with no outline. */
export const QUIET = "border-transparent bg-tint/7 hover:bg-tint/12 active:bg-tint/9";

/** A hotkey shown as a small keycap inside the button it triggers, in the button's own colours.
 * On a solid button the cap is darker than the fill, so its light text keeps its contrast. */
export function Key({ combo, solid = false }: { combo: string; solid?: boolean }) {
  if (!combo) return null;
  return (
    <kbd
      className={cn(
        "ml-1 inline-flex h-5 items-center rounded-[5px] px-1.5 font-sans text-xs font-medium tabular-nums",
        solid ? "bg-black/22" : "bg-current/14",
      )}
    >
      {keyLabel(combo)}
    </kbd>
  );
}

function HeroSkeleton() {
  return (
    <section aria-hidden="true" className="overflow-hidden rounded-xl border border-line bg-card">
      {/* The same heights as the real card: a 122 px main row and a 55 px footer. */}
      <div className="flex h-[122px] items-center gap-5 px-5">
        <Skeleton className="size-18 rounded-full" />
        <div className="flex flex-1 flex-col">
          <Skeleton className="h-5.5 w-20 rounded-full" />
          <Skeleton className="mt-2 h-8 w-1/3" />
          <Skeleton className="mt-0.5 h-5 w-1/2" />
        </div>
        <Skeleton className="h-10 w-46 rounded-lg" />
        <Skeleton className="h-10 w-44 rounded-lg" />
      </div>
      <div className="h-[55px] border-t border-line" />
    </section>
  );
}

function StartupHint() {
  const settings = useApp((s) => s.settings);
  const patch = useApp((s) => s.patchSettings);
  if (!settings || settings.onboarded || settings.general.launchOnStartup) return null;
  const answer = (on: boolean) =>
    patch((s) => {
      s.onboarded = true;
      s.general.launchOnStartup = on;
    });
  return (
    <section className="glass flex items-center gap-3 rounded-xl border border-line bg-card py-2.5 pr-2.5 pl-4">
      <Power className="size-4 shrink-0 text-accent-fg" />
      <p className="min-w-0 flex-1 text-sm">
        Start Hindsight with Windows, so it is always ready?{" "}
        <span className="text-dim">It waits in the tray and captures nothing until a game runs.</span>
      </p>
      <Button variant="ghost" onClick={() => answer(false)}>
        Not now
      </Button>
      <Button variant="primary" onClick={() => answer(true)}>
        Start with Windows
      </Button>
    </section>
  );
}

function savable(status: Status, seconds: number) {
  const active = status.state === "buffering" || status.recording !== null;
  return active && status.buffered >= 1 ? Math.min(seconds, Math.floor(status.buffered)) : seconds;
}

/** The status ring: it fills as the replay buffer fills, with the saved time or the state inside. */
function Orb({ status, elapsed }: { status: Status; elapsed: number }) {
  const r = 33;
  const c = 2 * Math.PI * r;
  // While recording the ring is a still, full rec ring: the time inside is the recording's own,
  // so the ring must not track the replay buffer there.
  const fill =
    status.recording !== null ? 1 : Math.min(1, status.buffered / Math.max(1, status.replaySeconds));
  const color = TONE[status.state];
  const read = status.recording?.paused ? "paused" : status.state;
  const held = Math.floor(Math.min(status.buffered, status.replaySeconds));
  const time = (t: string) => (
    <span className={cn("font-semibold tabular-nums", t.length > 5 ? "text-xs" : "text-[15px]")}>{t}</span>
  );
  const inner = {
    off: <Power className="size-5 text-faint" />,
    waiting: <span className="block size-3 rounded-full bg-warn-dot" />,
    starting: <span className="block size-3 rounded-full bg-warn-dot" />,
    buffering: time(duration(held)),
    recording: time(duration(elapsed)),
    paused: <Pause className="size-5 text-rec" />,
    error: <TriangleAlert className="size-5 text-warn" />,
  }[status.state];
  return (
    <div aria-hidden="true" data-l="orb" className="relative grid size-18 shrink-0 place-items-center">
      <span
        className="absolute inset-[5px] rounded-full"
        style={{ background: `color-mix(in oklab, ${color} 11%, transparent)` }}
      />
      <svg viewBox="0 0 72 72" className="absolute inset-0 size-full -rotate-90">
        <circle cx="36" cy="36" r={r} fill="none" stroke="var(--line-strong)" strokeWidth="3" />
        <circle
          cx="36"
          cy="36"
          r={r}
          fill="none"
          opacity={fill > 0.005 ? 1 : 0}
          stroke={color}
          strokeWidth="3"
          strokeLinecap="round"
          strokeDasharray={`${c * fill} ${c}`}
          className="transition-[stroke-dasharray] duration-500"
        />
      </svg>
      <span className="relative grid place-items-center">{inner}</span>
      {/* Cutroom shows this readout in place of the ring (layouts.css); Classic keeps it hidden. */}
      <span data-l="orb-read" data-state={read} className="hidden">
        <span data-l="orb-cap">{READ[read]}</span>
        <span data-l="orb-time">
          {status.state === "buffering"
            ? duration(held)
            : status.recording !== null
              ? duration(elapsed)
              : "0:00"}
          {status.state === "buffering" && <small>/ {duration(status.replaySeconds)}</small>}
        </span>
      </span>
    </div>
  );
}

/** The caption over the Cutroom readout: what the big time means. */
const READ: Record<Status["state"], string> = {
  off: "Off",
  waiting: "Standby",
  starting: "Starting",
  buffering: "Replay",
  recording: "Rec",
  paused: "Paused",
  error: "Stopped",
};

function FirstRun() {
  const settings = useApp((s) => s.settings);
  return (
    <EmptyState icon={<Film />} title="Your clips will appear here">
      Play something, and press{" "}
      <Kbd className="mx-0.5 align-middle">{keyLabel(settings?.hotkeys.saveReplay ?? "")}</Kbd> right after a
      good moment. The last {settings?.recording.replaySeconds} seconds are saved without
      interrupting your game.
    </EmptyState>
  );
}

function PanelHeader({ icon, title, action }: { icon: ReactNode; title: string; action?: ReactNode }) {
  return (
    <div className="mb-2 flex h-7 items-center gap-2">
      <span className="text-dim [&_svg]:size-4">{icon}</span>
      <h2 className="text-sm font-semibold">{title}</h2>
      <div className="ml-auto">{action}</div>
    </div>
  );
}

function ProjectsPanel() {
  const go = useApp((s) => s.go);
  const { data: projects } = useProjects(3);
  return (
    <section className="p-4">
      <PanelHeader
        icon={<Clapperboard />}
        title="Editor projects"
        action={
          <Button
            variant="ghost"
            size="sm"
            icon={<Plus />}
            onClick={() =>
              void useEditor
                .getState()
                .newProject()
                .then(() => go("editor"))
            }
          >
            New
          </Button>
        }
      />
      {projects === undefined ? (
        <div className="flex flex-col">
          <ProjectCardSkeleton flat />
          <ProjectCardSkeleton flat />
        </div>
      ) : projects.length > 0 ? (
        <div className="flex animate-fade flex-col">
          {projects.map((p) => (
            <ProjectCard key={p.id} project={p} flat />
          ))}
        </div>
      ) : (
        <button
          type="button"
          onClick={() => go("editor")}
          className="-mx-2 flex w-[calc(100%+1rem)] animate-fade items-center gap-3 rounded-lg p-2 text-left transition-colors hover:bg-raised"
        >
          <span className="grid size-9 place-items-center rounded-md bg-accent-soft text-accent-fg">
            <Clapperboard className="size-4.5" />
          </span>
          <span>
            <span className="block text-sm font-medium">Open the editor</span>
            <span className="block text-xs text-dim">Trim, combine, and export</span>
          </span>
        </button>
      )}
    </section>
  );
}

function StoragePanel() {
  const { data } = useStorage();
  const go = useApp((s) => s.go);
  const tweenUsed = useTween(data?.library.totalBytes ?? 0, { from: 0 });
  const header = (
    <PanelHeader
      icon={<HardDrive />}
      title="Storage"
      action={
        <Button variant="ghost" size="sm" onClick={() => go("settings", "storage")}>
          Manage
        </Button>
      }
    />
  );
  if (!data) {
    return (
      <section aria-hidden="true" className="p-4">
        {header}
        <div className="flex h-[118px] flex-col gap-3">
          <div className="flex items-center gap-3.5">
            <Skeleton className="size-13 rounded-full" />
            <div className="flex flex-1 flex-col gap-2">
              <Skeleton className="h-4.5 w-2/3" />
              <Skeleton className="h-3 w-1/2" />
            </div>
          </div>
          <div className="grid grid-cols-3 gap-3">
            <Skeleton className="h-7" />
            <Skeleton className="h-7" />
            <Skeleton className="h-7" />
          </div>
        </div>
      </section>
    );
  }
  const used = data.library.totalBytes;
  const limit = data.limitBytes || data.diskFree + used;
  const share = used / Math.max(1, limit);
  const tone = share > 0.95 ? "rec" : share > 0.8 ? "warn" : "accent";
  const left = Math.max(0, limit - used);
  return (
    <section className="p-4">
      {header}
      <div className="animate-fade">
        <div className="flex items-center gap-3.5">
          <Ring value={share} tone={tone} />
          <div className="min-w-0">
            <p className="flex items-baseline gap-1.5">
              <span className="num text-lg font-semibold">{bytesLike(tweenUsed, used)}</span>
              <span className="truncate text-sm text-dim">
                {data.limitBytes ? `of ${bytes(data.limitBytes)}` : "used"}
              </span>
            </p>
            <p
              className={cn(
                "text-xs",
                tone === "rec" ? "text-rec" : tone === "warn" ? "text-warn" : "text-dim",
              )}
            >
              {data.limitBytes ? `${bytes(left)} left` : `${bytes(data.diskFree)} free on the drive`}
              {tone !== "accent" && " · almost full"}
            </p>
          </div>
        </div>
        <dl className="mt-3.5 grid grid-cols-3 gap-2 text-xs">
          <Stat label={plural(data.library.clipCount, "clip")} value={bytes(data.library.clipBytes)} />
          <Stat
            label={plural(data.library.recordingCount, "recording")}
            value={bytes(data.library.recordingBytes)}
          />
          <Stat label={plural(data.library.exportCount, "export")} value={bytes(data.library.exportBytes)} />
        </dl>
        <button
          type="button"
          onClick={() => void attempt("Could not open the folder", () => api.openPath(data.libraryDir))}
          className="mt-3 flex w-full items-center gap-2 truncate rounded-sm text-xs text-dim hover:text-ink"
          title={data.libraryDir}
        >
          <FolderOpen className="size-3.5 shrink-0" />
          <span className="truncate">{data.libraryDir}</span>
        </button>
      </div>
    </section>
  );
}

/** `n` bytes in the unit `bytes(target)` uses, so a count up to "41 GB" stays in GB the whole way. */
function bytesLike(n: number, target: number) {
  const [, unit = "B"] = bytes(target).split(" ");
  const scale = { B: 1, KB: 1e3, MB: 1e6, GB: 1e9, TB: 1e12 }[unit] ?? 1;
  const v = n / scale;
  return `${v < 10 && scale > 1 ? v.toFixed(1) : Math.round(v)} ${unit}`;
}

/** How full the library is, as a ring that turns amber and then red near the limit. */
function Ring({ value, tone }: { value: number; tone: "accent" | "warn" | "rec" }) {
  const r = 22;
  const c = 2 * Math.PI * r;
  const share = Math.min(1, Math.max(0, value));
  const stroke = { accent: "var(--accent-fg)", warn: "var(--warn)", rec: "var(--rec)" }[tone];
  return (
    <div className="relative size-13 shrink-0">
      <svg viewBox="0 0 52 52" className="size-full" aria-hidden="true">
        <circle cx="26" cy="26" r={r} fill="none" stroke="var(--line-strong)" strokeWidth="5" />
        <circle
          cx="26"
          cy="26"
          r={r}
          fill="none"
          opacity={share > 0.005 ? 1 : 0}
          stroke={stroke}
          strokeWidth="5"
          strokeLinecap="round"
          strokeDasharray={`${c * share} ${c}`}
          transform="rotate(-90 26 26)"
        />
      </svg>
      <span className="num absolute inset-0 grid place-items-center text-2xs font-medium">
        {Math.round(share * 100)}%
      </span>
    </div>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <dt className="truncate text-dim">{label}</dt>
      <dd className="num mt-0.5 font-medium">{value}</dd>
    </div>
  );
}

export function summary(s: Settings, status: Status | null) {
  const r = s.recording;
  const session = status?.session;
  const resolution = session
    ? `${session.width}×${session.height}`
    : r.resolution === 0
      ? "Source size"
      : `Up to ${resolutionLabel(r.resolution * 2, r.resolution)}`;
  return {
    source: {
      auto: "Active game",
      monitor: "Monitor",
      window: r.window?.title ?? "Window",
    }[r.mode],
    video: `${resolution}, ${r.fps} fps`,
    encoder: session?.encoder ?? (r.encoder === "auto" ? "Best hardware encoder" : r.encoder),
    bitrate: session ? bitrate(session.bitrateKbps) : r.autoBitrate ? "Automatic" : bitrate(r.bitrateKbps),
    audio:
      [s.audio.desktop && (s.audio.desktopSource === "game" ? "Game" : "Desktop"), s.audio.microphone && "Mic"]
        .filter(Boolean)
        .join(" + ") || "Off",
  };
}

function SetupPanel() {
  const settings = useApp((s) => s.settings);
  const status = useApp((s) => s.status);
  const go = useApp((s) => s.go);
  const info = useMemo(() => settings && summary(settings, status), [settings, status]);
  if (!settings || !info) return null;
  const preset = settings.recording.preset;
  return (
    <section className="p-4">
      <PanelHeader
        icon={<SlidersHorizontal />}
        title="Recording setup"
        action={
          <Button variant="ghost" size="sm" onClick={() => go("settings", "recording")}>
            Edit
          </Button>
        }
      />
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
        <Fact k="Mode" v={preset[0].toUpperCase() + preset.slice(1)} />
        <Fact k="Source" v={info.source} />
        <Fact k="Video" v={info.video} />
        <Fact k="Encoder" v={`${info.encoder}, ${info.bitrate}`} />
        <Fact k="Audio" v={info.audio} />
      </dl>
    </section>
  );
}

function Fact({ k, v }: { k: string; v: string }) {
  return (
    <>
      <dt className="text-dim">{k}</dt>
      <dd className="truncate text-right" title={v}>
        {v}
      </dd>
    </>
  );
}

import {
  ArrowRight,
  Clapperboard,
  Film,
  FolderOpen,
  HardDrive,
  Keyboard,
  Monitor,
  Pause,
  Play,
  Power,
  RotateCcw,
  SlidersHorizontal,
  Square,
  TriangleAlert,
} from "lucide-react";
import { useMemo, type ReactNode } from "react";
import { attempt, useApp } from "@/app/store";
import { describe, useRecordingClock } from "@/app/status";
import { Button, IconButton } from "@/components/ui/button";
import { Segmented } from "@/components/ui/form";
import { EmptyState, Kbd, Meter, SectionTitle, Skeleton } from "@/components/ui/misc";
import { useEditor } from "@/features/editor/model/store";
import { ClipCard, ClipCardSkeleton } from "@/features/library/ClipCard";
import { ProjectCard, ProjectCardSkeleton } from "@/features/editor/ProjectCard";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bitrate, bytes, duration, plural, resolutionLabel } from "@/lib/format";
import { useClips, useLive, useProjects, useSize, useStorage } from "@/lib/hooks";
import type { Settings, Status } from "@/lib/types";

const REPLAY = [15, 30, 60, 90, 120];

export function HomePage() {
  const go = useApp((s) => s.go);
  const openViewer = useApp((s) => s.openViewer);
  const { data: clips } = useClips({ kinds: ["clip", "import"], sort: "newest", limit: 12 });
  const { data: edited } = useClips({ kinds: ["export"], sort: "newest", limit: 4 });
  const { data: projects } = useProjects(3);
  const [ref, size] = useSize<HTMLDivElement>();
  const columns = Math.max(2, Math.floor((size.width + 14) / 236));
  const shown = (clips ?? []).slice(0, columns * 2);
  return (
    <div className="h-full overflow-y-auto px-7 pt-2 pb-6">
      <div className="mx-auto max-w-340">
        <Hero />
        <StartupHint />
        <div className="mt-6 grid grid-cols-[minmax(0,1fr)_288px] gap-7">
          <div className="min-w-0">
            <SectionTitle
              action={
                <Button variant="ghost" size="sm" onClick={() => go("clips")}>
                  All clips
                  <ArrowRight />
                </Button>
              }
            >
              Recent clips
            </SectionTitle>
            <div ref={ref}>
              {clips === undefined ? (
                <div
                  className="grid gap-3.5"
                  style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
                >
                  {Array.from({ length: columns * 2 }, (_, i) => (
                    <ClipCardSkeleton key={i} />
                  ))}
                </div>
              ) : clips.length === 0 ? (
                <div className="rounded-xl border border-dashed border-line-strong">
                  <FirstRun />
                </div>
              ) : (
                <div
                  className="grid animate-fade gap-3.5"
                  style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
                >
                  {shown.map((c) => (
                    <ClipCard
                      key={c.id}
                      clip={c}
                      onOpen={(clip) =>
                        openViewer(
                          clip.id,
                          shown.map((x) => x.id),
                        )
                      }
                    />
                  ))}
                </div>
              )}
            </div>

            {edited && edited.length > 0 && (
              <>
                <div className="mt-7">
                  <SectionTitle>Recently edited videos</SectionTitle>
                </div>
                <div
                  className="grid gap-3.5"
                  style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
                >
                  {edited.slice(0, columns).map((c) => (
                    <ClipCard
                      key={c.id}
                      clip={c}
                      onOpen={(clip) =>
                        openViewer(
                          clip.id,
                          edited.map((x) => x.id),
                        )
                      }
                    />
                  ))}
                </div>
              </>
            )}
          </div>

          <div className="flex min-w-0 flex-col gap-5">
            <section>
              <SectionTitle
                action={
                  <Button
                    variant="ghost"
                    size="sm"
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
              >
                Editor
              </SectionTitle>
              {projects === undefined ? (
                <div className="flex flex-col gap-2">
                  <ProjectCardSkeleton />
                  <ProjectCardSkeleton />
                </div>
              ) : projects.length > 0 ? (
                <div className="flex animate-fade flex-col gap-2">
                  {projects.map((p) => (
                    <ProjectCard key={p.id} project={p} />
                  ))}
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => go("editor")}
                  className="glass flex w-full animate-fade items-center gap-3 rounded-lg border border-line bg-card p-3 text-left transition-colors hover:border-line-strong hover:bg-raised"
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
            <StorageCard />
            <ConfigCard />
          </div>
        </div>
      </div>
    </div>
  );
}

function Hero() {
  const pushed = useApp((s) => s.status);
  const settings = useApp((s) => s.settings);
  const patch = useApp((s) => s.patchSettings);
  const go = useApp((s) => s.go);
  const live = useLive(1000);
  const elapsed = useRecordingClock(pushed);
  if (!pushed || !settings) return null;
  const status: Status = { ...pushed, buffered: live?.status.buffered ?? pushed.buffered };
  const d = describe(status);
  const recording = status.recording !== null;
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
    buffering: `The last ${duration(status.buffered)} can be saved at any time.`,
    recording: status.recording ? `${bytes(live?.status.recording?.bytes ?? status.recording.bytes)} written` : "",
    paused: "Nothing is written until you resume.",
    error: status.message ?? "",
  }[status.state];

  return (
    <section
      className={cn(
        "glass rounded-xl border bg-card p-5 transition-colors duration-200",
        recording ? "border-rec/45" : "border-line",
      )}
    >
      <div className="flex items-center gap-5">
        <Orb status={status} />
        <div className="min-w-0 flex-1">
          <h1 className="truncate text-xl font-semibold">{title}</h1>
          <p className="mt-0.5 flex items-center gap-1.5 text-sm text-dim">
            {d.tone === "bad" && <TriangleAlert className="size-4 shrink-0 text-warn" />}
            <span className="line-clamp-2">{sub}</span>
          </p>
        </div>

        {status.state === "off" && (
          <Button
            size="lg"
            onClick={() => void attempt("Could not turn capture on", () => api.setBackgroundCapture(true))}
          >
            Turn on
          </Button>
        )}
        {status.state === "error" && (
          <Button size="lg" onClick={() => void api.retryCapture()}>
            Try again
          </Button>
        )}

        <div className="flex items-center gap-2.5">
          <Button
            size="lg"
            variant="primary"
            icon={<RotateCcw />}
            className="min-w-40"
            disabled={status.buffered < 1 || status.saving}
            onClick={() => void api.saveReplay()}
          >
            Save last {savable(status, settings.recording.replaySeconds)} s
          </Button>
          {recording && (
            <IconButton
              label={status.recording?.paused ? "Resume" : "Pause"}
              size="lg"
              variant="secondary"
              onClick={() => void attempt("Could not pause", api.togglePause)}
            >
              {status.recording?.paused ? <Play /> : <Pause />}
            </IconButton>
          )}
          <Button
            size="lg"
            variant={recording ? "record" : "secondary"}
            className={recording ? "min-w-36" : undefined}
            icon={
              recording ? (
                <Square fill="currentColor" className="!size-3.5" />
              ) : (
                <span className="size-3 rounded-full bg-rec" />
              )
            }
            onClick={() =>
              void attempt(recording ? "Could not stop recording" : "Could not start recording", () =>
                recording ? api.stopRecording() : api.startRecording(),
              )
            }
          >
            {recording ? (
              <>
                Stop <span className="num">{duration(elapsed)}</span>
              </>
            ) : (
              "Start recording"
            )}
          </Button>
        </div>
      </div>

      <div className="mt-4.5 flex items-center gap-x-6 gap-y-3 border-t border-line pt-4">
        <div className="flex items-center gap-2.5">
          <span className="text-sm text-dim">Replay length</span>
          <Segmented
            label="Replay length"
            size="sm"
            value={settings.recording.replaySeconds}
            onChange={(v) =>
              patch((s) => {
                s.recording.replaySeconds = v;
              })
            }
            options={REPLAY.map((v) => ({ value: v, label: `${v} s` }))}
          />
        </div>
        <div className="min-w-24 flex-1">
          <Meter
            value={status.buffered / Math.max(1, settings.recording.replaySeconds)}
            tone={status.state === "buffering" || recording ? "ok" : "accent"}
          />
        </div>
        <button
          type="button"
          onClick={() => go("settings", "hotkeys")}
          className="flex items-center gap-3 rounded-md text-sm text-dim hover:text-ink"
        >
          <Hotkey label="Save" combo={settings.hotkeys.saveReplay} />
          <Hotkey label="Record" combo={settings.hotkeys.toggleRecording} />
        </button>
      </div>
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
    <section className="glass mt-3 flex items-center gap-3 rounded-xl border border-line bg-card py-2.5 pr-2.5 pl-4">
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

function Hotkey({ label, combo }: { label: string; combo: string }) {
  if (!combo) return null;
  return (
    <span className="flex items-center gap-1.5">
      {label}
      <Kbd>{combo}</Kbd>
    </span>
  );
}

function Orb({ status }: { status: Status }) {
  const r = 22;
  const c = 2 * Math.PI * r;
  const fill = Math.min(1, status.buffered / Math.max(1, status.replaySeconds));
  const recording = status.recording !== null;
  const color = {
    off: "var(--faint)",
    waiting: "var(--warn-dot)",
    starting: "var(--warn-dot)",
    buffering: "var(--ok)",
    recording: "var(--rec)",
    paused: "var(--rec)",
    error: "var(--rec)",
  }[status.state];
  return (
    <svg viewBox="0 0 56 56" className="size-14 shrink-0" aria-hidden="true">
      <circle cx="28" cy="28" r={r} fill="none" stroke="var(--line-strong)" strokeWidth="4" />
      <circle
        cx="28"
        cy="28"
        r={r}
        fill="none"
        opacity={fill > 0.005 ? 1 : 0}
        stroke={color}
        strokeWidth="4"
        strokeLinecap="round"
        strokeDasharray={`${c * fill} ${c}`}
        transform="rotate(-90 28 28)"
      />
      <circle
        cx="28"
        cy="28"
        r="8"
        fill={color}
        className={cn(recording && !status.recording?.paused && "animate-pulse-dot")}
      />
    </svg>
  );
}

function FirstRun() {
  const settings = useApp((s) => s.settings);
  return (
    <EmptyState icon={<Film />} title="Your clips will appear here">
      Play something, and press{" "}
      <Kbd className="mx-0.5 align-middle">{settings?.hotkeys.saveReplay ?? ""}</Kbd> right after a
      good moment. The last {settings?.recording.replaySeconds} seconds are saved without
      interrupting your game.
    </EmptyState>
  );
}

function StorageCard() {
  const { data } = useStorage();
  const go = useApp((s) => s.go);
  const title = (
    <SectionTitle
      action={
        <Button variant="ghost" size="sm" onClick={() => go("settings", "storage")}>
          Manage
        </Button>
      }
    >
      Storage
    </SectionTitle>
  );
  if (!data) {
    return (
      <section aria-hidden="true">
        {title}
        <div className="flex h-[137px] flex-col gap-3 rounded-xl border border-line bg-card p-3.5">
          <Skeleton className="h-4.5 w-1/3" />
          <Skeleton className="h-1.5 w-full rounded-full" />
          <div className="mt-1 grid grid-cols-3 gap-3">
            <Skeleton className="h-6" />
            <Skeleton className="h-6" />
            <Skeleton className="h-6" />
          </div>
          <Skeleton className="mt-auto h-2.5 w-1/2" />
        </div>
      </section>
    );
  }
  const used = data.library.totalBytes;
  const limit = data.limitBytes || data.diskFree + used;
  const share = used / Math.max(1, limit);
  return (
    <section>
      {title}
      <div className="glass animate-fade rounded-xl border border-line bg-card p-3.5">
        <div className="flex items-baseline justify-between">
          <span className="num text-lg font-medium">{bytes(used)}</span>
          <span className="text-xs text-dim">
            {data.limitBytes ? `of ${bytes(data.limitBytes)}` : `${bytes(data.diskFree)} free`}
          </span>
        </div>
        <Meter className="mt-2" value={share} tone={share > 0.9 ? "warn" : "accent"} />
        <dl className="mt-3 grid grid-cols-3 gap-2 text-xs">
          <Stat label={plural(data.library.clipCount, "clip")} value={bytes(data.library.clipBytes)} />
          <Stat
            label={plural(data.library.recordingCount, "recording")}
            value={bytes(data.library.recordingBytes)}
          />
          <Stat
            label={plural(data.library.exportCount, "export")}
            value={bytes(data.library.exportBytes)}
          />
        </dl>
        <button
          type="button"
          onClick={() => void attempt("Could not open the folder", () => api.openPath(data.libraryDir))}
          className="mt-3 flex w-full items-center gap-2 truncate text-xs text-faint hover:text-ink"
          title={data.libraryDir}
        >
          <FolderOpen className="size-3.5 shrink-0" />
          <span className="truncate">{data.libraryDir}</span>
        </button>
      </div>
    </section>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-faint">{label}</dt>
      <dd className="num mt-0.5 text-dim">{value}</dd>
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
    video: `${resolution}, ${r.fps} FPS`,
    encoder: session?.encoder ?? (r.encoder === "auto" ? "Best hardware encoder" : r.encoder),
    bitrate: session ? bitrate(session.bitrateKbps) : r.autoBitrate ? "Automatic" : bitrate(r.bitrateKbps),
    audio:
      [s.audio.desktop && (s.audio.desktopSource === "game" ? "Game" : "Desktop"), s.audio.microphone && "Mic"]
        .filter(Boolean)
        .join(" + ") || "Off",
  };
}

function ConfigCard() {
  const settings = useApp((s) => s.settings);
  const status = useApp((s) => s.status);
  const go = useApp((s) => s.go);
  const info = useMemo(() => settings && summary(settings, status), [settings, status]);
  if (!settings || !info) return null;
  const preset = settings.recording.preset;
  return (
    <section>
      <SectionTitle
        action={
          <Button variant="ghost" size="sm" onClick={() => go("settings", "recording")}>
            Change
          </Button>
        }
      >
        Recording setup
      </SectionTitle>
      <dl className="glass grid grid-cols-2 gap-x-4 gap-y-3 rounded-xl border border-line bg-card p-3.5">
        <Fact icon={<SlidersHorizontal />} k="Mode" v={preset[0].toUpperCase() + preset.slice(1)} />
        <Fact icon={<Monitor />} k="Source" v={info.source} />
        <Fact icon={<Film />} k="Video" v={info.video} />
        <Fact icon={<Keyboard />} k="Audio" v={info.audio} />
        <Fact icon={<HardDrive />} k="Encoder" v={`${info.encoder}, ${info.bitrate}`} wide />
      </dl>
    </section>
  );
}

function Fact({ icon, k, v, wide }: { icon: ReactNode; k: string; v: string; wide?: boolean }) {
  return (
    <div className={cn("min-w-0", wide && "col-span-2")}>
      <dt className="flex items-center gap-1.5 text-xs text-faint [&_svg]:size-3.5 [&_svg]:shrink-0">
        {icon}
        {k}
      </dt>
      <dd className="mt-0.5 truncate text-sm" title={v}>
        {v}
      </dd>
    </div>
  );
}

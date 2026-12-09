import { Clapperboard, Ellipsis, FolderOpen, Pause, Play, Square, Trash2, Video } from "lucide-react";
import { useMemo, useState } from "react";
import { attempt, useApp } from "@/app/store";
import { useRecordingClock } from "@/app/status";
import { Button, IconButton } from "@/components/ui/button";
import { SearchInput } from "@/components/ui/form";
import { Menu } from "@/components/ui/menu";
import { Badge, EmptyState, Kbd, Skeleton } from "@/components/ui/misc";
import { Thumb } from "@/features/library/ClipCard";
import { clipMenu, deleteClips, editClips, effectiveDuration } from "@/features/library/actions";
import { api } from "@/lib/api";
import { bytes, duration, fpsLabel, fullDate, plural, relativeDate, resolutionLabel } from "@/lib/format";
import { useClips, useDebounced, useLive } from "@/lib/hooks";
import type { Clip } from "@/lib/types";

export function RecordingsPage() {
  const [search, setSearch] = useState("");
  const term = useDebounced(search, 150);
  const openViewer = useApp((s) => s.openViewer);
  const status = useApp((s) => s.status);
  const { data, isPending } = useClips({ kinds: ["recording"], sort: "newest", search: term });
  const list = useMemo(
    () => (data ?? []).filter((c) => c.path !== status?.recording?.path),
    [data, status?.recording?.path],
  );
  const total = list.reduce((n, c) => n + c.size, 0);
  return (
    <div className="flex h-full flex-col">
      <ControlBar />
      <div className="flex items-center gap-3 px-6 pt-5 pb-3">
        <SearchInput
          value={search}
          onChange={setSearch}
          placeholder="Search recordings"
          className="w-60"
        />
        <span className="text-sm text-faint">
          {data && `${plural(list.length, "recording")}${total ? `, ${bytes(total)}` : ""}`}
        </span>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-6">
        {isPending ? (
          <ul aria-hidden="true" className="flex flex-col gap-1.5">
            {Array.from({ length: 5 }, (_, i) => (
              <li key={i} className="flex items-center gap-4 rounded-lg border border-line bg-card p-2 pr-3">
                <Skeleton className="aspect-video w-36 shrink-0" />
                <div className="flex flex-1 flex-col gap-2.5">
                  <Skeleton className="h-3.5 w-2/5" />
                  <Skeleton className="h-3 w-1/4" />
                </div>
              </li>
            ))}
          </ul>
        ) : list.length === 0 ? (
          <EmptyState icon={<Video />} title={term ? "Nothing matches" : "No recordings yet"}>
            {term
              ? "No recordings match your search."
              : "Recordings are full sessions you start and stop yourself. Replay clips are in My Clips."}
          </EmptyState>
        ) : (
          <ul className="flex flex-col gap-1.5">
            {list.map((c) => (
              <RecordingRow
                key={c.id}
                clip={c}
                onOpen={() =>
                  openViewer(
                    c.id,
                    list.map((x) => x.id),
                  )
                }
              />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function ControlBar() {
  const status = useApp((s) => s.status);
  const combo = useApp((s) => s.settings?.hotkeys.toggleRecording ?? "");
  const go = useApp((s) => s.go);
  const elapsed = useRecordingClock(status);
  const live = useLive(1000);
  if (!status) return null;
  const rec = status.recording;
  return (
    <section className="flex items-center gap-4 border-b border-line px-6 pt-1 pb-4">
      <Button
        size="lg"
        variant={rec ? "record" : "primary"}
        icon={
          rec ? (
            <Square fill="currentColor" className="!size-3.5" />
          ) : (
            <span className="size-3 rounded-full bg-current" />
          )
        }
        onClick={() =>
          void attempt(rec ? "Could not stop recording" : "Could not start recording", () =>
            rec ? api.stopRecording() : api.startRecording(),
          )
        }
      >
        {rec ? "Stop recording" : "Start recording"}
      </Button>
      {rec && (
        <IconButton
          label={rec.paused ? "Resume" : "Pause"}
          size="lg"
          variant="secondary"
          onClick={() => void attempt("Could not pause", api.togglePause)}
        >
          {rec.paused ? <Play /> : <Pause />}
        </IconButton>
      )}
      <div className="min-w-0 flex-1">
        {rec ? (
          <>
            <p className="num text-xl font-medium">
              {duration(elapsed)}
              {rec.paused && <span className="ml-2 font-sans text-sm text-warn">Paused</span>}
            </p>
            <p className="truncate text-sm text-dim">
              {status.target?.name} · {bytes(live?.status.recording?.bytes ?? rec.bytes)}
            </p>
          </>
        ) : (
          <p className="text-sm text-dim">
            Records until you stop it.
            {combo && (
              <>
                {" "}
                Press <Kbd className="mx-0.5 align-middle">{combo}</Kbd> to start and stop from inside a
                game.
              </>
            )}
          </p>
        )}
      </div>
      <Button variant="ghost" onClick={() => go("settings", "recording")}>
        Recording settings
      </Button>
    </section>
  );
}

function RecordingRow({ clip, onOpen }: { clip: Clip; onOpen: () => void }) {
  return (
    <li
      className="glass group flex items-center gap-4 rounded-lg border border-line bg-card p-2 pr-3 transition-colors hover:border-line-strong hover:bg-raised"
      onClick={onOpen}
    >
      <Thumb clip={clip} className="w-36 shrink-0 rounded-md" />
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium">{clip.name}</p>
        <p className="mt-0.5 flex items-center gap-2 text-sm text-dim">
          {clip.game && <Badge tone="accent">{clip.game}</Badge>}
          <span title={fullDate(clip.createdAt)}>{relativeDate(clip.createdAt)}</span>
          {clip.missing && <Badge tone="warn">File missing</Badge>}
        </p>
      </div>
      <dl className="num hidden shrink-0 gap-6 text-right text-sm lg:flex">
        <div className="w-16">{duration(effectiveDuration(clip))}</div>
        <div className="w-28 text-dim">
          {[resolutionLabel(clip.width, clip.height), fpsLabel(clip.fps)].filter(Boolean).join(" ")}
        </div>
        <div className="w-18 text-dim">{bytes(clip.size)}</div>
      </dl>
      <div className="flex shrink-0" onClick={(e) => e.stopPropagation()}>
        <IconButton label="Edit" disabled={clip.missing} onClick={() => void editClips([clip])}>
          <Clapperboard />
        </IconButton>
        <IconButton
          label="Show in folder"
          disabled={clip.missing}
          onClick={() => void attempt("Could not open the folder", () => api.revealClip(clip.id))}
        >
          <FolderOpen />
        </IconButton>
        <IconButton
          label={clip.kind === "import" ? "Remove from library" : "Move to Recycle Bin"}
          className="hover:bg-rec-soft hover:text-rec"
          onClick={() => void deleteClips([clip])}
        >
          <Trash2 />
        </IconButton>
        <Menu items={clipMenu(clip, onOpen)}>
          <IconButton label="More">
            <Ellipsis />
          </IconButton>
        </Menu>
      </div>
    </li>
  );
}

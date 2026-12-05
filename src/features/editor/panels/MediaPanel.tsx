import { open as openFiles } from "@tauri-apps/plugin-dialog";
import { Import, Music, Plus, Type } from "lucide-react";
import { useState, type PointerEvent } from "react";
import { attempt } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { SearchInput, Segmented, Select } from "@/components/ui/form";
import { EmptyState } from "@/components/ui/misc";
import { effectiveDuration, importVideos } from "@/features/library/actions";
import { Thumb } from "@/features/library/ClipCard";
import { api } from "@/lib/api";
import { duration, fileName, relativeDate } from "@/lib/format";
import { useClips, useDebounced, useStats } from "@/lib/hooks";
import type { Clip, ClipKind } from "@/lib/types";
import { useEditor, usePlayback } from "../model/store";

const AUDIO = ["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac", "wma", "mp4"];

export function MediaPanel() {
  const [tab, setTab] = useState<"clips" | "text" | "music">("clips");
  return (
    <aside className="flex h-full w-full flex-col border-r border-line panel-fill">
      <div className="p-3 pb-2">
        <Segmented
          label="Media"
          className="w-full"
          value={tab}
          onChange={setTab}
          options={[
            { value: "clips", label: "Clips" },
            { value: "text", label: "Text" },
            { value: "music", label: "Music" },
          ]}
        />
      </div>
      {tab === "clips" && <ClipsTab />}
      {tab === "text" && <TextTab />}
      {tab === "music" && <MusicTab />}
    </aside>
  );
}

function ClipsTab() {
  const [search, setSearch] = useState("");
  const [kind, setKind] = useState<"all" | ClipKind>("all");
  const term = useDebounced(search, 150);
  const { data: stats } = useStats();
  const [game, setGame] = useState("all");
  const { data } = useClips({
    kinds: kind === "all" ? [] : [kind],
    search: term,
    game: game === "all" ? null : game,
    sort: "newest",
    limit: 300,
  });
  const clips = (data ?? []).filter((c) => !c.missing && c.durationMs > 100);
  return (
    <>
      <div className="flex flex-col gap-2 px-3 pb-2">
        <div className="flex gap-2">
          <SearchInput value={search} onChange={setSearch} placeholder="Search" className="flex-1" />
          <IconButton label="Import videos" variant="secondary" onClick={() => void importVideos()}>
            <Import />
          </IconButton>
        </div>
        <div className="flex gap-2">
          <Select
            label="Type"
            className="min-w-0 flex-1"
            value={kind}
            onChange={setKind}
            options={[
              { value: "all", label: "All types" },
              { value: "clip", label: "Clips" },
              { value: "recording", label: "Recordings" },
              { value: "import", label: "Imported" },
              { value: "export", label: "Exported" },
            ]}
          />
          <Select
            label="Game"
            className="min-w-0 flex-1"
            value={game}
            onChange={setGame}
            options={[
              { value: "all", label: "All games" },
              ...(stats?.games ?? []).map((g) => ({ value: g, label: g })),
            ]}
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
        {clips.length === 0 ? (
          <p className="px-4 pt-10 text-center text-sm text-faint">No clips to show.</p>
        ) : (
          <ul className="grid grid-cols-2 gap-2">
            {clips.map((c) => (
              <MediaItem key={c.id} clip={c} />
            ))}
          </ul>
        )}
      </div>
    </>
  );
}

function MediaItem({ clip }: { clip: Clip }) {
  const add = () =>
    void attempt("Could not add the clip", () => useEditor.getState().addFromLibrary([clip]));
  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    const from = { x: e.clientX, y: e.clientY };
    const move = (ev: globalThis.PointerEvent) => {
      if (Math.hypot(ev.clientX - from.x, ev.clientY - from.y) < 6) return;
      stop();
      useEditor.getState().setDrag({ clips: [clip], x: ev.clientX, y: ev.clientY });
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
  };
  return (
    <li
      className="group relative overflow-hidden rounded-md border border-line bg-card transition-colors hover:border-line-strong"
      onPointerDown={onPointerDown}
      onDoubleClick={add}
      title={`${clip.name}\nDrag to the timeline, or double-click to add`}
    >
      <Thumb clip={clip} />
      <span className="num pointer-events-none absolute top-1 right-1 rounded-sm bg-black/75 px-1 text-2xs text-white">
        {duration(effectiveDuration(clip))}
      </span>
      <button
        type="button"
        aria-label={`Add ${clip.name} to the timeline`}
        onClick={add}
        className="absolute top-1 left-1 grid size-6 place-items-center rounded-md accent-fill opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
      >
        <Plus className="size-4" />
      </button>
      <div className="px-2 py-1.5">
        <p className="truncate text-xs">{clip.name}</p>
        <p className="truncate text-2xs text-faint">{relativeDate(clip.createdAt)}</p>
      </div>
    </li>
  );
}

function TextTab() {
  const addText = useEditor((s) => s.addText);
  const texts = useEditor((s) => s.doc.texts);
  const select = useEditor((s) => s.select);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-3">
      <Button icon={<Type />} onClick={() => addText(usePlayback.getState().time)}>
        Add text at playhead
      </Button>
      {texts.length === 0 ? (
        <p className="px-4 pt-6 text-center text-sm text-faint">
          Captions and titles. Drag them around in the preview.
        </p>
      ) : (
        <ul className="flex flex-col gap-1">
          {texts.map((t) => (
            <li key={t.id}>
              <button
                type="button"
                onClick={() => select({ kind: "text", id: t.id })}
                className="flex h-9 w-full items-center gap-2.5 rounded-md border border-line bg-card px-2.5 text-left text-sm hover:bg-raised"
              >
                <Type className="size-3.5 shrink-0 text-faint" />
                <span className="min-w-0 flex-1 truncate">{t.text || "Empty text"}</span>
                <span className="num text-2xs text-faint">{duration(t.start)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function MusicTab() {
  const music = useEditor((s) => s.doc.music);
  const select = useEditor((s) => s.select);
  const add = async () => {
    const picked = await attempt("Could not open the file picker", () =>
      openFiles({
        multiple: false,
        title: "Add music",
        filters: [{ name: "Audio", extensions: AUDIO }],
      }),
    );
    if (!picked) return;
    await attempt("Could not add the music", () =>
      useEditor.getState().addMusic(picked, usePlayback.getState().time),
    );
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-3">
      <Button icon={<Music />} onClick={() => void add()}>
        Add music file
      </Button>
      {music.length === 0 ? (
        <EmptyState icon={<Music />} title="No music yet">
          Add an audio file and it plays under your clips. Shorter tracks loop.
        </EmptyState>
      ) : (
        <ul className="flex flex-col gap-1">
          {music.map((m) => (
            <li key={m.id} className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => select({ kind: "music", id: m.id })}
                title={m.path}
                className="flex h-9 min-w-0 flex-1 items-center gap-2.5 rounded-md border border-line bg-card px-2.5 text-left text-sm hover:bg-raised"
              >
                <Music className="size-3.5 shrink-0 text-faint" />
                <span className="min-w-0 flex-1 truncate">{m.name || fileName(m.path)}</span>
                <span className="num text-2xs text-faint">{duration(m.sourceDuration)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function DragGhost() {
  const drag = useEditor((s) => s.drag);
  if (!drag) return null;
  return (
    <div
      className="pointer-events-none fixed z-80 w-40 overflow-hidden rounded-md border border-accent-fg bg-card opacity-90 shadow-xl shadow-shade/60"
      style={{ left: drag.x + 10, top: drag.y + 10 }}
    >
      <Thumb clip={drag.clips[0]} preview={false} />
      <p className="truncate px-2 py-1 text-xs">{drag.clips[0].name}</p>
    </div>
  );
}

export const revealSource = (path: string) =>
  attempt("Could not open the folder", () => api.revealPath(path));

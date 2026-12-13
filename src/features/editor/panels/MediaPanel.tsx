import { open as openFiles } from "@tauri-apps/plugin-dialog";
import { Film, ImageIcon, Import, Music, Plus, SearchX, Type } from "lucide-react";
import { useState, type PointerEvent, type ReactNode } from "react";
import { attempt } from "@/app/store";
import { Button } from "@/components/ui/button";
import { SearchInput, Segmented, Select } from "@/components/ui/form";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { cn } from "@/lib/cn";
import { effectiveDuration, importVideos } from "@/features/library/actions";
import { Thumb } from "@/features/library/ClipCard";
import { api } from "@/lib/api";
import { duration, fileName, relativeDate } from "@/lib/format";
import { useClips, useDebounced, useStats } from "@/lib/hooks";
import type { Clip, ClipKind } from "@/lib/types";
import { pickPictures } from "../model/add";
import { useEditor, usePlayback } from "../model/store";

const AUDIO = ["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac", "wma", "mp4"];

type Tab = "clips" | "text" | "images" | "music";
// Editor rework: Kyrie. The chosen tab survives switching projects and remounts.
let lastTab: Tab = "clips";

export function MediaPanel() {
  const [tab, setTabState] = useState<Tab>(lastTab);
  const setTab = (t: Tab) => {
    lastTab = t;
    setTabState(t);
  };
  const texts = useEditor((s) => s.doc.texts.length);
  const music = useEditor((s) => s.doc.music.length);
  const images = useEditor((s) => s.doc.images.length);
  return (
    <aside className="flex h-full w-full flex-col border-r border-line panel-fill">
      <div className="p-3 pb-2.5">
        <Segmented
          label="Media"
          className="w-full"
          value={tab}
          onChange={setTab}
          options={[
            { value: "clips", label: <TabLabel icon={<Film />} text="Clips" /> },
            { value: "text", label: <TabLabel icon={<Type />} text="Text" count={texts} /> },
            { value: "images", label: <TabLabel icon={<ImageIcon />} text="Images" count={images} /> },
            { value: "music", label: <TabLabel icon={<Music />} text="Music" count={music} /> },
          ]}
        />
      </div>
      {tab === "clips" && <ClipsTab />}
      {tab === "text" && <TextTab />}
      {tab === "images" && <ImagesTab />}
      {tab === "music" && <MusicTab />}
    </aside>
  );
}

function TabLabel({ icon, text, count }: { icon: ReactNode; text: string; count?: number }) {
  return (
    <>
      {icon}
      <span>{text}</span>
      {!!count && <span className="num text-2xs text-dim">{count}</span>}
    </>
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
  const filtered = search.trim() !== "" || kind !== "all" || game !== "all";
  const games = stats?.games ?? [];
  const clear = () => {
    setSearch("");
    setKind("all");
    setGame("all");
  };
  return (
    <>
      <div className="flex flex-col gap-2 px-3 pb-2">
        <div className="flex gap-2">
          <SearchInput value={search} onChange={setSearch} placeholder="Search clips" className="min-w-0 flex-1" />
          <Button variant="secondary" icon={<Import />} onClick={() => void importVideos()}>
            Import
          </Button>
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
          {games.length > 1 && (
            <Select
              label="Game"
              className="min-w-0 flex-1"
              value={game}
              onChange={setGame}
              options={[{ value: "all", label: "All games" }, ...games.map((g) => ({ value: g, label: g }))]}
            />
          )}
        </div>
        {clips.length > 0 && (
          <p className="flex items-center justify-between gap-2 text-xs text-dim">
            <span className="truncate">Drag to the timeline, or press + to add.</span>
            {filtered && (
              <button type="button" onClick={clear} className="shrink-0 text-accent-fg hover:underline">
                Clear filters
              </button>
            )}
          </p>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
        {data === undefined ? (
          <ul aria-hidden="true" className="grid grid-cols-[repeat(auto-fill,minmax(112px,1fr))] gap-2">
            {Array.from({ length: 6 }, (_, i) => (
              <li key={i} className="overflow-hidden rounded-md border border-line bg-card">
                <Skeleton className="aspect-video rounded-none" />
                <div className="flex flex-col gap-1.5 px-2 py-2">
                  <Skeleton className="h-3 w-3/4" />
                  <Skeleton className="h-2.5 w-1/2" />
                </div>
              </li>
            ))}
          </ul>
        ) : clips.length === 0 ? (
          filtered ? (
            <EmptyState
              icon={<SearchX />}
              title="Nothing matches"
              action={
                <Button size="sm" variant="secondary" onClick={clear}>
                  Clear filters
                </Button>
              }
            >
              Try another word, type or game.
            </EmptyState>
          ) : (
            <EmptyState
              icon={<Film />}
              title="No clips yet"
              action={
                <Button size="sm" variant="primary" icon={<Import />} onClick={() => void importVideos()}>
                  Import videos
                </Button>
              }
            >
              Save a replay while you play, or import a video file to start editing.
            </EmptyState>
          )
        ) : (
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(112px,1fr))] gap-2">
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
      className="group relative cursor-grab overflow-hidden rounded-md border border-line bg-card transition-colors hover:border-line-strong active:cursor-grabbing"
      onPointerDown={onPointerDown}
      onDoubleClick={add}
      title={`${clip.name}\nDrag to the timeline, or double-click to add`}
    >
      <div className="relative">
        <Thumb clip={clip} />
        <span className="num pointer-events-none absolute bottom-1 left-1 rounded-sm bg-black/75 px-1 text-2xs text-white">
          {duration(effectiveDuration(clip))}
        </span>
        <button
          type="button"
          aria-label={`Add ${clip.name} to the timeline`}
          title="Add to the timeline"
          onClick={add}
          className={cn(
            "absolute right-1 bottom-1 grid size-6 place-items-center rounded-md bg-black/70 text-white transition-colors",
            "group-hover:bg-accent group-hover:text-accent-ink hover:brightness-110 focus-visible:bg-accent focus-visible:text-accent-ink",
          )}
        >
          <Plus className="size-4" strokeWidth={2.5} />
        </button>
      </div>
      <div className="px-2 py-1.5">
        <p className="truncate text-xs font-medium">{clip.name}</p>
        <p className="truncate text-2xs text-dim">{relativeDate(clip.createdAt)}</p>
      </div>
    </li>
  );
}

function TextTab() {
  const addText = useEditor((s) => s.addText);
  const texts = useEditor((s) => s.doc.texts);
  const select = useEditor((s) => s.select);
  const selected = useEditor((s) => (s.selection?.kind === "text" ? s.selection.id : null));
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-3">
      <Button variant="primary" icon={<Type />} onClick={() => addText(usePlayback.getState().time)}>
        Add text at playhead
      </Button>
      {texts.length === 0 ? (
        <EmptyState icon={<Type />} title="No text yet">
          Add a title or caption, then drag it into place in the preview.
        </EmptyState>
      ) : (
        <ItemList>
          {texts.map((t) => (
            <Item
              key={t.id}
              icon={<Type />}
              chosen={selected === t.id}
              onClick={() => select({ kind: "text", id: t.id })}
              meta={duration(t.start)}
            >
              {t.text || "Empty text"}
            </Item>
          ))}
        </ItemList>
      )}
    </div>
  );
}

function ImagesTab() {
  const images = useEditor((s) => s.doc.images);
  const select = useEditor((s) => s.select);
  const selected = useEditor((s) => (s.selection?.kind === "image" ? s.selection.id : null));
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-3">
      <Button variant="primary" icon={<ImageIcon />} onClick={() => void pickPictures()}>
        Add picture or GIF
      </Button>
      {images.length === 0 ? (
        <EmptyState icon={<ImageIcon />} title="No pictures yet">
          GIFs, animated WebP and PNG play and loop over your clips. You can also drop them from Explorer onto
          the preview.
        </EmptyState>
      ) : (
        <ItemList>
          {images.map((i) => (
            <Item
              key={i.id}
              icon={<ImageIcon />}
              chosen={selected === i.id}
              title={i.path}
              onClick={() => select({ kind: "image", id: i.id })}
              meta={i.animated ? "Animated" : "Still"}
            >
              {i.name || fileName(i.path)}
            </Item>
          ))}
        </ItemList>
      )}
    </div>
  );
}

function MusicTab() {
  const music = useEditor((s) => s.doc.music);
  const select = useEditor((s) => s.select);
  const selected = useEditor((s) => (s.selection?.kind === "music" ? s.selection.id : null));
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
      <Button variant="primary" icon={<Music />} onClick={() => void add()}>
        Add music file
      </Button>
      {music.length === 0 ? (
        <EmptyState icon={<Music />} title="No music yet">
          Add an audio file and it plays under your clips. Shorter tracks loop.
        </EmptyState>
      ) : (
        <ItemList>
          {music.map((m) => (
            <Item
              key={m.id}
              icon={<Music />}
              chosen={selected === m.id}
              title={m.path}
              onClick={() => select({ kind: "music", id: m.id })}
              meta={duration(m.sourceDuration)}
            >
              {m.name || fileName(m.path)}
            </Item>
          ))}
        </ItemList>
      )}
    </div>
  );
}

function ItemList({ children }: { children: ReactNode }) {
  return (
    <div>
      <p className="mb-1.5 text-xs text-dim">In this project. Click one to edit it.</p>
      <ul className="flex flex-col gap-1">{children}</ul>
    </div>
  );
}

function Item({
  icon,
  chosen,
  title,
  meta,
  onClick,
  children,
}: {
  icon: ReactNode;
  chosen: boolean;
  title?: string;
  meta: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <li>
      <button
        type="button"
        onClick={onClick}
        title={title}
        aria-current={chosen || undefined}
        className={cn(
          "flex h-9 w-full items-center gap-2.5 rounded-md border px-2.5 text-left text-sm transition-colors [&_svg]:size-3.5 [&_svg]:shrink-0",
          chosen ? "border-accent-fg bg-accent-soft" : "border-line bg-card hover:bg-hover",
        )}
      >
        <span className={cn("contents", chosen ? "text-accent-fg" : "text-dim")}>{icon}</span>
        <span className="min-w-0 flex-1 truncate">{children}</span>
        <span className="num text-2xs text-dim">{meta}</span>
      </button>
    </li>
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

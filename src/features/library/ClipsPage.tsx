import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ArrowDownUp,
  Clapperboard,
  Ellipsis,
  Film,
  FolderPlus,
  Gamepad2,
  Import,
  Plus,
  Star,
  Trash2,
  X,
  Minimize2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState, type MouseEvent, type ReactNode } from "react";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { confirm, prompt } from "@/components/ui/dialog";
import { SearchInput, Select } from "@/components/ui/form";
import { Menu } from "@/components/ui/menu";
import { EmptyState } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bytes, plural } from "@/lib/format";
import { isTyping, useClips, useCollections, useDebounced, useStats } from "@/lib/hooks";
import type { Clip, ClipKind, ClipSort, Collection } from "@/lib/types";
import {
  collectionItems,
  canShrink,
  deleteClips,
  shrinkClips,
  editClips,
  importPaths,
  importVideos,
  newCollection,
  renameClip,
  setFavorite,
} from "./actions";
import { ClipCardSkeleton } from "./ClipCard";
import { ClipGrid } from "./ClipGrid";

type Scope = "all" | "clips" | "imports" | "exports" | "favorites" | `c${number}`;

const kindsFor: Record<string, ClipKind[]> = {
  all: ["clip", "import", "export"],
  clips: ["clip"],
  imports: ["import"],
  exports: ["export"],
  favorites: [],
};

const sorts: { value: ClipSort; label: string }[] = [
  { value: "newest", label: "Newest" },
  { value: "oldest", label: "Oldest" },
  { value: "longest", label: "Longest" },
  { value: "shortest", label: "Shortest" },
  { value: "name", label: "Name" },
  { value: "largest", label: "Largest" },
];

export function ClipsPage() {
  const [scope, setScope] = useState<Scope>("all");
  const [search, setSearch] = useState("");
  const [game, setGame] = useState("");
  const [sort, setSort] = useState<ClipSort>("newest");
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [anchor, setAnchor] = useState<number | null>(null);
  const [dropping, setDropping] = useState(false);
  const term = useDebounced(search, 150);
  const openViewer = useApp((s) => s.openViewer);
  const viewer = useApp((s) => s.viewer);
  const { data: stats } = useStats();
  const { data: collections = [] } = useCollections();

  const collection = scope.startsWith("c") && scope !== "clips" ? Number(scope.slice(1)) : null;
  const { data: clips, isPending } = useClips({
    kinds: collection !== null ? [] : kindsFor[scope],
    favorites: scope === "favorites",
    collection,
    search: term,
    game: game || null,
    sort,
  });
  const list = useMemo(() => clips ?? [], [clips]);
  const selected = useMemo(() => list.filter((c) => selection.has(c.id)), [list, selection]);

  const open = useCallback(
    (clip: Clip) =>
      openViewer(
        clip.id,
        list.map((c) => c.id),
      ),
    [list, openViewer],
  );

  const toggle = useCallback(
    (clip: Clip, e: MouseEvent) => {
      setSelection((prev) => {
        const next = new Set(prev);
        if (e.shiftKey && anchor !== null) {
          const a = list.findIndex((c) => c.id === anchor);
          const b = list.findIndex((c) => c.id === clip.id);
          if (a >= 0 && b >= 0) {
            for (let i = Math.min(a, b); i <= Math.max(a, b); i++) next.add(list[i].id);
            return next;
          }
        }
        if (!next.delete(clip.id)) next.add(clip.id);
        return next;
      });
      setAnchor(clip.id);
    },
    [list, anchor],
  );

  useEffect(() => setSelection(new Set()), [scope, term, game]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (isTyping(e) || viewer) return;
      if (e.ctrlKey && e.key.toLowerCase() === "a") {
        e.preventDefault();
        setSelection(new Set(list.map((c) => c.id)));
      } else if (e.key === "Escape") setSelection(new Set());
      else if (e.key === "Delete" && selected.length) {
        void deleteClips(selected).then((ok) => ok && setSelection(new Set()));
      } else if (e.key === "F2" && selected.length === 1) void renameClip(selected[0]);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [list, selected, viewer]);

  useEffect(() => {
    const stop = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "enter" || e.payload.type === "over") setDropping(true);
      else {
        setDropping(false);
        if (e.payload.type === "drop" && e.payload.paths.length) void importPaths(e.payload.paths);
      }
    });
    return () => void stop.then((fn) => fn());
  }, []);

  const filtered = term !== "" || game !== "" || scope !== "all";
  return (
    <div className="flex h-full">
      <aside className="flex w-46 shrink-0 flex-col gap-0.5 overflow-y-auto px-2.5 pt-2 pb-4">
        <ScopeButton scope="all" current={scope} onPick={setScope} icon={<Film />}>
          All clips
        </ScopeButton>
        <ScopeButton scope="favorites" current={scope} onPick={setScope} icon={<Star />}>
          Favorites
        </ScopeButton>
        <ScopeButton scope="clips" current={scope} onPick={setScope} icon={<Gamepad2 />}>
          Captured
        </ScopeButton>
        <ScopeButton scope="imports" current={scope} onPick={setScope} icon={<Import />}>
          Imported
        </ScopeButton>
        <ScopeButton scope="exports" current={scope} onPick={setScope} icon={<Clapperboard />}>
          Exported
        </ScopeButton>
        <div className="mt-4 mb-1 flex items-center justify-between pr-0.5 pl-2.5">
          <span className="text-xs font-medium text-faint">Collections</span>
          <IconButton label="New collection" size="sm" onClick={() => void newCollection([])}>
            <Plus />
          </IconButton>
        </div>
        {collections.map((c) => (
          <CollectionRow
            key={c.id}
            collection={c}
            active={scope === `c${c.id}`}
            onPick={() => setScope(`c${c.id}`)}
            onGone={() => setScope("all")}
          />
        ))}
        {collections.length === 0 && (
          <p className="px-2.5 text-xs text-faint">Group clips for a montage or a game night.</p>
        )}
      </aside>

      <section className="relative flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-2 px-6 pt-1 pb-4">
          <SearchInput
            value={search}
            onChange={setSearch}
            placeholder="Search clips"
            className="w-60"
          />
          <Select
            label="Filter by game"
            value={game || "all"}
            onChange={(v) => setGame(v === "all" ? "" : v)}
            icon={<Gamepad2 />}
            className="w-40"
            options={[
              { value: "all", label: "All games" },
              ...(stats?.games ?? []).map((g) => ({ value: g, label: g })),
            ]}
          />
          <Select
            label="Sort by"
            value={sort}
            onChange={setSort}
            options={sorts}
            icon={<ArrowDownUp />}
            className="w-32"
          />
          <span className="ml-1 truncate text-sm text-faint">
            {clips ? plural(clips.length, "clip") : ""}
          </span>
          <div className="flex-1" />
          <Button icon={<Import />} onClick={() => void importVideos()}>
            Import
          </Button>
        </div>

        <div className="min-h-0 flex-1">
          {isPending ? (
            <div
              className="grid gap-3.5 overflow-hidden px-6 pr-[35px] pt-1"
              style={{ gridTemplateColumns: "repeat(auto-fill, minmax(222px, 1fr))" }}
            >
              {Array.from({ length: 12 }, (_, i) => (
                <ClipCardSkeleton key={i} />
              ))}
            </div>
          ) : list.length === 0 ? (
            filtered ? (
              <EmptyState
                icon={<Film />}
                title="Nothing matches"
                action={
                  <Button
                    onClick={() => {
                      setSearch("");
                      setGame("");
                      setScope("all");
                    }}
                  >
                    Clear filters
                  </Button>
                }
              >
                No clips match the current search and filters.
              </EmptyState>
            ) : (
              <EmptyState
                icon={<Film />}
                title="No clips yet"
                action={
                  <Button icon={<Import />} onClick={() => void importVideos()}>
                    Import videos
                  </Button>
                }
              >
                Press your save hotkey while playing and the last moments show up here. You can also
                drop video files into this window.
              </EmptyState>
            )
          ) : (
            <ClipGrid clips={list} selection={selection} onOpen={open} onToggle={toggle} />
          )}
        </div>

        {selected.length > 0 && (
          <div className="absolute bottom-5 left-1/2 flex -translate-x-1/2 animate-in items-center gap-1.5 rounded-xl border border-line-strong bg-raised p-1.5 pl-3 shadow-2xl shadow-shade/60">
            <span className="mr-2 text-sm">
              {plural(selected.length, "clip")}
              <span className="num ml-2 text-xs text-faint">
                {bytes(selected.reduce((n, c) => n + c.size, 0))}
              </span>
            </span>
            <Button variant="primary" icon={<Clapperboard />} onClick={() => void editClips(selected)}>
              {selected.length > 1 ? "Combine in editor" : "Edit"}
            </Button>
            <IconButton
              label={selected.every((c) => c.favorite) ? "Remove from favorites" : "Add to favorites"}
              onClick={() => void setFavorite(selected, !selected.every((c) => c.favorite))}
            >
              <Star />
            </IconButton>
            <Menu items={collectionItems(selected)} align="center">
              <IconButton label="Add to collection">
                <FolderPlus />
              </IconButton>
            </Menu>
            <IconButton
              label="Make smaller"
              disabled={!selected.some(canShrink)}
              onClick={() => void shrinkClips(selected.filter(canShrink))}
            >
              <Minimize2 />
            </IconButton>
            <IconButton
              label="Move to Recycle Bin"
              shortcut="Del"
              onClick={() =>
                void deleteClips(selected).then((ok) => ok && setSelection(new Set()))
              }
            >
              <Trash2 />
            </IconButton>
            <IconButton label="Clear selection" shortcut="Esc" onClick={() => setSelection(new Set())}>
              <X />
            </IconButton>
          </div>
        )}

        {dropping && (
          <div className="pointer-events-none absolute inset-3 z-10 grid animate-fade place-items-center rounded-xl border-2 border-dashed border-accent-fg bg-accent-soft">
            <p className="text-lg font-semibold">Drop to import</p>
          </div>
        )}
      </section>
    </div>
  );
}

function ScopeButton({
  scope,
  current,
  onPick,
  icon,
  children,
}: {
  scope: Scope;
  current: Scope;
  onPick: (s: Scope) => void;
  icon: ReactNode;
  children: ReactNode;
}) {
  const active = scope === current;
  return (
    <button
      type="button"
      aria-current={active}
      onClick={() => onPick(scope)}
      className={cn(
        "flex h-8 items-center gap-2.5 rounded-md px-2.5 text-left text-sm transition-colors [&_svg]:size-3.5",
        active ? "bg-raised font-medium" : "text-dim hover:bg-tint/5 hover:text-ink",
      )}
    >
      {icon}
      {children}
    </button>
  );
}

function CollectionRow({
  collection,
  active,
  onPick,
  onGone,
}: {
  collection: Collection;
  active: boolean;
  onPick: () => void;
  onGone: () => void;
}) {
  return (
    <div className="group relative">
      <button
        type="button"
        onClick={onPick}
        className={cn(
          "flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-sm transition-colors",
          active ? "bg-raised font-medium" : "text-dim hover:bg-tint/5 hover:text-ink",
        )}
      >
        <span className="min-w-0 flex-1 truncate">{collection.name}</span>
        <span className="num text-xs text-faint group-hover:opacity-0">{collection.count}</span>
      </button>
      <Menu
        items={[
          {
            label: "Rename…",
            onSelect: () =>
              void prompt({
                title: "Rename collection",
                label: "Name",
                value: collection.name,
                confirm: "Rename",
              }).then(async (name) => {
                if (!name) return;
                await attempt("Could not rename the collection", () =>
                  api.renameCollection(collection.id, name),
                );
              }),
          },
          {
            label: "Delete…",
            danger: true,
            onSelect: () =>
              void confirm({
                title: `Delete “${collection.name}”?`,
                body: "The clips in it stay in your library.",
                confirm: "Delete collection",
                danger: true,
              }).then(async (ok) => {
                if (!ok) return;
                await attempt("Could not delete the collection", () =>
                  api.deleteCollection(collection.id),
                );
                if (active) onGone();
              }),
          },
        ]}
      >
        <button
          type="button"
          aria-label={`Actions for ${collection.name}`}
          className="absolute top-1 right-1 grid size-6 place-items-center rounded-sm text-faint opacity-0 group-hover:opacity-100 hover:bg-hover hover:text-ink focus-visible:opacity-100 data-[state=open]:opacity-100"
        >
          <Ellipsis className="size-3.5" />
        </button>
      </Menu>
    </div>
  );
}

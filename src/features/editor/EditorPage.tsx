import {
  Check,
  ChevronLeft,
  Clapperboard,
  Film,
  Pencil,
  Plus,
  RectangleHorizontal,
  RectangleVertical,
  Redo2,
  Share,
  Square,
  Undo2,
} from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent as KeyEvent, type PointerEvent } from "react";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { prompt } from "@/components/ui/dialog";
import { Segmented } from "@/components/ui/form";
import { EmptyState, Spinner } from "@/components/ui/misc";
import { Tip } from "@/components/ui/tooltip";
import { ExportDialog } from "@/features/export/ExportDialog";
import { cn } from "@/lib/cn";
import { clamp } from "@/lib/format";
import { isTyping, useProjects, useSize } from "@/lib/hooks";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { addDropped, pickPictures } from "./model/add";
import { layout } from "./model/layout";
import { useEditor, usePlayback } from "./model/store";
import type { Aspect } from "./model/types";
import { DragGhost, MediaPanel } from "./panels/MediaPanel";
import { Inspector } from "./panels/Inspector";
import type { PreviewEngine } from "./preview/engine";
import { Preview, stepFrame, toggleFullscreen } from "./preview/Preview";
import { ProjectTile, ProjectTileSkeleton } from "./ProjectCard";
import { Timeline } from "./timeline/Timeline";

export function EditorPage() {
  const project = useEditor((s) => s.project);
  return project ? <Workspace key={project.id} /> : <ProjectList />;
}

/** The narrowest project tile; the grid fits as many columns as this allows. */
const TILES = "grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-4";

function ProjectList() {
  const { data, isPending } = useProjects();
  const go = useApp((s) => s.go);
  const create = () =>
    void attempt("Could not create the project", () => useEditor.getState().newProject());
  const count = data?.length ?? 0;
  return (
    <div className="h-full overflow-y-auto px-6 pt-2 pb-8" style={{ scrollbarGutter: "stable" }}>
      <div className="mx-auto flex max-w-420 flex-col gap-5">
        <header className="flex flex-wrap items-end gap-x-4 gap-y-3">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <h1 className="truncate text-2xl font-semibold tracking-tight">Projects</h1>
              {count > 0 && (
                <span className="num rounded-sm bg-tint/7 px-1.5 text-xs leading-5 text-ink">{count}</span>
              )}
            </div>
            <p className="mt-0.5 text-sm text-dim">Trim and combine clips, then export them as one video.</p>
          </div>
          {count > 0 && (
            <Button size="lg" variant="primary" icon={<Plus />} onClick={create}>
              New project
            </Button>
          )}
        </header>
        {isPending ? (
          <div className={TILES}>
            {Array.from({ length: 8 }, (_, i) => (
              <ProjectTileSkeleton key={i} />
            ))}
          </div>
        ) : count > 0 ? (
          <div className={`${TILES} animate-fade`}>
            {data?.map((p) => (
              <ProjectTile key={p.id} project={p} />
            ))}
          </div>
        ) : (
          <div className="rounded-xl border border-dashed border-line-strong py-10">
            <EmptyState
              icon={<Clapperboard />}
              title="No projects yet"
              action={
                <div className="flex flex-wrap justify-center gap-2">
                  <Button icon={<Film />} onClick={() => go("clips")}>
                    Pick clips
                  </Button>
                  <Button variant="primary" icon={<Plus />} onClick={create}>
                    New project
                  </Button>
                </div>
              }
            >
              Select clips in My Clips and choose Combine in editor, or start with an empty project and
              add clips here.
            </EmptyState>
          </div>
        )}
      </div>
    </div>
  );
}

function usePaneSize(key: string, initial: number, min: number, max: number) {
  const [size, setSize] = useState(() => {
    try {
      return clamp(Number(localStorage.getItem(key)) || initial, min, max);
    } catch {
      return initial;
    }
  });
  const drag = (axis: "x" | "y", sign: 1 | -1) => (e: PointerEvent<HTMLElement>) => {
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const from = axis === "x" ? e.clientX : e.clientY;
    let latest = size;
    const move = (ev: globalThis.PointerEvent) => {
      const at = axis === "x" ? ev.clientX : ev.clientY;
      latest = clamp(size + (at - from) * sign, min, max);
      setSize(latest);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      try {
        localStorage.setItem(key, String(Math.round(latest)));
      } catch {
      }
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };
  // Arrow keys on a focused divider move it too.
  const nudge = (axis: "x" | "y", sign: 1 | -1) => (e: KeyEvent<HTMLElement>) => {
    const keys = axis === "x" ? ["ArrowLeft", "ArrowRight"] : ["ArrowUp", "ArrowDown"];
    const dir = keys.indexOf(e.key);
    if (dir < 0) return;
    e.preventDefault();
    e.stopPropagation();
    const next = clamp(size + (dir === 1 ? 16 : -16) * sign, min, max);
    setSize(next);
    try {
      localStorage.setItem(key, String(Math.round(next)));
    } catch {
    }
  };
  return [size, drag, nudge] as const;
}

/** The timeline's first height: a little shorter in a small window, so the video gets the room. */
const TIMELINE_START = typeof window !== "undefined" && window.innerHeight < 760 ? 244 : 262;

function Workspace() {
  const engineRef = useRef<PreviewEngine | null>(null);
  const [root, rootSize] = useSize<HTMLDivElement>();
  const [exporting, setExporting] = useState(false);
  const [left, dragLeft, nudgeLeft] = usePaneSize("pane-media", 264, 210, 420);
  const [right, dragRight, nudgeRight] = usePaneSize("pane-inspector", 292, 250, 400);
  const [stored, dragBottom, nudgeBottom] = usePaneSize("pane-timeline", TIMELINE_START, 210, 460);
  // A tall saved timeline never squeezes the video below a usable size when the window is small.
  const bottom = rootSize.height ? Math.min(stored, Math.max(210, rootSize.height - 48 - 230)) : stored;

  useEffect(() => {
    usePlayback.setState({ time: 0, playing: false });
    return () => void useEditor.getState().flush();
  }, []);

  const dropping = useExplorerDrop();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (isTyping(e) || exporting || useApp.getState().viewer) return;
      if (document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')) return;
      const s = useEditor.getState();
      const engine = engineRef.current;
      const t = usePlayback.getState().time;
      const ctrl = e.ctrlKey || e.metaKey;
      const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
      const actions: Record<string, (() => void) | undefined> = ctrl
        ? {
            z: e.shiftKey ? s.redo : s.undo,
            y: s.redo,
            d: s.duplicateSelection,
            a: s.selectAllClips,
            s: () => void s.flush(),
            e: () => setExporting(true),
          }
        : {
            " ": () => engine?.toggle(),
            k: () => engine?.toggle(),
            s: () => {
              engine?.pause();
              s.splitAt(t);
            },
            t: () => s.addText(t),
            p: () => void pickPictures(),
            m: () => {
              if (s.selection?.kind === "clip") {
                const c = s.doc.clips.find((x) => x.id === s.selection?.id);
                if (c) s.updateClip(c.id, { muted: !c.muted });
              }
            },
            Delete: s.removeSelection,
            Backspace: s.removeSelection,
            ArrowLeft: () => stepFrame(engine, -1, e.shiftKey ? 10 : 1),
            ArrowRight: () => stepFrame(engine, 1, e.shiftKey ? 10 : 1),
            Home: () => engine?.seek(0),
            End: () => engine?.seek(Infinity),
            Escape: () => {
              if (document.fullscreenElement) void document.exitFullscreen();
              else s.select(null);
            },
            f: () => void toggleFullscreen(root.current?.querySelector<HTMLElement>("[data-preview-shell]") ?? null),
          };
      const run = actions[key];
      if (run) {
        e.preventDefault();
        run();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [exporting]);

  return (
    <div ref={root} className="flex h-full flex-col">
      <TopBar onExport={() => setExporting(true)} />
      <div className="flex min-h-0 flex-1">
        <div className="relative shrink-0" style={{ width: left }}>
          <MediaPanel />
          <Divider
            axis="x"
            label="Resize the media panel"
            className="-right-1"
            onPointerDown={dragLeft("x", 1)}
            onKeyDown={nudgeLeft("x", 1)}
          />
        </div>
        <div data-preview className="flex min-w-0 flex-1 flex-col">
          <Preview engineRef={engineRef} />
        </div>
        <div className="relative shrink-0" style={{ width: right }}>
          <Inspector />
          <Divider
            axis="x"
            label="Resize the settings panel"
            className="-left-1"
            onPointerDown={dragRight("x", -1)}
            onKeyDown={nudgeRight("x", -1)}
          />
        </div>
      </div>
      <div className="relative shrink-0 border-t border-line" style={{ height: bottom }}>
        <Divider
          axis="y"
          label="Resize the timeline"
          className="-top-1"
          onPointerDown={dragBottom("y", -1)}
          onKeyDown={nudgeBottom("y", -1)}
        />
        <Timeline engineRef={engineRef} />
      </div>
      <DragGhost />
      {dropping && (
        <div className="pointer-events-none fixed inset-x-0 bottom-6 z-50 flex justify-center">
          <span className="rounded-lg bg-raised px-3 py-2 text-sm text-ink shadow-xl shadow-shade/50">
            {dropping}
          </span>
        </div>
      )}
      {exporting && <ExportDialog onClose={() => setExporting(false)} />}
    </div>
  );
}

/**
 * Files dragged in from Explorer. Over the preview, pictures land where
 * they are dropped; over the timeline, everything starts at the pointer and
 * videos go between the clips there. Anywhere else, the playhead is used.
 * Returns a hint to show while files are over the window.
 */
function useExplorerDrop() {
  const [hint, setHint] = useState<string | null>(null);
  useEffect(() => {
    const target = (px: number, py: number) => {
      const k = window.devicePixelRatio || 1;
      const x = px / k;
      const y = py / k;
      const under = document.elementFromPoint(x, y);
      const frame = under?.closest<HTMLElement>("[data-frame]");
      const timeline = under?.closest<HTMLElement>("[data-timeline]");
      const now = usePlayback.getState().time;
      if (frame) {
        const r = frame.getBoundingClientRect();
        return { place: "frame" as const, t: now, point: { x: (x - r.left) / r.width, y: (y - r.top) / r.height } };
      }
      if (timeline) {
        const r = timeline.getBoundingClientRect();
        const t = Math.max(0, (x - r.left) / useEditor.getState().zoom);
        const items = layout(useEditor.getState().doc).items;
        const i = items.findIndex((it) => t < it.start + it.duration / 2);
        return { place: "timeline" as const, t, index: i >= 0 ? i : undefined };
      }
      return { place: "elsewhere" as const, t: now };
    };
    const stop = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "leave") {
        setHint(null);
        return;
      }
      const at = target(p.position.x, p.position.y);
      if (p.type === "enter" || p.type === "over") {
        setHint(
          at.place === "frame"
            ? "Drop to place pictures and GIFs here"
            : at.place === "timeline"
              ? "Drop to add at this point on the timeline"
              : "Drop to add at the playhead",
        );
        return;
      }
      setHint(null);
      if (p.type === "drop" && p.paths.length) void addDropped(p.paths, at);
    });
    return () => void stop.then((fn) => fn());
  }, []);
  return hint;
}

/** A resize handle between panes: a short grip shows where to grab, the full line lights up on hover. */
function Divider({
  axis,
  label,
  className,
  onPointerDown,
  onKeyDown,
}: {
  axis: "x" | "y";
  label: string;
  className: string;
  onPointerDown: (e: PointerEvent<HTMLElement>) => void;
  onKeyDown: (e: KeyEvent<HTMLElement>) => void;
}) {
  const x = axis === "x";
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-label={label}
      aria-orientation={x ? "vertical" : "horizontal"}
      title={label}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
      className={cn(
        "group absolute z-20 flex touch-none items-center justify-center outline-none",
        x ? "inset-y-0 w-2 cursor-col-resize" : "inset-x-0 h-2 cursor-row-resize",
        className,
      )}
    >
      <span
        className={cn(
          "transition-colors group-hover:bg-accent-fg group-focus-visible:bg-accent-fg group-active:bg-accent-fg",
          x ? "h-full w-0.5" : "h-0.5 w-full",
        )}
      />
      <span
        className={cn(
          "absolute rounded-full bg-line-strong transition-colors group-hover:bg-accent-fg group-focus-visible:bg-accent-fg",
          x ? "h-8 w-1" : "h-1 w-8",
        )}
      />
    </div>
  );
}

const ASPECTS: { value: Aspect; label: string; title: string; icon: React.ReactNode }[] = [
  { value: "16:9", label: "16:9", title: "Landscape, for YouTube", icon: <RectangleHorizontal /> },
  { value: "9:16", label: "9:16", title: "Portrait, for TikTok, Shorts and Reels", icon: <RectangleVertical /> },
  { value: "1:1", label: "1:1", title: "Square", icon: <Square /> },
];

function TopBar({ onExport }: { onExport: () => void }) {
  const project = useEditor((s) => s.project);
  const saved = useEditor((s) => s.saved);
  const canUndo = useEditor((s) => s.past.length > 0);
  const canRedo = useEditor((s) => s.future.length > 0);
  const undo = useEditor((s) => s.undo);
  const redo = useEditor((s) => s.redo);
  const aspect = useEditor((s) => s.doc.aspect);
  const edit = useEditor((s) => s.edit);
  const empty = useEditor((s) => s.doc.clips.length === 0);
  const rename = async () => {
    const name = await prompt({
      title: "Rename project",
      label: "Name",
      value: project?.name ?? "",
      confirm: "Rename",
    });
    if (name) {
      await attempt("Could not rename the project", () => useEditor.getState().renameProject(name));
    }
  };
  return (
    <div className="@container grid h-12 shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-line px-2.5">
      <div className="flex min-w-0 items-center gap-1">
        <Button
          variant="ghost"
          icon={<ChevronLeft />}
          className="pl-1.5"
          onClick={() =>
            void attempt("Could not close the project", () => useEditor.getState().closeProject())
          }
        >
          Projects
        </Button>
        <span className="mx-1 h-5 w-px shrink-0 bg-line-strong" />
        <Tip label="Rename project">
          <button
            type="button"
            onClick={() => void rename()}
            className="group flex h-8 min-w-0 items-center gap-2 rounded-md px-2 hover:bg-raised"
          >
            <span className="truncate text-base font-semibold">{project?.name}</span>
            <Pencil className="size-3.5 shrink-0 text-dim group-hover:text-ink" />
          </button>
        </Tip>
        <span
          className="flex shrink-0 items-center gap-1 text-xs text-dim [&_svg]:size-3.5"
          aria-live="polite"
        >
          {saved ? <Check /> : <Spinner className="size-3" />}
          <span className="hidden @[760px]:inline">{saved ? "Saved" : "Saving…"}</span>
        </span>
      </div>
      <div className="flex items-center gap-2">
        <span className="hidden text-xs text-dim @[900px]:inline">Format</span>
        <Segmented
          label="Video format"
          value={aspect}
          onChange={(v: Aspect) => edit((d) => ({ ...d, aspect: v }))}
          options={ASPECTS.map((a) => ({
            value: a.value,
            title: a.title,
            label: (
              <>
                {a.icon}
                {a.label}
              </>
            ),
          }))}
        />
      </div>
      <div className="flex items-center justify-self-end gap-1">
        <IconButton label="Undo" shortcut="Ctrl+Z" disabled={!canUndo} onClick={undo}>
          <Undo2 />
        </IconButton>
        <IconButton label="Redo" shortcut="Ctrl+Y" disabled={!canRedo} onClick={redo}>
          <Redo2 />
        </IconButton>
        <Tip label={empty ? "Add a clip first" : "Export video"} shortcut={empty ? undefined : "Ctrl+E"}>
          <span className="ml-1.5 inline-flex">
            <Button variant="primary" icon={<Share />} disabled={empty} onClick={onExport}>
              Export
            </Button>
          </span>
        </Tip>
      </div>
    </div>
  );
}

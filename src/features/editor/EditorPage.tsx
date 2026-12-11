import {
  ChevronLeft,
  Clapperboard,
  Film,
  Plus,
  Redo2,
  Share,
  Undo2,
} from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent } from "react";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { prompt } from "@/components/ui/dialog";
import { Segmented } from "@/components/ui/form";
import { EmptyState } from "@/components/ui/misc";
import { ExportDialog } from "@/features/export/ExportDialog";
import { clamp } from "@/lib/format";
import { isTyping, useProjects } from "@/lib/hooks";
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
  return [size, drag] as const;
}

function Workspace() {
  const engineRef = useRef<PreviewEngine | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const [exporting, setExporting] = useState(false);
  const [left, dragLeft] = usePaneSize("pane-media", 264, 210, 420);
  const [right, dragRight] = usePaneSize("pane-inspector", 292, 250, 400);
  const [bottom, dragBottom] = usePaneSize("pane-timeline", 262, 210, 460);

  useEffect(() => {
    usePlayback.setState({ time: 0, playing: false });
    return () => void useEditor.getState().flush();
  }, []);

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
            Escape: () => s.select(null),
            f: () => void toggleFullscreen(root.current?.querySelector<HTMLElement>("[data-preview]") ?? null),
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
          <Divider axis="x" className="-right-1" onPointerDown={dragLeft("x", 1)} />
        </div>
        <div data-preview className="flex min-w-0 flex-1 flex-col">
          <Preview engineRef={engineRef} />
        </div>
        <div className="relative shrink-0" style={{ width: right }}>
          <Inspector />
          <Divider axis="x" className="-left-1" onPointerDown={dragRight("x", -1)} />
        </div>
      </div>
      <div className="relative shrink-0 border-t border-line" style={{ height: bottom }}>
        <Divider axis="y" className="-top-1" onPointerDown={dragBottom("y", -1)} />
        <Timeline engineRef={engineRef} />
      </div>
      <DragGhost />
      {exporting && <ExportDialog onClose={() => setExporting(false)} />}
    </div>
  );
}

function Divider({
  axis,
  className,
  onPointerDown,
}: {
  axis: "x" | "y";
  className: string;
  onPointerDown: (e: PointerEvent<HTMLElement>) => void;
}) {
  return (
    <div
      role="separator"
      aria-orientation={axis === "x" ? "vertical" : "horizontal"}
      onPointerDown={onPointerDown}
      className={`absolute z-20 touch-none transition-colors hover:bg-accent-fg/60 ${className} ${
        axis === "x" ? "inset-y-0 w-2 cursor-col-resize" : "inset-x-0 h-2 cursor-row-resize"
      }`}
    />
  );
}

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
    <div className="flex h-12 shrink-0 items-center gap-1 border-b border-line px-2.5">
      <IconButton
        label="All projects"
        onClick={() =>
          void attempt("Could not close the project", () => useEditor.getState().closeProject())
        }
      >
        <ChevronLeft />
      </IconButton>
      <button
        type="button"
        title="Rename project"
        onClick={() => void rename()}
        className="max-w-72 truncate rounded-md px-2 py-1 text-base font-medium hover:bg-raised"
      >
        {project?.name}
      </button>
      <span className="text-xs text-faint">{saved ? "Saved" : "Saving…"}</span>
      <div className="flex-1" />
      <IconButton label="Undo" shortcut="Ctrl+Z" disabled={!canUndo} onClick={undo}>
        <Undo2 />
      </IconButton>
      <IconButton label="Redo" shortcut="Ctrl+Y" disabled={!canRedo} onClick={redo}>
        <Redo2 />
      </IconButton>
      <Segmented
        label="Aspect ratio"
        size="sm"
        className="mx-2"
        value={aspect}
        onChange={(v: Aspect) => edit((d) => ({ ...d, aspect: v }))}
        options={[
          { value: "16:9", label: "16:9" },
          { value: "9:16", label: "9:16" },
          { value: "1:1", label: "1:1" },
        ]}
      />
      <Button variant="primary" icon={<Share />} disabled={empty} onClick={onExport}>
        Export
      </Button>
    </div>
  );
}

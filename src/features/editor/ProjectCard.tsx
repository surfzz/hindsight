import { useQuery } from "@tanstack/react-query";
import { Clapperboard, Ellipsis, Film } from "lucide-react";
import { attempt, useApp } from "@/app/store";
import { confirm, prompt } from "@/components/ui/dialog";
import { ContextMenu, Menu, type MenuEntry } from "@/components/ui/menu";
import { Skeleton } from "@/components/ui/misc";
import { api, media } from "@/lib/api";
import { cn } from "@/lib/cn";
import { duration, fullDate, plural, relativeDate } from "@/lib/format";
import type { ProjectSummary } from "@/lib/types";
import { useEditor } from "./model/store";

export async function openProject(id: number) {
  const done = await attempt("Could not open the project", async () => {
    await useEditor.getState().openProject(id);
    return true;
  });
  if (done) useApp.getState().go("editor");
}

function useCover(project: ProjectSummary) {
  const { data } = useQuery({
    queryKey: ["clips", "one", project.coverClip],
    queryFn: () => api.clip(project.coverClip ?? 0),
    enabled: project.coverClip !== null,
  });
  return data && !data.missing ? data : null;
}

/** Open, rename and delete: the same list in the card's "More" menu and on right-click. */
function projectMenu(project: ProjectSummary): MenuEntry[] {
  return [
    { label: "Open", onSelect: () => void openProject(project.id) },
    {
      label: "Rename…",
      onSelect: () =>
        void prompt({
          title: "Rename project",
          label: "Name",
          value: project.name,
          confirm: "Rename",
        }).then(async (name) => {
          if (!name) return;
          await attempt("Could not rename the project", () => api.renameProject(project.id, name));
          const s = useEditor.getState();
          if (s.project?.id === project.id) useEditor.setState({ project: { id: project.id, name } });
        }),
    },
    "separator",
    {
      label: "Delete…",
      danger: true,
      onSelect: () =>
        void confirm({
          title: `Delete “${project.name}”?`,
          body: "The edit is gone for good. Your clips and exported videos are not touched.",
          confirm: "Delete project",
          danger: true,
        }).then(async (ok) => {
          if (!ok) return;
          if (useEditor.getState().project?.id === project.id) {
            await useEditor.getState().closeProject();
          }
          await attempt("Could not delete the project", () => api.deleteProject(project.id));
        }),
    },
  ];
}

/** "Edited 5 h ago", "Edited yesterday 6:05 PM". */
function edited(ms: number) {
  const when = relativeDate(ms);
  return `Edited ${/^(Just|Today|Yesterday)/.test(when) ? when[0].toLowerCase() + when.slice(1) : when}`;
}

/** Stands in for a project row while projects load. */
export function ProjectCardSkeleton({ flat }: { flat?: boolean }) {
  return (
    <div
      aria-hidden="true"
      className={cn("flex items-center gap-3 rounded-lg p-2", !flat && "border border-line bg-card")}
    >
      <Skeleton className="aspect-video w-20 shrink-0" />
      <div className="flex flex-1 flex-col gap-2">
        <Skeleton className="h-3 w-3/5" />
        <Skeleton className="h-2.5 w-2/5" />
        <Skeleton className="h-2.5 w-1/3" />
      </div>
    </div>
  );
}

/** A compact project row. `flat` drops the row's own box, for a list inside another card. */
export function ProjectCard({ project, flat }: { project: ProjectSummary; flat?: boolean }) {
  const cover = useCover(project);
  return (
    <div
      className={cn(
        "group flex items-center gap-3 rounded-lg p-2 transition-colors",
        flat ? "-mx-2 hover:bg-raised" : "glass border border-line bg-card hover:border-line-strong hover:bg-raised",
      )}
      onClick={() => void openProject(project.id)}
    >
      <div className="grid aspect-video w-20 shrink-0 place-items-center overflow-hidden rounded-md bg-field text-faint">
        {cover ? (
          <img src={media.thumb(cover.token)} alt="" loading="lazy" decoding="async" className="size-full object-cover" draggable={false} />
        ) : (
          <Clapperboard className="size-5" />
        )}
      </div>
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium">{project.name}</p>
        <p className="truncate text-xs text-dim">
          {project.clipCount === 0
            ? "Empty"
            : `${plural(project.clipCount, "clip")}, ${duration(project.durationMs / 1000)}`}
        </p>
        <p className="truncate text-xs text-faint">{relativeDate(project.updatedAt)}</p>
      </div>
      <Menu items={projectMenu(project)}>
        <button
          type="button"
          aria-label={`Actions for ${project.name}`}
          onClick={(e) => e.stopPropagation()}
          className="grid size-7 shrink-0 place-items-center rounded-md text-faint opacity-0 group-hover:opacity-100 hover:bg-hover hover:text-ink focus-visible:opacity-100 data-[state=open]:opacity-100"
        >
          <Ellipsis className="size-4" />
        </button>
      </Menu>
    </div>
  );
}

/** Stands in for a project tile while projects load: same size, so nothing moves when they arrive. */
export function ProjectTileSkeleton() {
  return (
    <div aria-hidden="true" className="rounded-xl border border-line bg-card p-1.5">
      <Skeleton className="aspect-video rounded-lg" />
      <div className="flex h-[49px] flex-col justify-center gap-2.5 px-1.5">
        <Skeleton className="h-3 w-3/5" />
        <Skeleton className="h-2.5 w-2/5" />
      </div>
    </div>
  );
}

/** A large project card for the Projects page: cover, name, clips and when it was last edited. */
export function ProjectTile({ project }: { project: ProjectSummary }) {
  const cover = useCover(project);
  const menu = projectMenu(project);
  const empty = project.clipCount === 0;
  return (
    <ContextMenu items={menu}>
      <article
        className="glass group relative cursor-pointer rounded-xl border border-line bg-card p-1.5 transition-[border-color,background-color,translate,box-shadow] duration-150 hover:-translate-y-0.5 hover:border-line-strong hover:bg-raised hover:shadow-[0_16px_32px_-18px_rgb(0_0_0/0.65)]"
        onClick={() => void openProject(project.id)}
      >
        {/* Keyboard way in: Enter or Space clicks this button, the click reaches the card's handler above. */}
        <button
          type="button"
          aria-label={`Open ${project.name}`}
          className="pointer-events-none absolute inset-0 z-10 rounded-xl focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-fg"
        />
        <div className="relative aspect-video overflow-hidden rounded-lg bg-field">
          {cover ? (
            <img
              src={media.thumb(cover.token)}
              alt=""
              loading="lazy"
              draggable={false}
              className="size-full object-cover"
            />
          ) : (
            <div className="grid size-full place-items-center bg-linear-to-br from-tint/7 to-transparent text-faint">
              <Clapperboard className="size-7" />
            </div>
          )}
          {!empty && (
            <span className="pointer-events-none absolute bottom-2 left-2 inline-flex items-center gap-1 rounded-md bg-black/75 px-1.5 py-0.5 text-xs text-white">
              <Film className="size-3" />
              {plural(project.clipCount, "clip")}
            </span>
          )}
          {project.durationMs > 0 && (
            <span className="num pointer-events-none absolute right-2 bottom-2 rounded-md bg-black/75 px-1.5 py-0.5 text-xs text-white">
              {duration(project.durationMs / 1000)}
            </span>
          )}
          <div className="absolute top-2 right-2 z-20 translate-y-[-2px] opacity-0 transition-[opacity,translate] duration-150 group-focus-within:translate-y-0 group-focus-within:opacity-100 group-hover:translate-y-0 group-hover:opacity-100 has-[[data-state=open]]:translate-y-0 has-[[data-state=open]]:opacity-100">
            <Menu items={menu}>
              <button
                type="button"
                aria-label={`More actions for ${project.name}`}
                onClick={(e) => e.stopPropagation()}
                className="grid size-7 place-items-center rounded-md bg-black/65 text-white backdrop-blur-sm transition-colors hover:bg-black/85 data-[state=open]:bg-black/85"
              >
                <Ellipsis className="size-4" />
              </button>
            </Menu>
          </div>
        </div>
        <div className="px-1.5 pt-2.5 pb-1">
          <p className="truncate text-sm font-semibold" title={project.name}>
            {project.name}
          </p>
          <p className="mt-0.5 truncate text-xs text-dim" title={fullDate(project.updatedAt)}>
            {empty ? "No clips yet · " : ""}
            {edited(project.updatedAt)}
          </p>
        </div>
      </article>
    </ContextMenu>
  );
}

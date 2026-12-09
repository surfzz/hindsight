import { useQuery } from "@tanstack/react-query";
import { Clapperboard, Ellipsis } from "lucide-react";
import { attempt, useApp } from "@/app/store";
import { confirm, prompt } from "@/components/ui/dialog";
import { Menu } from "@/components/ui/menu";
import { Skeleton } from "@/components/ui/misc";
import { api, media } from "@/lib/api";
import { duration, plural, relativeDate } from "@/lib/format";
import type { ProjectSummary } from "@/lib/types";
import { useEditor } from "./model/store";

export async function openProject(id: number) {
  const done = await attempt("Could not open the project", async () => {
    await useEditor.getState().openProject(id);
    return true;
  });
  if (done) useApp.getState().go("editor");
}

/** Stands in for a project card while projects load. */
export function ProjectCardSkeleton() {
  return (
    <div aria-hidden="true" className="flex items-center gap-3 rounded-lg border border-line bg-card p-2">
      <Skeleton className="aspect-video w-20 shrink-0" />
      <div className="flex flex-1 flex-col gap-2">
        <Skeleton className="h-3 w-3/5" />
        <Skeleton className="h-2.5 w-2/5" />
        <Skeleton className="h-2.5 w-1/3" />
      </div>
    </div>
  );
}

export function ProjectCard({ project }: { project: ProjectSummary }) {
  const { data: cover } = useQuery({
    queryKey: ["clips", "one", project.coverClip],
    queryFn: () => api.clip(project.coverClip ?? 0),
    enabled: project.coverClip !== null,
  });
  return (
    <div
      className="glass group flex items-center gap-3 rounded-lg border border-line bg-card p-2 transition-colors hover:border-line-strong hover:bg-raised"
      onClick={() => void openProject(project.id)}
    >
      <div className="grid aspect-video w-20 shrink-0 place-items-center overflow-hidden rounded-md bg-field text-faint">
        {cover && !cover.missing ? (
          <img src={media.thumb(cover.token)} alt="" className="size-full object-cover" draggable={false} />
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
      <Menu
        items={[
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
                await attempt("Could not rename the project", () =>
                  api.renameProject(project.id, name),
                );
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
        ]}
      >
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

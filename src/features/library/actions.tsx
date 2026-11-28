import { open as openFiles } from "@tauri-apps/plugin-dialog";
import {
  Clapperboard,
  FolderOpen,
  FolderPlus,
  Gamepad2,
  Minimize2,
  Pencil,
  Play,
  Star,
  StarOff,
  Trash2,
} from "lucide-react";
import { attempt, useApp } from "@/app/store";
import { confirm, prompt } from "@/components/ui/dialog";
import type { MenuEntry } from "@/components/ui/menu";
import { useEditor } from "@/features/editor/model/store";
import { api } from "@/lib/api";
import { bytes, plural } from "@/lib/format";
import type { Clip, Collection } from "@/lib/types";
import { queryClient } from "@/lib/query";

export function effectiveDuration(clip: Clip) {
  const full = clip.durationMs / 1000;
  if (clip.trimInMs === null || clip.trimOutMs === null) return full;
  return (clip.trimOutMs - clip.trimInMs) / 1000;
}

export async function renameClip(clip: Clip) {
  const name = await prompt({
    title: "Rename clip",
    label: "Name",
    value: clip.name,
    confirm: "Rename",
  });
  if (name && name !== clip.name) {
    await attempt("Could not rename the clip", () => api.renameClip(clip.id, name));
  }
}

export async function changeGame(clip: Clip) {
  const name = await prompt({
    title: "Change game",
    label: "Game or program",
    value: clip.game ?? "",
    confirm: "Save",
  });
  if (name !== null) await attempt("Could not change the game", () => api.setClipGame(clip.id, name));
}

export function trashLabel(clip: Clip) {
  return clip.kind === "import" ? "Remove from library" : "Move to Recycle Bin";
}

export async function deleteClips(clips: Clip[]): Promise<boolean> {
  if (clips.length === 0) return false;
  const imported = clips.filter((c) => c.kind === "import").length;
  const owned = clips.length - imported;
  if (clips.length > 1) {
    const ok = await confirm({
      title: owned ? `Move ${plural(clips.length, "clip")} to the Recycle Bin?` : `Remove ${plural(clips.length, "clip")}?`,
      danger: true,
      confirm: owned ? "Move to Recycle Bin" : "Remove",
      body: imported > 0 && (
        <p>
          {plural(imported, "clip")} {imported === 1 ? "was" : "were"} imported, so only the library
          entry is removed. The original files stay where they are.
        </p>
      ),
    });
    if (!ok) return false;
  }
  const result = await attempt("Could not delete", () =>
    api.deleteClips(
      clips.map((c) => c.id),
      true,
    ),
  );
  if (!result) return false;
  const { toast } = useApp.getState();
  if (result.errors.length) {
    toast({ level: "error", title: "Not everything could be deleted", detail: result.errors.join("\n") });
  }
  const undo = result.undo;
  if (undo === null) return false;
  const what = clips.length === 1 ? `“${clips[0].name}”` : plural(result.count, "clip");
  toast({
    level: "info",
    title: owned ? `${what} moved to the Recycle Bin` : `${what} removed from the library`,
    action: {
      label: "Undo",
      run: () => void attempt("Could not undo", () => api.undoDelete(undo)),
    },
  });
  return true;
}

export async function setFavorite(clips: Clip[], favorite: boolean) {
  await attempt("Could not change favorites", () =>
    api.setFavorite(
      clips.map((c) => c.id),
      favorite,
    ),
  );
}

export async function newCollection(clips: Clip[]) {
  const name = await prompt({ title: "New collection", label: "Name", confirm: "Create" });
  if (!name) return;
  const id = await attempt("Could not create the collection", () =>
    api.createCollection(
      name,
      clips.map((c) => c.id),
    ),
  );
  if (id !== undefined && clips.length > 0) {
    useApp.getState().toast({
      level: "success",
      title: `Added ${plural(clips.length, "clip")} to ${name}`,
    });
  }
}

export function collectionItems(clips: Clip[]): MenuEntry[] {
  const all = queryClient.getQueryData<Collection[]>(["library", "collections"]) ?? [];
  return [
    ...all.map((c): MenuEntry => {
      const inside = clips.every((clip) => clip.collections.includes(c.id));
      return {
        label: c.name,
        checked: inside,
        onSelect: () =>
          void attempt("Could not change the collection", () =>
            api.setInCollection(
              c.id,
              clips.map((x) => x.id),
              !inside,
            ),
          ),
      };
    }),
    ...(all.length ? (["separator"] as MenuEntry[]) : []),
    { label: "New collection…", icon: <FolderPlus />, onSelect: () => void newCollection(clips) },
  ];
}

export async function editClips(clips: Clip[]) {
  const usable = clips.filter((c) => !c.missing);
  if (usable.length === 0) return;
  const ok = await attempt("Could not open the editor", () => useEditor.getState().addFromLibrary(usable));
  if (ok !== undefined) useApp.getState().go("editor");
}

const SHRINK_BODY =
  "Each clip is encoded again on your graphics card with AV1 (HEVC on older cards), at about half the size. It looks the same to the eye, and the file is replaced. Clips already small are left alone.";

export function canShrink(c: Clip) {
  return (c.kind === "clip" || c.kind === "recording") && !c.missing && c.videoCodec !== "hevc" && c.videoCodec !== "av1";
}

export async function shrinkClips(clips: Clip[], all?: { count: number; bytes: number }) {
  const count = all?.count ?? clips.length;
  if (count === 0) return;
  const ok = await confirm({
    title: all ? `Make ${plural(count, "clip")} smaller?` : count === 1 ? "Make this clip smaller?" : `Make ${plural(count, "clip")} smaller?`,
    body: all ? `${SHRINK_BODY} Right now they take ${bytes(all.bytes)}.` : SHRINK_BODY,
    confirm: "Make smaller",
  });
  if (!ok) return;
  const { toast } = useApp.getState();
  toast({ level: "info", title: count === 1 ? "Making the clip smaller…" : `Making ${plural(count, "clip")} smaller…`, detail: "You can keep using Hindsight meanwhile." });
  const result = await attempt("Could not make the clips smaller", () =>
    api.shrinkClips(all ? [] : clips.map((c) => c.id)),
  );
  void queryClient.invalidateQueries();
  if (!result) return;
  const parts = [
    result.shrunk > 0 && `${plural(result.shrunk, "clip")} made smaller`,
    result.skipped > 0 && `${plural(result.skipped, "clip")} already small`,
  ].filter(Boolean);
  if (result.failed.length) {
    toast({ level: "error", title: "Some clips could not be made smaller", detail: result.failed.join("\n") });
  }
  if (result.shrunk > 0 || result.skipped > 0) {
    toast({
      level: "success",
      title: result.savedBytes > 0 ? `Saved ${bytes(result.savedBytes)}` : "Nothing to gain",
      detail: parts.join(", "),
    });
  }
}

export function clipMenu(clip: Clip, onPlay: () => void): MenuEntry[] {
  return [
    { label: "Play", icon: <Play />, disabled: clip.missing, onSelect: onPlay },
    {
      label: "Edit",
      icon: <Clapperboard />,
      disabled: clip.missing,
      onSelect: () => void editClips([clip]),
    },
    "separator",
    { label: "Rename…", icon: <Pencil />, shortcut: "F2", onSelect: () => void renameClip(clip) },
    { label: "Change game…", icon: <Gamepad2 />, onSelect: () => void changeGame(clip) },
    {
      label: clip.favorite ? "Remove from favorites" : "Add to favorites",
      icon: clip.favorite ? <StarOff /> : <Star />,
      onSelect: () => void setFavorite([clip], !clip.favorite),
    },
    { label: "Collections", icon: <FolderPlus />, items: collectionItems([clip]) },
    {
      label: "Show in folder",
      icon: <FolderOpen />,
      disabled: clip.missing,
      onSelect: () => void attempt("Could not open the folder", () => api.revealClip(clip.id)),
    },
    {
      label: "Make smaller…",
      icon: <Minimize2 />,
      disabled: !canShrink(clip),
      onSelect: () => void shrinkClips([clip]),
    },
    "separator",
    {
      label: trashLabel(clip),
      icon: <Trash2 />,
      danger: true,
      onSelect: () => void deleteClips([clip]),
    },
  ];
}

export const VIDEO_FILTER = {
  name: "Videos",
  extensions: ["mp4", "mov", "mkv", "webm", "avi", "m4v", "ts", "flv", "wmv"],
};

export async function importVideos(): Promise<number[]> {
  const picked = await attempt("Could not open the file picker", () =>
    openFiles({ multiple: true, filters: [VIDEO_FILTER], title: "Import videos" }),
  );
  if (!picked?.length) return [];
  return importPaths(picked);
}

export async function importPaths(paths: string[]): Promise<number[]> {
  const result = await attempt("Import failed", () => api.importFiles(paths));
  if (!result) return [];
  const { toast } = useApp.getState();
  if (result.added.length) {
    toast({ level: "success", title: `Imported ${plural(result.added.length, "video")}` });
  }
  if (result.failed.length) {
    toast({
      level: "error",
      title: `${plural(result.failed.length, "file")} could not be imported`,
      detail: result.failed.slice(0, 4).join("\n"),
    });
  }
  return result.added;
}

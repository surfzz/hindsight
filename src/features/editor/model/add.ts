import { open as openFiles } from "@tauri-apps/plugin-dialog";
import { attempt, useApp } from "@/app/store";
import { importPaths, importVideos, VIDEO_FILTER } from "@/features/library/actions";
import { api } from "@/lib/api";
import type { Clip } from "@/lib/types";
import { useEditor, usePlayback } from "./store";
import { PICTURE_EXTENSIONS } from "./types";

export const AUDIO_EXTENSIONS = ["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac", "wma", "mp4"];

/** Picks pictures or animated GIFs and puts them on top of the video at the playhead. */
export async function pickPictures() {
  const picked = await attempt("Could not open the file picker", () =>
    openFiles({
      multiple: true,
      title: "Add a picture or GIF",
      filters: [{ name: "Pictures and GIFs", extensions: PICTURE_EXTENSIONS }],
    }),
  );
  if (!picked?.length) return;
  const t = usePlayback.getState().time;
  for (const path of picked) {
    await attempt("Could not add the picture", () => useEditor.getState().addImage(path, t));
  }
}

function extension(path: string) {
  return path.split(".").pop()?.toLowerCase() ?? "";
}

/** Sorts files dropped from Explorer into pictures, music and videos. */
export function sortDropped(paths: string[]) {
  const pictures = paths.filter((p) => PICTURE_EXTENSIONS.includes(extension(p)));
  const videos = paths.filter((p) => VIDEO_FILTER.extensions.includes(extension(p)));
  const music = paths.filter(
    (p) => AUDIO_EXTENSIONS.includes(extension(p)) && !videos.includes(p) && !pictures.includes(p),
  );
  return { pictures, videos, music, other: paths.length - pictures.length - videos.length - music.length };
}

/**
 * Adds files dropped from Explorer: pictures go on top of the video (at
 * `point` when dropped on the preview), audio goes on the music track and
 * videos are imported and placed on the timeline (at `index` when known).
 */
export async function addDropped(
  paths: string[],
  where: { t: number; point?: { x: number; y: number }; index?: number; gap?: number },
) {
  const { pictures, videos, music, other } = sortDropped(paths);
  for (const p of pictures) {
    await attempt("Could not add the picture", () => useEditor.getState().addImage(p, where.t, where.point));
  }
  for (const p of music) {
    await attempt("Could not add the music", () => useEditor.getState().addMusic(p, where.t));
  }
  if (videos.length) {
    const ids = await importPaths(videos);
    if (ids.length) {
      await attempt("Could not add the clip", async () => {
        const found = await Promise.all(ids.map((id) => api.clip(id)));
        const clips = found.filter((c): c is Clip => !!c);
        if (clips.length) await useEditor.getState().addFromLibrary(clips, where.index, where.gap);
      });
    }
  }
  if (other > 0) {
    useApp.getState().toast({
      level: "error",
      title: other === 1 ? "That file can't be added" : `${other} files can't be added`,
      detail: "Drop videos, music, pictures or GIFs.",
    });
  }
}

/** Picks video files, adds them to the library, then puts them at the end of the timeline. */
export async function importToTimeline() {
  const ids = await importVideos();
  if (!ids.length) return;
  await attempt("Could not add the clip", async () => {
    const found = await Promise.all(ids.map((id) => api.clip(id)));
    const clips = found.filter((c): c is Clip => !!c);
    if (clips.length) await useEditor.getState().addFromLibrary(clips);
  });
}

/** Picks one audio file and places it on the music track at the playhead. */
export async function pickMusic() {
  const picked = await attempt("Could not open the file picker", () =>
    openFiles({
      multiple: false,
      title: "Add music",
      filters: [{ name: "Audio", extensions: AUDIO_EXTENSIONS }],
    }),
  );
  if (!picked) return;
  await attempt("Could not add the music", () =>
    useEditor.getState().addMusic(picked, usePlayback.getState().time),
  );
}

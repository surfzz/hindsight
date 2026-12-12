import { open as openFiles } from "@tauri-apps/plugin-dialog";
import { attempt } from "@/app/store";
import { importVideos } from "@/features/library/actions";
import { api } from "@/lib/api";
import type { Clip } from "@/lib/types";
import { useEditor, usePlayback } from "./store";

export const AUDIO_EXTENSIONS = ["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac", "wma", "mp4"];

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

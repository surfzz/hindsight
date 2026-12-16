import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type * as T from "./types";

export type CaptureFault = "freeze" | "black" | "lost" | "device" | "display";

export const api = {
  status: () => invoke<T.Status>("get_status"),
  live: () => invoke<T.LiveStats>("get_live"),
  saveReplay: (seconds?: number) => invoke<void>("save_replay", { seconds: seconds ?? null }),
  startRecording: () => invoke<void>("start_recording"),
  stopRecording: () => invoke<void>("stop_recording"),
  togglePause: () => invoke<boolean>("toggle_pause"),
  setMicMuted: (muted: boolean) => invoke<void>("set_mic_muted", { muted }),
  setBackgroundCapture: (on: boolean) => invoke<void>("set_background_capture", { on }),
  retryCapture: () => invoke<void>("retry_capture"),
  sources: () => invoke<{ monitors: T.Monitor[]; windows: T.AppWindow[] }>("list_sources"),
  devices: () =>
    invoke<{ microphones: T.AudioDevice[]; outputs: T.AudioDevice[] }>("list_devices"),
  encoders: () => invoke<T.EncoderInfo[]>("list_encoders"),
  picturePreview: (path: string) =>
    invoke<T.PicturePreview>("picture_preview", { path }),
  suspendHotkeys: (on: boolean) => invoke<void>("suspend_hotkeys", { on }),
  listenForHotkey: (on: boolean) => invoke<void>("listen_for_hotkey", { on }),
  hotkeyProblems: () => invoke<T.HotkeyProblem[]>("hotkey_problems"),
  skippedHotkey: () => invoke<T.SkippedHotkey | null>("skipped_hotkey"),

  clips: (filter: T.ClipFilter) => invoke<T.Clip[]>("list_clips", { filter }),
  clip: (id: number) => invoke<T.Clip | null>("get_clip", { id }),
  renameClip: (id: number, name: string) => invoke<void>("rename_clip", { id, name }),
  setClipGame: (id: number, game: string | null) => invoke<void>("set_clip_game", { id, game }),
  setFavorite: (ids: number[], favorite: boolean) =>
    invoke<void>("set_favorite", { ids, favorite }),
  setTrim: (id: number, inMs: number | null, outMs: number | null) =>
    invoke<void>("set_trim", { id, inMs, outMs }),
  deleteClips: (ids: number[], deleteFiles: boolean) =>
    invoke<T.Deleted>("delete_clips", { ids, deleteFiles }),
  undoDelete: (id: number) => invoke<number>("undo_delete", { id }),
  importFiles: (files: string[]) =>
    invoke<{ added: number[]; failed: string[] }>("import_files", { files }),
  trimClip: (id: number, inMs: number, outMs: number, lossless: boolean) =>
    invoke<T.Clip>("trim_clip", { id, inMs, outMs, lossless }),
  replacePlan: (id: number, inMs: number, outMs: number) =>
    invoke<T.ReplacePlan>("replace_plan", { id, inMs, outMs }),
  replaceClip: (id: number, inMs: number, outMs: number, lossless: boolean) =>
    invoke<T.Replaced>("replace_clip", { id, inMs, outMs, lossless }),
  revealClip: (id: number) => invoke<void>("reveal_clip", { id }),
  dragClips: (ids: number[], image: string | null, grab: [number, number] | null) =>
    invoke<void>("drag_clips", { ids, image, grab }),
  collections: () => invoke<T.Collection[]>("list_collections"),
  createCollection: (name: string, clips: number[]) =>
    invoke<number>("create_collection", { name, clips }),
  renameCollection: (id: number, name: string) => invoke<void>("rename_collection", { id, name }),
  deleteCollection: (id: number) => invoke<void>("delete_collection", { id }),
  setInCollection: (collection: number, clips: number[], present: boolean) =>
    invoke<void>("set_in_collection", { collection, clips, present }),
  libraryStats: () => invoke<T.LibraryStats>("library_stats"),
  storageInfo: () => invoke<T.StorageInfo>("storage_info"),
  runCleanup: () => invoke<number>("run_cleanup"),
  rescanLibrary: () => invoke<number>("rescan_library"),
  clearCache: () => invoke<void>("clear_cache"),

  projects: (limit?: number) =>
    invoke<T.ProjectSummary[]>("list_projects", { limit: limit ?? null }),
  project: (id: number) => invoke<T.ProjectRecord | null>("get_project", { id }),
  createProject: (name: string, doc: unknown) => invoke<number>("create_project", { name, doc }),
  saveProject: (
    id: number,
    doc: unknown,
    durationMs: number,
    clipCount: number,
    coverClip: number | null,
  ) => invoke<void>("save_project", { id, doc, durationMs, clipCount, coverClip }),
  renameProject: (id: number, name: string) => invoke<void>("rename_project", { id, name }),
  deleteProject: (id: number) => invoke<void>("delete_project", { id }),
  prepareMedia: (path: string) =>
    invoke<T.PreparedMedia>("prepare_media", { path, hevc: canPlayHevc() }),
  registerPicture: (path: string) => invoke<string>("register_picture", { path }),
  luts: () => invoke<T.LutInfo[]>("lut_list"),
  importLut: (path: string) => invoke<T.LutInfo>("lut_import", { path }),
  renameLut: (id: string, name: string) => invoke<T.LutInfo>("lut_rename", { id, name }),
  removeLut: (id: string) => invoke<void>("lut_remove", { id }),
  lutTable: (id: string) => invoke<ArrayBuffer>("lut_table", { id }),
  estimateExport: (doc: unknown, settings: T.ExportSettings) =>
    invoke<T.ExportEstimate>("estimate_export", { doc, settings }),
  startExport: (request: {
    name: string;
    projectId: number | null;
    doc: unknown;
    settings: T.ExportSettings;
    texts: T.TextImage[];
    folder: string | null;
  }) => invoke<number>("start_export", { request }),
  exports: () => invoke<T.ExportJob[]>("list_exports"),
  cancelExport: (id: number) => invoke<void>("cancel_export", { id }),
  dismissExport: (id: number) => invoke<void>("dismiss_export", { id }),

  settings: () => invoke<T.Settings>("get_settings"),
  updateSettings: (settings: T.Settings) => invoke<T.Settings>("update_settings", { settings }),
  appInfo: () => invoke<T.AppInfo>("app_info"),
  playClipSound: (volume: number) => invoke<void>("play_clip_sound", { volume }),
  startupState: () => invoke<T.StartupState>("startup_state"),
  nowPlayingPreview: (config: T.NowPlaying) => invoke<T.NowPlayingPreview | null>("now_playing_preview", { config }),
  inputOverlayWatch: (on: boolean) => invoke<void>("input_overlay_watch", { on }),
  inputOverlayTheme: (colors: T.InputTheme) => invoke<void>("input_overlay_theme", { colors }),
  perfSample: () => invoke<T.PerfSample>("perf_sample"),
  perfStop: () => invoke<void>("perf_stop"),
  readText: (id: number, seconds: number, area: { x: number; y: number; w: number; h: number }) =>
    invoke<T.TextRead>("read_text", { id, seconds, area }),
  shrinkClips: (ids: number[]) => invoke<T.ShrinkSummary>("shrink_clips", { ids }),
  shrinkInfo: () => invoke<T.ShrinkInfo>("shrink_info"),
  audioApps: () => invoke<T.AudioApps>("list_audio_apps"),
  simulateCaptureFault: (kind: CaptureFault) => invoke<void>("simulate_capture_fault", { kind }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  uiReady: () => invoke<void>("ui_ready"),
  quit: () => invoke<void>("quit_app"),
};

export interface Events {
  status: T.Status;
  "library-changed": null;
  "drag-end": { ids: number[]; dropped: boolean };
  "settings-changed": T.Settings;
  "hotkey-problems": T.HotkeyProblem[];
  "hotkey-combo": string;
  "hotkey-skipped": T.SkippedHotkey;
  "shrink-progress": T.ShrinkProgress;
  hotkey: T.HotkeyAction;
  notice: T.Notice;
  export: T.ExportJob;
  "trim-progress": number;
  "proxy-progress": [string, number];
  "input-overlay-live": T.InputLive;
}

export function on<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void) {
  let stop: UnlistenFn | null = null;
  let cancelled = false;
  void listen<Events[K]>(event, (e) => handler(e.payload)).then((fn) => {
    if (cancelled) fn();
    else stop = fn;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

const base = "http://media.localhost";

export const media = {
  play: (token: string) => `${base}/play/${token}`,
  file: (token: string) => `${base}/file/${token}`,
  thumb: (token: string) => `${base}/thumb/${token}`,
  strip: (token: string, frames: number) => `${base}/strip/${token}/${frames}`,
  wave: (token: string, track: number | "both" = 0) => `${base}/wave/${token}/${track}`,
  audio: (token: string, track: number) => `${base}/audio/${token}/${track}`,
  image: (token: string) => `${base}/image/${token}`,
};

let hevc: boolean | null = null;
export function canPlayHevc() {
  hevc ??= document.createElement("video").canPlayType('video/mp4; codecs="hvc1.1.6.L153.B0"') !== "";
  return hevc;
}

export function errorText(e: unknown) {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

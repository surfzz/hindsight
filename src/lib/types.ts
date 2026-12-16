export type CaptureState =
  | "off"
  | "waiting"
  | "starting"
  | "buffering"
  | "recording"
  | "paused"
  | "error";

export interface SessionInfo {
  encoder: string;
  hardware: boolean;
  codec: "h264" | "hevc";
  width: number;
  height: number;
  fps: number;
  bitrateKbps: number;
  capture: string;
  gpu: string;
  audioTracks: string[];
}

export interface RecordingStatus {
  path: string;
  seconds: number;
  paused: boolean;
  bytes: number;
}

export interface Status {
  state: CaptureState;
  backgroundCapture: boolean;
  replaySeconds: number;
  target: {
    kind: "game" | "window" | "monitor";
    name: string;
    game: string | null;
    /** Picked by Hindsight because the source follows the game. */
    automatic: boolean;
  } | null;
  message: string | null;
  session: SessionInfo | null;
  recording: RecordingStatus | null;
  micEnabled: boolean;
  micMuted: boolean;
  buffered: number;
  saving: boolean;
}

export interface EngineStats {
  captured: number;
  encoded: number;
  repeated: number;
  droppedEncoder: number;
  droppedLate: number;
  videoBytes: number;
  audioBytes: number;
  frameCpuUs: number;
  desktopLevel: number;
  micLevel: number;
}

export interface LiveStats {
  status: Status;
  stats: EngineStats | null;
  bufferBytes: number;
  bufferMemoryBytes: number;
  uptime: number;
}

export type ClipKind = "clip" | "recording" | "import" | "export";

export interface Clip {
  id: number;
  path: string;
  name: string;
  kind: ClipKind;
  game: string | null;
  createdAt: number;
  durationMs: number;
  width: number;
  height: number;
  fps: number;
  size: number;
  videoCodec: string | null;
  audioCodec: string | null;
  audioTracks: number;
  favorite: boolean;
  trimInMs: number | null;
  trimOutMs: number | null;
  projectId: number | null;
  probed: boolean;
  collections: number[];
  token: string;
  missing: boolean;
}

export type ClipSort = "newest" | "oldest" | "longest" | "shortest" | "name" | "largest";

export interface ClipFilter {
  kinds?: ClipKind[];
  search?: string;
  game?: string | null;
  favorites?: boolean;
  collection?: number | null;
  sort?: ClipSort;
  limit?: number | null;
}

export interface Deleted {
  count: number;
  undo: number | null;
  errors: string[];
}

export interface StartupState {
  registered: boolean;
  blocked: boolean;
}

export interface Collection {
  id: number;
  name: string;
  count: number;
}

export interface LibraryStats {
  totalBytes: number;
  clipCount: number;
  clipBytes: number;
  recordingCount: number;
  recordingBytes: number;
  exportCount: number;
  exportBytes: number;
  importCount: number;
  games: string[];
}

export interface StorageInfo {
  library: LibraryStats;
  libraryDir: string;
  diskFree: number;
  diskTotal: number;
  cacheBytes: number;
  limitBytes: number;
  cleanupCount: number;
  cleanupBytes: number;
}

export interface Monitor {
  device: string;
  name: string;
  width: number;
  height: number;
  refresh: number;
  primary: boolean;
}

export interface AppWindow {
  hwnd: number;
  title: string;
  app: string;
  exe: string;
  pid: number;
  width: number;
  height: number;
  fullscreen: boolean;
  minimized: boolean;
  isGame: boolean;
}

export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface EncoderInfo {
  name: string;
  label: string;
  vendor: "nvidia" | "amd" | "intel" | "software" | "other";
  codec: "h264" | "hevc";
  hardware: boolean;
}

export type Preset = "performance" | "balanced" | "quality" | "custom";

export interface AppRule {
  exe: string;
  name: string;
  volume: number;
  muted: boolean;
  live: boolean;
  before: [number, boolean] | null;
}

export interface ShrinkSummary {
  shrunk: number;
  skipped: number;
  savedBytes: number;
  failed: string[];
}

export interface ShrinkInfo {
  encoder: string | null;
  candidates: number;
  candidateBytes: number;
}

export interface ShrinkProgress {
  done: number;
  total: number;
  savedBytes: number;
  name: string;
}

export interface TextRead {
  text: string;
  lines: number;
  confidence: number;
  thumbnail: string;
  language: string;
}

export interface AudioApp {
  exe: string;
  name: string;
  icon: string | null;
  playing: boolean;
  present: boolean;
}

export interface AudioApps {
  apps: AudioApp[];
  perApp: boolean;
}

export type LayoutId = "classic" | "cutroom";

export interface Settings {
  general: {
    launchOnStartup: boolean;
    startMinimized: boolean;
    closeToTray: boolean;
    theme: "charcoal" | "midnight" | "slate" | "white" | "pink" | "gradient";
    accent: "white" | "black" | "blue" | "violet" | "teal" | "rose" | "red" | "amber";
    soundOnClip: boolean;
    soundVolume: number;
    overlayOnClip: boolean;
    showPerformance: boolean;
    gradientFrom: string;
    gradientTo: string;
    gradientAngle: number;
    /** How the window is laid out (Settings > Layouts). */
    layout: LayoutId;
    /** Whether a layout other than Classic uses its own colours instead of the theme and accent. */
    layoutColors: boolean;
  };
  recording: {
    backgroundCapture: boolean;
    mode: "auto" | "monitor" | "window";
    monitor: string | null;
    window: { exe: string; title: string } | null;
    replaySeconds: number;
    freshClips: boolean;
    preset: Preset;
    resolution: number;
    fps: number;
    codec: "h264" | "hevc";
    encoder: "auto" | "nvidia" | "amd" | "intel" | "software";
    autoBitrate: boolean;
    bitrateKbps: number;
    qualityVsSpeed: number;
    method: "auto" | "wgc" | "dda";
    cursor: boolean;
    gameColors: GameColor[];
    picture: OverlayPicture;
  };
  audio: {
    desktop: boolean;
    desktopSource: "system" | "game";
    outputDevice: string | null;
    desktopGain: number;
    microphone: boolean;
    micDevice: string | null;
    micGain: number;
    tracks: "mix" | "all" | "two";
    bitrateKbps: number;
    apps: AppRule[];
  };
  hotkeys: Record<HotkeyAction, string> & { strict: boolean };
  storage: {
    libraryDir: string;
    maxGb: number;
    autoCleanup: boolean;
    cleanupDays: number;
    cleanupRecordings: boolean;
    keepFavorites: boolean;
    bufferStorage: "auto" | "memory" | "disk";
    bufferMaxMb: number;
    shrinkAfterDays: number;
  };
  nowPlaying: NowPlaying;
  inputOverlay: InputOverlay;
  /** Proof mode: every gameplay key, the mouse and a clock burned into clips and recordings. */
  proof: { enabled: boolean; clickChatGuard: boolean };
  onboarded: boolean;
  /** The last version whose "What's new" was shown. Empty for settings from 1.2.36 and earlier. */
  seenVersion: string;
  version: number;
}

export interface NowPlaying {
  enabled: boolean;
  onScreen: boolean;
  inClips: boolean;
  show: "change" | "always";
  seconds: number;
  style: "notch" | "card" | "pill";
  position: "top-left" | "top" | "top-right" | "bottom-left" | "bottom-right" | "custom";
  x: number;
  y: number;
  size: "small" | "medium" | "large";
  color: "album" | "accent" | "custom";
  customColor: string;
  art: boolean;
  progress: boolean;
  browsers: boolean;
  /** How see-through the Glass card is, from 0 (nearly solid) to 100 (clearest). */
  glass: number;
}

/** One key on the input overlay, on a grid of key widths. `code` is a `KeyboardEvent.code`. */
export interface InputKey {
  code: string;
  x: number;
  y: number;
  w: number;
}

export type InputPreset = "full" | "wasd" | "fps" | "obby" | "custom";
export type InputPosition = "bottom-left" | "bottom-right" | "top-left" | "top-right" | "custom";

/** The input overlay: chosen keys and mouse, drawn into clips and recordings, never stored. */
export interface InputOverlay {
  enabled: boolean;
  preset: InputPreset;
  keys: InputKey[];
  mouse: boolean;
  /** The pad beside the mouse buttons. */
  movement: boolean;
  /** A short fading trail in the pad. */
  trail: boolean;
  /** How far the mouse moved this session, in the pad's corner. */
  distance: boolean;
  /** The mouse's DPI, to work out the distance. */
  dpi: number;
  /** Clicks per second in the left and right button. */
  cps: boolean;
  /** What keys and buttons light up in, as `#rrggbb`, or "" for the theme's accent. */
  keyColor: string;
  /** The trail's colour, as `#rrggbb`, or "" for the theme's text colour. */
  trailColor: string;
  position: InputPosition;
  x: number;
  y: number;
  /** Percent of the normal size, 50 to 200. */
  size: number;
  /** Percent, 20 to 100. */
  opacity: number;
}

/** What the input overlay lights up right now, each level from 0 (at rest) to 1 (held). */
export interface InputLive {
  keys: number[];
  left: number;
  right: number;
  wheel: number;
  /** The mouse trail, oldest to newest: x (-aspect to aspect), y (-1 to 1) and freshness (0 to 1). */
  trail: [number, number, number][];
  /** Like "6.21 m", or null when hidden. */
  distance: string | null;
  /** Clicks in the last second, left and right, when they are shown. */
  cps: [number, number] | null;
  /** Proof mode's date and time, or null when it is off. */
  clock?: string | null;
  /** Proof mode's note beside the clock, like "Keys hidden while typing". */
  note?: string | null;
  /** Proof mode is hiding the keys right now. */
  muted?: boolean;
  /** Proof mode's chips for keys outside its block, oldest first: lit level, how far in (0 to 1), place in the stack,
   *  the burst of colour from the last press (1 to 0), and whether it is shrinking away. */
  chips?: { name: string; level: number; show: number; slot: number; flash?: number; leaving?: boolean }[];
}

/** The theme colours the input overlay is drawn in, as `#rrggbb`. */
export interface InputTheme {
  surface: string;
  ink: string;
  accent: string;
  accentInk: string;
  light: boolean;
}

export interface NowPlayingPreview {
  song: { app: string; title: string; artist: string; playing: boolean } | null;
  image: string;
  width: number;
  height: number;
}

export interface OverlayPicture {
  enabled: boolean;
  path: string;
  position: "top-left" | "top-right" | "bottom-left" | "bottom-right" | "custom";
  x: number;
  y: number;
  /** Width as a percentage of the video's width. */
  size: number;
  opacity: number;
  /** Room from the edges as a percentage of the video's width. */
  margin: number;
}

/** The overlay picture as the settings page shows it. */
export interface PicturePreview {
  /** A data URL for a still picture, or the file itself for a moving one. */
  dataUrl: string;
  width: number;
  height: number;
  /** Set when the picture moves (animated GIF, APNG or WebP): what capture keeps of it. */
  moving: {
    frames: number;
    loopMs: number;
    keptWidth: number;
    keptHeight: number;
    megabytes: number;
  } | null;
}

export interface GameColor {
  game: string;
  brightness: number;
  contrast: number;
  saturation: number;
  since: number;
  /** An imported LUT (look) applied before the sliders; empty for none. */
  lut?: string;
  /** How much of the LUT shows, 0..1. */
  lutStrength?: number;
}

/** An imported LUT (colour look), kept in the app's data folder. */
export interface LutInfo {
  id: string;
  name: string;
  /** Grid points per side. */
  size: number;
  /** The kind of file it came from, like "cube" or "3dl". */
  format: string;
  /** The original file name. */
  source: string;
  added: number;
}

export type HotkeyAction =
  | "saveReplay"
  | "toggleRecording"
  | "pauseRecording"
  | "openApp"
  | "toggleMic"
  | "toggleProof";

export interface HotkeyProblem {
  action: HotkeyAction;
  combo: string;
  reason: string;
  shared: boolean;
}

/** The last hotkey press that strict keybinds ignored, kept in memory only. */
export interface SkippedHotkey {
  action: HotkeyAction;
  keys: string[];
  secondsAgo: number;
}

export interface MediaInfo {
  durationMs: number;
  width: number;
  height: number;
  fps: number;
  size: number;
  container: string;
  videoCodec: string | null;
  pixelFormat: string | null;
  audioCodec: string | null;
  audioTracks: number;
}

export interface PreparedMedia {
  token: string;
  path: string;
  name: string;
  info: MediaInfo;
  proxied: boolean;
}

export interface ProjectSummary {
  id: number;
  name: string;
  durationMs: number;
  clipCount: number;
  coverClip: number | null;
  createdAt: number;
  updatedAt: number;
}

export interface ProjectRecord extends ProjectSummary {
  doc: unknown;
}

export type ExportFormat = "h264" | "hevc" | "webm";
export type ExportQuality = "low" | "medium" | "high" | "custom";

export interface ExportSettings {
  resolution: number;
  fps: number;
  format: ExportFormat;
  quality: ExportQuality;
  bitrateKbps: number;
  hardware: boolean;
}

export interface ExportEstimate {
  bytes: number;
  kbps: number;
  fps: number;
  width: number;
  height: number;
  duration: number;
  encoder: string;
  hardware: boolean;
}

export interface TextImage {
  id: string;
  image: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ExportJob {
  id: number;
  name: string;
  path: string;
  state: "queued" | "running" | "done" | "failed" | "cancelled";
  paused: boolean;
  progress: number;
  fps: number;
  speed: number;
  remaining: number | null;
  bytes: number;
  encoder: string;
  error: string | null;
  clipId: number | null;
}

export interface PerfSample {
  cpuCore: number;
  cpuUi: number;
  memoryCore: number;
  memoryUi: number;
  gpu3d: number | null;
  gpuEncode: number | null;
  processes: number;
}

export interface AppInfo {
  logDir: string;
  version: string;
  ffmpeg: string | null;
  libraryDir: string;
  exportsDir: string;
  dataDir: string;
}

export interface Notice {
  level: "info" | "success" | "error";
  title: string;
  detail: string | null;
}

/** What replacing a clip's file with its trim would do. */
export interface ReplacePlan {
  /** Editor projects that use the clip; their parts move to match the new file. */
  projects: string[];
  /** Why it can't be done, if it can't. */
  blocked: string | null;
}

export interface Replaced {
  clip: Clip;
  /** Editor projects that were moved to match the new file. */
  projects: number[];
  /** Set when the original could not go to the Recycle Bin and was kept here instead. */
  keptOriginal: string | null;
}

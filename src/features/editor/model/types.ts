export type Aspect = "16:9" | "9:16" | "1:1";
export type Fit = "fit" | "fill" | "stretch";
export type TransitionType =
  | "none"
  | "crossfade"
  | "dipBlack"
  | "dipWhite"
  | "wipeLeft"
  | "slideLeft"
  | "slideUp"
  | "circle";

export interface Crop {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ColorAdjust {
  brightness: number;
  contrast: number;
  saturation: number;
}

export const NO_COLOR: ColorAdjust = { brightness: 1, contrast: 1, saturation: 1 };

export const LOOKS: { value: string; label: string; color: ColorAdjust }[] = [
  { value: "natural", label: "Natural", color: NO_COLOR },
  { value: "vivid", label: "Vivid", color: { brightness: 1.03, contrast: 1.1, saturation: 1.35 } },
  { value: "soft", label: "Soft", color: { brightness: 1.03, contrast: 0.9, saturation: 0.8 } },
  { value: "mono", label: "B&W", color: { brightness: 1, contrast: 1.1, saturation: 0 } },
];

export function isNeutral(c: ColorAdjust) {
  return c.brightness === 1 && c.contrast === 1 && c.saturation === 1;
}

export function colorFilter(c: ColorAdjust | undefined) {
  if (!c || isNeutral(c)) return "";
  return `brightness(${c.brightness}) contrast(${c.contrast}) saturate(${c.saturation})`;
}

export type BlurWeighting = "even" | "smooth";

export interface MotionBlur {
  enabled: boolean;
  amount: number;
  fps: 30 | 60;
  weighting: BlurWeighting;
}

export const NO_BLUR: MotionBlur = { enabled: false, amount: 1, fps: 60, weighting: "even" };

export function blurFrames(mb: MotionBlur, fps: number, speed: number) {
  if (!mb.enabled || !fps) return 1;
  return Math.max(1, Math.round((mb.amount * fps * speed) / mb.fps));
}

export interface TimelineClip {
  id: string;
  mediaId: number | null;
  path: string;
  name: string;
  sourceDuration: number;
  width: number;
  height: number;
  fps: number;
  audioTracks: number;
  in: number;
  out: number;
  speed: number;
  volume: number;
  muted: boolean;
  gameVolume: number;
  micVolume: number;
  fadeIn: number;
  fadeOut: number;
  crop: Crop;
  fit: Fit;
  scale: number;
  offsetX: number;
  offsetY: number;
  transition: { type: TransitionType; duration: number };
  color: ColorAdjust;
  /** Empty time on the timeline before this clip, in seconds. */
  gap: number;
}

export type FontChoice = "sans" | "heavy" | "serif" | "mono" | "hand";

export interface TextOverlay {
  id: string;
  text: string;
  start: number;
  duration: number;
  x: number;
  y: number;
  size: number;
  font: FontChoice;
  bold: boolean;
  color: string;
  background: string | null;
  outline: boolean;
  align: "left" | "center" | "right";
  fade: number;
}

export interface MusicClip {
  id: string;
  path: string;
  name: string;
  start: number;
  in: number;
  duration: number;
  sourceDuration: number;
  volume: number;
  fadeIn: number;
  fadeOut: number;
}

export interface Doc {
  version: 1;
  aspect: Aspect;
  background: "black" | "blur";
  masterVolume: number;
  motionBlur: MotionBlur;
  clips: TimelineClip[];
  texts: TextOverlay[];
  music: MusicClip[];
}

export const TRANSITIONS: { value: TransitionType; label: string }[] = [
  { value: "none", label: "Cut" },
  { value: "crossfade", label: "Crossfade" },
  { value: "dipBlack", label: "Dip to black" },
  { value: "dipWhite", label: "Flash" },
  { value: "wipeLeft", label: "Wipe" },
  { value: "slideLeft", label: "Slide left" },
  { value: "slideUp", label: "Slide up" },
  { value: "circle", label: "Circle" },
];

export const FONTS: { value: FontChoice; label: string; family: string }[] = [
  { value: "sans", label: "Geist", family: '"Geist Variable", "Segoe UI", sans-serif' },
  { value: "heavy", label: "Impact", family: 'Impact, "Arial Black", sans-serif' },
  { value: "serif", label: "Georgia", family: "Georgia, serif" },
  { value: "mono", label: "Geist Mono", family: '"Geist Mono Variable", Consolas, monospace' },
  { value: "hand", label: "Ink Free", family: '"Ink Free", "Segoe Print", cursive' },
];

export function fontFamily(f: FontChoice) {
  return FONTS.find((x) => x.value === f)?.family ?? FONTS[0].family;
}

export function emptyDoc(): Doc {
  return {
    version: 1,
    aspect: "16:9",
    background: "black",
    masterVolume: 1,
    motionBlur: NO_BLUR,
    clips: [],
    texts: [],
    music: [],
  };
}

export const MIN_CLIP = 0.1;
export const FULL_CROP: Crop = { x: 0, y: 0, w: 1, h: 1 };

let counter = 0;
export function uid() {
  return `${Date.now().toString(36)}${(counter++).toString(36)}${Math.random().toString(36).slice(2, 6)}`;
}

export function normalize(raw: unknown): Doc {
  const d = (raw ?? {}) as Partial<Doc>;
  const base = emptyDoc();
  return {
    ...base,
    ...d,
    clips: (d.clips ?? []).map((c) => ({
      ...c,
      speed: c.speed ?? 1,
      volume: c.volume ?? 1,
      muted: c.muted ?? false,
      gameVolume: c.gameVolume ?? 1,
      micVolume: c.micVolume ?? 1,
      fadeIn: c.fadeIn ?? 0,
      fadeOut: c.fadeOut ?? 0,
      crop: c.crop ?? FULL_CROP,
      fit: c.fit ?? "fit",
      scale: c.scale ?? 1,
      offsetX: c.offsetX ?? 0,
      offsetY: c.offsetY ?? 0,
      transition: c.transition ?? { type: "none", duration: 0.5 },
      color: c.color ?? NO_COLOR,
      gap: Math.max(0, c.gap ?? 0),
    })),
    motionBlur: { ...NO_BLUR, ...(d.motionBlur ?? {}) },
    texts: d.texts ?? [],
    music: d.music ?? [],
  };
}

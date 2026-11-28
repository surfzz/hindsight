import type { Preset, Settings } from "@/lib/types";

export function applyPreset(s: Settings, preset: Preset) {
  const r = s.recording;
  r.preset = preset;
  if (preset === "custom") return;
  r.fps = 60;
  r.codec = "h264";
  r.encoder = "auto";
  r.autoBitrate = true;
  r.resolution = { performance: 1080, balanced: 1440, quality: 0 }[preset];
  r.qualityVsSpeed = { performance: 0, balanced: 50, quality: 100 }[preset];
}

export function bitrateFor(s: Settings, width: number, height: number) {
  const r = s.recording;
  if (!r.autoBitrate) return r.bitrateKbps;
  const pixels = (width * height) / (1920 * 1080);
  const rate = r.fps / 60;
  const factor = {
    performance: 0.75,
    balanced: 1,
    quality: 1.9,
    custom: 1 + (r.qualityVsSpeed / 100) * 0.6,
  }[r.preset];
  const codec = r.codec === "hevc" ? 0.7 : 1;
  const kbps = 18000 * pixels ** 0.8 * rate ** 0.5 * factor * codec;
  return Math.min(150000, Math.max(2000, Math.round(kbps / 500) * 500));
}

export const PRESETS: { value: Preset; label: string; text: string }[] = [
  {
    value: "performance",
    label: "Performance",
    text: "Lowest overhead. 1080p60 on the hardware encoder, no on-screen messages.",
  },
  { value: "balanced", label: "Balanced", text: "Good quality at little cost. Up to 1440p60. Recommended." },
  { value: "quality", label: "Quality", text: "Source resolution and nearly twice the bitrate. Larger files." },
  { value: "custom", label: "Custom", text: "Choose everything yourself." },
];

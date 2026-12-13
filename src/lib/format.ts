export function duration(seconds: number) {
  const s = Math.max(0, Math.round(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function timecode(seconds: number) {
  const t = Math.max(0, seconds);
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const s = Math.floor(t % 60);
  const c = Math.floor((t * 100) % 100);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${h > 0 ? `${h}:` : ""}${two(m)}:${two(s)}.${two(c)}`;
}

export function bytes(n: number) {
  if (n < 1000) return `${Math.round(n)} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n;
  let i = -1;
  do {
    v /= 1000;
    i++;
  } while (v >= 999.5 && i < units.length - 1);
  return `${v < 10 && i > 0 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

export function bitrate(kbps: number) {
  return kbps >= 1000 ? `${(kbps / 1000).toFixed(kbps % 1000 === 0 ? 0 : 1)} Mbps` : `${kbps} kbps`;
}

const day = 86_400_000;

export function relativeDate(ms: number) {
  const d = new Date(ms);
  const now = new Date();
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const ago = Date.now() - ms;
  if (ago < 60_000) return "Just now";
  if (ago < 3_600_000) return `${Math.floor(ago / 60_000)} min ago`;
  if (ago < 6 * 3_600_000) return `${Math.floor(ago / 3_600_000)} h ago`;
  if (ms >= start) return `Today ${time}`;
  if (ms >= start - day) return `Yesterday ${time}`;
  if (ms >= start - 6 * day) return `${d.toLocaleDateString(undefined, { weekday: "long" })} ${time}`;
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: d.getFullYear() === now.getFullYear() ? undefined : "numeric",
  });
}

export function fullDate(ms: number) {
  return new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function resolutionLabel(width: number, height: number) {
  const short = Math.min(width, height);
  if (!short) return "";
  if (short >= 2160) return "4K";
  for (const known of [1440, 1080, 720, 480]) {
    if (Math.abs(short - known) <= 8) return `${known}p`;
  }
  return `${width}×${height}`;
}

export function fpsLabel(fps: number) {
  if (!fps) return "";
  return Math.abs(fps - Math.round(fps)) < 0.05 ? `${Math.round(fps)} FPS` : `${fps.toFixed(2)} FPS`;
}

export function plural(n: number, one: string, many = `${one}s`) {
  return `${n} ${n === 1 ? one : many}`;
}

export function fileName(path: string) {
  return path.split(/[\\/]/).pop() ?? path;
}

export function clamp(v: number, min: number, max: number) {
  return Math.min(Math.max(v, min), max);
}

export function versionLabel(version: string | null | undefined) {
  return version ? `BETA ${version}` : "";
}

/** A hotkey as people read it: "Alt+F8", "Caps Lock" (stored as "CapsLock"). */
export function keyLabel(combo: string): string {
  return combo
    .split("+")
    .map((k) => (k === "CapsLock" ? "Caps Lock" : k))
    .join("+");
}

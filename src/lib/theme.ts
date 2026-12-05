import type { Settings } from "./types";

type General = Settings["general"];
type Rgb = [number, number, number];

const HEX = /^#[0-9a-f]{6}$/i;
export const DEFAULT_GRADIENT = { from: "#2a1b6e", to: "#0f6a8c", angle: 135 };

export const GRADIENTS: { label: string; from: string; to: string; angle: number }[] = [
  { label: "Deep sea", from: "#2a1b6e", to: "#0f6a8c", angle: 135 },
  { label: "Sunset", from: "#ff5f6d", to: "#ffc371", angle: 135 },
  { label: "Aurora", from: "#0b3d2e", to: "#3f2b96", angle: 160 },
  { label: "Grape", from: "#41295a", to: "#2f0743", angle: 135 },
  { label: "Ember", from: "#3a0d0d", to: "#b33a1c", angle: 120 },
  { label: "Peach", from: "#fbd3e9", to: "#bb377d", angle: 135 },
  { label: "Mint", from: "#d4fc79", to: "#96e6a1", angle: 120 },
  { label: "Night", from: "#0f2027", to: "#2c5364", angle: 180 },
];

function rgb(hex: string): Rgb {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function hex(c: Rgb) {
  return `#${c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;
}

function luminance(c: Rgb) {
  const [r, g, b] = c.map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function gradientOf(g: Pick<General, "gradientFrom" | "gradientTo" | "gradientAngle">) {
  const from = HEX.test(g.gradientFrom) ? g.gradientFrom : DEFAULT_GRADIENT.from;
  const to = HEX.test(g.gradientTo) ? g.gradientTo : DEFAULT_GRADIENT.to;
  const angle = Number.isFinite(g.gradientAngle) ? Math.round(Math.min(360, Math.max(0, g.gradientAngle))) : 135;
  const a = rgb(from);
  const b = rgb(to);
  const mid: Rgb = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
  return {
    css: `linear-gradient(${angle}deg, ${from}, ${to})`,
    mid: hex(mid),
    light: luminance(mid) > 0.42,
  };
}

const DARK_MIDDLE =
  "radial-gradient(ellipse 72% 68% at 50% 50%, rgb(0 0 0 / 0.64), rgb(0 0 0 / 0.42) 58%, rgb(0 0 0 / 0.16))";
const LIGHT_MIDDLE =
  "radial-gradient(ellipse 72% 68% at 50% 50%, rgb(0 0 0 / 0.12), rgb(0 0 0 / 0.05) 58%, rgb(0 0 0 / 0)), linear-gradient(rgb(255 255 255 / 0.4), rgb(255 255 255 / 0.4))";

export function applyTheme(g: General) {
  const root = document.documentElement;
  root.dataset.theme = g.theme;
  root.dataset.accent = g.accent;
  if (g.theme === "gradient") {
    const grad = gradientOf(g);
    root.style.setProperty("--app", grad.mid);
    root.style.setProperty("--app-fill", grad.css);
    root.style.setProperty("--panel-fill", `${grad.light ? LIGHT_MIDDLE : DARK_MIDDLE}, ${grad.css}`);
    root.dataset.scheme = grad.light ? "light" : "dark";
  } else {
    root.style.removeProperty("--app");
    root.style.removeProperty("--app-fill");
    root.style.removeProperty("--panel-fill");
    root.dataset.scheme = g.theme === "white" || g.theme === "pink" ? "light" : "dark";
  }
}

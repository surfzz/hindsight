import type { CSSProperties } from "react";
import { layoutInfo, layoutPalette } from "./layouts";
import type { InputTheme, Settings } from "./types";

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

function contrast(x: number, y: number) {
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** Colours along the gradient, blended in sRGB like the browser does. */
function stops(a: Rgb, b: Rgb, n = 11): Rgb[] {
  return Array.from({ length: n }, (_, i) => {
    const t = i / (n - 1);
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] as Rgb;
  });
}

function worst(lums: number[], ink: number) {
  return Math.min(...lums.map((l) => contrast(l, ink)));
}

// --ink of the dark and light schemes in styles.css, used to choose a gradient's scheme.
const LIGHT_INK = luminance(rgb("#eceef2"));
const DARK_INK = luminance(rgb("#14161b"));

/**
 * The weakest black (light = false) or white (light = true) layer, between `min` and `max`, that
 * gives every colour in `checks` its contrast against every point of the gradient. `shade` is the
 * black that other layers already add on top. Colours are theme tokens read from styles.css.
 */
function layerFor(
  colors: Rgb[],
  light: boolean,
  checks: [color: string, target: number][],
  min: number,
  max: number,
  shade = 0,
) {
  const over = light ? 255 : 0;
  const inks = checks.filter(([c]) => HEX.test(c)).map(([c, t]) => [luminance(rgb(c)), t] as const);
  if (!inks.length) return min;
  for (let a = min; a < max; a += 0.02) {
    const lums = colors.map((c) => luminance(c.map((v) => (v + (over - v) * a) * (1 - shade)) as Rgb));
    if (inks.every(([ink, target]) => worst(lums, ink) >= target)) return a;
  }
  return max;
}

/**
 * Gradient colours along the top bar, where the frame's icons sit. The gradient is fixed to the
 * window, so which part of it shows up there depends on the window's shape and the angle.
 */
function topBar(a: Rgb, b: Rgb, angle: number, w: number, h: number): Rgb[] {
  const rad = (angle * Math.PI) / 180;
  const sin = Math.sin(rad);
  const cos = Math.cos(rad);
  const length = Math.abs(w * sin) + Math.abs(h * cos) || 1;
  const out: Rgb[] = [];
  for (const y of [0, 26, 56]) {
    for (let i = 0; i <= 24; i++) {
      const x = (w * i) / 24;
      const t = Math.min(1, Math.max(0, 0.5 + ((x - w / 2) * sin - (y - h / 2) * cos) / length));
      out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]);
    }
  }
  return out;
}

const fill = (light: boolean, a: number) => {
  const c = `rgb(${light ? "255 255 255" : "0 0 0"} / ${a.toFixed(2)})`;
  return `linear-gradient(${c}, ${c})`;
};

export function gradientOf(g: Pick<General, "gradientFrom" | "gradientTo" | "gradientAngle">) {
  const from = HEX.test(g.gradientFrom) ? g.gradientFrom : DEFAULT_GRADIENT.from;
  const to = HEX.test(g.gradientTo) ? g.gradientTo : DEFAULT_GRADIENT.to;
  const angle = Number.isFinite(g.gradientAngle) ? Math.round(Math.min(360, Math.max(0, g.gradientAngle))) : 135;
  const a = rgb(from);
  const b = rgb(to);
  const mid: Rgb = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
  const lum = luminance(mid);
  const lums = stops(a, b).map(luminance);
  // Dark text when it beats light text at the gradient's worst point, not just in the middle:
  // a gradient that runs from pastel to mid-tone (Peach) reads far better with dark text.
  const light = worst(lums, DARK_INK) > worst(lums, LIGHT_INK);
  return {
    css: `linear-gradient(${angle}deg, ${from}, ${to})`,
    mid: hex(mid),
    light,
    lum,
    stops: stops(a, b),
    from: a,
    to: b,
    angle,
    /** Luminance of the lighter of the two colours. */
    brightest: Math.max(luminance(a), luminance(b)),
  };
}

const DARK_MIDDLE =
  "radial-gradient(ellipse 72% 68% at 50% 50%, rgb(0 0 0 / 0.64), rgb(0 0 0 / 0.42) 58%, rgb(0 0 0 / 0.16))";
/** Black the dark panel's edge already gets from DARK_MIDDLE. */
const DARK_EDGE = 0.16;
/** Contrast --dim needs on a dark panel's edge before it gets a deeper layer. */
const PANEL_DARK_TARGET = 4;
const LIGHT_MIDDLE =
  "radial-gradient(ellipse 72% 68% at 50% 50%, rgb(0 0 0 / 0.12), rgb(0 0 0 / 0.05) 58%, rgb(0 0 0 / 0))";
/** Black LIGHT_MIDDLE adds where side bars and section titles sit. */
const LIGHT_SHADE = 0.05;

/** Matches the key the window passes to the loading screen (theme_key in window.rs). */
function themeKey(g: General) {
  const palette = layoutPalette(g);
  if (palette) return `layout:${palette.id}`;
  return g.theme === "gradient" ? `gradient:${g.gradientFrom}:${g.gradientTo}:${g.gradientAngle}` : g.theme;
}

const GRADIENT_VARS = ["--app", "--app-fill", "--panel-fill", "--glass"];

let current: General | undefined;
let resizeTimer: number | undefined;

/** Which part of the gradient sits behind the top bar changes with the window's shape. */
function onResize() {
  window.clearTimeout(resizeTimer);
  resizeTimer = window.setTimeout(() => {
    if (current?.theme === "gradient") applyTheme(current);
  }, 200);
}

export function applyTheme(g: General) {
  const root = document.documentElement;
  if (!current) window.addEventListener("resize", onResize);
  current = g;
  // The theme is laid down first without the layout, so the colours read below are the theme's own.
  delete root.dataset.layout;
  delete root.dataset.layoutColors;
  root.dataset.theme = g.theme;
  root.dataset.accent = g.accent;
  if (g.theme === "gradient") {
    const grad = gradientOf(g);
    root.style.setProperty("--app", grad.mid);
    root.dataset.scheme = grad.light ? "light" : "dark";
    // The frame (top bar, nav pill, window buttons) and the panel's edges sit right on the
    // gradient. The frame's layer is sized for the part of the gradient behind the top bar, the
    // only place it has icons, so the rest of the user's colours are not dimmed for nothing. Where their quiet icons and text would get too faint, a black or white layer just
    // strong enough is laid over it; gradients that already read well are left as chosen.
    const css = getComputedStyle(root);
    const token = (name: string) => css.getPropertyValue(name).trim();
    const bar = topBar(grad.from, grad.to, grad.angle, window.innerWidth || 1320, window.innerHeight || 840);
    const frame = layerFor(bar, grad.light, [[token("--chrome-dim"), 4.5], [token("--chrome-rec"), 3]], 0, 0.6);
    root.style.setProperty("--app-fill", frame > 0 ? `${fill(grad.light, frame)}, ${grad.css}` : grad.css);
    const panel = grad.light
      ? layerFor(grad.stops, true, [[token("--dim"), 4.6], [token("--faint"), 4.9]], 0.4, 0.65, LIGHT_SHADE)
      : layerFor(grad.stops, false, [[token("--dim"), PANEL_DARK_TARGET]], 0, 0.3, DARK_EDGE);
    const middle = grad.light ? LIGHT_MIDDLE : DARK_MIDDLE;
    root.style.setProperty(
      "--panel-fill",
      panel > 0 ? `${middle}, ${fill(grad.light, panel)}, ${grad.css}` : `${middle}, ${grad.css}`,
    );
    // Panels let the gradient show through, less so on brighter gradients to keep text readable.
    const glass = grad.light ? 0.74 : Math.min(0.8, 0.47 + grad.lum * 0.95);
    root.style.setProperty("--glass", glass.toFixed(2));
  } else {
    for (const name of GRADIENT_VARS) root.style.removeProperty(name);
    root.dataset.scheme = g.theme === "white" || g.theme === "pink" ? "light" : "dark";
  }
  // The in-game input overlay and the Proof preview keep the theme's colours in every layout.
  themeColors = readThemeColors();
  applyLayout(g);
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    saveBoot(g);
    for (const fn of settled) fn();
  }, 300);
}

let saveTimer: number | undefined;
const settled = new Set<() => void>();

/** Runs `fn` each time a new theme has been applied and its colours can be read. */
export function whenThemeSettles(fn: () => void) {
  settled.add(fn);
  return () => void settled.delete(fn);
}

/** A theme token as `#rrggbb`, solid, whatever colour syntax the stylesheet uses. */
function solid(value: string, fallback: string) {
  const ctx = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  if (!ctx || !value) return fallback;
  ctx.fillStyle = fallback;
  ctx.fillStyle = value;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
  if (!a) return fallback;
  return "#" + [r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("");
}

/**
 * Lays the window out as Settings > Layouts says (src/layouts.css). A layout with its own colours
 * starts from the plain dark theme and blue accent, which its colours then replace,
 * so nothing from the user's theme or gradient shows through in between.
 */
function applyLayout(g: General) {
  const root = document.documentElement;
  const info = layoutInfo(g.layout);
  if (info.id === "classic") return;
  root.dataset.layout = info.id;
  const palette = layoutPalette(g);
  if (!palette) return;
  root.dataset.layoutColors = "";
  root.dataset.theme = "charcoal";
  root.dataset.accent = "blue";
  root.dataset.scheme = "dark";
  for (const name of GRADIENT_VARS) root.style.removeProperty(name);
}

let themeColors: InputTheme | undefined;

/** The colours the input overlay is drawn in: the theme's key surface, text and accent. */
export function inputThemeColors(): InputTheme {
  return themeColors ?? readThemeColors();
}

function readThemeColors(): InputTheme {
  const root = document.documentElement;
  const css = getComputedStyle(root);
  const read = (name: string) => css.getPropertyValue(name).trim();
  return {
    surface: solid(read("--raised"), "#212429"),
    ink: solid(read("--ink"), "#eceef2"),
    accent: solid(read("--accent"), "#4c7dff"),
    accentInk: solid(read("--accent-ink"), "#ffffff"),
    light: root.dataset.scheme === "light",
  };
}

/** Saves what the loading screen needs to draw this theme before the app has loaded. */
function saveBoot(g: General) {
  const root = document.documentElement;
  const css = getComputedStyle(root);
  const read = (name: string) => css.getPropertyValue(name).trim();
  const vars: Record<string, string> = {
    "--boot-fill": read("--app-fill"),
    "--boot-panel": read("--panel-fill"),
    "--boot-accent": read("--accent-fg"),
    "--boot-ink": read("--ink"),
  };
  for (const name of GRADIENT_VARS) {
    const value = root.style.getPropertyValue(name);
    if (value) vars[name] = value;
  }
  try {
    localStorage.setItem(
      "hindsight-boot",
      JSON.stringify({
        key: themeKey(g),
        layout: root.dataset.layout,
        theme: root.dataset.theme,
        accent: root.dataset.accent,
        scheme: root.dataset.scheme,
        vars,
      }),
    );
  } catch {
    // Storage can be full or off; the loading screen then uses the window's colour.
  }
}

/**
 * The theme's colours for the input overlay previews, which src/layouts.css uses in place of a
 * layout's own colours, so the previews keep showing the overlay as it is drawn in clips.
 */
export function pinColors(c: InputTheme) {
  return {
    "--pin-raised": c.surface,
    "--pin-ink": c.ink,
    "--pin-accent": c.accent,
    "--pin-accent-ink": c.accentInk,
  } as CSSProperties;
}

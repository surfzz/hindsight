import { useEffect, useRef, useState } from "react";
import { Keyboard, Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input, NumberInput, Segmented, Slider } from "@/components/ui/form";
import { useApp } from "@/app/store";
import { api, on } from "@/lib/api";
import { cn } from "@/lib/cn";
import { inputThemeColors, pinColors, whenThemeSettles } from "@/lib/theme";
import type { InputKey, InputLive, InputOverlay, InputPosition, InputPreset, InputTheme } from "@/lib/types";
import { NowPlayingScene } from "./NowPlayingScene";
import { Group, Row, Toggle, useSettings } from "./parts";

/*
 * The input overlay's look, kept in step with src-tauri/src/inputs/paint.rs so the preview here
 * is the picture that goes into a clip. Sizes are pixels of a 1080p frame at 100 %.
 */
const UNIT = 56;
const GAP = 6;
const KEY_ROUND = 12;
const SPACING = 10;
const EDGE = 1;
const COLUMN = 4 * UNIT - GAP;
const PILL = UNIT - GAP;
const MIDDLE = 20;
const PAD_MIN = 2 * UNIT - GAP;
const PAD_ROUND = 16;
const PAD_INSET = 14;
const TRAIL = 5;
const PILL_TEXT = 16;
const CPS_TEXT = 12;
/** Where a button's name and its clicks per second sit, as parts of the pill's height. */
const NAME_AT = 0.35;
const CPS_AT = 0.72;
const FONT = '"Segoe UI Variable Text", "Segoe UI", sans-serif';
const FRAME = { width: 1920, height: 1080 };
/* Proof mode's date and time bar, as in paint.rs. */
const STAMP = 34;
const STAMP_MIN = 440;
const STAMP_INSET = 14;
const CLOCK_TEXT = 17;
const NOTE_TEXT = 13;
/* Proof mode's chips for keys outside the block, as in paint.rs. */
const CHIP_W = 118;
const CHIP_H = 36;
const CHIP_MIN = 56;
const CHIP_SPACING = 16;
const CHIP_TEXT = 15;
const CHIP_FROM = 0.5;
const CHIP_TO = 0.55;
const CHIP_BUMP = 0.06;
const BURST = 0.45;
const BURST_LIGHT = 0.42;
const CHIP_COLS = 2;
const CHIP_PER_COL = 7;
const CHIP_AREA_W = CHIP_COLS * CHIP_W + (CHIP_COLS - 1) * GAP;
/** How faint keys are while Proof mode hides them. */
const MUTED = 0.4;
const MAX_KEYS = 32;

type Box = { l: number; t: number; r: number; b: number };

interface Layout {
  keys: Box[];
  /** Left, middle and right button. */
  buttons: [Box, Box, Box] | null;
  pad: Box | null;
  /** Proof mode's date and time bar across the top. */
  stamp: Box | null;
  /** Proof mode's column of chips, on the side facing into the screen. */
  side: { column: Box; left: boolean; fromTop: boolean } | null;
  width: number;
  height: number;
}

/**
 * The layout, with Proof mode's bar across the top when `stamp` is set (as `Layout::with_stamp`),
 * and its chips' column beside it when `side` is given (as `Layout::with_side`).
 */
export function layoutOf(keys: InputKey[], mouse: boolean, pad: boolean, stamp = false, side?: [boolean, boolean]): Layout {
  const l = plainLayout(keys, mouse, pad);
  if (!stamp) return l;
  const down = STAMP + GAP;
  const shift = (r: Box): Box => ({ l: r.l, t: r.t + down, r: r.r, b: r.b + down });
  const width = Math.max(l.width, STAMP_MIN + 2 * EDGE);
  const stamped: Layout = {
    keys: l.keys.map(shift),
    buttons: l.buttons && [shift(l.buttons[0]), shift(l.buttons[1]), shift(l.buttons[2])],
    pad: l.pad && shift(l.pad),
    stamp: { l: EDGE, t: EDGE, r: width - EDGE, b: EDGE + STAMP },
    side: null,
    width,
    height: l.height + down,
  };
  return side ? withSide(stamped, side[0], side[1]) : stamped;
}

function withSide(l: Layout, left: boolean, fromTop: boolean): Layout {
  const room = CHIP_AREA_W + CHIP_SPACING;
  const over = (r: Box): Box => ({ l: r.l + room, t: r.t, r: r.r + room, b: r.b });
  const at = left ? EDGE : l.width - EDGE + CHIP_SPACING;
  const column = { l: at, t: EDGE, r: at + CHIP_AREA_W, b: l.height - EDGE };
  const moved = left
    ? { keys: l.keys.map(over), buttons: l.buttons && ([over(l.buttons[0]), over(l.buttons[1]), over(l.buttons[2])] as Layout["buttons"]), pad: l.pad && over(l.pad), stamp: l.stamp && over(l.stamp) }
    : {};
  return { ...l, ...moved, side: { column, left, fromTop }, width: l.width + room };
}

/** Which way Proof mode's chips go: toward the middle of the screen from the overlay's corner. As `side_of`. */
export function sideOf(o: InputOverlay): [boolean, boolean] {
  switch (o.position) {
    case "custom":
      return [o.x >= 0.5, o.y < 0.5];
    case "top-left":
      return [false, true];
    case "top-right":
      return [true, true];
    case "bottom-right":
      return [true, false];
    default:
      return [false, false];
  }
}

type Chip = NonNullable<InputLive["chips"]>[number];

/** A springy pop from 0 to 1 with one soft overshoot. As `spring`. */
function spring(p: number) {
  const x = Math.min(1, Math.max(0, p));
  return x >= 1 ? 1 : 1 - Math.exp(-6 * x) * Math.cos(9 * x);
}

/** How a chip looks: its full-size box, how solid it is, its scale around the middle of its block side,
 *  and its burst of colour. As `chip_look`. */
function chipLook(side: NonNullable<Layout["side"]>, chip: Chip) {
  const w = Math.min(CHIP_W, Math.max(CHIP_MIN, 26 + 8 * [...chip.name].length));
  const h = CHIP_H;
  const c = side.column;
  const step = CHIP_H + GAP;
  const col = Math.floor(Math.max(0, chip.slot) / CHIP_PER_COL);
  const row = chip.slot - col * CHIP_PER_COL;
  const mid = side.fromTop ? c.t + row * step + CHIP_H / 2 : c.b - row * step - CHIP_H / 2;
  const shift = col * (CHIP_W + GAP);
  const l = side.left ? c.r - shift - w : c.l + shift;
  const inner = side.left ? l + w : l;
  const show = Math.min(1, Math.max(0, chip.show));
  const flash = Math.min(1, Math.max(0, chip.flash ?? 0));
  let s: number;
  let alpha: number;
  if (chip.leaving) {
    const e = show * show * (3 - 2 * show);
    s = CHIP_TO + (1 - CHIP_TO) * e;
    alpha = show ** 1.5;
  } else {
    s = CHIP_FROM + (1 - CHIP_FROM) * spring(show);
    alpha = Math.min(1, show * 4);
  }
  if (!chip.leaving && show >= 1 && flash > 0.25) s += CHIP_BUMP * Math.sin((Math.PI * (1 - flash)) / 0.75);
  const sx = Math.min(s, Math.max(1, CHIP_W / w));
  return { box: { l, t: mid - h / 2, r: l + w, b: mid + h / 2 }, alpha, sx, sy: s, ax: inner, ay: mid, burst: chip.leaving ? 0 : flash * flash };
}

function plainLayout(keys: InputKey[], mouse: boolean, pad: boolean): Layout {
  const minX = Math.min(...keys.map((k) => k.x));
  const minY = Math.min(...keys.map((k) => k.y));
  let rects = keys.map((k) => {
    const x = k.x - minX;
    const y = k.y - minY;
    return { l: x * UNIT, t: y * UNIT, r: (x + k.w) * UNIT - GAP, b: (y + 1) * UNIT - GAP };
  });
  const blockW = Math.max(0, ...rects.map((r) => r.r));
  const blockH = Math.max(0, ...rects.map((r) => r.b));
  const columnH = mouse && pad ? PILL + GAP + PAD_MIN : mouse ? PILL : pad ? PAD_MIN : 0;
  const tall = Math.max(blockH, columnH);
  const drop = tall - blockH;
  rects = rects.map((r) => ({ l: r.l + EDGE, t: r.t + drop + EDGE, r: r.r + EDGE, b: r.b + drop + EDGE }));
  const x = (rects.length ? blockW + SPACING : 0) + EDGE;
  let buttons: Layout["buttons"] = null;
  if (mouse) {
    const top = (pad ? 0 : tall - PILL) + EDGE;
    const side = (COLUMN - MIDDLE - 2 * GAP) / 2;
    const row = (l: number, w: number): Box => ({ l, t: top, r: l + w, b: top + PILL });
    buttons = [row(x, side), row(x + side + GAP, MIDDLE), row(x + side + MIDDLE + 2 * GAP, side)];
  }
  const padBox = pad ? { l: x, t: (mouse ? PILL + GAP : 0) + EDGE, r: x + COLUMN, b: tall + EDGE } : null;
  const width = mouse || pad ? x - EDGE + COLUMN : blockW;
  return { keys: rects, buttons, pad: padBox, stamp: null, side: null, width: Math.max(0, width) + 2 * EDGE, height: tall + 2 * EDGE };
}

/** The pad's width over its height, inside the room the trail keeps from its edge. */
function aspectOf(p: Box) {
  return Math.max(0.1, (p.r - p.l - 2 * PAD_INSET) / Math.max(1, p.b - p.t - 2 * PAD_INSET));
}

const HEX = /^#[0-9a-f]{6}$/i;

/** Ready-made colours for lit keys and the trail. */
const SWATCHES = ["#f4f4f5", "#ff4d5e", "#ff8a3d", "#ffd23f", "#3ddc84", "#2ec5ff", "#7c6bff", "#ff5fb0"];

function luminance(hex: string) {
  const v = parseInt(hex.slice(1), 16);
  const lin = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(((v >> 16) & 255) / 255) + 0.7152 * lin(((v >> 8) & 255) / 255) + 0.0722 * lin((v & 255) / 255);
}

/** White or near black text, whichever reads on a lit key of this colour. As `ink_on` in paint.rs. */
function inkOn(hex: string) {
  return luminance(hex) > 0.22 ? "#121217" : "#ffffff";
}

function contrast(a: string, b: string) {
  const x = luminance(a) + 0.05;
  const y = luminance(b) + 0.05;
  return Math.max(x, y) / Math.min(x, y);
}

function mixHex(a: string, b: string, t: number) {
  const k = Math.min(1, Math.max(0, t));
  const x = parseInt(a.slice(1), 16);
  const y = parseInt(b.slice(1), 16);
  const part = (shift: number) => Math.round(((x >> shift) & 255) + (((y >> shift) & 255) - ((x >> shift) & 255)) * k);
  return "#" + [16, 8, 0].map((s) => part(s).toString(16).padStart(2, "0")).join("");
}

/* Keys the overlay can read, as in src-tauri/src/inputs/keys.rs. Anything else is never read. */
const NAMED: Record<string, string> = {
  Space: "Space",
  ShiftLeft: "Shift",
  ShiftRight: "Shift",
  ControlLeft: "Ctrl",
  ControlRight: "Ctrl",
  AltLeft: "Alt",
  AltRight: "Alt",
  Tab: "Tab",
  CapsLock: "Caps",
  Escape: "Esc",
  Enter: "Enter",
  NumpadEnter: "Enter",
  Backspace: "Back",
  ArrowLeft: "←",
  ArrowUp: "↑",
  ArrowRight: "→",
  ArrowDown: "↓",
  Insert: "Ins",
  Delete: "Del",
  Home: "Home",
  End: "End",
  PageUp: "PgUp",
  PageDown: "PgDn",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  NumpadAdd: "+",
  NumpadSubtract: "-",
  NumpadMultiply: "*",
  NumpadDivide: "/",
  NumpadDecimal: ".",
  MouseBack: "M4",
  MouseForward: "M5",
};

function supported(code: string) {
  return /^Key[A-Z]$|^Digit[0-9]$|^Numpad[0-9]$/.test(code) || /^F([1-9]|1[0-9]|2[0-4])$/.test(code) || code in NAMED;
}

function labelOf(code: string) {
  const m = /^(?:Key|Digit)(.)$/.exec(code);
  if (m) return m[1];
  const n = /^Numpad([0-9])$/.exec(code);
  if (n) return `Num ${n[1]}`;
  return NAMED[code] ?? code;
}

/** The longer name shown in the key list. */
function nameOf(code: string) {
  const side = /^(Shift|Control|Alt)(Left|Right)$/.exec(code);
  if (side) return `${side[2]} ${side[1] === "Control" ? "Ctrl" : side[1]}`;
  if (code === "CapsLock") return "Caps Lock";
  if (code === "MouseBack") return "Mouse back";
  if (code === "MouseForward") return "Mouse forward";
  if (code === "Backspace") return "Backspace";
  if (code === "Escape") return "Esc";
  return labelOf(code);
}

/** Two codes that are the same Windows key, so a key is not added twice. */
const same = (a: string, b: string) => (a === "NumpadEnter" ? "Enter" : a) === (b === "NumpadEnter" ? "Enter" : b);

function widthOf(code: string) {
  if (code === "Space") return 2;
  if (code === "Enter" || code === "NumpadEnter" || code === "Backspace") return 1.5;
  if (/^(Shift|Control)(Left|Right)$/.test(code) || code === "Tab" || code === "CapsLock") return 1.25;
  return 1;
}

const key = (code: string, x: number, y: number, w = 1): InputKey => ({ code, x, y, w });

const PRESETS: Record<Exclude<InputPreset, "custom">, Pick<InputOverlay, "keys" | "mouse" | "movement">> = {
  full: {
    keys: [
      key("Digit1", 1, 0),
      key("Digit2", 2, 0),
      key("Digit3", 3, 0),
      key("Digit4", 4, 0),
      key("Tab", 0, 1, 1.5),
      key("KeyQ", 1.5, 1),
      key("KeyW", 2.5, 1),
      key("KeyE", 3.5, 1),
      key("KeyR", 4.5, 1),
      key("ShiftLeft", 0, 2, 1.75),
      key("KeyA", 1.75, 2),
      key("KeyS", 2.75, 2),
      key("KeyD", 3.75, 2),
      key("KeyF", 4.75, 2),
      key("ControlLeft", 0, 3, 1.25),
      key("AltLeft", 1.25, 3, 1.25),
      key("Space", 2.5, 3, 3.25),
    ],
    mouse: true,
    movement: true,
  },
  wasd: {
    keys: [key("KeyW", 1, 0), key("KeyA", 0, 1), key("KeyS", 1, 1), key("KeyD", 2, 1)],
    mouse: true,
    movement: false,
  },
  fps: {
    keys: [
      key("KeyW", 1, 0),
      key("KeyE", 2, 0),
      key("KeyR", 3, 0),
      key("KeyA", 0, 1),
      key("KeyS", 1, 1),
      key("KeyD", 2, 1),
      key("ShiftLeft", 0, 2, 1.25),
      key("Space", 1.25, 2, 2.75),
    ],
    mouse: true,
    movement: true,
  },
  obby: {
    keys: [
      key("KeyW", 1, 0),
      key("KeyA", 0, 1),
      key("KeyS", 1, 1),
      key("KeyD", 2, 1),
      key("ShiftLeft", 0, 2, 1.25),
      key("Space", 1.25, 2, 1.75),
    ],
    mouse: true,
    movement: true,
  },
};

const PRESET_OPTIONS: { value: InputPreset; label: string; title?: string }[] = [
  { value: "full", label: "Full", title: "1 to 4, Tab to R, Shift to F, Ctrl, Alt and Space" },
  { value: "wasd", label: "WASD" },
  { value: "fps", label: "Shooter" },
  { value: "obby", label: "Roblox obby" },
  { value: "custom", label: "Your own", title: "Add or remove a key to make your own" },
];

const POSITIONS: { value: Exclude<InputPosition, "custom">; label: string }[] = [
  { value: "top-left", label: "Top left" },
  { value: "top-right", label: "Top right" },
  { value: "bottom-left", label: "Bottom left" },
  { value: "bottom-right", label: "Bottom right" },
];

/** Proof mode's keys, the left-hand block of a keyboard. As `proof::keys` in proof.rs. */
export const PROOF_KEYS: InputKey[] = [
  ...[1, 2, 3, 4, 5, 6].map((d) => key(`Digit${d}`, d - 0.5, 0)),
  ...(
    [
      ["Tab", "QWERT"],
      ["ShiftLeft", "ASDFG"],
      ["ControlLeft", "ZXCVB"],
    ] as const
  ).flatMap(([first, letters], row) => [key(first, 0, row + 1, 1.5), ...[...letters].map((c, i) => key(`Key${c}`, 1.5 + i, row + 1))]),
  key("AltLeft", 0, 4, 1.5),
  key("Space", 1.5, 4, 5),
];

/** The overlay as Proof mode draws it: its own keys and the whole mouse, in the user's own look. As `proof::config`. */
export function proofConfig(o: InputOverlay): InputOverlay {
  return { ...o, enabled: true, preset: "custom", keys: PROOF_KEYS, mouse: true, movement: true, trail: true, cps: true };
}

/** Puts a new key at the end of the last row, or starts a new row when it would not fit. */
function added(keys: InputKey[], code: string): InputKey[] {
  const w = widthOf(code);
  if (!keys.length) return [key(code, 0, 0, w)];
  const lastRow = Math.max(...keys.map((k) => k.y));
  const end = Math.max(...keys.filter((k) => k.y === lastRow).map((k) => k.x + k.w));
  if (w >= 2 || end + w > 5) return [...keys, key(code, 0, lastRow + 1, w)];
  return [...keys, key(code, end, lastRow, w)];
}

/** Takes a key out, closes the gap in its row and drops rows left empty. */
function removed(keys: InputKey[], index: number): InputKey[] {
  const gone = keys[index];
  const rest = keys
    .filter((_, i) => i !== index)
    .map((k) => (k.y === gone.y && k.x > gone.x ? { ...k, x: Math.max(0, k.x - gone.w) } : k));
  const rows = [...new Set(rest.map((k) => k.y))].sort((a, b) => a - b);
  return rest.map((k) => ({ ...k, y: rows.indexOf(k.y) }));
}

const REST: InputLive = { keys: [], left: 0, right: 0, wheel: 0, trail: [], distance: null, cps: null, clock: null, note: null, muted: false, chips: [] };

/** The theme's overlay colours as `#rrggbb`, kept fresh as the theme changes. */
export function useColors() {
  const [colors, setColors] = useState<InputTheme>(inputThemeColors);
  useEffect(() => whenThemeSettles(() => setColors(inputThemeColors())), []);
  useEffect(() => {
    const watcher = new MutationObserver(() => setColors(inputThemeColors()));
    watcher.observe(document.documentElement, { attributes: true, attributeFilter: ["data-scheme", "data-theme", "data-accent", "style"] });
    return () => watcher.disconnect();
  }, []);
  return colors;
}

/** What the app reads right now, while this tab is open and the overlay is on. */
export function useLive(enabled: boolean, signature: string) {
  const [live, setLive] = useState<InputLive>(REST);
  useEffect(() => setLive(REST), [signature]);
  useEffect(() => {
    if (!enabled) {
      setLive(REST);
      return;
    }
    const stop = on("input-overlay-live", setLive);
    const ask = () => void api.inputOverlayWatch(true).catch(() => {});
    ask();
    const timer = window.setInterval(ask, 4000);
    return () => {
      stop();
      window.clearInterval(timer);
      void api.inputOverlayWatch(false).catch(() => {});
    };
  }, [enabled]);
  return live;
}

const mixed = (a: string, b: string, t: number) => {
  const p = Math.round(Math.min(1, Math.max(0, t)) * 100);
  return p <= 0 ? a : p >= 100 ? b : `color-mix(in srgb, ${a}, ${b} ${p}%)`;
};

/** The overlay itself, drawn like the clip picture: flat fills in the theme's colours. */
export function Board({ layout, config, live, colors, className, style }: { layout: Layout; config: InputOverlay; live: InputLive; colors: InputTheme; className?: string; style?: React.CSSProperties }) {
  const idle = colors.light ? 0.88 : 0.8;
  const own = HEX.test(config.keyColor) ? config.keyColor.toLowerCase() : null;
  const accent = own ?? "var(--accent)";
  const accentHex = own ?? colors.accent;
  const accentInk = own ? inkOn(own) : colors.accentInk;
  /* The theme's text or the lit text, whichever reads on the fill right now. As `label_ink`. */
  const labelInk = (level: number) => {
    const fill = mixHex(colors.surface, accentHex, level);
    return contrast(colors.ink, fill) >= contrast(accentInk, fill) ? colors.ink : accentInk;
  };
  const fill = (level: number) => ({
    fill: mixed("var(--raised)", accent, level),
    fillOpacity: idle + (1 - idle) * Math.min(1, Math.max(0, level)),
    transition: "fill 40ms linear, fill-opacity 40ms linear",
  });
  const ink = (level: number, size: number, weight = 700, alpha = 0.94) => ({
    font: `${weight} ${size}px ${FONT}`,
    fill: labelInk(level),
    fillOpacity: alpha + (1 - alpha) * level,
  });
  const cps = config.mouse && config.cps ? (live.cps ?? [0, 0]) : null;
  /* Keys Proof mode hides draw unlit and faint, as `fill_at` and `text_at` with MUTED. */
  const k = live.muted ? MUTED : 1;
  const bar = layout.stamp;
  return (
    <svg viewBox={`0 0 ${layout.width} ${layout.height}`} className={className} style={style} aria-hidden>
      {bar && (
        <g>
          <rect x={bar.l} y={bar.t} width={bar.r - bar.l} height={bar.b - bar.t} rx={KEY_ROUND} style={fill(0)} />
          <text x={bar.l + STAMP_INSET} y={(bar.t + bar.b) / 2} dominantBaseline="central" style={{ font: `600 ${CLOCK_TEXT}px ${FONT}`, fill: colors.ink, fillOpacity: 0.94 }}>
            {live.clock ?? ""}
          </text>
          {live.note && (
            <text x={bar.r - STAMP_INSET} y={(bar.t + bar.b) / 2} textAnchor="end" dominantBaseline="central" style={{ font: `600 ${NOTE_TEXT}px ${FONT}`, fill: colors.ink, fillOpacity: 0.62 }}>
              {live.note}
            </text>
          )}
        </g>
      )}
      {layout.keys.map((r, i) => {
        const level = live.muted ? 0 : (live.keys[i] ?? 0);
        const label = labelOf(config.keys[i]?.code ?? "").toUpperCase();
        const base = fill(level);
        const text = ink(level, [...label].length <= 2 ? 20 : 14);
        return (
          <g key={i}>
            <rect x={r.l} y={r.t} width={r.r - r.l} height={r.b - r.t} rx={KEY_ROUND} style={{ ...base, fillOpacity: (base.fillOpacity as number) * k }} />
            <text x={(r.l + r.r) / 2} y={(r.t + r.b) / 2} textAnchor="middle" dominantBaseline="central" style={{ ...text, fillOpacity: text.fillOpacity * k }}>
              {label}
            </text>
          </g>
        );
      })}
      {layout.buttons?.map((r, i) => {
        const level = [live.left, live.wheel, live.right][i];
        const name = ["M1", "", "M2"][i];
        const clicks = cps && name ? cps[i === 0 ? 0 : 1] : null;
        const round = Math.min(r.r - r.l, r.b - r.t) / 2;
        const cx = (r.l + r.r) / 2;
        const h = r.b - r.t;
        return (
          <g key={`m${i}`}>
            <rect x={r.l} y={r.t} width={r.r - r.l} height={h} rx={round} style={fill(level)} />
            {name && (
              <text x={cx} y={clicks === null ? r.t + h / 2 : r.t + h * NAME_AT} textAnchor="middle" dominantBaseline="central" style={ink(level, PILL_TEXT)}>
                {name}
              </text>
            )}
            {clicks !== null && (
              <text x={cx} y={r.t + h * CPS_AT} textAnchor="middle" dominantBaseline="central" style={ink(level, CPS_TEXT, 600, 0.72)}>
                {clicks} CPS
              </text>
            )}
          </g>
        );
      })}
      {layout.pad && <Pad p={layout.pad} config={config} live={live} fill={fill} />}
      {layout.side && (
        <g>
          {(live.chips ?? []).map((chip, i) => {
            const { box: r, alpha, sx, sy, ax, ay, burst } = chipLook(layout.side!, chip);
            if (alpha <= 0.004) return null;
            const base = fill(chip.level);
            const text = ink(chip.level, CHIP_TEXT);
            const h = r.b - r.t;
            const cx = (r.l + r.r) / 2;
            return (
              <g key={`${chip.name}-${i}`} transform={`translate(${ax} ${ay}) scale(${sx} ${sy}) translate(${-ax} ${-ay})`}>
                <rect x={r.l} y={r.t} width={r.r - r.l} height={h} rx={h / 2} style={{ ...base, transition: "none", fillOpacity: (base.fillOpacity as number) * alpha }} />
                {burst > 0.004 && (
                  <rect x={r.l} y={r.t} width={r.r - r.l} height={h} rx={h / 2} style={{ fill: mixHex(accentHex, "#ffffff", BURST_LIGHT), fillOpacity: BURST * burst * alpha }} />
                )}
                <text x={cx} y={(r.t + r.b) / 2} textAnchor="middle" dominantBaseline="central" style={{ ...text, fillOpacity: text.fillOpacity * alpha }}>
                  {chip.name}
                </text>
              </g>
            );
          })}
        </g>
      )}
    </svg>
  );
}

type Fill = (level: number) => React.CSSProperties;

/** The wide pad: a short trail that thins and fades as the mouse moves, and the distance. */
function Pad({ p, config, live, fill }: { p: Box; config: InputOverlay; live: InputLive; fill: Fill }) {
  const aspect = aspectOf(p);
  const half = Math.max(1, (p.b - p.t) / 2 - PAD_INSET);
  const cx = (p.l + p.r) / 2;
  const cy = (p.t + p.b) / 2;
  const at = (x: number, y: number) => [cx + Math.min(aspect, Math.max(-aspect, x)) * half, cy + Math.min(1, Math.max(-1, y)) * half] as const;
  const trail = config.trail ? live.trail : [];
  const head = trail[trail.length - 1];
  const distance = config.distance ? (live.distance ?? "0.00 m") : null;
  const color = HEX.test(config.trailColor) ? config.trailColor : "var(--ink)";
  return (
    <>
      <rect x={p.l} y={p.t} width={p.r - p.l} height={p.b - p.t} rx={PAD_ROUND} style={fill(0)} />
      {distance && (
        <text x={p.r - PAD_INSET * 0.85} y={p.b - PAD_INSET * 0.6} textAnchor="end" style={{ font: `600 14px ${FONT}`, fill: "var(--ink)", fillOpacity: 0.62 }}>
          {distance}
        </text>
      )}
      {trail.slice(1).map((b, i) => {
        const a = trail[i];
        const fresh = Math.min(1, Math.max(0, (a[2] + b[2]) / 2));
        if (fresh <= 0.01) return null;
        const [ax, ay] = at(a[0], a[1]);
        const [bx, by] = at(b[0], b[1]);
        return <line key={i} x1={ax} y1={ay} x2={bx} y2={by} style={{ stroke: color, strokeOpacity: fresh ** 1.3, strokeWidth: TRAIL * (0.35 + 0.65 * fresh) }} />;
      })}
      {head && head[2] > 0.01 && <circle cx={at(head[0], head[1])[0]} cy={at(head[0], head[1])[1]} r={TRAIL * 0.62} style={{ fill: color, fillOpacity: head[2] ** 1.3 }} />}
    </>
  );
}

/** Theme, a few ready-made colours, any colour, or a hex code. */
function ColorChoice({ label, value, themeHint, disabled, onChange }: { label: string; value: string; themeHint: string; disabled?: boolean; onChange: (v: string) => void }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const own = HEX.test(value) ? value.toLowerCase() : "";
  const other = own !== "" && !SWATCHES.includes(own);
  const commit = () => {
    const text = draft.trim();
    const hex = (text.startsWith("#") ? text : `#${text}`).toLowerCase();
    if (text === "") onChange("");
    else if (HEX.test(hex)) onChange(hex);
    else setDraft(value);
  };
  const picked = "ring-2 ring-accent-fg ring-offset-2 ring-offset-panel";
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <button
        type="button"
        disabled={disabled}
        aria-pressed={own === ""}
        title={themeHint}
        onClick={() => onChange("")}
        className={cn("h-7 rounded-md px-2.5 text-sm transition-colors", own === "" ? "bg-accent text-accent-ink" : "bg-raised text-ink hover:bg-hover")}
      >
        Theme
      </button>
      {SWATCHES.map((c) => (
        <button
          key={c}
          type="button"
          disabled={disabled}
          aria-label={`${label}: ${c}`}
          aria-pressed={own === c}
          onClick={() => onChange(c)}
          className={cn("size-6 rounded-full border border-tint/25", own === c && picked)}
          style={{ background: c }}
        />
      ))}
      <label
        title="Any color"
        className={cn("relative size-6 overflow-hidden rounded-full border border-tint/25", !other && "bg-[conic-gradient(red,yellow,lime,cyan,blue,magenta,red)]", other && picked)}
        style={other ? { background: own } : undefined}
      >
        <input
          type="color"
          disabled={disabled}
          aria-label={`${label}: any color`}
          value={own || "#4c7dff"}
          onChange={(e) => onChange(e.target.value.toLowerCase())}
          className="absolute inset-0 cursor-pointer opacity-0"
        />
      </label>
      <Input
        aria-label={`${label}: hex code`}
        disabled={disabled}
        value={draft}
        placeholder="#rrggbb"
        maxLength={7}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") setDraft(value);
        }}
        className="num ml-1 h-7 w-24"
      />
    </div>
  );
}

type Spot = { left: number; top: number };

function presetSpot(position: InputPosition, cw: number, ch: number): Spot {
  const [x, ax] = position.endsWith("right") ? [0.982, 1] : [0.018, 0];
  const [y, ay] = position.startsWith("top") ? [0.03, 0] : [0.97, 1];
  return { left: x - ax * cw, top: y - ay * ch };
}

/** The overlay on a game scene, at the size it has in a 16:9 clip. Drag it to move it. */
function Stage({ config, layout, live, colors, disabled, onPlace }: { config: InputOverlay; layout: Layout; live: InputLive; colors: InputTheme; disabled: boolean; onPlace: (x: number, y: number) => void }) {
  const stage = useRef<HTMLDivElement>(null);
  const grab = useRef<{ dx: number; dy: number } | null>(null);
  const [drag, setDrag] = useState<{ x: number; y: number } | null>(null);
  const factor = config.size / 100;
  const cw = (layout.width * factor) / FRAME.width;
  const ch = (layout.height * factor) / FRAME.height;
  const free = (x: number, y: number): Spot => ({ left: x * (1 - cw), top: y * (1 - ch) });
  const spot = drag ? free(drag.x, drag.y) : config.position === "custom" ? free(config.x, config.y) : presetSpot(config.position, cw, ch);
  const empty = layout.width <= 2 * EDGE;

  const place = (e: React.PointerEvent) => {
    const box = stage.current?.getBoundingClientRect();
    if (!box || !grab.current) return null;
    const left = (e.clientX - box.left) / box.width - grab.current.dx;
    const top = (e.clientY - box.top) / box.height - grab.current.dy;
    const x = Math.min(1, Math.max(0, cw < 1 ? left / (1 - cw) : 0));
    const y = Math.min(1, Math.max(0, ch < 1 ? top / (1 - ch) : 0));
    return { x, y };
  };

  return (
    <div ref={stage} className="relative aspect-video w-full touch-none overflow-hidden rounded-xl bg-[#1a2436] ring-1 ring-line select-none">
      <NowPlayingScene hud={false} />
      {!empty && (
        <div
          role="img"
          aria-label="Preview of the input overlay. Drag it to move it."
          onPointerDown={(e) => {
            if (disabled || e.button !== 0) return;
            const box = stage.current?.getBoundingClientRect();
            if (!box) return;
            e.currentTarget.setPointerCapture(e.pointerId);
            grab.current = { dx: (e.clientX - box.left) / box.width - spot.left, dy: (e.clientY - box.top) / box.height - spot.top };
            const at = place(e);
            if (at) setDrag(at);
          }}
          onPointerMove={(e) => {
            if (!grab.current) return;
            const at = place(e);
            if (at) setDrag(at);
          }}
          onPointerUp={(e) => {
            const at = grab.current ? place(e) : null;
            grab.current = null;
            setDrag(null);
            if (at) onPlace(at.x, at.y);
          }}
          onPointerCancel={() => {
            grab.current = null;
            setDrag(null);
          }}
          className={cn("absolute", disabled ? "cursor-default" : drag ? "cursor-grabbing" : "cursor-grab", !drag && "transition-[left,top,width] duration-200")}
          style={{ width: `${cw * 100}%`, left: `${spot.left * 100}%`, top: `${spot.top * 100}%`, opacity: config.opacity / 100 }}
        >
          <Board layout={layout} config={config} live={live} colors={colors} className="block h-auto w-full" />
        </div>
      )}
    </div>
  );
}

/** Waits for the next key or side mouse button and hands back its code. Esc gives up. */
function useCatch(onKey: (code: string) => void) {
  const [catching, setCatching] = useState(false);
  const latest = useRef(onKey);
  latest.current = onKey;
  useEffect(() => {
    if (!catching) return;
    const done = (code: string | null) => {
      setCatching(false);
      if (code) latest.current(code);
    };
    const key = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      done(e.code === "Escape" ? null : e.code);
    };
    const button = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return;
      e.preventDefault();
      if (e.type === "mousedown") done(e.button === 3 ? "MouseBack" : "MouseForward");
    };
    const blur = () => setCatching(false);
    window.addEventListener("keydown", key, true);
    window.addEventListener("mousedown", button, true);
    window.addEventListener("mouseup", button, true);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("mousedown", button, true);
      window.removeEventListener("mouseup", button, true);
      window.removeEventListener("blur", blur);
    };
  }, [catching]);
  return [catching, setCatching] as const;
}

export function InputOverlayTab() {
  const [s, patch] = useSettings();
  const o = s.inputOverlay;
  const proving = s.proof.enabled;
  /* While Proof mode is on, clips get its layout in this overlay's look, so the previews show that. */
  const shown = proving ? proofConfig(o) : o;
  const colors = useColors();
  const layout = layoutOf(shown.keys, shown.mouse, shown.movement, proving, proving ? sideOf(o) : undefined);
  const live = useLive(shown.enabled, `${proving}|${shown.keys.map((k) => k.code).join(",")}|${shown.mouse}|${shown.movement}|${shown.trail}|${shown.distance}|${shown.cps}`);
  const go = useApp((x) => x.go);
  const [note, setNote] = useState<string | null>(null);
  const set = (change: Partial<InputOverlay>) => patch((d) => void (d.inputOverlay = { ...d.inputOverlay, ...change }));

  const [catching, setCatching] = useCatch((code) => {
    if (!supported(code)) return setNote("That key can't be shown. Try a letter, number, F key, Shift, Ctrl, Space or a side mouse button.");
    if (o.keys.some((k) => same(k.code, code))) return setNote(`${nameOf(code)} is already on the overlay.`);
    setNote(null);
    set({ keys: added(o.keys, code), preset: "custom" });
  });

  const full = o.keys.length >= MAX_KEYS;
  const pick = (preset: InputPreset) => {
    setNote(null);
    if (preset === "custom") return set({ preset });
    set({ preset, ...PRESETS[preset] });
  };

  return (
    <>
      <Group title="Input overlay" description="Shows the keys and mouse buttons you press, drawn into your clips and recordings so viewers can follow along.">
        {proving && (
          <Row
            label="Proof mode is on"
            hint="Clips show every gameplay key, the whole mouse and a clock instead of the keys below. The look below still applies."
          >
            <Button size="sm" variant="secondary" onClick={() => go("settings", "proof")}>
              Proof mode settings
            </Button>
          </Row>
        )}
        <Toggle
          label="Show my inputs in clips"
          hint="Not shown on your screen while you play. Only the keys below are read, and nothing you type is saved."
          checked={o.enabled}
          disabled={proving}
          onChange={(v) => set({ enabled: v })}
        />
        <Row label="Preview" stacked hint={shown.enabled ? "Press your keys and click to try it." : "Turn it on to try it with your own keys."}>
          <div className="l-pin relative grid min-h-36 w-full place-items-center overflow-hidden rounded-xl px-6 py-7 ring-1 ring-line" style={pinColors(colors)}>
            <NowPlayingScene top hud={false} />
            {layout.width > 2 * EDGE ? (
              <Board
                layout={layout}
                config={shown}
                live={live}
                colors={colors}
                className="relative h-auto max-w-full"
                style={{ width: layout.width * 1.5, opacity: o.opacity / 100 }}
              />
            ) : (
              <p className="relative rounded-md bg-black/45 px-3 py-1.5 text-sm text-white">Nothing to show yet. Add a key or turn on the mouse.</p>
            )}
          </div>
        </Row>

      </Group>

      <Group title="Keys" description={proving ? "Not used while Proof mode is on. They come back when you turn it off." : undefined}>
        <Row label="Layout" hint={o.preset === "custom" ? "Your own keys. Pick a layout to start over." : undefined}>
          <Segmented
            label="Layout"
            value={o.preset}
            onChange={pick}
            options={PRESET_OPTIONS.map((p) => ({ ...p, disabled: p.value === "custom" && o.preset !== "custom" }))}
          />
        </Row>
        <Row
          label="On the overlay"
          stacked
          hint={catching ? "Press the key or side mouse button to add. Esc cancels." : note ?? "Remove a key with its x."}
        >
          <div className="flex w-full flex-wrap items-center gap-1.5">
            {o.keys.map((k, i) => (
              <span key={`${k.code}-${i}`} className="flex h-7 items-center gap-1 rounded-md bg-raised pr-1 pl-2.5 text-sm text-ink">
                {nameOf(k.code)}
                <button
                  type="button"
                  aria-label={`Remove ${nameOf(k.code)}`}
                  onClick={() => {
                    setNote(null);
                    set({ keys: removed(o.keys, i), preset: "custom" });
                  }}
                  className="grid size-5 place-items-center rounded text-dim transition-colors hover:bg-hover hover:text-ink"
                >
                  <X className="size-3.5" />
                </button>
              </span>
            ))}
            <Button
              variant={catching ? "primary" : "secondary"}
              disabled={full && !catching}
              title={full ? `Up to ${MAX_KEYS} keys` : undefined}
              onClick={() => {
                setNote(null);
                setCatching(!catching);
              }}
              size="sm"
              icon={catching ? <Keyboard /> : <Plus />}
            >
              {catching ? "Press a key..." : "Add key"}
            </Button>
          </div>
        </Row>
        <Toggle label="Mouse buttons" hint="Left and right, with the wheel between them." checked={o.mouse} onChange={(v) => set({ mouse: v, preset: "custom" })} />
        <Toggle
          label="Clicks per second"
          hint="How many times you clicked each button in the last second, shown in M1 and M2."
          checked={o.cps}
          disabled={!o.mouse}
          onChange={(v) => set({ cps: v })}
        />
        <Toggle label="Mouse pad" hint="A wide pad beside the buttons for your mouse movement." checked={o.movement} onChange={(v) => set({ movement: v, preset: "custom" })} />
        <Toggle label="Trail" hint="A short line that follows your mouse and fades out." checked={o.trail} disabled={!o.movement} onChange={(v) => set({ trail: v })} />
        <Toggle
          label="Distance"
          hint="Roughly how far your mouse has moved this session, in the pad's corner. It starts over each time capture starts."
          checked={o.distance}
          disabled={!o.movement}
          onChange={(v) => set({ distance: v })}
        />
        <Row
          label="Mouse DPI"
          hint="The distance is worked out from your mouse's DPI, so it's only as close as this number. Find it in your mouse's app; 800 is common."
          disabled={!o.movement || !o.distance}
        >
          <NumberInput label="Mouse DPI" min={100} max={32000} step={100} value={o.dpi} onCommit={(v) => set({ dpi: Math.round(v) })} suffix="DPI" className="w-28" />
        </Row>
      </Group>

      <Group title="Look">
        <Row label="In a clip" stacked hint="Where it sits and how big it is in a 1080p clip. Drag it to move it.">
          <div className="w-full">
            <Stage config={shown} layout={layout} live={live} colors={colors} disabled={!shown.enabled} onPlace={(x, y) => set({ position: "custom", x, y })} />
          </div>
        </Row>
        <Row label="Position" hint={o.position === "custom" ? "Placed by dragging it in the picture above." : "Or drag it in the picture above."}>
          <Segmented label="Position" value={o.position === "custom" ? ("" as never) : o.position} onChange={(v) => set({ position: v })} options={POSITIONS} />
        </Row>
        <Row label="Size">
          <Slider label="Size" min={50} max={200} step={5} value={o.size} onChange={(v) => set({ size: v })} className="w-48" />
          <span className="num w-12 text-right text-sm">{o.size}%</span>
        </Row>
        <Row label="Opacity">
          <Slider label="Opacity" min={20} max={100} step={5} value={o.opacity} onChange={(v) => set({ opacity: v })} className="w-48" />
          <span className="num w-12 text-right text-sm">{o.opacity}%</span>
        </Row>
        <Row label="Pressed keys" stacked hint="The color keys and mouse buttons light up in. Their labels turn dark or light so they stay easy to read.">
          <ColorChoice label="Pressed keys" value={o.keyColor} themeHint="Your accent color" onChange={(v) => set({ keyColor: v })} />
        </Row>
        <Row label="Trail color" stacked disabled={!o.movement || !o.trail} hint="The line your mouse leaves in the pad.">
          <ColorChoice label="Trail color" value={o.trailColor} themeHint="Your theme's text color" disabled={!o.movement || !o.trail} onChange={(v) => set({ trailColor: v })} />
        </Row>
      </Group>
    </>
  );
}

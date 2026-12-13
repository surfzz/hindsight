import { useEffect, useRef, useState } from "react";
import { Keyboard, Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input, NumberInput, Segmented, Slider } from "@/components/ui/form";
import { api, on } from "@/lib/api";
import { cn } from "@/lib/cn";
import { inputThemeColors, whenThemeSettles } from "@/lib/theme";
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
const MAX_KEYS = 32;

type Box = { l: number; t: number; r: number; b: number };

interface Layout {
  keys: Box[];
  /** Left, middle and right button. */
  buttons: [Box, Box, Box] | null;
  pad: Box | null;
  width: number;
  height: number;
}

function layoutOf(keys: InputKey[], mouse: boolean, pad: boolean): Layout {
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
  return { keys: rects, buttons, pad: padBox, width: Math.max(0, width) + 2 * EDGE, height: tall + 2 * EDGE };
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

const REST: InputLive = { keys: [], left: 0, right: 0, wheel: 0, trail: [], distance: null, cps: null };

/** The theme's overlay colours as `#rrggbb`, kept fresh as the theme changes. */
function useColors() {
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
function useLive(enabled: boolean, signature: string) {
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
function Board({ layout, config, live, colors, className, style }: { layout: Layout; config: InputOverlay; live: InputLive; colors: InputTheme; className?: string; style?: React.CSSProperties }) {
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
  return (
    <svg viewBox={`0 0 ${layout.width} ${layout.height}`} className={className} style={style} aria-hidden>
      {layout.keys.map((r, i) => {
        const level = live.keys[i] ?? 0;
        const label = labelOf(config.keys[i]?.code ?? "").toUpperCase();
        return (
          <g key={i}>
            <rect x={r.l} y={r.t} width={r.r - r.l} height={r.b - r.t} rx={KEY_ROUND} style={fill(level)} />
            <text x={(r.l + r.r) / 2} y={(r.t + r.b) / 2} textAnchor="middle" dominantBaseline="central" style={ink(level, [...label].length <= 2 ? 20 : 14)}>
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
  const colors = useColors();
  const layout = layoutOf(o.keys, o.mouse, o.movement);
  const live = useLive(o.enabled, `${o.keys.map((k) => k.code).join(",")}|${o.mouse}|${o.movement}|${o.trail}|${o.distance}|${o.cps}`);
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
        <Toggle
          label="Show my inputs in clips"
          hint="Not shown on your screen while you play. Only the keys below are read, and nothing you type is saved."
          checked={o.enabled}
          onChange={(v) => set({ enabled: v })}
        />
        <Row label="Preview" stacked hint={o.enabled ? "Press your keys and click to try it." : "Turn it on to try it with your own keys."}>
          <div className="relative grid min-h-36 w-full place-items-center overflow-hidden rounded-xl px-6 py-7 ring-1 ring-line">
            <NowPlayingScene top hud={false} />
            {layout.width > 2 * EDGE ? (
              <Board
                layout={layout}
                config={o}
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

      <Group title="Keys">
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
            <Stage config={o} layout={layout} live={live} colors={colors} disabled={!o.enabled} onPlace={(x, y) => set({ position: "custom", x, y })} />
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

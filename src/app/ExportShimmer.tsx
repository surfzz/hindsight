/*!
 * The export-done wave is drawn by distortion-waves 0.1.0.
 * @license MIT
 * Copyright (c) 2026 Jakub Antalik
 * https://github.com/Jakubantalik/Libraries.dev (packages/distortion-waves)
 * The full licence text ships with Hindsight as licenses/distortion-waves.txt.
 */
import type {
  CaptureFunction,
  Palette,
  RGB,
  WaveController,
  WaveStyleInput,
} from "distortion-waves";
import { useEffect, useRef, useState } from "react";
import { useApp } from "./store";

/**
 * A short wave over the whole window when an export finishes: it rings out from the finished
 * export's check mark, gently bending the app under a lens with a thin green edge.
 *
 * Plays once per export that turns "done" while the app is open: never for failed or cancelled
 * jobs, and never again for jobs that were already finished at start. It never takes clicks or
 * keys. With reduced motion, or when the picture of the app or WebGL is not available, a still,
 * soft glow fades in and out instead.
 */
/** The wave library loads only when an export runs, so it stays out of app start-up. */
let waves: Promise<typeof import("distortion-waves")> | null = null;
const loadWaves = () => (waves ??= import("distortion-waves"));

export function ExportShimmer() {
  const [run, setRun] = useState<{ n: number; id: number } | null>(null);
  const playing = useRef(false);

  useEffect(() => {
    // Exports that were already done when the app opened never play.
    const seen = new Set(
      useApp
        .getState()
        .exports.filter((j) => j.state === "done")
        .map((j) => j.id),
    );
    return useApp.subscribe((s, before) => {
      if (s.exports === before.exports) return;
      // Fetch the wave while the export runs, so it is ready when it finishes.
      if (s.exports.some((j) => j.state === "running")) void loadWaves().catch(() => {});
      let fresh: number | null = null;
      for (const j of s.exports) {
        if (j.state !== "done" || seen.has(j.id)) continue;
        seen.add(j.id);
        fresh = j.id;
      }
      if (
        fresh !== null &&
        !playing.current &&
        document.visibilityState === "visible"
      ) {
        playing.current = true;
        const id = fresh;
        setRun((r) => ({ n: (r?.n ?? 0) + 1, id }));
      }
    });
  }, []);

  if (!run) return null;
  return (
    <Wave
      key={run.n}
      job={run.id}
      onDone={() => {
        playing.current = false;
        setRun(null);
      }}
    />
  );
}

/**
 * The look of a finished export: one quiet ring with a gentle lens, a thin, faint rim and no
 * sparks. `particleLife` also sets how long the wave lasts, so it is kept short with no sparks.
 */
const RING: WaveStyleInput = {
  strength: 0.4,
  rimStrength: 0.45,
  rimWidth: 9,
  swell: 8,
  amplitude: 12,
  lensWidth: 70,
  blur: 3,
  blurAhead: 24,
  blurBehind: 40,
  lead: 50,
  tail: 90,
  rimSoftness: 120,
  pull: 6,
  inhale: 14,
  travel: 3,
  hairlineWhite: 0.2,
  hairlineOpacity: 0.55,
  rimFade: 1.2,
  hairlineLinger: 0.15,
  hairlineFade: 0.9,
  particleCount: 0,
  particleLife: 1,
};

/** Longest wait for the picture of the app before giving up on the wave. */
const PICTURE_TIMEOUT = 1500;

function Wave({ job, onDone }: { job: number; onDone: () => void }) {
  const done = useRef(onDone);
  done.current = onDone;
  const [glow, setGlow] = useState(prefersReducedMotion);

  useEffect(() => {
    if (glow) return;
    let live = true;
    let wave: WaveController | null = null;
    let picture: HTMLCanvasElement | null = null;
    let guard = 0;
    const release = () => {
      // The picture is on the GPU once taken; let its pixels go right away.
      if (picture) picture.width = picture.height = 0;
      picture = null;
    };
    const end = () => {
      window.clearTimeout(guard);
      wave?.destroy();
      wave = null;
      release();
    };
    const finish = () => {
      end();
      if (live) done.current();
    };
    const fallBack = () => {
      end();
      if (live) setGlow(true);
    };

    // Two frames, so the tray card already shows the finished export when the app is pictured.
    const frame = afterPaint(async () => {
      const root = document.querySelector<HTMLElement>("[data-wave-root]");
      if (!live || !root) return fallBack();
      try {
        const { WaveController, snapshot } = await loadWaves();
        if (!live) return end();
        wave = new WaveController(root, root);
        wave.update({
          type: "center",
          waveStyle: RING,
          palette: successPalette() ?? "green",
          live: false,
          prewarm: false,
          reducedMotion: "never",
          capture: async (request) => (picture = await pictureOf(snapshot, request)),
          onFinish: finish,
        });
        await Promise.race([wave.prepare(), wait(PICTURE_TIMEOUT)]);
        if (!live || !wave) return end();
        const state = wave.debug;
        release();
        if (!state.webgl || !state.content.ready) return fallBack();
        // Above the tray and the editor's own layers; dialogs and menus sit outside the root.
        const canvas = root.querySelector<HTMLCanvasElement>(
          ":scope > canvas[data-dw-skip]",
        );
        if (canvas) canvas.style.zIndex = "60";
        const source = root.querySelector<HTMLElement>(
          `[data-export-done="${job}"]`,
        );
        wave.play(source ? { source } : undefined);
        // In case the wave never reports back, it still goes away.
        guard = window.setTimeout(finish, state.duration * 1000 + 2000);
      } catch {
        fallBack();
      }
    });

    return () => {
      live = false;
      cancelAnimationFrame(frame.id);
      end();
    };
  }, [glow, job]);

  return glow ? <Glow onDone={() => done.current()} /> : null;
}

/** A still, soft glow that only fades: for reduced motion, and when the wave cannot be drawn. */
function Glow({ onDone }: { onDone: () => void }) {
  const root = useRef<HTMLDivElement>(null);
  const done = useRef(onDone);
  done.current = onDone;

  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const fade = el.animate(
      [{ opacity: 0 }, { opacity: 0.7, offset: 0.4 }, { opacity: 0 }],
      {
        duration: 900,
        easing: "ease-in-out",
        fill: "both",
      },
    );
    let live = true;
    void fade.finished.then(
      () => live && done.current(),
      () => {},
    );
    return () => {
      live = false;
      fade.cancel();
    };
  }, []);

  return (
    <div
      ref={root}
      aria-hidden="true"
      className="pointer-events-none fixed inset-2 z-[200] overflow-hidden rounded-2xl opacity-0"
      style={{
        contain: "strict",
        background:
          "radial-gradient(ellipse at 50% 60%, color-mix(in srgb, var(--ok) 22%, transparent), transparent 70%)",
      }}
    />
  );
}

const SIDES = ["top", "right", "bottom", "left"] as const;

/**
 * The library's own picture of the window, with one fix: it copies only the styles that differ
 * from a plain element, and the app's base styles give every element a solid border of width 0.
 * A plain element's border width also reads as 0, so the width was left out and the picture drew
 * every box with a 3 px border. Here a zero width is written out wherever a border style is set.
 */
const pictureOf = async (
  snapshot: typeof import("distortion-waves").snapshot,
  request: Parameters<CaptureFunction>[0],
) => {
  const { element: root, width, height, scale, background, ignore } = request;
  // The root itself, pinned to the picture's corner, as the library's own capture does.
  const pinned: Record<string, string> = {
    "border-radius": "0",
    position: "absolute",
    left: "0px",
    top: "0px",
    right: "auto",
    bottom: "auto",
    margin: "0",
    transform: "none",
    translate: "none",
    rotate: "none",
    scale: "none",
    opacity: "1",
    visibility: "visible",
    width: `${root.offsetWidth}px`,
    height: `${root.offsetHeight}px`,
    "box-sizing": "border-box",
    "min-width": "0",
    "min-height": "0",
    "max-width": "none",
    "max-height": "none",
  };
  const shot = await snapshot(root, {
    width,
    height,
    scale,
    background,
    skip: ignore,
    force: (el) => {
      let over: Record<string, string> | undefined =
        el === root ? { ...pinned } : undefined;
      const css = getComputedStyle(el);
      for (const side of SIDES) {
        if (
          css.getPropertyValue(`border-${side}-style`) !== "none" &&
          css.getPropertyValue(`border-${side}-width`) === "0px"
        )
          (over ??= {})[`border-${side}-width`] = "0px";
      }
      return over;
    },
  });
  return shot.canvas;
};

const WHITE: RGB = [255, 255, 255];
const BLACK: RGB = [0, 0, 0];
const mix = (a: RGB, b: RGB, t: number): RGB => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
  a[2] + (b[2] - a[2]) * t,
];

/** The wave's colours from the theme: its green only, a touch lighter or darker in places. */
function successPalette(): Palette | null {
  const base = tokenColor("--ok");
  if (!base) return null;
  return {
    colors: [base, mix(base, WHITE, 0.15), base, mix(base, BLACK, 0.08), base],
    ahead: mix(base, WHITE, 0.3),
    behind: mix(base, BLACK, 0.15),
  };
}

/** A theme colour as plain RGB, whatever form the theme writes it in. */
function tokenColor(name: string): RGB | null {
  const span = document.createElement("span");
  span.style.cssText = `display:none;color:var(${name})`;
  document.body.appendChild(span);
  const css = getComputedStyle(span).color;
  span.remove();
  const ctx = document
    .createElement("canvas")
    .getContext("2d", { willReadFrequently: true });
  if (!ctx || !css) return null;
  ctx.canvas.width = ctx.canvas.height = 1;
  ctx.fillStyle = css;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
  return a === 0 ? null : [r, g, b];
}

/** Runs `fn` after the next paint; `id` is the frame to cancel. */
function afterPaint(fn: () => void) {
  const frame = { id: 0 };
  frame.id = requestAnimationFrame(() => {
    frame.id = requestAnimationFrame(fn);
  });
  return frame;
}

const wait = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));

const prefersReducedMotion = () =>
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

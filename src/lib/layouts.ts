import type { LayoutId, Settings } from "./types";

/** Where the page buttons sit: the floating bar at the top or a bar down the left. */
export type FrameKind = "classic" | "rail";

export interface LayoutInfo {
  id: LayoutId;
  label: string;
  blurb: string;
  frame: FrameKind;
  /** For the preview card: frame, page, card and highlight colours of the layout's own palette (layouts.css). */
  swatch?: { app: string; panel: string; card: string; accent: string };
}

/** The layouts in Settings > Layouts. The looks themselves are in src/layouts.css. */
export const LAYOUTS: LayoutInfo[] = [
  {
    id: "classic",
    label: "Classic",
    blurb: "The original look, with the page bar floating at the top.",
    frame: "classic",
  },
  {
    id: "cutroom",
    label: "Cutroom",
    blurb: "An editing bay for your clips: a labelled bar down the left, a status line along the bottom, orange marks on what is current.",
    frame: "rail",
    swatch: { app: "#0b0c0e", panel: "#121316", card: "#17181c", accent: "#ff8a3d" },
  },
];

export function layoutInfo(id: string | undefined): LayoutInfo {
  return LAYOUTS.find((l) => l.id === id) ?? LAYOUTS[0];
}

/** The layout whose own colours replace the theme and accent, if any (`layout_palette` in settings.rs). */
export function layoutPalette(g: Pick<Settings["general"], "layout" | "layoutColors">): LayoutInfo | null {
  const info = layoutInfo(g.layout);
  return info.id !== "classic" && g.layoutColors !== false ? info : null;
}

/**
 * Sizes the clip grids work out in code, so they must match the layout's cards in layouts.css:
 * the narrowest Home card and the gap between, and a library card's edge around its picture
 * (border and padding, per side) and the height of the text under it.
 */
const METRICS: Record<LayoutId, { card: number; gap: number; inset: number; caption: number }> = {
  classic: { card: 264, gap: 16, inset: 7, caption: 76 },
  cutroom: { card: 196, gap: 10, inset: 1, caption: 80 },
};

export function layoutMetrics(id: string | undefined) {
  return METRICS[layoutInfo(id).id];
}

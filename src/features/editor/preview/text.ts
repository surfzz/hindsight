import { fontFamily, type TextOverlay } from "../model/types";
import type { TextImage } from "@/lib/types";

export interface DrawnText {
  canvas: HTMLCanvasElement;
  x: number;
  y: number;
  w: number;
  h: number;
}

const MAX_WIDTH = 0.94;

function wrap(g: CanvasRenderingContext2D, text: string, max: number): string[] {
  const out: string[] = [];
  for (const paragraph of text.split("\n")) {
    let line = "";
    for (const word of paragraph.split(" ")) {
      const next = line ? `${line} ${word}` : word;
      if (line && g.measureText(next).width > max) {
        out.push(line);
        line = word;
      } else line = next;
    }
    out.push(line);
  }
  return out;
}

export function drawText(
  t: TextOverlay,
  frameW: number,
  frameH: number,
  canvas = document.createElement("canvas"),
): DrawnText {
  const size = Math.max(4, t.size * Math.min(frameW, frameH));
  const font = `${t.bold ? 700 : 400} ${size}px ${fontFamily(t.font)}`;
  const g = canvas.getContext("2d");
  if (!g) return { canvas, x: 0, y: 0, w: 0, h: 0 };
  g.font = font;
  const lines = wrap(g, t.text || " ", frameW * MAX_WIDTH);
  const lineHeight = size * 1.18;
  const textW = Math.max(1, ...lines.map((l) => g.measureText(l).width));
  const padX = t.background ? size * 0.4 : size * 0.18;
  const padY = t.background ? size * 0.24 : size * 0.18;
  const w = Math.ceil(textW + padX * 2);
  const h = Math.ceil(lines.length * lineHeight + padY * 2);
  canvas.width = w;
  canvas.height = h;
  g.clearRect(0, 0, w, h);
  if (t.background) {
    g.fillStyle = t.background;
    g.beginPath();
    g.roundRect(0, 0, w, h, size * 0.18);
    g.fill();
  }
  g.font = font;
  g.textBaseline = "middle";
  g.textAlign = t.align;
  g.lineJoin = "round";
  const x = t.align === "left" ? padX : t.align === "right" ? w - padX : w / 2;
  lines.forEach((line, i) => {
    const y = padY + lineHeight * (i + 0.5);
    if (t.outline) {
      g.strokeStyle = "rgba(0,0,0,0.85)";
      g.lineWidth = Math.max(1, size * 0.11);
      g.strokeText(line, x, y);
    }
    g.fillStyle = t.color;
    g.fillText(line, x, y);
  });
  return { canvas, x: t.x - w / frameW / 2, y: t.y - h / frameH / 2, w: w / frameW, h: h / frameH };
}

export async function renderTexts(
  texts: TextOverlay[],
  frameW: number,
  frameH: number,
): Promise<TextImage[]> {
  await document.fonts.ready;
  return texts
    .filter((t) => t.text.trim())
    .map((t) => {
      const d = drawText(t, frameW, frameH);
      return { id: t.id, image: d.canvas.toDataURL("image/png"), x: d.x, y: d.y, w: d.w, h: d.h };
    });
}

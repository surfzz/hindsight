import { Check, Copy, RotateCcw, X } from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent, type RefObject } from "react";
import { Button, IconButton } from "@/components/ui/button";
import { Spinner } from "@/components/ui/misc";
import { api, errorText } from "@/lib/api";
import { ZOOM_EVENT } from "./zoom";
import type { TextRead } from "@/lib/types";

export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

export type Reading =
  | { phase: "select" }
  | { phase: "busy"; area: Area }
  | { phase: "done"; area: Area; result: TextRead }
  | { phase: "failed"; area: Area; error: string };

function pictureBox(video: HTMLVideoElement, stage: HTMLElement) {
  const s = stage.getBoundingClientRect();
  const r = video.getBoundingClientRect();
  const vw = video.videoWidth || 16;
  const vh = video.videoHeight || 9;
  const k = Math.min(r.width / vw, r.height / vh);
  const w = vw * k;
  const h = vh * k;
  return { left: r.left + (r.width - w) / 2, top: r.top + (r.height - h) / 2, w, h, stage: s };
}

const stop = (e: { stopPropagation: () => void }) => e.stopPropagation();

export function AreaPicker({
  video,
  stage,
  onPick,
  onCancel,
}: {
  video: RefObject<HTMLVideoElement | null>;
  stage: RefObject<HTMLDivElement | null>;
  onPick: (a: Area) => void;
  onCancel: () => void;
}) {
  const [drag, setDrag] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      onCancel();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onCancel]);

  const local = (e: PointerEvent) => {
    const s = stage.current!.getBoundingClientRect();
    return { x: e.clientX - s.left, y: e.clientY - s.top };
  };
  const finish = () => {
    const v = video.current;
    const s = stage.current;
    if (!drag || !v || !s) return;
    const box = pictureBox(v, s);
    const ox = box.left - box.stage.left;
    const oy = box.top - box.stage.top;
    const clamp = (n: number) => Math.min(1, Math.max(0, n));
    const x0 = clamp((Math.min(drag.x0, drag.x1) - ox) / box.w);
    const x1 = clamp((Math.max(drag.x0, drag.x1) - ox) / box.w);
    const y0 = clamp((Math.min(drag.y0, drag.y1) - oy) / box.h);
    const y1 = clamp((Math.max(drag.y0, drag.y1) - oy) / box.h);
    setDrag(null);
    if ((x1 - x0) * box.w < 6 || (y1 - y0) * box.h < 6) return;
    onPick({ x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
  };

  return (
    <div
      className="absolute inset-0 z-10 cursor-crosshair bg-black/25"
      onClick={stop}
      onDoubleClick={stop}
      onPointerDown={(e) => {
        e.stopPropagation();
        e.currentTarget.setPointerCapture(e.pointerId);
        const p = local(e);
        setDrag({ x0: p.x, y0: p.y, x1: p.x, y1: p.y });
      }}
      onPointerMove={(e) => {
        if (!drag) return;
        const p = local(e);
        setDrag({ ...drag, x1: p.x, y1: p.y });
      }}
      onPointerUp={finish}
    >
      {!drag && (
        <div className="pointer-events-none absolute top-4 left-1/2 -translate-x-1/2 rounded-full bg-black/70 px-3.5 py-1.5 text-sm text-white">
          Drag over the text to read. Esc cancels.
        </div>
      )}
      {drag && (
        <div
          className="pointer-events-none absolute border-2 border-accent-fg bg-accent-soft"
          style={{
            left: Math.min(drag.x0, drag.x1),
            top: Math.min(drag.y0, drag.y1),
            width: Math.abs(drag.x1 - drag.x0),
            height: Math.abs(drag.y1 - drag.y0),
          }}
        />
      )}
    </div>
  );
}

export function AreaOutline({
  area,
  video,
  stage,
}: {
  area: Area;
  video: RefObject<HTMLVideoElement | null>;
  stage: RefObject<HTMLDivElement | null>;
}) {
  const [, redraw] = useState(0);
  useEffect(() => {
    const on = () => redraw((n) => n + 1);
    window.addEventListener(ZOOM_EVENT, on);
    return () => window.removeEventListener(ZOOM_EVENT, on);
  }, []);
  const v = video.current;
  const s = stage.current;
  if (!v || !s) return null;
  const box = pictureBox(v, s);
  return (
    <div
      className="pointer-events-none absolute z-10 border-2 border-accent-fg"
      style={{
        left: box.left - box.stage.left + area.x * box.w,
        top: box.top - box.stage.top + area.y * box.h,
        width: area.w * box.w,
        height: area.h * box.h,
      }}
    />
  );
}

export function TextCard({
  reading,
  onAgain,
  onClose,
}: {
  reading: Exclude<Reading, { phase: "select" }>;
  onAgain: () => void;
  onClose: () => void;
}) {
  const [text, setText] = useState("");
  const [copied, setCopied] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const result = reading.phase === "done" ? reading.result : null;
  useEffect(() => {
    if (result) setText(result.text);
  }, [result]);
  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(t);
  }, [copied]);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      field.current?.select();
      document.execCommand("copy");
    }
    setCopied(true);
  };

  return (
    <div
      className="absolute inset-x-4 bottom-4 z-20 mx-auto max-w-170 rounded-xl border border-line bg-panel p-3.5 shadow-xl shadow-shade/40"
      onClick={stop}
      onDoubleClick={stop}
      onPointerDown={stop}
    >
      <div className="mb-2.5 flex items-center gap-2">
        <span className="flex-1 text-sm font-medium">Text in the selection</span>
        <IconButton label="Select another area" size="sm" onClick={onAgain}>
          <RotateCcw />
        </IconButton>
        <IconButton label="Close" size="sm" onClick={onClose}>
          <X />
        </IconButton>
      </div>
      <div className="flex gap-3">
        <div className="min-w-0 flex-1">
          {reading.phase === "busy" && (
            <div className="flex h-28 items-center justify-center gap-2.5 rounded-md border border-line bg-field text-sm text-dim">
              <Spinner className="size-4" />
              Reading text…
            </div>
          )}
          {reading.phase === "failed" && (
            <div className="flex h-28 items-center justify-center rounded-md border border-line bg-field p-3 text-center text-sm text-dim">
              {reading.error}
            </div>
          )}
          {result && (
            <textarea
              ref={field}
              value={text}
              onChange={(e) => setText(e.target.value)}
              spellCheck={false}
              aria-label="Recognized text"
              placeholder="No text was found. Try a tighter box around it."
              className="h-28 w-full resize-none rounded-md border border-line bg-field p-2.5 font-mono text-sm leading-relaxed whitespace-pre outline-none focus:border-accent-fg"
            />
          )}
        </div>
        <div className="grid h-28 w-44 shrink-0 place-items-center overflow-hidden rounded-md border border-line bg-black">
          {result ? (
            <img src={result.thumbnail} alt="The selected area" className="max-h-full max-w-full object-contain" />
          ) : (
            <span className="text-xs text-white/50">Selected area</span>
          )}
        </div>
      </div>
      <div className="mt-2.5 flex items-center gap-3">
        <span
          className="num flex-1 text-xs text-dim"
          title="Windows reads the area three ways, prepared differently. Confidence is how closely the three reads agree; Windows itself reports none."
        >
          {result
            ? `${result.lines} ${result.lines === 1 ? "line" : "lines"} • ${result.confidence}% confidence`
            : reading.phase === "busy"
              ? "On this computer, nothing is sent anywhere"
              : ""}
        </span>
        <Button
          variant="primary"
          size="sm"
          icon={copied ? <Check /> : <Copy />}
          disabled={!result || !text}
          onClick={() => void copy()}
        >
          {copied ? "Copied!" : "Copy"}
        </Button>
      </div>
    </div>
  );
}

export async function readArea(id: number, seconds: number, area: Area): Promise<Reading> {
  try {
    const result = await api.readText(id, seconds, area);
    return { phase: "done", area, result };
  } catch (e) {
    return { phase: "failed", area, error: errorText(e) };
  }
}

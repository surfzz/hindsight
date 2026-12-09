import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { cn } from "@/lib/cn";

type Hsv = { h: number; s: number; v: number };

const HEX = /^#?([0-9a-f]{6})$/i;

export function hexToHsv(hex: string): Hsv {
  const m = HEX.exec(hex.trim());
  const n = m ? parseInt(m[1], 16) : 0;
  const r = ((n >> 16) & 255) / 255;
  const g = ((n >> 8) & 255) / 255;
  const b = (n & 255) / 255;
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  let h = 0;
  if (d) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h = (h * 60 + 360) % 360;
  }
  return { h, s: max ? d / max : 0, v: max };
}

export function hsvToHex({ h, s, v }: Hsv) {
  const f = (k: number) => {
    const x = (k + h / 60) % 6;
    return v - v * s * Math.max(0, Math.min(x, 4 - x, 1));
  };
  return `#${[f(5), f(3), f(1)].map((c) => Math.round(c * 255).toString(16).padStart(2, "0")).join("")}`;
}

function useDrag(onMove: (x: number, y: number) => void, onEnd?: () => void) {
  const box = useRef<HTMLDivElement>(null);
  const track = (e: { clientX: number; clientY: number }) => {
    const r = box.current?.getBoundingClientRect();
    if (!r) return;
    onMove(
      Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)),
      Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)),
    );
  };
  return {
    ref: box,
    onPointerDown: (e: ReactPointerEvent) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      track(e);
    },
    onPointerMove: (e: ReactPointerEvent) => {
      if (e.currentTarget.hasPointerCapture(e.pointerId)) track(e);
    },
    onPointerUp: () => onEnd?.(),
  };
}

export function ColorPicker({
  value,
  onChange,
  className,
  compact,
}: {
  value: string;
  onChange: (hex: string) => void;
  className?: string;
  compact?: boolean;
}) {
  const [hsv, setHsv] = useState(() => hexToHsv(value));
  const [text, setText] = useState(value);
  const last = useRef(value);
  useEffect(() => {
    if (value.toLowerCase() !== last.current.toLowerCase()) {
      last.current = value;
      setHsv(hexToHsv(value));
    }
    setText(value);
  }, [value]);
  const emit = (next: Hsv) => {
    setHsv(next);
    const hex = hsvToHex(next);
    last.current = hex;
    onChange(hex);
  };
  const area = useDrag((x, y) => emit({ ...hsv, s: x, v: 1 - y }));
  const hue = useDrag((x) => emit({ ...hsv, h: Math.min(359.9, x * 360) }));
  const pure = hsvToHex({ h: hsv.h, s: 1, v: 1 });
  const commitText = () => {
    const m = HEX.exec(text.trim());
    if (m) emit(hexToHsv(`#${m[1]}`));
    else setText(value);
  };
  return (
    <div className={cn("flex flex-col gap-2.5", className)}>
      <div
        {...area}
        role="slider"
        aria-label="Saturation and brightness"
        aria-valuetext={value}
        tabIndex={0}
        className={cn(compact ? "h-26" : "h-36", "relative w-full cursor-crosshair touch-none overflow-hidden rounded-lg ring-1 ring-tint/15 select-none")}
        style={{
          background: `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, ${pure})`,
        }}
      >
        <span
          className="pointer-events-none absolute size-4 -translate-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_rgba(0,0,0,0.35),0_2px_6px_rgba(0,0,0,0.4)]"
          style={{ left: `${hsv.s * 100}%`, top: `${(1 - hsv.v) * 100}%`, background: value }}
        />
      </div>
      <div
        {...hue}
        role="slider"
        aria-label="Hue"
        aria-valuemin={0}
        aria-valuemax={360}
        aria-valuenow={Math.round(hsv.h)}
        tabIndex={0}
        className="relative h-3.5 w-full cursor-pointer touch-none rounded-full ring-1 ring-tint/15 select-none"
        style={{
          background:
            "linear-gradient(to right, #f00, #ff0 17%, #0f0 33%, #0ff 50%, #00f 67%, #f0f 83%, #f00)",
        }}
      >
        <span
          className="pointer-events-none absolute top-1/2 size-4.5 -translate-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_rgba(0,0,0,0.35),0_2px_6px_rgba(0,0,0,0.4)]"
          style={{ left: `${(hsv.h / 360) * 100}%`, background: pure }}
        />
      </div>
      <div className="flex items-center gap-2">
        <span className="size-7 shrink-0 rounded-md ring-1 ring-tint/20" style={{ background: value }} />
        <input
          aria-label="Hex color"
          value={text}
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
          onBlur={commitText}
          onKeyDown={(e) => {
            if (e.key === "Enter") commitText();
          }}
          className="num h-7 w-24 rounded-md border border-line bg-field px-2 text-sm uppercase outline-none focus:border-accent-fg"
        />
      </div>
    </div>
  );
}

export function AngleDial({
  value,
  onChange,
  size = 64,
}: {
  value: number;
  onChange: (deg: number) => void;
  size?: number;
}) {
  const box = useRef<HTMLDivElement>(null);
  const set = (e: { clientX: number; clientY: number; shiftKey: boolean }) => {
    const r = box.current?.getBoundingClientRect();
    if (!r) return;
    const dx = e.clientX - (r.left + r.width / 2);
    const dy = e.clientY - (r.top + r.height / 2);
    let deg = (Math.atan2(dx, -dy) * 180) / Math.PI;
    deg = (deg + 360) % 360;
    const step = e.shiftKey ? 45 : 5;
    onChange(Math.round(deg / step) * step % 360);
  };
  return (
    <div
      ref={box}
      role="slider"
      aria-label="Gradient angle"
      aria-valuemin={0}
      aria-valuemax={359}
      aria-valuenow={value}
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight" || e.key === "ArrowUp") onChange((value + 5) % 360);
        if (e.key === "ArrowLeft" || e.key === "ArrowDown") onChange((value + 355) % 360);
      }}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        set(e);
      }}
      onPointerMove={(e) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId)) set(e);
      }}
      className="relative shrink-0 cursor-grab touch-none rounded-full bg-raised ring-1 ring-line-strong select-none active:cursor-grabbing"
      style={{ width: size, height: size }}
    >
      <span
        className="pointer-events-none absolute inset-0"
        style={{ transform: `rotate(${value}deg)` }}
      >
        <span className="absolute top-1.5 left-1/2 h-[38%] w-0.5 -translate-x-1/2 rounded-full bg-accent-fg" />
        <span className="absolute top-1 left-1/2 size-2.5 -translate-x-1/2 rounded-full bg-accent-fg" />
      </span>
    </div>
  );
}

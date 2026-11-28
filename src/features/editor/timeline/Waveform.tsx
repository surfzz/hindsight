import { useEffect, useRef, useState } from "react";
import { media } from "@/lib/api";

const PEAKS_PER_SECOND = 50;
const cache = new Map<string, Promise<Uint8Array>>();

function load(token: string, track: number | "both") {
  const url = media.wave(token, track);
  let p = cache.get(url);
  if (!p) {
    p = fetch(url)
      .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(String(r.status)))))
      .then((b) => new Uint8Array(b));
    p.catch(() => cache.delete(url));
    cache.set(url, p);
  }
  return p;
}

export function Waveform({
  token,
  track = 0,
  from,
  to,
  width,
  height,
  level,
  color,
  loop,
}: {
  token: string;
  track?: number | "both";
  from: number;
  to: number;
  width: number;
  height: number;
  level: number;
  color: string;
  loop?: number;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [peaks, setPeaks] = useState<Uint8Array | null>(null);
  useEffect(() => {
    let alive = true;
    load(token, track)
      .then((p) => alive && setPeaks(p))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [token, track]);

  const pixels = Math.min(3000, Math.max(1, Math.round(width)));
  useEffect(() => {
    const canvas = ref.current;
    const g = canvas?.getContext("2d");
    if (!canvas || !g || !peaks) return;
    canvas.width = pixels;
    canvas.height = height;
    g.clearRect(0, 0, pixels, height);
    g.fillStyle = color;
    const span = to - from;
    const wrap = loop && loop > 0 ? Math.max(1, Math.round(loop * PEAKS_PER_SECOND)) : 0;
    for (let x = 0; x < pixels; x++) {
      let a = Math.floor((from + (span * x) / pixels) * PEAKS_PER_SECOND);
      const b = Math.max(a + 1, Math.floor((from + (span * (x + 1)) / pixels) * PEAKS_PER_SECOND));
      let peak = 0;
      for (; a < b; a++) {
        const v = peaks[wrap ? a % wrap : a] ?? 0;
        if (v > peak) peak = v;
      }
      const h = Math.min(1, Math.sqrt(peak / 255) * level) * height;
      if (h > 0.5) g.fillRect(x, height - h, 1, h);
    }
  }, [peaks, pixels, height, from, to, level, color, loop]);

  return <canvas ref={ref} className="block" style={{ width, height }} />;
}

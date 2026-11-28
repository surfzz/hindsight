import { Activity, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useApp } from "@/app/store";
import { IconButton } from "@/components/ui/button";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bitrate, bytes } from "@/lib/format";
import type { LiveStats, PerfSample } from "@/lib/types";

const INTERVAL = 1000;

interface Reading {
  perf: PerfSample;
  live: LiveStats;
  fps: number;
  captureFps: number;
  kbps: number;
}

function useReadings() {
  const [reading, setReading] = useState<Reading | null>(null);
  const before = useRef<{ live: LiveStats; at: number } | null>(null);
  useEffect(() => {
    let timer: number | undefined;
    let alive = true;
    const tick = async () => {
      if (!document.hidden) {
        try {
          const [perf, live] = await Promise.all([api.perfSample(), api.live()]);
          const at = performance.now();
          const last = before.current;
          let fps = 0;
          let captureFps = 0;
          let kbps = 0;
          if (last?.live.stats && live.stats && live.uptime > last.live.uptime) {
            const dt = (at - last.at) / 1000;
            fps = (live.stats.encoded - last.live.stats.encoded) / dt;
            captureFps = (live.stats.captured - last.live.stats.captured) / dt;
            kbps = ((live.stats.videoBytes - last.live.stats.videoBytes) * 8) / 1000 / dt;
          }
          before.current = { live, at };
          if (alive) setReading({ perf, live, fps, captureFps, kbps });
        } catch {
        }
      }
      if (alive) timer = window.setTimeout(tick, INTERVAL);
    };
    void tick();
    return () => {
      alive = false;
      window.clearTimeout(timer);
      void api.perfStop();
    };
  }, []);
  return reading;
}

export function PerfPanel() {
  const r = useReadings();
  const patch = useApp((s) => s.patchSettings);
  const route = useApp((s) => s.route);
  const stats = r?.live.stats ?? null;
  const session = r?.live.status.session ?? null;
  const dropped = stats ? stats.droppedEncoder + stats.droppedLate : 0;
  const total = stats ? stats.encoded + dropped : 0;
  return (
    <aside
      aria-label="Performance"
      className={cn(
        "absolute right-4 z-30 w-78 animate-in rounded-xl border border-line-strong bg-panel/95 p-3 shadow-2xl shadow-shade/50",
        route === "editor" ? "bottom-72" : "bottom-4",
      )}
    >
      <header className="mb-2 flex items-center gap-2">
        <Activity className="size-4 text-accent-fg" />
        <h2 className="flex-1 text-sm font-semibold">Performance</h2>
        <IconButton
          label="Hide"
          size="sm"
          className="-mr-1"
          onClick={() =>
            patch((s) => {
              s.general.showPerformance = false;
            })
          }
        >
          <X />
        </IconButton>
      </header>
      {!r ? (
        <p className="py-4 text-center text-xs text-faint">Measuring…</p>
      ) : (
        <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-xs">
          <Row k="Capture CPU" v={`${r.perf.cpuCore.toFixed(1)}%`} hint="The recorder's share of the whole processor" />
          <Row k="Window CPU" v={`${r.perf.cpuUi.toFixed(1)}%`} hint="This window. Gone when it is closed to the tray" />
          <Row k="Capture RAM" v={bytes(r.perf.memoryCore)} />
          <Row k="Window RAM" v={bytes(r.perf.memoryUi)} />
          <Row k="GPU" v={r.perf.gpu3d === null ? "n/a" : `${r.perf.gpu3d.toFixed(1)}%`} />
          <Row k="GPU encode" v={r.perf.gpuEncode === null ? "n/a" : `${r.perf.gpuEncode.toFixed(1)}%`} />
          <div className="col-span-2 my-1 h-px bg-line" />
          {stats && session ? (
            <>
              <Row
                k="Recording"
                v={`${Math.round(r.fps)} / ${session.fps} FPS`}
                tone={r.fps > 0 && r.fps < session.fps * 0.95 ? "warn" : undefined}
                hint="Falls on purpose while the picture is not changing"
              />
              <Row k="Source" v={`${Math.round(r.captureFps)} FPS`} />
              <Row
                k="Dropped"
                v={total ? `${dropped} (${((dropped / total) * 100).toFixed(2)}%)` : "0"}
                tone={dropped / Math.max(1, total) > 0.005 ? "warn" : undefined}
              />
              <Row k="Bitrate" v={bitrate(Math.round(r.kbps))} />
              <Row k="Frame CPU" v={`${(stats.frameCpuUs / 1000).toFixed(2)} ms`} />
              <Row k="Buffer" v={bytes(r.live.bufferBytes)} />
              <Row k="In memory" v={bytes(r.live.bufferMemoryBytes)} />
              <Row k="Method" v={session.capture.replace("Windows Graphics Capture", "WGC").replace("Desktop Duplication", "DDA")} />
              <dt className="col-span-2 mt-1 text-faint">
                {session.encoder}, {session.width}×{session.height}
              </dt>
            </>
          ) : (
            <p className="col-span-2 py-1 text-center text-faint">Not capturing</p>
          )}
        </dl>
      )}
    </aside>
  );
}

function Row({ k, v, tone, hint }: { k: string; v: ReactNode; tone?: "warn"; hint?: string }) {
  return (
    <div className="flex justify-between gap-2 whitespace-nowrap" title={hint}>
      <dt className="text-dim">{k}</dt>
      <dd className={cn("num", tone === "warn" && "text-warn")}>{v}</dd>
    </div>
  );
}

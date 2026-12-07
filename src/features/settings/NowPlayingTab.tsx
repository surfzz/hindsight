import { useQuery } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { Music2 } from "lucide-react";
import { ColorPicker } from "@/components/ui/color";
import { Segmented, Slider } from "@/components/ui/form";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import type { NowPlaying } from "@/lib/types";
import { Group, Row, Toggle, useSettings } from "./parts";

const STYLES: { value: NowPlaying["style"]; label: string }[] = [
  { value: "notch", label: "Notch" },
  { value: "card", label: "Glass card" },
  { value: "pill", label: "Pill" },
];

const POSITIONS: { value: NowPlaying["position"]; label: string }[] = [
  { value: "top-left", label: "Top left" },
  { value: "top", label: "Top" },
  { value: "top-right", label: "Top right" },
  { value: "bottom-left", label: "Bottom left" },
  { value: "bottom-right", label: "Bottom right" },
];

function usePreview(config: NowPlaying) {
  return useQuery({
    queryKey: ["now-playing-preview", config],
    queryFn: () => api.nowPlayingPreview(config),
    refetchInterval: 1500,
    placeholderData: (previous) => previous,
  });
}

function StyleTile({ config, value, label, chosen, onPick }: { config: NowPlaying; value: NowPlaying["style"]; label: string; chosen: boolean; onPick: () => void }) {
  const { data } = usePreview({ ...config, style: value, size: "medium" });
  return (
    <button
      type="button"
      role="radio"
      aria-checked={chosen}
      onClick={onPick}
      className={cn(
        "flex flex-col overflow-hidden rounded-lg border text-left transition-colors",
        chosen ? "border-accent-fg" : "border-line hover:border-line-strong",
      )}
    >
      <span className="grid h-24 place-items-center bg-[linear-gradient(135deg,#1b2a4a,#4a2350_60%,#2a1b3d)] px-3">
        {data && <img src={`data:image/png;base64,${data.image}`} alt="" className="max-h-20 max-w-full object-contain" draggable={false} />}
      </span>
      <span className="block px-2.5 py-1.5 text-sm">{label}</span>
    </button>
  );
}

type Spot = { left: number; top: number };

function presetSpot(config: NowPlaying, cw: number, ch: number): Spot {
  const notch = config.style === "notch";
  const p = config.position;
  const [x, ax] = p.endsWith("left") ? [0.018, 0] : p.endsWith("right") ? [0.982, 1] : [0.5, 0.5];
  const bottom = !notch && p.startsWith("bottom");
  const [y, ay] = bottom ? [0.97, 1] : notch ? [0, 0] : [0.03, 0];
  return { left: x - ax * cw, top: y - ay * ch };
}

function Stage({ config, disabled, onPlace }: { config: NowPlaying; disabled: boolean; onPlace: (x: number, y: number) => void }) {
  const { data } = usePreview(config);
  const stage = useRef<HTMLDivElement>(null);
  const grab = useRef<{ dx: number; dy: number } | null>(null);
  const [drag, setDrag] = useState<{ x: number; y: number; snapped: boolean } | null>(null);
  const notch = config.style === "notch";
  const cw = data ? data.width / 2 / 1920 : 0;
  const ch = data ? data.height / 2 / 1080 : 0;
  const free = (x: number, y: number): Spot => ({ left: x * (1 - cw), top: y * (1 - ch) });
  const spot = drag ? free(drag.x, drag.y) : config.position === "custom" ? free(config.x, notch ? 0 : config.y) : presetSpot(config, cw, ch);

  const place = (e: React.PointerEvent) => {
    const box = stage.current?.getBoundingClientRect();
    if (!box || !grab.current) return null;
    const left = (e.clientX - box.left) / box.width - grab.current.dx;
    const top = (e.clientY - box.top) / box.height - grab.current.dy;
    let x = Math.min(1, Math.max(0, cw < 1 ? left / (1 - cw) : 0.5));
    const y = notch ? 0 : Math.min(1, Math.max(0, ch < 1 ? top / (1 - ch) : 0));
    const snapped = Math.abs(x - 0.5) < 0.025;
    if (snapped) x = 0.5;
    return { x, y, snapped };
  };

  return (
    <div className="flex flex-col gap-2">
      <div
        ref={stage}
        className="relative aspect-video w-full touch-none overflow-hidden rounded-xl ring-1 ring-line select-none"
        style={{
          background:
            "radial-gradient(ellipse at 30% 70%, rgba(255,140,60,0.35), transparent 55%), radial-gradient(ellipse at 75% 30%, rgba(80,120,255,0.4), transparent 60%), linear-gradient(160deg, #10172b, #241532 55%, #0d1a22)",
        }}
      >
        {drag?.snapped && <span className="pointer-events-none absolute inset-y-0 left-1/2 w-px bg-white/35" />}
        {data && (
          <img
            src={`data:image/png;base64,${data.image}`}
            alt="Preview of the now playing overlay. Drag it to move it."
            draggable={false}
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
            className={cn(
              "absolute",
              disabled ? "cursor-default" : drag ? "cursor-grabbing" : "cursor-grab",
              !drag && "transition-[left,top] duration-200",
            )}
            style={{ width: `${cw * 100}%`, left: `${spot.left * 100}%`, top: `${spot.top * 100}%` }}
          />
        )}
      </div>
      <p className="flex items-center gap-2 text-sm text-dim">
        <Music2 className="size-4 shrink-0" />
        {data?.song ? (
          <span className="min-w-0 flex-1 truncate">
            {data.song.app} {data.song.playing ? "is playing" : "is paused on"}{" "}
            <span className="text-ink">{data.song.title}</span>
            {data.song.artist && ` by ${data.song.artist}`}
          </span>
        ) : (
          <span className="min-w-0 flex-1">Nothing is playing right now, so the preview shows a sample song.</span>
        )}
        <span className="shrink-0 text-xs text-faint">As it looks in a clip. Drag it to move it.</span>
      </p>
    </div>
  );
}

export function NowPlayingTab() {
  const [s, patch] = useSettings();
  const n = s.nowPlaying;
  const set = (change: Partial<NowPlaying>) =>
    patch((d) => {
      d.nowPlaying = { ...d.nowPlaying, ...change };
      if (d.nowPlaying.style === "notch" && d.nowPlaying.position.startsWith("bottom")) {
        d.nowPlaying.position = d.nowPlaying.position === "bottom-left" ? "top-left" : "top-right";
      }
    });
  return (
    <>
      <Group
        title="Now playing"
        description="Shows the song from Spotify, Apple Music, TIDAL and other players while you play, and in your clips."
      >
        <Toggle
          label="Show what's playing"
          hint="Reads the song from Windows' media controls, on this PC."
          checked={n.enabled}
          onChange={(v) => set({ enabled: v })}
        />
        <Row label="Preview" stacked disabled={!n.enabled}>
          <div className="w-full">
            <Stage config={n} disabled={!n.enabled} onPlace={(x, y) => set({ position: "custom", x, y })} />
          </div>
        </Row>
      </Group>

      <Group title="Look">
        <Row label="Style" stacked>
          <div className="grid w-full grid-cols-3 gap-2.5" role="radiogroup" aria-label="Overlay style">
            {STYLES.map((st) => (
              <StyleTile key={st.value} config={n} value={st.value} label={st.label} chosen={n.style === st.value} onPick={() => set({ style: st.value })} />
            ))}
          </div>
        </Row>
        <Row label="Position" hint={n.position === "custom" ? "Placed by dragging it in the preview." : "Or drag it in the preview."}>
          <Segmented
            label="Position"
            value={n.position}
            onChange={(v) => set({ position: v })}
            options={POSITIONS.map((p) => ({
              ...p,
              disabled: n.style === "notch" && p.value.startsWith("bottom"),
              title: n.style === "notch" && p.value.startsWith("bottom") ? "The notch hangs from the top edge" : undefined,
            }))}
          />
        </Row>
        <Row label="Size">
          <Segmented
            label="Size"
            value={n.size}
            onChange={(v) => set({ size: v })}
            options={[
              { value: "small", label: "Small" },
              { value: "medium", label: "Medium" },
              { value: "large", label: "Large" },
            ]}
          />
        </Row>
        <Row label="Color" hint={n.color === "album" ? "Taken from the cover art of each song." : undefined}>
          <Segmented
            label="Color"
            value={n.color}
            onChange={(v) => set({ color: v })}
            options={[
              { value: "album", label: "From the album" },
              { value: "accent", label: "Accent" },
              { value: "custom", label: "Custom" },
            ]}
          />
        </Row>
        {n.color === "custom" && (
          <Row label="Custom color" stacked>
            <ColorPicker value={n.customColor} onChange={(v) => set({ customColor: v })} className="w-64" />
          </Row>
        )}
        <Toggle label="Cover art" checked={n.art} onChange={(v) => set({ art: v })} />
        <Toggle
          label="Progress bar"
          hint={n.style === "pill" ? "The pill has no room for one." : undefined}
          checked={n.progress}
          disabled={n.style === "pill"}
          onChange={(v) => set({ progress: v })}
        />
      </Group>

      <Group title="When and where">
        <Row label="Show it">
          <Segmented
            label="When to show"
            value={n.show}
            onChange={(v) => set({ show: v })}
            options={[
              { value: "change", label: "When the song changes" },
              { value: "always", label: "The whole time" },
            ]}
          />
        </Row>
        {n.show === "change" && (
          <Row label="For">
            <Slider label="Seconds to show" min={3} max={15} step={1} value={n.seconds} onChange={(v) => set({ seconds: v })} className="w-48" />
            <span className="num w-10 text-right text-sm">{n.seconds} s</span>
          </Row>
        )}
        <Toggle
          label="On your screen"
          hint="Floats above your game."
          checked={n.onScreen}
          onChange={(v) => set({ onScreen: v })}
        />
        <Toggle
          label="Show in screen shares"
          hint="Lets Discord, OBS and others see it when you share or stream your screen. Off keeps it on your screen only."
          checked={n.shares}
          disabled={!n.onScreen}
          onChange={(v) => set({ shares: v })}
        />
        <Toggle
          label="In your clips"
          hint="Drawn into the recording itself, so it is in every clip and recording."
          checked={n.inClips}
          onChange={(v) => set({ inClips: v })}
        />
        <Toggle
          label="Include browsers"
          hint="YouTube, YouTube Music, SoundCloud and others playing in Chrome, Edge or Firefox."
          checked={n.browsers}
          onChange={(v) => set({ browsers: v })}
        />
      </Group>
    </>
  );
}

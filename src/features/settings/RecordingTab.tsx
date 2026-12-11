import { Gamepad2, Monitor, RefreshCw, SquareDashedMousePointer } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { useApp } from "@/app/store";
import { IconButton } from "@/components/ui/button";
import { Segmented, Select, Slider } from "@/components/ui/form";
import { Badge } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { bitrate, bytes } from "@/lib/format";
import type { Settings } from "@/lib/types";
import { GameColors } from "./GameColors";
import { OverlayPicture } from "./OverlayPicture";
import { Group, Row, Toggle, useSettings } from "./parts";
import { applyPreset, bitrateFor, PRESETS } from "./presets";

const MODES: {
  value: Settings["recording"]["mode"];
  label: string;
  text: string;
  icon: typeof Monitor;
}[] = [
  {
    value: "auto",
    label: "Active game",
    text: "Follows the game you play. Idle otherwise.",
    icon: Gamepad2,
  },
  { value: "monitor", label: "Monitor", text: "Everything on one screen.", icon: Monitor },
  {
    value: "window",
    label: "Window",
    text: "Your game by itself, or one program you pin.",
    icon: SquareDashedMousePointer,
  },
];

export function RecordingTab() {
  const [s, patch] = useSettings();
  const status = useApp((x) => x.status);
  const r = s.recording;
  const { data: sources, refetch, isFetching } = useQuery({
    queryKey: ["sources"],
    queryFn: api.sources,
    staleTime: 0,
  });
  const { data: encoders } = useQuery({ queryKey: ["encoders"], queryFn: api.encoders });
  const detail = (recipe: (d: Settings) => void) =>
    patch((d) => {
      recipe(d);
      d.recording.preset = "custom";
    });
  const primary = sources?.monitors.find((m) => m.primary);
  const height = r.resolution || primary?.height || 1080;
  const capped = Math.min(height, primary?.height ?? height);
  const width = Math.round((capped * (primary ? primary.width / primary.height : 16 / 9)) / 2) * 2;
  const kbps = status?.session?.bitrateKbps ?? bitrateFor(s, width, capped);
  const hardware = (encoders ?? []).filter((e) => e.hardware);
  const has = (vendor: string) => hardware.some((e) => e.vendor === vendor);
  const hevc = hardware.some((e) => e.codec === "hevc");
  const following = status?.target?.automatic ? status.target.name : null;
  const windowHint = r.window
    ? "Pinned. Choose Automatic to follow whichever game you play."
    : following
      ? `Auto: ${following}`
      : "Auto: waiting for a game. Start one and it is picked up by itself.";

  return (
    <>
      <Group title="Mode" description="How much quality to trade for how little overhead.">
        <div className="grid grid-cols-2 gap-2.5 p-3" role="radiogroup" aria-label="Mode">
          {PRESETS.map((p) => (
            <button
              key={p.value}
              type="button"
              role="radio"
              aria-checked={r.preset === p.value}
              onClick={() => patch((d) => applyPreset(d, p.value))}
              className={cn(
                "rounded-lg border px-3.5 py-2.5 text-left transition-colors",
                r.preset === p.value
                  ? "border-accent-fg bg-accent-soft"
                  : "border-line hover:border-line-strong",
              )}
            >
              <span className="block text-base font-medium">{p.label}</span>
              <span className="mt-0.5 block text-sm text-dim">{p.text}</span>
            </button>
          ))}
        </div>
      </Group>

      <Group title="What to capture">
        <Toggle
          label="Background capture"
          hint="Keeps the last moments in memory so you can save them after they happen."
          checked={r.backgroundCapture}
          onChange={(v) =>
            patch((d) => {
              d.recording.backgroundCapture = v;
            })
          }
        />
        <div className="grid grid-cols-3 gap-2.5 border-b border-line p-3" role="radiogroup" aria-label="Source">
          {MODES.map(({ value, label, text, icon: Icon }) => (
            <button
              key={value}
              type="button"
              role="radio"
              aria-checked={r.mode === value}
              onClick={() =>
                patch((d) => {
                  d.recording.mode = value;
                })
              }
              className={cn(
                "flex gap-2.5 rounded-lg border px-3 py-2.5 text-left transition-colors",
                r.mode === value ? "border-accent-fg bg-accent-soft" : "border-line hover:border-line-strong",
              )}
            >
              <Icon className={cn("mt-0.5 size-4 shrink-0", r.mode === value ? "text-accent-fg" : "text-faint")} />
              <span>
                <span className="block text-base font-medium">{label}</span>
                <span className="block text-sm text-dim">{text}</span>
              </span>
            </button>
          ))}
        </div>
        {r.mode === "window" && (
          <Row label="Window" hint={windowHint}>
            <Select
              label="Window"
              className="w-72"
              value={
                r.window
                  ? (sources?.windows
                      .find((w) => w.exe === r.window?.exe && w.title === r.window?.title)
                      ?.hwnd.toString() ?? "saved")
                  : "auto"
              }
              onChange={(v) => {
                if (v === "auto") {
                  patch((d) => {
                    d.recording.window = null;
                  });
                  return;
                }
                const w = sources?.windows.find((x) => x.hwnd.toString() === v);
                if (w) {
                  patch((d) => {
                    d.recording.window = { exe: w.exe, title: w.title };
                  });
                }
              }}
              options={[
                { value: "auto", label: "Automatic", hint: "Follows the game you play" },
                ...(r.window &&
                !sources?.windows.some((w) => w.exe === r.window?.exe && w.title === r.window?.title)
                  ? [{ value: "saved", label: r.window.title, hint: "Not open right now" }]
                  : []),
                ...(sources?.windows ?? []).map((w) => ({
                  value: w.hwnd.toString(),
                  label: w.title,
                  hint: w.isGame ? `${w.app}, game` : w.app,
                })),
              ]}
            />
            <IconButton label="Refresh list" disabled={isFetching} onClick={() => void refetch()}>
              <RefreshCw className={cn(isFetching && "animate-spin")} />
            </IconButton>
          </Row>
        )}
        {(r.mode === "monitor" || r.mode === "auto") && (sources?.monitors.length ?? 0) > 0 && (
          <Row
            label="Monitor"
            hint={
              r.mode === "auto" ? "Used when you start a recording with no game running." : undefined
            }
          >
            <Select
              label="Monitor"
              className="w-72"
              value={r.monitor ?? primary?.device ?? ""}
              onChange={(v) =>
                patch((d) => {
                  d.recording.monitor = v;
                })
              }
              options={(sources?.monitors ?? []).map((m) => ({
                value: m.device,
                label: `${m.name}${m.primary ? " (main)" : ""}`,
                hint: `${m.width}×${m.height} at ${m.refresh} Hz`,
              }))}
            />
          </Row>
        )}
        <Toggle
          label="Show the mouse cursor"
          checked={r.cursor}
          onChange={(v) =>
            patch((d) => {
              d.recording.cursor = v;
            })
          }
        />
      </Group>

      <Group title="Instant replay">
        <Row label="Replay length" hint="How far back the save hotkey reaches.">
          <Segmented
            label="Replay length"
            value={r.replaySeconds}
            onChange={(v) =>
              patch((d) => {
                d.recording.replaySeconds = v;
              })
            }
            options={[15, 30, 60, 90, 120].map((v) => ({ value: v, label: `${v} s` }))}
          />
        </Row>
        <Toggle
          label="Don't repeat footage"
          hint="A clip starts where the last one ended. Save 30 seconds, then press again 5 seconds later, and you get a 5-second clip."
          checked={r.freshClips}
          onChange={(v) =>
            patch((d) => {
              d.recording.freshClips = v;
            })
          }
        />
        <Row
          label="Buffer size"
          hint={`About ${bytes(((kbps + 400) * 1000 * r.replaySeconds) / 8)} for ${r.replaySeconds} seconds at the current quality.`}
        >
          <Badge>
            {{ auto: "Automatic", memory: "In memory", disk: "On disk" }[s.storage.bufferStorage]}
          </Badge>
        </Row>
      </Group>

      <Group title="Video">
        <Row label="Resolution" hint="Larger sources are scaled down on the GPU.">
          <Select
            label="Resolution"
            className="w-44"
            value={String(r.resolution)}
            onChange={(v) =>
              detail((d) => {
                d.recording.resolution = Number(v);
              })
            }
            options={[
              { value: "0", label: "Source" },
              { value: "2160", label: "Up to 4K" },
              { value: "1440", label: "Up to 1440p" },
              { value: "1080", label: "Up to 1080p" },
              { value: "720", label: "Up to 720p" },
            ]}
          />
        </Row>
        <Row
          label="Frame rate"
          hint={
            primary && r.fps > primary.refresh
              ? `Your display runs at ${primary.refresh} Hz, so extra frames would be repeats.`
              : undefined
          }
        >
          <Segmented
            label="Frame rate"
            value={r.fps}
            onChange={(v) =>
              detail((d) => {
                d.recording.fps = v;
              })
            }
            options={[30, 60, 120].map((v) => ({ value: v, label: `${v} FPS` }))}
          />
        </Row>
        <Row label="Encoder" hint="Hardware encoders run on a separate part of the graphics card.">
          <Select
            label="Encoder"
            className="w-56"
            value={r.encoder}
            onChange={(v) =>
              detail((d) => {
                d.recording.encoder = v;
              })
            }
            options={[
              {
                value: "auto",
                label: "Automatic",
                hint: hardware[0]?.label.replace(/ (H\.264|HEVC)$/, "") ?? "Software",
              },
              { value: "nvidia", label: "NVIDIA NVENC", disabled: !has("nvidia") },
              { value: "amd", label: "AMD AMF", disabled: !has("amd") },
              { value: "intel", label: "Intel Quick Sync", disabled: !has("intel") },
              { value: "software", label: "Software (CPU)", hint: "Costs game performance" },
            ]}
          />
        </Row>
        <Row
          label="Codec"
          hint="HEVC looks as good at about two thirds of the size, but some players and editors cannot open it."
        >
          <Segmented
            label="Codec"
            value={r.codec}
            onChange={(v) =>
              detail((d) => {
                d.recording.codec = v;
              })
            }
            options={[
              { value: "h264", label: "H.264" },
              { value: "hevc", label: "HEVC", disabled: !hevc },
            ]}
          />
        </Row>
        <Row label="Quality">
          <Segmented
            label="Quality"
            value={r.autoBitrate ? (r.qualityVsSpeed < 34 ? "low" : r.qualityVsSpeed < 67 ? "medium" : "high") : "custom"}
            onChange={(v) =>
              detail((d) => {
                d.recording.autoBitrate = v !== "custom";
                if (v === "custom") d.recording.bitrateKbps = kbps;
                else d.recording.qualityVsSpeed = { low: 0, medium: 50, high: 100 }[v] ?? 50;
              })
            }
            options={[
              { value: "low", label: "Low" },
              { value: "medium", label: "Medium" },
              { value: "high", label: "High" },
              { value: "custom", label: "Custom" },
            ]}
          />
        </Row>
        <Row label="Bitrate" hint={r.autoBitrate ? "Chosen from resolution, frame rate, and quality." : undefined}>
          {!r.autoBitrate && (
            <Slider
              label="Bitrate"
              className="w-48"
              min={2000}
              max={100000}
              step={500}
              value={r.bitrateKbps}
              onChange={(v) =>
                detail((d) => {
                  d.recording.bitrateKbps = v;
                })
              }
            />
          )}
          <span className="num w-20 text-right text-sm">{bitrate(r.autoBitrate ? kbps : r.bitrateKbps)}</span>
        </Row>
        <Row
          label="Capture method"
          hint="Automatic uses Windows Graphics Capture. Try Desktop Duplication if a monitor capture stays black."
        >
          <Select
            label="Capture method"
            className="w-56"
            value={r.method}
            onChange={(v) =>
              patch((d) => {
                d.recording.method = v;
              })
            }
            options={[
              { value: "auto", label: "Automatic" },
              { value: "wgc", label: "Windows Graphics Capture" },
              { value: "dda", label: "Desktop Duplication", hint: "Monitors only, without the cursor" },
            ]}
          />
        </Row>
      </Group>
      <GameColors />
      <OverlayPicture />
    </>
  );
}

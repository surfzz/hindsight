import { useQuery } from "@tanstack/react-query";
import { Segmented, Select, Slider } from "@/components/ui/form";
import { api } from "@/lib/api";
import { useLive } from "@/lib/hooks";
import { AppVolumes } from "./AppVolumes";
import { Group, Row, Toggle, useSettings } from "./parts";

export function AudioTab() {
  const [s, patch] = useSettings();
  const a = s.audio;
  const { data: devices } = useQuery({
    queryKey: ["devices"],
    queryFn: api.devices,
    staleTime: 0,
  });
  const live = useLive(250);
  return (
    <>
      <Group title="Game audio">
        <Toggle
          label="Record game audio"
          checked={a.desktop}
          onChange={(v) =>
            patch((d) => {
              d.audio.desktop = v;
            })
          }
        />
        <Row
          label="Source"
          disabled={!a.desktop}
          hint={
            a.desktopSource === "game"
              ? "Only the captured program. Music and voice chat stay out."
              : "Everything you hear, including voice chat and music."
          }
        >
          <Segmented
            label="Source"
            value={a.desktopSource}
            onChange={(v) =>
              patch((d) => {
                d.audio.desktopSource = v;
              })
            }
            options={[
              { value: "system", label: "All sound" },
              { value: "game", label: "Game only" },
            ]}
          />
        </Row>
        {a.desktopSource === "system" && (
          <Row label="Output device" disabled={!a.desktop}>
            <Select
              label="Output device"
              className="w-72"
              value={a.outputDevice ?? "default"}
              onChange={(v) =>
                patch((d) => {
                  d.audio.outputDevice = v === "default" ? null : v;
                })
              }
              options={[
                { value: "default", label: "Follow Windows default" },
                ...(devices?.outputs ?? []).map((o) => ({ value: o.id, label: o.name })),
              ]}
            />
          </Row>
        )}
        <Row label="Volume" disabled={!a.desktop}>
          <Level value={live?.stats?.desktopLevel ?? 0} />
          <Slider
            label="Game volume"
            className="w-40"
            min={0}
            max={2}
            step={0.01}
            origin={1}
            value={a.desktopGain}
            onChange={(v) =>
              patch((d) => {
                d.audio.desktopGain = v;
              })
            }
          />
          <span className="num w-10 text-right text-sm text-dim">{Math.round(a.desktopGain * 100)}%</span>
        </Row>
      </Group>

      <AppVolumes settings={s} patch={patch} />

      <Group title="Microphone" description="Off until you turn it on.">
        <Toggle
          label="Record microphone"
          checked={a.microphone}
          onChange={(v) =>
            patch((d) => {
              d.audio.microphone = v;
            })
          }
        />
        <Row label="Input device" disabled={!a.microphone}>
          <Select
            label="Input device"
            className="w-72"
            value={a.micDevice ?? "default"}
            disabled={!a.microphone}
            onChange={(v) =>
              patch((d) => {
                d.audio.micDevice = v === "default" ? null : v;
              })
            }
            options={[
              { value: "default", label: "Follow Windows default" },
              ...(devices?.microphones ?? []).map((m) => ({ value: m.id, label: m.name })),
            ]}
          />
        </Row>
        <Row
          label="Volume"
          disabled={!a.microphone}
          hint={a.microphone && !live?.stats ? "The level shows while something is being captured." : undefined}
        >
          <Level value={live?.stats?.micLevel ?? 0} />
          <Slider
            label="Microphone volume"
            className="w-40"
            min={0}
            max={3}
            step={0.01}
            origin={1}
            value={a.micGain}
            disabled={!a.microphone}
            onChange={(v) =>
              patch((d) => {
                d.audio.micGain = v;
              })
            }
          />
          <span className="num w-10 text-right text-sm text-dim">{Math.round(a.micGain * 100)}%</span>
        </Row>
      </Group>

      <Group title="Tracks">
        <Row
          label="Desktop and microphone"
          disabled={!a.microphone || !a.desktop}
          hint={
            !a.microphone || !a.desktop
              ? "Record both to choose how they are stored."
              : {
                  all: "First a mix that plays everywhere, then desktop and microphone on their own.",
                  two: "Desktop first, then microphone. Discord and most players only play the first, so nobody hears your microphone there.",
                  mix: "Both in one track. They cannot be rebalanced later.",
                }[a.tracks]
          }
        >
          <Segmented
            label="Desktop and microphone"
            value={a.tracks}
            onChange={(v) =>
              patch((d) => {
                d.audio.tracks = v;
              })
            }
            options={[
              { value: "all", label: "3 tracks" },
              { value: "two", label: "2 tracks" },
              { value: "mix", label: "1 track" },
            ]}
          />
        </Row>
        <Row label="Audio quality">
          <Segmented
            label="Audio quality"
            value={a.bitrateKbps}
            onChange={(v) =>
              patch((d) => {
                d.audio.bitrateKbps = v;
              })
            }
            options={[128, 160, 192].map((v) => ({ value: v, label: `${v} kbps` }))}
          />
        </Row>
      </Group>
    </>
  );
}

function Level({ value }: { value: number }) {
  const db = 20 * Math.log10(Math.max(value, 1e-5));
  const k = Math.min(1, Math.max(0, (db + 60) / 60));
  return (
    <div className="h-1.5 w-24 overflow-hidden rounded-full bg-tint/8" aria-hidden="true">
      <div
        className="h-full origin-left rounded-full bg-ok transition-transform duration-150"
        style={{ transform: `scaleX(${k})` }}
      />
    </div>
  );
}

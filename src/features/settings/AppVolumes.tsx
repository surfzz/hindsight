import { useQuery } from "@tanstack/react-query";
import { RotateCcw, Volume2, VolumeX } from "lucide-react";
import { IconButton } from "@/components/ui/button";
import { Select, Slider } from "@/components/ui/form";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import type { AppRule, AudioApp, Settings } from "@/lib/types";
import { Group } from "./parts";

const DEFAULT: Omit<AppRule, "exe" | "name"> = { volume: 100, muted: false, live: false, before: null };

const isDefault = (r: AppRule) => r.volume >= 100 && !r.muted && !r.live;

export function AppVolumes({
  settings,
  patch,
}: {
  settings: Settings;
  patch: (fn: (d: Settings) => void) => void;
}) {
  const a = settings.audio;
  const { data } = useQuery({
    queryKey: ["audio-apps"],
    queryFn: api.audioApps,
    refetchInterval: 1500,
    staleTime: 0,
  });
  const apps = data?.apps ?? [];
  const rule = (exe: string) => a.apps.find((r) => r.exe.toLowerCase() === exe.toLowerCase());
  const change = (app: AudioApp, next: Partial<AppRule>) =>
    patch((d) => {
      const i = d.audio.apps.findIndex((r) => r.exe.toLowerCase() === app.exe.toLowerCase());
      const merged: AppRule = { ...DEFAULT, ...(i >= 0 ? d.audio.apps[i] : {}), exe: app.exe, name: app.name, ...next };
      if (isDefault(merged)) {
        if (i >= 0) d.audio.apps.splice(i, 1);
      } else if (i >= 0) d.audio.apps[i] = merged;
      else d.audio.apps.push(merged);
    });
  const reset = (app: AudioApp) =>
    patch((d) => {
      d.audio.apps = d.audio.apps.filter((r) => r.exe.toLowerCase() !== app.exe.toLowerCase());
    });

  const note = !a.desktop
    ? "Game audio is off, so only settings for what you hear do anything."
    : data && !data.perApp
      ? "This version of Windows cannot record programs one at a time (Windows 10 version 2004 or newer can). Settings for the recording only are kept but do nothing here; settings for what you hear work."
      : a.desktopSource === "game"
        ? "Only the game is recorded, so for the recording only its own row matters."
        : null;

  return (
    <Group
      title="Programs"
      description="Make a program quieter or silent in your clips, and if you like in your ears too."
    >
      {note && <p className="border-b border-line px-4 py-2.5 text-sm text-dim">{note}</p>}
      {apps.length === 0 && (
        <p className="px-4 py-4 text-sm text-dim">
          {data ? "No program is playing sound right now. Programs show up here as soon as they do." : "Looking…"}
        </p>
      )}
      {apps.map((app) => {
        const r = rule(app.exe);
        const volume = r?.volume ?? 100;
        const muted = r?.muted ?? false;
        const live = r?.live ?? false;
        return (
          <div
            key={app.exe}
            className="flex min-h-13 items-center gap-3 border-b border-line px-4 py-2 last:border-0"
          >
            <AppIcon app={app} />
            <div className="min-w-0 flex-1">
              <p className={cn("truncate text-base", !app.present && "text-dim")}>{app.name}</p>
              <p className="truncate text-xs text-faint">
                {app.playing ? (
                  <span className="text-ok">Playing</span>
                ) : app.present ? (
                  "Quiet"
                ) : (
                  "Not running"
                )}
                <span> · {app.exe}</span>
              </p>
            </div>
            <IconButton
              label={muted ? `Unmute ${app.name}` : `Mute ${app.name}`}
              size="sm"
              onClick={() => change(app, { muted: !muted })}
            >
              {muted ? <VolumeX className="text-rec" /> : <Volume2 />}
            </IconButton>
            <Slider
              label={`${app.name} volume`}
              className="w-32"
              min={0}
              max={100}
              step={1}
              origin={100}
              value={muted ? 0 : volume}
              onChange={(v) => change(app, { volume: Math.round(v), muted: false })}
            />
            <span className="num w-10 text-right text-sm text-dim">{muted ? "Off" : `${volume}%`}</span>
            <Select
              label={`What the ${app.name} setting changes`}
              className="w-44"
              value={live ? "live" : "recording"}
              onChange={(v) => change(app, { live: v === "live" })}
              options={[
                { value: "recording", label: "Recording only" },
                { value: "live", label: "Recording and my ears" },
              ]}
            />
            <IconButton
              label="Reset"
              size="sm"
              disabled={!r}
              className={cn(!r && "invisible")}
              onClick={() => reset(app)}
            >
              <RotateCcw />
            </IconButton>
          </div>
        );
      })}
    </Group>
  );
}

function AppIcon({ app }: { app: AudioApp }) {
  if (app.icon) return <img src={app.icon} alt="" className="size-6 shrink-0" draggable={false} />;
  return (
    <span className="grid size-6 shrink-0 place-items-center rounded-md bg-raised text-xs font-semibold text-dim">
      {app.name.slice(0, 1).toUpperCase()}
    </span>
  );
}

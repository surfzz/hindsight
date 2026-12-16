import { useQuery } from "@tanstack/react-query";
import { Gamepad2, X } from "lucide-react";
import { useApp } from "@/app/store";
import { IconButton } from "@/components/ui/button";
import { Select, Slider } from "@/components/ui/form";
import { colorFilter, LOOKS } from "@/features/editor/model/types";
import { LookThumb, LutPicker, MissingLook } from "@/features/looks/LutPicker";
import { api, media } from "@/lib/api";
import { cn } from "@/lib/cn";
import { useStats } from "@/lib/hooks";
import type { GameColor } from "@/lib/types";
import { Group, useSettings } from "./parts";

const SLIDERS: { key: "brightness" | "contrast" | "saturation"; label: string; max: number }[] = [
  { key: "brightness", label: "Brightness", max: 2 },
  { key: "contrast", label: "Contrast", max: 2 },
  { key: "saturation", label: "Saturation", max: 3 },
];

function Preview({ rule }: { rule: GameColor }) {
  const { data: clip } = useQuery({
    queryKey: ["game-color-preview", rule.game, rule.since],
    queryFn: async () => {
      const list = await api.clips({ game: rule.game, sort: "newest", limit: 60 });
      return list.find((c) => c.createdAt < rule.since) ?? null;
    },
    staleTime: 60_000,
  });
  return (
    <LookThumb
      src={clip ? media.thumb(clip.token) : null}
      lut={rule.lut ?? ""}
      strength={rule.lutStrength ?? 1}
      filter={colorFilter(rule)}
      split
      className="w-44 shrink-0 self-start ring-1 ring-line"
    />
  );
}

function Rule({ rule, index }: { rule: GameColor; index: number }) {
  const [, patch] = useSettings();
  const change = (next: Partial<GameColor>) =>
    patch((d) => {
      Object.assign(d.recording.gameColors[index], next);
    });
  return (
    <div className="flex gap-4 border-b border-line px-4 py-3.5 last:border-b-0">
      <Preview rule={rule} />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex items-center gap-2">
          <span className="min-w-0 flex-1 truncate font-medium">{rule.game}</span>
          <div className="flex gap-1">
            {LOOKS.map((l) => {
              const on =
                l.color.brightness === rule.brightness &&
                l.color.contrast === rule.contrast &&
                l.color.saturation === rule.saturation;
              return (
                <button
                  key={l.value}
                  type="button"
                  onClick={() => change(l.color)}
                  className={cn(
                    "h-6 rounded-md px-2 text-xs transition-colors",
                    on ? "accent-fill" : "bg-raised text-dim hover:bg-hover hover:text-ink",
                  )}
                >
                  {l.label}
                </button>
              );
            })}
          </div>
          <IconButton
            label={`Remove ${rule.game}`}
            onClick={() =>
              patch((d) => {
                d.recording.gameColors.splice(index, 1);
              })
            }
          >
            <X />
          </IconButton>
        </div>
        {SLIDERS.map((s) => (
          <div key={s.key} className="flex items-center gap-3">
            <span className="w-20 text-sm text-dim">{s.label}</span>
            <Slider
              label={`${s.label} for ${rule.game}`}
              min={0}
              max={s.max}
              step={0.01}
              origin={1}
              value={rule[s.key]}
              onChange={(v) => change({ [s.key]: Math.round(v * 100) / 100 })}
            />
            <span className="num w-11 text-right text-sm text-dim">{Math.round(rule[s.key] * 100)}%</span>
          </div>
        ))}
        <div className="flex items-center gap-3">
          <span className="w-20 text-sm text-dim">LUT</span>
          <LutPicker
            label={`LUT for ${rule.game}`}
            className="flex-1"
            value={rule.lut ?? ""}
            onChange={(lut) => change({ lut, lutStrength: rule.lutStrength ?? 1 })}
          />
        </div>
        {rule.lut ? (
          <div className="flex items-center gap-3">
            <span className="w-20 text-sm text-dim">Strength</span>
            <Slider
              label={`LUT strength for ${rule.game}`}
              min={0}
              max={1}
              step={0.01}
              value={rule.lutStrength ?? 1}
              onChange={(v) => change({ lutStrength: Math.round(v * 100) / 100 })}
            />
            <span className="num w-11 text-right text-sm text-dim">{Math.round((rule.lutStrength ?? 1) * 100)}%</span>
          </div>
        ) : null}
        <MissingLook value={rule.lut ?? ""} />
      </div>
    </div>
  );
}

export function GameColors() {
  const [s, patch] = useSettings();
  const rules = s.recording.gameColors ?? [];
  const playing = useApp((st) => st.status?.target?.game ?? null);
  const { data: stats } = useStats();
  const taken = new Set(rules.map((r) => r.game.toLowerCase()));
  const candidates = [...new Set([playing, ...(stats?.games ?? [])].filter((g): g is string => !!g))].filter(
    (g) => !taken.has(g.toLowerCase()),
  );
  return (
    <Group
      title="Game colors"
      description="How each game looks in your clips. Applied while recording, so every clip comes out this way. Import a LUT (.cube, .3dl and more) to use a color look you already have."
    >
      {rules.map((r, i) => (
        <Rule key={r.game} rule={r} index={i} />
      ))}
      <div className="flex items-center gap-3 px-4 py-3">
        <span className="flex-1 text-sm text-dim">
          {rules.length ? "Add another game" : "Pick a game to give its clips their own colors."}
        </span>
        <Select
          label="Add a game"
          placeholder={candidates.length ? "Add a game" : "Play a game first"}
          disabled={!candidates.length}
          icon={<Gamepad2 />}
          className="w-52"
          value={"" as string}
          onChange={(game) =>
            patch((d) => {
              d.recording.gameColors = [
                ...(d.recording.gameColors ?? []),
                { game, brightness: 1, contrast: 1, saturation: 1, since: Date.now(), lut: "", lutStrength: 1 },
              ];
            })
          }
          options={candidates.map((g) => ({ value: g, label: g, hint: g === playing ? "Playing now" : undefined }))}
        />
      </div>
    </Group>
  );
}

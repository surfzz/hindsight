import { ArrowLeftRight, Check } from "lucide-react";
import { useEffect, useState } from "react";
import { useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { AngleDial, ColorPicker } from "@/components/ui/color";
import { Slider } from "@/components/ui/form";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { layoutPalette } from "@/lib/layouts";
import { GRADIENTS, gradientOf } from "@/lib/theme";
import type { Settings } from "@/lib/types";
import { Group, Row, SaveLocation, Toggle, useSettings } from "./parts";

export const THEMES: { value: Settings["general"]["theme"]; label: string; colors: [string, string, string] }[] = [
  { value: "charcoal", label: "Charcoal", colors: ["#1d1f24", "#111215", "#212429"] },
  { value: "midnight", label: "Midnight", colors: ["#17171a", "#050506", "#191b20"] },
  { value: "slate", label: "Slate", colors: ["#2b303a", "#1b1e25", "#2d323d"] },
  { value: "white", label: "White", colors: ["#ffffff", "#f1f2f5", "#dde0e7"] },
  { value: "pink", label: "Pink", colors: ["#ffc9dd", "#fff1f6", "#ffd0e2"] },
];

export const ACCENTS: {
  value: Settings["general"]["accent"];
  label: string;
  color: string;
  ink?: string;
}[] = [
  { value: "white", label: "White", color: "#ededf0", ink: "#0c0d0f" },
  { value: "black", label: "Black", color: "#0a0a0c" },
  { value: "blue", label: "Electric blue", color: "#4c7dff" },
  { value: "violet", label: "Violet", color: "#8b6bff" },
  { value: "teal", label: "Teal", color: "#18b7a6" },
  { value: "rose", label: "Rose", color: "#ff5d8f" },
  { value: "red", label: "Red", color: "#e5262b" },
  { value: "amber", label: "Amber", color: "#f0a63c" },
];

function GradientEditor() {
  const [s, patch] = useSettings();
  const g = s.general;
  const [stop, setStop] = useState<"from" | "to">("from");
  const set = (from: string, to: string, angle: number) =>
    patch((d) => {
      d.general.gradientFrom = from;
      d.general.gradientTo = to;
      d.general.gradientAngle = angle;
    });
  const current = stop === "from" ? g.gradientFrom : g.gradientTo;
  const stopButton = (which: "from" | "to", label: string, color: string) => (
    <button
      type="button"
      aria-pressed={stop === which}
      onClick={() => setStop(which)}
      className={cn(
        "flex h-10 items-center gap-2.5 rounded-lg border pr-3 pl-1.5 text-left transition-colors",
        stop === which ? "border-accent-fg bg-accent-soft" : "border-line bg-raised hover:bg-hover",
      )}
    >
      <span className="size-7 rounded-md ring-1 ring-tint/20" style={{ background: color }} />
      <span className="leading-tight">
        <span className="block text-xs text-dim">{label}</span>
        <span className="num block text-sm uppercase">{color}</span>
      </span>
    </button>
  );
  return (
    <Row label="Gradient" hint="The whole window is the preview." stacked>
      <div className="grid w-full grid-cols-[minmax(0,1fr)_13rem] gap-6">
        <div className="flex min-w-0 flex-col gap-4">
          <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="Gradient presets">
            {GRADIENTS.map((p) => {
              const chosen = p.from === g.gradientFrom && p.to === g.gradientTo && p.angle === g.gradientAngle;
              return (
                <button
                  key={p.label}
                  type="button"
                  role="radio"
                  aria-checked={chosen}
                  aria-label={p.label}
                  title={p.label}
                  onClick={() => set(p.from, p.to, p.angle)}
                  className={cn(
                    "h-8 w-12 rounded-md ring-1 transition-[box-shadow,scale] duration-120 active:scale-95",
                    chosen ? "ring-2 ring-accent-fg ring-offset-2 ring-offset-card" : "ring-tint/20 hover:ring-tint/45",
                  )}
                  style={{ background: `linear-gradient(${p.angle}deg, ${p.from}, ${p.to})` }}
                />
              );
            })}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {stopButton("from", "From", g.gradientFrom)}
            <IconButton label="Swap colors" onClick={() => set(g.gradientTo, g.gradientFrom, g.gradientAngle)}>
              <ArrowLeftRight />
            </IconButton>
            {stopButton("to", "To", g.gradientTo)}
            <div className="ml-auto flex items-center gap-2.5">
              <span className="text-sm text-dim">Angle</span>
              <AngleDial value={g.gradientAngle} onChange={(a) => set(g.gradientFrom, g.gradientTo, a)} size={40} />
              <span className="num w-9 text-sm">{g.gradientAngle}°</span>
            </div>
          </div>
        </div>
        <ColorPicker
          compact
          value={current}
          onChange={(hex) =>
            stop === "from" ? set(hex, g.gradientTo, g.gradientAngle) : set(g.gradientFrom, hex, g.gradientAngle)
          }
        />
      </div>
    </Row>
  );
}

export function GeneralTab() {
  const [s, patch] = useSettings();
  const g = s.general;
  const gradient = gradientOf(g);
  const palette = layoutPalette(g);
  const go = useApp((x) => x.go);
  const [blocked, setBlocked] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(
      () => void api.startupState().then((x) => setBlocked(g.launchOnStartup && x.blocked)),
      400,
    );
    return () => window.clearTimeout(t);
  }, [g.launchOnStartup]);
  return (
    <>
      <Group title="Startup and window">
        <Toggle
          label="Start with Windows"
          hint={
            blocked
              ? "Switched off in Windows' own list of startup apps. Turn this off and on again to allow it."
              : "Hindsight is ready before your first game, without you having to open it."
          }
          checked={g.launchOnStartup}
          onChange={(v) =>
            patch((d) => {
              d.general.launchOnStartup = v;
            })
          }
        />
        <Toggle
          label="Start in the tray"
          hint="When started by Windows, stay out of the way until you open the window."
          checked={g.startMinimized}
          disabled={!g.launchOnStartup}
          onChange={(v) =>
            patch((d) => {
              d.general.startMinimized = v;
            })
          }
        />
        <Toggle
          label="Keep running in the tray"
          hint="Closing the window frees its memory while capture carries on. Quit from the tray icon."
          checked={g.closeToTray}
          onChange={(v) =>
            patch((d) => {
              d.general.closeToTray = v;
            })
          }
        />
      </Group>

      <Group title="Files">
        <SaveLocation />
      </Group>

      <Group title="Appearance">
        {palette && (
          <Row
            label={`The ${palette.label} layout uses its own colors`}
            hint="Your theme and accent color below come back when you turn its colors off in Layouts, or switch to Classic."
          >
            <Button size="sm" variant="secondary" onClick={() => go("settings", "layouts")}>
              Layouts
            </Button>
          </Row>
        )}
        <Row label="Theme" stacked>
          <div className="grid w-full grid-cols-6 gap-2.5" role="radiogroup" aria-label="Theme">
            {THEMES.map((t) => (
              <button
                key={t.value}
                type="button"
                role="radio"
                aria-checked={g.theme === t.value}
                onClick={() =>
                  patch((d) => {
                    d.general.theme = t.value;
                  })
                }
                className={cn(
                  "overflow-hidden rounded-lg border text-left transition-colors",
                  g.theme === t.value ? "border-accent-fg" : "border-line hover:border-line-strong",
                )}
              >
                <span className="flex h-16 p-1" style={{ background: t.colors[0] }}>
                  <span className="relative flex-1 rounded-md" style={{ background: t.colors[1] }}>
                    <span
                      className="absolute top-0 left-1/2 h-2.5 w-2/5 -translate-x-1/2 rounded-b-md"
                      style={{ background: t.colors[0] }}
                    />
                    <span
                      className="absolute inset-x-3 bottom-2 h-5 rounded-sm"
                      style={{ background: t.colors[2] }}
                    />
                  </span>
                </span>
                <span className="block px-2.5 py-1.5 text-sm">{t.label}</span>
              </button>
            ))}
            <button
              type="button"
              role="radio"
              aria-checked={g.theme === "gradient"}
              onClick={() =>
                patch((d) => {
                  d.general.theme = "gradient";
                })
              }
              className={cn(
                "overflow-hidden rounded-lg border text-left transition-colors",
                g.theme === "gradient" ? "border-accent-fg" : "border-line hover:border-line-strong",
              )}
            >
              <span className="@container flex h-16 p-1" style={{ backgroundImage: gradient.css }}>
                {/* Like the window: a light gradient lightens the middle, a dark one darkens it. */}
                <span className={cn("relative flex-1 rounded-md", gradient.light ? "bg-white/45" : "bg-black/45")}>
                  {/* The notch shows the frame's gradient, lined up with the frame around it. */}
                  <span
                    className="absolute top-0 left-1/2 h-2.5 w-2/5 -translate-x-1/2 rounded-b-md"
                    style={{
                      backgroundImage: gradient.css,
                      // 100cqw is the frame's width inside its 0.25rem padding.
                      backgroundSize: "calc(100cqw + 0.5rem) 4rem",
                      backgroundPosition: "calc(-0.25rem - 0.3 * 100cqw) -0.25rem",
                    }}
                  />
                  <span
                    className={cn(
                      "absolute inset-x-3 bottom-2 h-5 rounded-sm",
                      gradient.light ? "bg-black/8" : "bg-white/12",
                    )}
                  />
                </span>
              </span>
              <span className="block px-2.5 py-1.5 text-sm">Gradient</span>
            </button>
          </div>
        </Row>
        {g.theme === "gradient" && <GradientEditor />}
        <Row label="Accent color">
          <div className="flex gap-2" role="radiogroup" aria-label="Accent color">
            {ACCENTS.map((a) => (
              <button
                key={a.value}
                type="button"
                role="radio"
                aria-checked={g.accent === a.value}
                aria-label={a.label}
                title={a.label}
                onClick={() =>
                  patch((d) => {
                    d.general.accent = a.value;
                  })
                }
                className="grid size-7 place-items-center rounded-full ring-1 ring-tint/25"
                style={{ background: a.color, color: a.ink ?? "#ffffff" }}
              >
                {g.accent === a.value && <Check className="size-4" strokeWidth={3} />}
              </button>
            ))}
          </div>
        </Row>
      </Group>

      <Group title="In-game feedback">
        <Toggle
          label="Play a sound"
          hint="When a clip is saved, or a recording starts or stops."
          checked={g.soundOnClip}
          onChange={(v) =>
            patch((d) => {
              d.general.soundOnClip = v;
            })
          }
        />
        <Row label="Volume" hint="Let go of the slider to hear it." disabled={!g.soundOnClip}>
          <Slider
            label="Sound volume"
            className="w-40"
            min={0}
            max={100}
            step={1}
            origin={50}
            disabled={!g.soundOnClip}
            value={g.soundVolume}
            onChange={(v) =>
              patch((d) => {
                d.general.soundVolume = v;
              })
            }
            onCommit={(v) => void api.playClipSound(v)}
          />
          <span className="num w-10 text-right text-sm text-dim">{g.soundVolume}%</span>
        </Row>
        <Toggle
          label="Show a small message"
          hint="At the right edge, for two seconds. Not part of game recordings, only of whole-monitor ones. Performance mode keeps it off for clips."
          checked={g.overlayOnClip}
          onChange={(v) =>
            patch((d) => {
              d.general.overlayOnClip = v;
            })
          }
        />
      </Group>
    </>
  );
}

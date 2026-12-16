import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Bold,
  Clapperboard,
  Film,
  FolderOpen,
  ImageIcon,
  MousePointerClick,
  Music,
  RotateCcw,
  Square,
  Type,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { IconButton } from "@/components/ui/button";
import { NumberInput, Segmented, Select, Slider, Switch } from "@/components/ui/form";
import { cn } from "@/lib/cn";
import { duration, timecode } from "@/lib/format";
import { clipDuration, layout } from "../model/layout";
import { useEditor, useSelectedClip } from "../model/store";
import {
  blurFrames,
  FONTS,
  FULL_CROP,
  isNeutral,
  LOOKS,
  NO_COLOR,
  MIN_CLIP,
  TRANSITIONS,
  type Aspect,
  type Crop,
  type ImageOverlay,
  type MusicClip,
  type TextOverlay,
  type TimelineClip,
} from "../model/types";
import { revealSource } from "./MediaPanel";
import { LutPicker, MissingLook } from "@/features/looks/LutPicker";

// Editor rework: Kyrie. The inspector says what is selected, groups clip settings into
// tabs so nothing needs a long scroll, and keeps project-wide settings (motion blur,
// background, master volume) on the project view only. Aspect ratio lives in the top bar.

export function Inspector() {
  const clip = useSelectedClip();
  const selection = useEditor((s) => s.selection);
  const text = useEditor((s) =>
    s.selection?.kind === "text" ? s.doc.texts.find((t) => t.id === s.selection?.id) : undefined,
  );
  const music = useEditor((s) =>
    s.selection?.kind === "music" ? s.doc.music.find((m) => m.id === s.selection?.id) : undefined,
  );
  const image = useEditor((s) =>
    s.selection?.kind === "image" ? s.doc.images.find((i) => i.id === s.selection?.id) : undefined,
  );
  return (
    <aside
      key={selection?.id ?? "project"}
      className="flex h-full w-full flex-col overflow-hidden border-l border-line panel-fill"
    >
      {clip ? (
        <ClipInspector clip={clip} />
      ) : text ? (
        <TextInspector text={text} />
      ) : music ? (
        <MusicInspector music={music} />
      ) : image ? (
        <ImageInspector image={image} />
      ) : (
        <ProjectInspector />
      )}
    </aside>
  );
}

/** The top of the panel: what kind of thing is selected, its name, and quick actions. */
function Header({
  icon,
  kind,
  title,
  actions,
  children,
}: {
  icon: ReactNode;
  kind: string;
  title: string;
  actions?: ReactNode;
  children?: ReactNode;
}) {
  const select = useEditor((s) => s.select);
  const selected = useEditor((s) => s.selection !== null);
  return (
    <header className="shrink-0 border-b border-line px-4 pt-3 pb-3">
      <div className="flex items-start gap-2.5">
        <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-md bg-accent-soft text-accent-fg [&_svg]:size-4">
          {icon}
        </span>
        <div className="min-w-0 flex-1">
          <p className="text-xs text-dim">{kind}</p>
          <h2 className="truncate text-sm font-semibold" title={title}>
            {title}
          </h2>
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          {actions}
          {selected && (
            <IconButton label="Back to project settings" shortcut="Esc" size="sm" onClick={() => select(null)}>
              <X />
            </IconButton>
          )}
        </div>
      </div>
      {children && <div className="mt-3">{children}</div>}
    </header>
  );
}

function Body({ children }: { children: ReactNode }) {
  return <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>;
}

function Section({
  title,
  action,
  children,
}: {
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="border-b border-line px-4 py-3.5 last:border-0">
      <div className="mb-2.5 flex h-6 items-center justify-between">
        <h3 className="text-sm font-semibold">{title}</h3>
        {action}
      </div>
      <div className="flex flex-col gap-2.5">{children}</div>
    </section>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid min-h-7 grid-cols-[74px_minmax(0,1fr)] items-center gap-3 text-sm">
      <span className="text-dim">{label}</span>
      {children}
    </div>
  );
}

function SliderField({
  label,
  value,
  min,
  max,
  step,
  origin,
  format,
  onChange,
  disabled,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  origin?: number;
  format: (v: number) => string;
  onChange: (v: number) => void;
  disabled?: boolean;
}) {
  return (
    <div className="grid min-h-7 grid-cols-[74px_minmax(0,1fr)_46px] items-center gap-3 text-sm">
      <span className="text-dim">{label}</span>
      <Slider
        label={label}
        value={value}
        min={min}
        max={max}
        step={step}
        origin={origin}
        disabled={disabled}
        onChange={onChange}
      />
      <span className="num text-right text-xs text-ink">{format(value)}</span>
    </div>
  );
}

function SwitchRow({
  label,
  hint,
  checked,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-3 text-sm">
      <span className="min-w-0">
        {label}
        <span className="block text-xs text-dim">{hint}</span>
      </span>
      <Switch label={label} checked={checked} onChange={onChange} />
    </div>
  );
}

const percent = (v: number) => `${Math.round(v * 100)}%`;
const secs = (v: number) => `${v.toFixed(1)} s`;

function Reset({ onClick, show }: { onClick: () => void; show: boolean }) {
  if (!show) return null;
  return (
    <IconButton label="Reset" size="sm" onClick={onClick}>
      <RotateCcw />
    </IconButton>
  );
}

const sameColor = (a: { brightness: number; contrast: number; saturation: number }, b: typeof a) =>
  a.brightness === b.brightness && a.contrast === b.contrast && a.saturation === b.saturation;

/** Project-wide. Compact while off: one switch and one line. */
function MotionBlurSection() {
  const doc = useEditor((s) => s.doc);
  const edit = useEditor((s) => s.edit);
  const mb = doc.motionBlur;
  const set = (patch: Partial<typeof mb>, merge?: string) =>
    edit((d) => ({ ...d, motionBlur: { ...d.motionBlur, ...patch } }), merge);
  const fps = Math.max(0, ...doc.clips.map((c) => c.fps || 0));
  const frames = blurFrames({ ...mb, enabled: true }, fps, 1);
  const nothing = doc.clips.length > 0 && frames < 2;
  const note = nothing
    ? `Your clips have ${Math.round(fps)} fps, so at ${mb.fps} fps there is nothing to blend. Record at 120 fps, or export at 30 fps.`
    : doc.clips.length
      ? `Blends ${frames} recorded frames into each of ${mb.fps} per second. The preview shows an approximation while playing.`
      : "";
  return (
    <section className="border-b border-line px-4 py-3.5 last:border-0">
      <SwitchRow
        label="Motion blur"
        hint="Smooth, film-like motion in the export."
        checked={mb.enabled}
        onChange={(enabled) => set({ enabled })}
      />
      {mb.enabled && (
        <div className="mt-3 flex flex-col gap-2.5">
          <SliderField
            label="Strength"
            value={mb.amount}
            min={0.25}
            max={2}
            step={0.05}
            origin={1}
            format={percent}
            onChange={(v) => set({ amount: Math.round(v * 20) / 20 }, "blur-amount")}
          />
          <Field label="Frame rate">
            <Segmented
              label="Frame rate with motion blur"
              size="sm"
              className="w-full"
              value={mb.fps}
              onChange={(v) => set({ fps: v })}
              options={[
                { value: 30, label: "30 fps" },
                { value: 60, label: "60 fps" },
              ]}
            />
          </Field>
          <Field label="Blend">
            <Segmented
              label="How frames are blended"
              size="sm"
              className="w-full"
              value={mb.weighting}
              onChange={(v) => set({ weighting: v })}
              options={[
                { value: "even", label: "Even" },
                { value: "smooth", label: "Smooth" },
              ]}
            />
          </Field>
          {note && <p className={cn("text-xs", nothing ? "text-warn" : "text-dim")}>{note}</p>}
        </div>
      )}
    </section>
  );
}

type ClipTab = "basic" | "look" | "audio" | "layout";
// The chosen clip tab stays when you click from one clip to the next.
let lastClipTab: ClipTab = "basic";

function ClipInspector({ clip }: { clip: TimelineClip }) {
  const [tab, setTabState] = useState<ClipTab>(lastClipTab);
  const setTab = (t: ClipTab) => {
    lastClipTab = t;
    setTabState(t);
  };
  const updateClip = useEditor((s) => s.updateClip);
  const edit = useEditor((s) => s.edit);
  const others = useEditor((s) => s.doc.clips.some((c) => c.id !== clip.id && !sameColor(c.color, clip.color)));
  const first = useEditor((s) => s.doc.clips[0]?.id === clip.id);
  const up = (patch: Partial<TimelineClip>, merge?: string) =>
    updateClip(clip.id, patch, merge ? `${merge}-${clip.id}` : undefined);
  const crop = clip.crop;
  const setCrop = (edge: "l" | "t" | "r" | "b", v: number) => {
    const l = edge === "l" ? v : crop.x;
    const t = edge === "t" ? v : crop.y;
    const r = edge === "r" ? v : 1 - crop.x - crop.w;
    const b = edge === "b" ? v : 1 - crop.y - crop.h;
    if (l + r > 0.9 || t + b > 0.9) return;
    const next: Crop = { x: l, y: t, w: 1 - l - r, h: 1 - t - b };
    up({ crop: next }, "crop");
  };
  const cropped = crop.w < 0.999 || crop.h < 0.999;
  const moved = clip.scale !== 1 || clip.offsetX !== 0 || clip.offsetY !== 0 || clip.fit !== "fit";
  const changed: Record<ClipTab, boolean> = {
    basic: clip.speed !== 1 || clip.fadeIn > 0 || clip.fadeOut > 0 || (!first && clip.transition.type !== "none"),
    look: !isNeutral(clip.color),
    audio: clip.muted || clip.volume !== 1 || clip.gameVolume !== 1 || clip.micVolume !== 1,
    layout: moved || cropped,
  };
  const label = (t: ClipTab, text: string) => (
    <span className="relative">
      {text}
      {changed[t] && (
        <>
          <span aria-hidden="true" className="absolute -top-0.5 -right-2 size-1.5 rounded-full bg-accent-fg" />
          <span className="sr-only">, changed</span>
        </>
      )}
    </span>
  );

  return (
    <>
      <Header
        icon={<Film />}
        kind={`Clip · ${duration(clipDuration(clip))}`}
        title={clip.name}
        actions={
          <>
            <IconButton
              label={clip.muted ? "Unmute" : "Mute"}
              shortcut="M"
              size="sm"
              active={clip.muted}
              onClick={() => up({ muted: !clip.muted })}
            >
              {clip.muted ? <VolumeX /> : <Volume2 />}
            </IconButton>
            <IconButton label="Show source file" size="sm" onClick={() => void revealSource(clip.path)}>
              <FolderOpen />
            </IconButton>
          </>
        }
      >
        <Segmented
          label="Clip settings"
          size="sm"
          className="w-full"
          value={tab}
          onChange={setTab}
          options={[
            { value: "basic", label: label("basic", "Basic") },
            { value: "look", label: label("look", "Look") },
            { value: "audio", label: label("audio", "Audio") },
            { value: "layout", label: label("layout", "Layout") },
          ]}
        />
      </Header>

      <Body>
        {tab === "basic" && (
          <>
            <Section title="Trim">
              <div className="grid grid-cols-3 gap-2">
                <Labeled label="Start">
                  <NumberInput
                    label="Start"
                    value={clip.in}
                    min={0}
                    max={clip.out - MIN_CLIP}
                    step={0.1}
                    digits={2}
                    onCommit={(v) => up({ in: v })}
                  />
                </Labeled>
                <Labeled label="End">
                  <NumberInput
                    label="End"
                    value={clip.out}
                    min={clip.in + MIN_CLIP}
                    max={clip.sourceDuration}
                    step={0.1}
                    digits={2}
                    onCommit={(v) => up({ out: v })}
                  />
                </Labeled>
                <Labeled label="Length">
                  <span className="num flex h-8 items-center justify-end text-sm text-dim">
                    {timecode(clipDuration(clip))}
                  </span>
                </Labeled>
              </div>
              <p className="text-xs text-dim">Or drag the clip's edges on the timeline.</p>
            </Section>

            <Section title="Speed" action={<Reset show={clip.speed !== 1} onClick={() => up({ speed: 1 })} />}>
              <SliderField
                label="Speed"
                value={Math.log2(clip.speed)}
                min={-2}
                max={2}
                step={0.05}
                origin={0}
                format={() => `${clip.speed}×`}
                onChange={(v) => up({ speed: Math.round(2 ** v * 20) / 20 || 0.25 }, "speed")}
              />
              <Segmented
                label="Speed presets"
                size="sm"
                className="w-full"
                value={clip.speed}
                onChange={(speed) => up({ speed })}
                options={[0.25, 0.5, 1, 1.25, 1.5, 2, 4].map((v) => ({ value: v, label: `${v}` }))}
              />
            </Section>

            <Section
              title="Fade"
              action={
                <Reset show={clip.fadeIn > 0 || clip.fadeOut > 0} onClick={() => up({ fadeIn: 0, fadeOut: 0 })} />
              }
            >
              <SliderField
                label="Fade in"
                value={clip.fadeIn}
                min={0}
                max={3}
                step={0.1}
                origin={0}
                format={secs}
                onChange={(v) => up({ fadeIn: v }, "fadeIn")}
              />
              <SliderField
                label="Fade out"
                value={clip.fadeOut}
                min={0}
                max={3}
                step={0.1}
                origin={0}
                format={secs}
                onChange={(v) => up({ fadeOut: v }, "fadeOut")}
              />
            </Section>

            {!first && (
              <Section title="Transition in">
                <Field label="Type">
                  <Select
                    label="Transition"
                    value={clip.transition.type}
                    onChange={(type) => up({ transition: { ...clip.transition, type } })}
                    options={TRANSITIONS}
                  />
                </Field>
                {clip.transition.type !== "none" && (
                  <SliderField
                    label="Length"
                    value={clip.transition.duration}
                    min={0.1}
                    max={2}
                    step={0.05}
                    origin={0.5}
                    format={(v) => `${v.toFixed(2)} s`}
                    onChange={(duration) => up({ transition: { ...clip.transition, duration } }, "transition")}
                  />
                )}
              </Section>
            )}
          </>
        )}

        {tab === "look" && (
          <Section
            title="Color"
            action={<Reset show={!isNeutral(clip.color)} onClick={() => up({ color: NO_COLOR })} />}
          >
            <Segmented
              label="Look"
              size="sm"
              className="w-full"
              value={LOOKS.find((l) => sameColor(l.color, clip.color))?.value ?? "custom"}
              onChange={(v) => up({ color: LOOKS.find((l) => l.value === v)?.color ?? NO_COLOR })}
              options={LOOKS.map((l) => ({ value: l.value, label: l.label }))}
            />
            <SliderField
              label="Brightness"
              value={clip.color.brightness}
              min={0.5}
              max={1.5}
              step={0.01}
              origin={1}
              format={percent}
              onChange={(v) => up({ color: { ...clip.color, brightness: v } }, "color")}
            />
            <SliderField
              label="Contrast"
              value={clip.color.contrast}
              min={0.5}
              max={1.5}
              step={0.01}
              origin={1}
              format={percent}
              onChange={(v) => up({ color: { ...clip.color, contrast: v } }, "color")}
            />
            <SliderField
              label="Saturation"
              value={clip.color.saturation}
              min={0}
              max={2}
              step={0.01}
              origin={1}
              format={percent}
              onChange={(v) => up({ color: { ...clip.color, saturation: v } }, "color")}
            />
            <button
              type="button"
              className="self-start text-xs text-accent-fg hover:underline disabled:opacity-50 disabled:hover:no-underline"
              disabled={!others}
              onClick={() =>
                edit((d) => ({ ...d, clips: d.clips.map((c) => ({ ...c, color: clip.color })) }))
              }
            >
              Use these colors on every clip
            </button>
          </Section>
        )}
        {tab === "look" && <LutSection clip={clip} up={up} />}

        {tab === "audio" && (
          <Section
            title="Sound"
            action={
              <Switch
                label="Clip sound on"
                checked={!clip.muted}
                onChange={(on) => up({ muted: !on })}
              />
            }
          >
            {clip.audioTracks === 0 ? (
              <p className="text-sm text-dim">This clip has no sound.</p>
            ) : (
              <>
                <SliderField
                  label="Volume"
                  value={clip.volume}
                  min={0}
                  max={2}
                  step={0.01}
                  origin={1}
                  disabled={clip.muted}
                  format={percent}
                  onChange={(v) => up({ volume: v }, "volume")}
                />
                {clip.audioTracks >= 2 && (
                  <>
                    <SliderField
                      label="Game"
                      value={clip.gameVolume}
                      min={0}
                      max={2}
                      step={0.01}
                      origin={1}
                      disabled={clip.muted}
                      format={percent}
                      onChange={(v) => up({ gameVolume: v }, "game")}
                    />
                    <SliderField
                      label="Microphone"
                      value={clip.micVolume}
                      min={0}
                      max={2}
                      step={0.01}
                      origin={1}
                      disabled={clip.muted}
                      format={percent}
                      onChange={(v) => up({ micVolume: v }, "mic")}
                    />
                  </>
                )}
                {clip.muted && <p className="text-xs text-dim">Muted. Press M or turn the switch on.</p>}
              </>
            )}
          </Section>
        )}

        {tab === "layout" && (
          <>
            <Section
              title="Size and position"
              action={<Reset show={moved} onClick={() => up({ scale: 1, offsetX: 0, offsetY: 0, fit: "fit" })} />}
            >
              <Segmented
                label="Fit"
                size="sm"
                className="w-full"
                value={clip.fit}
                onChange={(fit) => up({ fit })}
                options={[
                  { value: "fit", label: "Fit" },
                  { value: "fill", label: "Fill" },
                  { value: "stretch", label: "Stretch" },
                ]}
              />
              <SliderField
                label="Zoom"
                value={clip.scale}
                min={0.2}
                max={4}
                step={0.01}
                origin={1}
                format={percent}
                onChange={(v) => up({ scale: v }, "scale")}
              />
              <SliderField
                label="Horizontal"
                value={clip.offsetX}
                min={-1}
                max={1}
                step={0.005}
                origin={0}
                format={percent}
                onChange={(v) => up({ offsetX: v }, "x")}
              />
              <SliderField
                label="Vertical"
                value={clip.offsetY}
                min={-1}
                max={1}
                step={0.005}
                origin={0}
                format={percent}
                onChange={(v) => up({ offsetY: v }, "y")}
              />
            </Section>

            <Section title="Crop" action={<Reset show={cropped} onClick={() => up({ crop: FULL_CROP })} />}>
              {(
                [
                  ["Left", "l", crop.x],
                  ["Right", "r", 1 - crop.x - crop.w],
                  ["Top", "t", crop.y],
                  ["Bottom", "b", 1 - crop.y - crop.h],
                ] as const
              ).map(([label, edge, v]) => (
                <SliderField
                  key={edge}
                  label={label}
                  value={Math.max(0, v)}
                  min={0}
                  max={0.8}
                  step={0.005}
                  origin={0}
                  format={percent}
                  onChange={(n) => setCrop(edge, n)}
                />
              ))}
            </Section>
          </>
        )}
      </Body>
    </>
  );
}

function Labeled({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <span className="mb-1 block text-xs text-dim">{label}</span>
      {children}
    </div>
  );
}

const SWATCHES = ["#ffffff", "#000000", "#ffd84d", "#ff4b5c", "#4c7dff", "#3ecf8e", "#ff8ad4"];

function TextInspector({ text }: { text: TextOverlay }) {
  const update = useEditor((s) => s.updateText);
  const up = (patch: Partial<TextOverlay>, merge?: string) =>
    update(text.id, patch, merge ? `${merge}-${text.id}` : undefined);
  return (
    <>
      <Header icon={<Type />} kind={`Text · at ${duration(text.start)}`} title={text.text || "Empty text"} />
      <Body>
        <Section title="Text">
          <textarea
            aria-label="Text"
            value={text.text}
            rows={3}
            autoFocus
            onFocus={(e) => text.text === "Your text" && e.currentTarget.select()}
            onChange={(e) => up({ text: e.target.value }, "text")}
            className="w-full resize-none rounded-md border border-line bg-field p-2.5 text-sm hover:border-line-strong focus:border-accent-fg focus:outline-none"
          />
          <Field label="Font">
            <Select
              label="Font"
              value={text.font}
              onChange={(font) => up({ font })}
              options={FONTS.map((f) => ({ value: f.value, label: f.label }))}
            />
          </Field>
          <SliderField
            label="Size"
            value={text.size}
            min={0.02}
            max={0.3}
            step={0.001}
            origin={0.075}
            format={(v) => String(Math.round(v * 1000))}
            onChange={(v) => up({ size: v }, "size")}
          />
          <Field label="Style">
            <div className="flex items-center gap-1">
              <IconButton label="Bold" size="sm" active={text.bold} onClick={() => up({ bold: !text.bold })}>
                <Bold />
              </IconButton>
              <IconButton
                label="Outline"
                size="sm"
                active={text.outline}
                onClick={() => up({ outline: !text.outline })}
              >
                {/* A hollow "A", drawn as a shape rather than stroked text. */}
                <svg
                  aria-hidden
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.6"
                  strokeLinejoin="round"
                >
                  <path d="M4 20 10.4 4h3.2L20 20h-3.3l-1.5-4H8.8l-1.5 4Z" />
                  <path d="M9.9 13h4.2L12 7.6Z" />
                </svg>
              </IconButton>
              <IconButton
                label="Background"
                size="sm"
                active={text.background !== null}
                onClick={() => up({ background: text.background ? null : "rgba(0,0,0,0.7)" })}
              >
                <Square fill="currentColor" />
              </IconButton>
            </div>
          </Field>
          <Field label="Align">
            <div className="flex items-center gap-1">
              {(
                [
                  ["left", AlignLeft],
                  ["center", AlignCenter],
                  ["right", AlignRight],
                ] as const
              ).map(([align, Icon]) => (
                <IconButton
                  key={align}
                  label={`Align ${align}`}
                  size="sm"
                  active={text.align === align}
                  onClick={() => up({ align })}
                >
                  <Icon />
                </IconButton>
              ))}
            </div>
          </Field>
          <Field label="Color">
            <div className="flex items-center gap-1.5">
              {SWATCHES.map((c) => (
                <button
                  key={c}
                  type="button"
                  aria-label={`Color ${c}`}
                  aria-pressed={text.color === c}
                  onClick={() => up({ color: c })}
                  className={cn(
                    "size-5 rounded-full border border-tint/25",
                    text.color === c && "ring-2 ring-accent-fg ring-offset-2 ring-offset-panel",
                  )}
                  style={{ background: c }}
                />
              ))}
              <label className="relative size-5 overflow-hidden rounded-full border border-tint/25 bg-[conic-gradient(red,yellow,lime,cyan,blue,magenta,red)]">
                <input
                  type="color"
                  aria-label="Custom color"
                  value={text.color}
                  onChange={(e) => up({ color: e.target.value }, "color")}
                  className="absolute inset-0 opacity-0"
                />
              </label>
            </div>
          </Field>
        </Section>
        <Section title="Timing">
          <div className="grid grid-cols-2 gap-2">
            <Labeled label="Start">
              <NumberInput
                label="Start"
                value={text.start}
                min={0}
                max={36000}
                step={0.1}
                digits={2}
                suffix="s"
                onCommit={(v) => up({ start: v })}
              />
            </Labeled>
            <Labeled label="Length">
              <NumberInput
                label="Length"
                value={text.duration}
                min={0.2}
                max={3600}
                step={0.1}
                digits={2}
                suffix="s"
                onCommit={(v) => up({ duration: v })}
              />
            </Labeled>
          </div>
          <SliderField
            label="Fade"
            value={text.fade}
            min={0}
            max={1.5}
            step={0.05}
            origin={0.2}
            format={(v) => `${v.toFixed(2)} s`}
            onChange={(v) => up({ fade: v }, "fade")}
          />
        </Section>
        <Section title="Position">
          <SliderField
            label="Horizontal"
            value={text.x}
            min={0}
            max={1}
            step={0.005}
            origin={0.5}
            format={percent}
            onChange={(v) => up({ x: v }, "x")}
          />
          <SliderField
            label="Vertical"
            value={text.y}
            min={0}
            max={1}
            step={0.005}
            origin={0.5}
            format={percent}
            onChange={(v) => up({ y: v }, "y")}
          />
          <p className="text-xs text-dim">Or drag the text in the preview.</p>
        </Section>
      </Body>
    </>
  );
}

function MusicInspector({ music }: { music: MusicClip }) {
  const update = useEditor((s) => s.updateMusic);
  const doc = useEditor((s) => s.doc);
  const up = (patch: Partial<MusicClip>, merge?: string) =>
    update(music.id, patch, merge ? `${merge}-${music.id}` : undefined);
  const total = layout(doc).videoEnd;
  return (
    <>
      <Header
        icon={<Music />}
        kind={`Music · ${duration(music.sourceDuration)}`}
        title={music.name}
        actions={
          <IconButton label="Show source file" size="sm" onClick={() => void revealSource(music.path)}>
            <FolderOpen />
          </IconButton>
        }
      />
      <Body>
        <Section title="Sound">
          <SliderField
            label="Volume"
            value={music.volume}
            min={0}
            max={2}
            step={0.01}
            origin={0.5}
            format={percent}
            onChange={(v) => up({ volume: v }, "volume")}
          />
          <SliderField
            label="Fade in"
            value={music.fadeIn}
            min={0}
            max={8}
            step={0.1}
            origin={0}
            format={secs}
            onChange={(v) => up({ fadeIn: v }, "fadeIn")}
          />
          <SliderField
            label="Fade out"
            value={music.fadeOut}
            min={0}
            max={8}
            step={0.1}
            origin={0}
            format={secs}
            onChange={(v) => up({ fadeOut: v }, "fadeOut")}
          />
        </Section>
        <Section title="Timing">
          <div className="grid grid-cols-2 gap-2">
            <Labeled label="Starts at">
              <NumberInput
                label="Starts at"
                value={music.start}
                min={0}
                max={36000}
                step={0.1}
                digits={2}
                suffix="s"
                onCommit={(v) => up({ start: v })}
              />
            </Labeled>
            <Labeled label="Skip into track">
              <NumberInput
                label="Skip into track"
                value={music.in}
                min={0}
                max={Math.max(0, music.sourceDuration - 0.5)}
                step={0.5}
                digits={2}
                suffix="s"
                onCommit={(v) => up({ in: v })}
              />
            </Labeled>
          </div>
          <button
            type="button"
            className="self-start text-sm text-accent-fg hover:underline disabled:opacity-40"
            disabled={total <= 0}
            onClick={() => up({ start: 0, duration: total })}
          >
            Stretch across the whole video
          </button>
        </Section>
      </Body>
    </>
  );
}

/** A picture or GIF over the video. Moving and resizing also work by dragging it in the preview. */
function ImageInspector({ image }: { image: ImageOverlay }) {
  const update = useEditor((s) => s.updateImage);
  const total = useEditor((s) => layout(s.doc).videoEnd);
  const up = (patch: Partial<ImageOverlay>, merge?: string) =>
    update(image.id, patch, merge ? `${merge}-${image.id}` : undefined);
  const loops = image.animated && image.loop > 0;
  const kind = loops ? `Animated · ${Number(image.loop.toFixed(2))} s loop` : "Picture";
  return (
    <>
      <Header
        icon={<ImageIcon />}
        kind={kind}
        title={image.name}
        actions={
          <IconButton label="Show source file" size="sm" onClick={() => void revealSource(image.path)}>
            <FolderOpen />
          </IconButton>
        }
      />
      <Body>
        <Section
          title="Look"
          action={<Reset show={image.opacity !== 1 || image.fade !== 0} onClick={() => up({ opacity: 1, fade: 0 })} />}
        >
          <SliderField
            label="Size"
            value={image.size}
            min={0.04}
            max={1}
            step={0.005}
            origin={0.25}
            format={percent}
            onChange={(v) => up({ size: v }, "size")}
          />
          <SliderField
            label="Opacity"
            value={image.opacity}
            min={0}
            max={1}
            step={0.01}
            origin={1}
            format={percent}
            onChange={(v) => up({ opacity: v }, "opacity")}
          />
          <SliderField
            label="Fade"
            value={image.fade}
            min={0}
            max={1.5}
            step={0.05}
            origin={0}
            format={(v) => `${v.toFixed(2)} s`}
            onChange={(v) => up({ fade: v }, "fade")}
          />
        </Section>
        <Section title="Timing">
          <div className="grid grid-cols-2 gap-2">
            <Labeled label="Start">
              <NumberInput
                label="Start"
                value={image.start}
                min={0}
                max={36000}
                step={0.1}
                digits={2}
                suffix="s"
                onCommit={(v) => up({ start: v })}
              />
            </Labeled>
            <Labeled label="Length">
              <NumberInput
                label="Length"
                value={image.duration}
                min={0.2}
                max={3600}
                step={0.1}
                digits={2}
                suffix="s"
                onCommit={(v) => up({ duration: v })}
              />
            </Labeled>
          </div>
          {loops && (
            <p className="text-xs text-dim">
              The animation repeats for as long as the picture is shown. Drag its left edge on the timeline to
              start from a later frame.
            </p>
          )}
          <button
            type="button"
            className="self-start text-sm text-accent-fg hover:underline disabled:opacity-40"
            disabled={total <= 0}
            onClick={() => up({ start: 0, duration: total })}
          >
            Show for the whole video
          </button>
        </Section>
        <Section
          title="Position"
          action={<Reset show={image.x !== 0.5 || image.y !== 0.5} onClick={() => up({ x: 0.5, y: 0.5 })} />}
        >
          <SliderField
            label="Horizontal"
            value={image.x}
            min={0}
            max={1}
            step={0.005}
            origin={0.5}
            format={percent}
            onChange={(v) => up({ x: v }, "x")}
          />
          <SliderField
            label="Vertical"
            value={image.y}
            min={0}
            max={1}
            step={0.005}
            origin={0.5}
            format={percent}
            onChange={(v) => up({ y: v }, "y")}
          />
          <p className="text-xs text-dim">
            Or drag it in the preview. It snaps to the centre and edges; hold Alt to place it freely.
          </p>
        </Section>
      </Body>
    </>
  );
}

function ProjectInspector() {
  const doc = useEditor((s) => s.doc);
  const edit = useEditor((s) => s.edit);
  const name = useEditor((s) => s.project?.name ?? "Project");
  const l = layout(doc);
  const empty = doc.clips.length === 0;
  const parts = [
    `${doc.clips.length} ${doc.clips.length === 1 ? "clip" : "clips"}`,
    doc.texts.length ? `${doc.texts.length} text` : "",
    doc.music.length ? `${doc.music.length} music` : "",
    doc.images.length ? `${doc.images.length} ${doc.images.length === 1 ? "picture" : "pictures"}` : "",
  ].filter(Boolean);
  return (
    <>
      <Header
        icon={<Clapperboard />}
        kind={empty ? "Project · empty" : `Project · ${duration(l.duration)} · ${parts.join(" · ")}`}
        title={name}
      />
      <Body>
        <div className="px-4 pt-3.5">
          <div className="flex gap-2.5 rounded-lg border border-line bg-card p-3 text-sm">
            <MousePointerClick className="mt-0.5 size-4 shrink-0 text-accent-fg" />
            <p className="text-dim">
              {empty ? (
                <>
                  <span className="font-medium text-ink">These settings apply to the whole video.</span> Once
                  clips are in, click one on the timeline to edit it.
                </>
              ) : (
                <>
                  <span className="font-medium text-ink">Click a clip, text, picture or music</span> on the timeline to
                  trim it, change its speed, look and sound.
                </>
              )}
            </p>
          </div>
        </div>
        <Section title="Video">
          <SwitchRow
            label="Blurred background"
            hint="Fills empty space around the picture."
            checked={doc.background === "blur"}
            onChange={(on) => edit((d) => ({ ...d, background: on ? "blur" : "black" }))}
          />
        </Section>
        <Section title="Sound">
          <SliderField
            label="Master"
            value={doc.masterVolume}
            min={0}
            max={2}
            step={0.01}
            origin={1}
            format={percent}
            onChange={(v) => edit((d) => ({ ...d, masterVolume: v }), "master")}
          />
        </Section>
        <MotionBlurSection />
      </Body>
    </>
  );
}

const SHAPES: { value: Aspect; label: string; w: number; h: number; hint: string }[] = [
  { value: "16:9", label: "16:9", w: 28, h: 16, hint: "YouTube, desktop" },
  { value: "9:16", label: "9:16", w: 13, h: 23, hint: "TikTok, Shorts, Reels" },
  { value: "1:1", label: "1:1", w: 19, h: 19, hint: "Feed posts" },
];

/** Used by the export dialog. In the editor, aspect ratio is chosen in the top bar. */
export function AspectPicker({ value, onChange }: { value: Aspect; onChange: (a: Aspect) => void }) {
  return (
    <div className="grid grid-cols-3 gap-2" role="radiogroup" aria-label="Aspect ratio">
      {SHAPES.map((s) => (
        <button
          key={s.value}
          type="button"
          role="radio"
          aria-checked={value === s.value}
          title={s.hint}
          onClick={() => onChange(s.value)}
          className={cn(
            "flex h-18 flex-col items-center justify-between rounded-lg border py-2.5 text-xs transition-colors",
            value === s.value
              ? "border-accent-fg bg-accent-soft text-ink"
              : "border-line text-dim hover:border-line-strong",
          )}
        >
          <span className="grid h-6 place-items-center">
            <span
              className="rounded-[2px] border-2 border-current"
              style={{ width: s.w, height: s.h }}
            />
          </span>
          {s.label}
        </button>
      ))}
    </div>
  );
}

/** An imported LUT on the clip, applied before the color sliders. */
function LutSection({
  clip,
  up,
}: {
  clip: TimelineClip;
  up: (patch: Partial<TimelineClip>, merge?: string) => void;
}) {
  const edit = useEditor((s) => s.edit);
  const others = useEditor((s) =>
    s.doc.clips.some((c) => c.id !== clip.id && (c.lut !== clip.lut || c.lutStrength !== clip.lutStrength)),
  );
  return (
    <Section title="LUT" action={<Reset show={!!clip.lut} onClick={() => up({ lut: "", lutStrength: 1 })} />}>
      <LutPicker label="LUT" value={clip.lut} onChange={(lut) => up({ lut })} />
      {clip.lut ? (
        <SliderField
          label="Strength"
          value={clip.lutStrength}
          min={0}
          max={1}
          step={0.01}
          format={percent}
          onChange={(v) => up({ lutStrength: v }, "lut-strength")}
        />
      ) : (
        <p className="text-xs text-dim">
          Import a color look from a .cube, .3dl or similar file. It goes on before the sliders above.
        </p>
      )}
      <MissingLook value={clip.lut} />
      {clip.lut && (
        <button
          type="button"
          className="self-start text-xs text-accent-fg hover:underline disabled:opacity-50 disabled:hover:no-underline"
          disabled={!others}
          onClick={() =>
            edit((d) => ({
              ...d,
              clips: d.clips.map((c) => ({ ...c, lut: clip.lut, lutStrength: clip.lutStrength })),
            }))
          }
        >
          Use this look on every clip
        </button>
      )}
    </Section>
  );
}

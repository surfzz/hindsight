import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Bold,
  FolderOpen,
  RotateCcw,
  Square,
  Volume2,
  VolumeX,
} from "lucide-react";
import type { ReactNode } from "react";
import { IconButton } from "@/components/ui/button";
import { NumberInput, Segmented, Select, Slider, Switch } from "@/components/ui/form";
import { cn } from "@/lib/cn";
import { timecode } from "@/lib/format";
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
  type MusicClip,
  type TextOverlay,
  type TimelineClip,
} from "../model/types";
import { revealSource } from "./MediaPanel";

export function Inspector() {
  const clip = useSelectedClip();
  const selection = useEditor((s) => s.selection);
  const text = useEditor((s) =>
    s.selection?.kind === "text" ? s.doc.texts.find((t) => t.id === s.selection?.id) : undefined,
  );
  const music = useEditor((s) =>
    s.selection?.kind === "music" ? s.doc.music.find((m) => m.id === s.selection?.id) : undefined,
  );
  return (
    <aside
      key={selection?.id ?? "project"}
      className="h-full w-full overflow-y-auto border-l border-line panel-fill"
    >
      {clip ? (
        <ClipInspector clip={clip} />
      ) : text ? (
        <TextInspector text={text} />
      ) : music ? (
        <MusicInspector music={music} />
      ) : (
        <ProjectInspector />
      )}
    </aside>
  );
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
      <span className="num text-right text-xs text-dim">{format(value)}</span>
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

function MotionBlurSection() {
  const doc = useEditor((s) => s.doc);
  const edit = useEditor((s) => s.edit);
  const mb = doc.motionBlur;
  const set = (patch: Partial<typeof mb>, merge?: string) =>
    edit((d) => ({ ...d, motionBlur: { ...d.motionBlur, ...patch } }), merge);
  const fps = Math.max(0, ...doc.clips.map((c) => c.fps || 0));
  const frames = blurFrames({ ...mb, enabled: true }, fps, 1);
  const note = !doc.clips.length
    ? "Blends the frames you recorded into each exported frame, the way 120 FPS footage looks smooth at 60."
    : frames < 2
      ? `Your clips have ${Math.round(fps)} FPS, so at ${mb.fps} FPS there is nothing to blend. Record at 120 FPS, or export at 30 FPS.`
      : `Blends ${frames} recorded frames into each of ${mb.fps} per second. The export runs at ${mb.fps} FPS. While playing, the preview shows an approximation.`;
  return (
    <Section
      title="Motion blur"
      action={<Switch label="Motion blur" checked={mb.enabled} onChange={(enabled) => set({ enabled })} />}
    >
      <SliderField
        label="Strength"
        value={mb.amount}
        min={0.25}
        max={2}
        step={0.05}
        origin={1}
        disabled={!mb.enabled}
        format={percent}
        onChange={(v) => set({ amount: Math.round(v * 20) / 20 }, "blur-amount")}
      />
      <Field label="Frame rate">
        <Segmented
          label="Frame rate with motion blur"
          size="sm"
          className="w-full"
          disabled={!mb.enabled}
          value={mb.fps}
          onChange={(v) => set({ fps: v })}
          options={[
            { value: 30, label: "30 FPS" },
            { value: 60, label: "60 FPS" },
          ]}
        />
      </Field>
      <Field label="Blend">
        <Segmented
          label="How frames are blended"
          size="sm"
          className="w-full"
          disabled={!mb.enabled}
          value={mb.weighting}
          onChange={(v) => set({ weighting: v })}
          options={[
            { value: "even", label: "Even" },
            { value: "smooth", label: "Smooth" },
          ]}
        />
      </Field>
      <p className={cn("text-xs", mb.enabled && frames < 2 && doc.clips.length ? "text-warn" : "text-faint")}>{note}</p>
    </Section>
  );
}

function ClipInspector({ clip }: { clip: TimelineClip }) {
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
  return (
    <>
      <Section
        title={clip.name}
        action={
          <IconButton label="Show source file" size="sm" onClick={() => void revealSource(clip.path)}>
            <FolderOpen />
          </IconButton>
        }
      >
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

      <MotionBlurSection />

      <Section
        title="Audio"
        action={
          <IconButton
            label={clip.muted ? "Unmute" : "Mute"}
            shortcut="M"
            size="sm"
            active={clip.muted}
            onClick={() => up({ muted: !clip.muted })}
          >
            {clip.muted ? <VolumeX /> : <Volume2 />}
          </IconButton>
        }
      >
        {clip.audioTracks === 0 ? (
          <p className="text-sm text-faint">This clip has no sound.</p>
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
          </>
        )}
      </Section>

      <Section title="Fade">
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

      <Section
        title="Size and position"
        action={
          <Reset show={moved} onClick={() => up({ scale: 1, offsetX: 0, offsetY: 0, fit: "fit" })} />
        }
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

      <Section
        title="Crop"
        action={<Reset show={cropped} onClick={() => up({ crop: FULL_CROP })} />}
      >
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
  );
}

function Labeled({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <span className="mb-1 block text-xs text-faint">{label}</span>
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
              <span className="text-sm font-bold [-webkit-text-stroke:1px_currentColor]">A</span>
            </IconButton>
            <IconButton
              label="Background"
              size="sm"
              active={text.background !== null}
              onClick={() => up({ background: text.background ? null : "rgba(0,0,0,0.7)" })}
            >
              <Square fill="currentColor" />
            </IconButton>
            <span className="mx-1 h-4 w-px bg-line-strong" />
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
      </Section>
    </>
  );
}

function MusicInspector({ music }: { music: MusicClip }) {
  const update = useEditor((s) => s.updateMusic);
  const doc = useEditor((s) => s.doc);
  const up = (patch: Partial<MusicClip>, merge?: string) =>
    update(music.id, patch, merge ? `${merge}-${music.id}` : undefined);
  const total = layout(doc).duration;
  return (
    <>
      <Section
        title={music.name}
        action={
          <IconButton label="Show source file" size="sm" onClick={() => void revealSource(music.path)}>
            <FolderOpen />
          </IconButton>
        }
      >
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
    </>
  );
}

function ProjectInspector() {
  const doc = useEditor((s) => s.doc);
  const edit = useEditor((s) => s.edit);
  const l = layout(doc);
  return (
    <>
      <Section title="Video">
        <AspectPicker
          value={doc.aspect}
          onChange={(aspect) => edit((d) => ({ ...d, aspect }))}
        />
        <div className="flex items-center justify-between gap-3 text-sm">
          <span className="text-dim">
            Blurred background
            <span className="block text-xs text-faint">Fills empty space around the picture</span>
          </span>
          <Switch
            label="Blurred background"
            checked={doc.background === "blur"}
            onChange={(on) => edit((d) => ({ ...d, background: on ? "blur" : "black" }))}
          />
        </div>
      </Section>
      <MotionBlurSection />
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
      <Section title="Summary">
        <dl className="grid grid-cols-2 gap-y-1.5 text-sm">
          <dt className="text-dim">Length</dt>
          <dd className="num text-right">{timecode(l.duration)}</dd>
          <dt className="text-dim">Clips</dt>
          <dd className="num text-right">{doc.clips.length}</dd>
          <dt className="text-dim">Texts</dt>
          <dd className="num text-right">{doc.texts.length}</dd>
          <dt className="text-dim">Music</dt>
          <dd className="num text-right">{doc.music.length}</dd>
        </dl>
        <p className="mt-1 text-xs text-faint">Select something on the timeline to edit it.</p>
      </Section>
    </>
  );
}

const SHAPES: { value: Aspect; label: string; w: number; h: number; hint: string }[] = [
  { value: "16:9", label: "16:9", w: 28, h: 16, hint: "YouTube, desktop" },
  { value: "9:16", label: "9:16", w: 13, h: 23, hint: "TikTok, Shorts, Reels" },
  { value: "1:1", label: "1:1", w: 19, h: 19, hint: "Feed posts" },
];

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

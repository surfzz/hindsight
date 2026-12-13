import { Popover } from "radix-ui";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input, Segmented } from "@/components/ui/form";
import { cn } from "@/lib/cn";

/** The quick choices; any whole number of seconds in between is a custom length. */
export const REPLAY_PRESETS = [15, 30, 60, 90, 120];
/** Matches the limits the app keeps the setting to (crates/store, Recording::REPLAY_*). */
export const REPLAY_MIN = 5;
export const REPLAY_MAX = 600;

const CUSTOM = -1;

/**
 * Replay length: the preset seconds plus "Custom". A custom length shows as the chosen
 * segment ("20 s"); choosing Custom opens a small box to type or step the seconds.
 */
export function ReplayLength({
  value,
  onChange,
  bufferMb,
  kbps,
  size = "md",
}: {
  value: number;
  onChange: (seconds: number) => void;
  /** The maximum buffer size, to say when a long replay will not fit. */
  bufferMb: number;
  /** Video bitrate now in use, when known. */
  kbps?: number;
  size?: "sm" | "md";
}) {
  const [open, setOpen] = useState(false);
  const custom = !REPLAY_PRESETS.includes(value);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Anchor asChild>
        <div className="inline-flex">
          <Segmented
            label="Replay length"
            size={size}
            value={custom ? CUSTOM : value}
            onChange={(v) => (v === CUSTOM ? setOpen(true) : onChange(v))}
            options={[
              ...REPLAY_PRESETS.map((v) => ({ value: v, label: `${v} s` })),
              {
                value: CUSTOM,
                label: custom ? `${value} s` : "Custom",
                title: custom ? "Custom length. Click to change it." : "Choose any length",
              },
            ]}
          />
        </div>
      </Popover.Anchor>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={6}
          collisionPadding={12}
          className="z-90 w-64 animate-in rounded-lg border border-line-strong bg-raised p-3 shadow-xl shadow-shade/50"
        >
          <CustomLength
            start={value}
            bufferMb={bufferMb}
            kbps={kbps}
            onDone={(v) => {
              onChange(v);
              setOpen(false);
            }}
          />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function CustomLength({
  start,
  bufferMb,
  kbps,
  onDone,
}: {
  start: number;
  bufferMb: number;
  kbps?: number;
  onDone: (seconds: number) => void;
}) {
  const [text, setText] = useState(String(start));
  useEffect(() => setText(String(start)), [start]);
  const trimmed = text.trim();
  const n = Number(trimmed);
  const problem =
    trimmed === ""
      ? "Enter a number of seconds."
      : !/^\d+$/.test(trimmed)
        ? "Whole seconds only, like 20."
        : n < REPLAY_MIN
          ? `At least ${REPLAY_MIN} seconds.`
          : n > REPLAY_MAX
            ? `At most ${REPLAY_MAX} seconds (10 minutes).`
            : null;
  // Video plus about 400 kbps of audio, the same estimate as Settings › Recording.
  const fits = kbps ? Math.floor((bufferMb * 1024 * 1024 * 8) / ((kbps + 400) * 1000)) : null;
  const tight = !problem && fits !== null && n > fits;
  const apply = () => {
    if (!problem) onDone(n);
  };
  const step = (by: number) => {
    const base = /^\d+$/.test(trimmed) ? n : start;
    setText(String(Math.min(REPLAY_MAX, Math.max(REPLAY_MIN, base + by))));
  };

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        apply();
      }}
    >
      <label htmlFor="replay-custom" className="text-xs font-medium text-dim">
        Custom replay length
      </label>
      <div className="mt-1.5 flex items-center gap-2">
        <div className="relative flex-1">
          <Input
            id="replay-custom"
            autoFocus
            inputMode="numeric"
            aria-invalid={!!problem}
            value={text}
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowUp" || e.key === "ArrowDown") {
                e.preventDefault();
                step((e.key === "ArrowUp" ? 1 : -1) * (e.shiftKey ? 10 : 1));
              }
            }}
            className={cn("num pr-7 text-right", problem && "border-warn/60 focus:border-warn")}
          />
          <span className="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 text-xs text-faint">s</span>
        </div>
        <Button type="submit" variant="primary" size="sm" disabled={!!problem}>
          Use
        </Button>
      </div>
      <p className={cn("mt-2 text-xs", problem ? "text-warn" : "text-dim")} aria-live="polite">
        {problem ??
          (tight
            ? `At the current quality the buffer holds about ${fits} s. Raise the maximum buffer size in Settings › Storage to keep all of it.`
            : `Any whole number from ${REPLAY_MIN} to ${REPLAY_MAX}. Arrow keys step by 1, with Shift by 10.`)}
      </p>
    </form>
  );
}

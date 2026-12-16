import {
  ChevronDown,
  CircleDot,
  Clapperboard,
  Film,
  House,
  Mic,
  MicOff,
  Pause,
  Play,
  RotateCcw,
  Settings as SettingsIcon,
  Square,
  Video,
} from "lucide-react";
import type { ReactNode } from "react";
import { IconButton } from "@/components/ui/button";
import { Menu, type MenuEntry } from "@/components/ui/menu";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { duration } from "@/lib/format";
import type { Status } from "@/lib/types";
import { describe, useRecordingClock, useStatus, type Tone } from "./status";
import { attempt, useApp, type Route } from "./store";

const items: { route: Route; label: string; icon: typeof House }[] = [
  { route: "home", label: "Home", icon: House },
  { route: "clips", label: "My Clips", icon: Film },
  { route: "editor", label: "Editor", icon: Clapperboard },
  { route: "recordings", label: "Recordings", icon: Video },
  { route: "settings", label: "Settings", icon: SettingsIcon },
];

export function Notch() {
  return (
    <div className="island group/notch pointer-events-auto flex h-11 items-center px-1.5 pb-0.5">
      <nav aria-label="Pages">
        <ul className="flex items-center">
          {items.map((item) => (
            <li key={item.route}>
              <Item {...item} />
            </li>
          ))}
        </ul>
      </nav>
      <span className="mx-2 h-4 w-px bg-line-strong" aria-hidden="true" />
      <Actions />
    </div>
  );
}

function Item({ route, label, icon: Icon }: (typeof items)[number]) {
  const active = useApp((s) => s.route === route);
  const go = useApp((s) => s.go);
  const problem = useApp((s) => route === "settings" && s.hotkeyProblems.some((p) => !p.shared));
  return (
    <button
      type="button"
      onClick={() => go(route)}
      aria-current={active ? "page" : undefined}
      aria-label={label}
      className={cn(
        "relative flex h-8 items-center rounded-full px-2.75 text-sm font-medium transition-colors duration-200",
        active ? "text-accent-ink" : "text-chrome-dim hover:bg-tint/9 hover:text-ink",
      )}
    >
      <span
        aria-hidden="true"
        className={cn(
          "accent-fill absolute inset-0 rounded-full transition-[opacity,scale] duration-200 ease-out",
          active ? "scale-100 opacity-100" : "scale-90 opacity-0",
        )}
      />
      <Icon className="relative size-4 shrink-0" strokeWidth={1.9} />
      {problem && (
        <span
          className="absolute top-1 left-6 size-2 rounded-full bg-warn-dot ring-2 ring-app"
          title="A hotkey is not working"
        />
      )}
      <span
        className={cn(
          "relative grid transition-[grid-template-columns,opacity] duration-250 ease-out",
          active
            ? "grid-cols-[1fr] opacity-100"
            : "grid-cols-[0fr] opacity-0 group-hover/notch:grid-cols-[1fr] group-hover/notch:opacity-100 group-hover/notch:delay-75 group-has-[:focus-visible]/notch:grid-cols-[1fr] group-has-[:focus-visible]/notch:opacity-100",
        )}
      >
        <span className="min-w-0 overflow-hidden whitespace-nowrap">
          <span className="pl-1.5">{label}</span>
        </span>
      </span>
    </button>
  );
}

function Actions() {
  const status = useApp((s) => s.status);
  const elapsed = useRecordingClock(status);
  if (!status) return null;
  const rec = status.recording;
  return (
    <div className="flex items-center gap-0.5">
      <Round
        data-l="save"
        label={`Save last ${status.replaySeconds} s`}
        disabled={status.buffered < 0.5 && status.state !== "buffering" && status.state !== "recording"}
        onClick={() => void api.saveReplay()}
      >
        <RotateCcw />
      </Round>
      {rec ? (
        <>
          <Round
            data-l={rec.paused ? "resume" : "pause"}
            label={rec.paused ? "Resume" : "Pause"}
            onClick={() => void attempt("Could not pause", api.togglePause)}
          >
            {rec.paused ? <Play /> : <Pause />}
          </Round>
          <button
            type="button"
            aria-label="Stop recording"
            data-l="stop"
            onClick={() => void attempt("Could not stop recording", api.stopRecording)}
            className="flex h-8 items-center gap-2 rounded-full bg-rec px-3 text-sm font-medium text-white hover:brightness-110"
          >
            <Square className="size-3" fill="currentColor" />
            <span className="num">{duration(elapsed)}</span>
          </button>
        </>
      ) : (
        <Round
          data-l="rec"
          label="Start recording"
          className="text-chrome-rec hover:text-chrome-rec"
          onClick={() => void attempt("Could not start recording", api.startRecording)}
        >
          <CircleDot />
        </Round>
      )}
    </div>
  );
}

function Round({
  label,
  className,
  disabled,
  onClick,
  children,
  "data-l": hook,
}: {
  "data-l"?: string;
  label: string;
  className?: string;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <IconButton
      label={label}
      side="bottom"
      disabled={disabled}
      data-l={hook}
      className={cn("rounded-full text-chrome-dim hover:bg-tint/9", className)}
      onClick={onClick}
    >
      {children}
    </IconButton>
  );
}

const dots: Record<Tone, string> = {
  off: "bg-faint",
  idle: "bg-warn-dot",
  live: "bg-ok",
  rec: "bg-rec",
  bad: "bg-rec",
};

export function StatusMenu() {
  const status = useStatus();
  const startup = useApp((s) => s.settings?.general.launchOnStartup ?? false);
  const patch = useApp((s) => s.patchSettings);
  const go = useApp((s) => s.go);
  if (!status) return null;
  const d = describe(status);
  return (
    <Menu align="start" items={entries(status, startup, patch, go)}>
      <button
        type="button"
        title={d.detail}
        className="flex h-8 max-w-[max(120px,calc(50vw-270px))] items-center gap-2 rounded-full px-2.5 text-sm hover:bg-tint/6 data-[state=open]:bg-tint/6"
      >
        <span
          className={cn(
            "size-2 shrink-0 rounded-full",
            dots[d.tone],
            d.tone === "rec" && !status.recording?.paused && "animate-pulse-dot",
          )}
        />
        <span className="shrink-0 font-medium">{d.title}</span>
        {(d.tone === "live" || d.tone === "rec") && (
          <span className="truncate text-dim">{d.detail}</span>
        )}
        <ChevronDown className="size-3.5 shrink-0 text-faint" />
      </button>
    </Menu>
  );
}

function entries(
  status: Status,
  startup: boolean,
  patch: ReturnType<typeof useApp.getState>["patchSettings"],
  go: ReturnType<typeof useApp.getState>["go"],
): MenuEntry[] {
  const mic: MenuEntry[] = status.micEnabled
    ? [
        {
          label: status.micMuted ? "Unmute microphone" : "Mute microphone",
          icon: status.micMuted ? <MicOff /> : <Mic />,
          onSelect: () => void api.setMicMuted(!status.micMuted),
        },
      ]
    : [];
  return [
    {
      label: "Background capture",
      checked: status.backgroundCapture,
      onSelect: () =>
        void attempt("Could not change background capture", () =>
          api.setBackgroundCapture(!status.backgroundCapture),
        ),
    },
    {
      label: "Start with Windows",
      checked: startup,
      onSelect: () =>
        patch((d) => {
          d.general.launchOnStartup = !startup;
        }),
    },
    ...mic,
    "separator",
    {
      label: "Recording settings",
      icon: <SettingsIcon />,
      onSelect: () => go("settings", "recording"),
    },
  ];
}

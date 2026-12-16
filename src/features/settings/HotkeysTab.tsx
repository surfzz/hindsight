import { Check, RotateCcw, TriangleAlert, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useApp } from "@/app/store";
import { IconButton } from "@/components/ui/button";
import { Kbd } from "@/components/ui/misc";
import { api, on } from "@/lib/api";
import { cn } from "@/lib/cn";
import type { HotkeyAction, SkippedHotkey } from "@/lib/types";
import { Group, Row, Toggle, useSettings } from "./parts";

const ACTIONS: { key: HotkeyAction; label: string; hint: string; fallback: string }[] = [
  { key: "saveReplay", label: "Save replay", hint: "Saves the last moments as a clip.", fallback: "Alt+F8" },
  { key: "toggleRecording", label: "Start or stop recording", hint: "Records until pressed again.", fallback: "Alt+F7" },
  { key: "pauseRecording", label: "Pause or resume recording", hint: "Leaves the break out of the file.", fallback: "Alt+F6" },
  { key: "openApp", label: "Open Hindsight", hint: "Brings up this window.", fallback: "Alt+F12" },
  { key: "toggleMic", label: "Mute or unmute microphone", hint: "Only in recordings, not in voice chat.", fallback: "Alt+F11" },
  { key: "toggleProof", label: "Proof mode on or off", hint: "Shows every gameplay key and a clock in clips.", fallback: "" },
];

const NAMED: Record<string, string> = {
  Space: "Space",
  PageUp: "PageUp",
  PageDown: "PageDown",
  End: "End",
  Home: "Home",
  ArrowLeft: "Left",
  ArrowUp: "Up",
  ArrowRight: "Right",
  ArrowDown: "Down",
  Insert: "Insert",
  Delete: "Delete",
  Pause: "Pause",
  ScrollLock: "ScrollLock",
  CapsLock: "CapsLock",
  PrintScreen: "PrintScreen",
  NumpadAdd: "NumAdd",
  NumpadSubtract: "NumSubtract",
  NumpadMultiply: "NumMultiply",
  NumpadDivide: "NumDivide",
  NumpadDecimal: "NumDecimal",
  Semicolon: ";",
  Equal: "=",
  Comma: ",",
  Minus: "-",
  Period: ".",
  Slash: "/",
  Backquote: "`",
  BracketLeft: "[",
  Backslash: "\\",
  BracketRight: "]",
  Quote: "'",
};

/** How a key is written on screen, where its stored name is not friendly enough. */
const SHOWN: Record<string, string> = { CapsLock: "Caps Lock" };

function keyName({ code, keyCode }: KeyboardEvent): string | null {
  if ((keyCode >= 65 && keyCode <= 90) || (keyCode >= 48 && keyCode <= 57)) {
    return String.fromCharCode(keyCode);
  }
  if (/^F\d{1,2}$/.test(code)) return code;
  if (/^Numpad\d$/.test(code)) return `Num${code.slice(6)}`;
  return NAMED[code] ?? null;
}

export function HotkeysTab() {
  const [s, patch] = useSettings();
  const problems = useApp((x) => x.hotkeyProblems);
  const [pressed, setPressed] = useState<HotkeyAction | null>(null);
  useEffect(() => {
    let timer: number | undefined;
    const stop = on("hotkey", (action) => {
      setPressed(action);
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setPressed(null), 2500);
    });
    return () => {
      stop();
      window.clearTimeout(timer);
    };
  }, []);
  return (
    <>
      <Group
        title="Hotkeys"
        description="Work everywhere, including inside games. Click one and press the new combination, then press it once more to see that it works."
      >
        {ACTIONS.map((a) => {
          const combo = s.hotkeys[a.key];
          const problem = problems.find((p) => p.action === a.key && p.combo === combo);
          const clash = combo
            ? ACTIONS.find((b) => b.key !== a.key && s.hotkeys[b.key].toLowerCase() === combo.toLowerCase())
            : undefined;
          return (
            <Row
              key={a.key}
              label={a.label}
              hint={
                pressed === a.key ? (
                  <span className="flex items-center gap-1.5 text-ok">
                    <Check className="size-3.5 shrink-0" /> It works
                  </span>
                ) : clash ? (
                  <Warn>Also used for “{clash.label}”.</Warn>
                ) : problem ? (
                  problem.shared ? problem.reason : <Warn>{problem.reason}</Warn>
                ) : (
                  a.hint
                )
              }
            >
              <Recorder
                value={combo}
                bad={(!!problem && !problem.shared) || !!clash}
                label={a.label}
                onChange={(v) =>
                  patch((d) => {
                    d.hotkeys[a.key] = v;
                  })
                }
              />
              <IconButton
                label="Remove"
                size="sm"
                disabled={!combo}
                onClick={() =>
                  patch((d) => {
                    d.hotkeys[a.key] = "";
                  })
                }
              >
                <X />
              </IconButton>
              <IconButton
                label={a.fallback ? `Reset to ${a.fallback}` : "Reset to none"}
                size="sm"
                disabled={combo === a.fallback}
                onClick={() =>
                  patch((d) => {
                    d.hotkeys[a.key] = a.fallback;
                  })
                }
              >
                <RotateCcw />
              </IconButton>
            </Row>
          );
        })}
      </Group>
      <Group title="How they react">
        <Toggle
          label="Strict keybinds"
          hint={<StrictHint strict={s.hotkeys.strict} />}
          checked={s.hotkeys.strict}
          onChange={(v) =>
            patch((d) => {
              d.hotkeys.strict = v;
            })
          }
        />
      </Group>
    </>
  );
}

function ago(seconds: number) {
  if (seconds < 60) return "just now";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  return `${Math.round(minutes / 60)} h ago`;
}

function StrictHint({ strict }: { strict: boolean }) {
  const [last, setLast] = useState<SkippedHotkey | null>(null);
  useEffect(() => {
    void api.skippedHotkey().then(setLast);
    return on("hotkey-skipped", setLast);
  }, []);
  const plain = "A hotkey only works when exactly its keys are held, so pressing it while also holding another key, like W or Shift in a game, does nothing.";
  if (!strict || !last) return plain;
  const label = ACTIONS.find((a) => a.key === last.action)?.label ?? "A hotkey";
  return (
    <>
      {plain}{" "}
      <span className="text-faint">
        Last ignored: {label}, {ago(last.secondsAgo)}, with {last.keys.join(" + ")} also held.
      </span>
    </>
  );
}

function Warn({ children }: { children: React.ReactNode }) {
  return (
    <span className="flex items-center gap-1.5 text-warn">
      <TriangleAlert className="size-3.5 shrink-0" />
      <span>{children}</span>
    </span>
  );
}

export function Recorder({
  value,
  bad,
  label,
  onChange,
}: {
  value: string;
  bad: boolean;
  label: string;
  onChange: (combo: string) => void;
}) {
  const [listening, setListening] = useState(false);
  const [held, setHeld] = useState("");

  useEffect(() => {
    if (!listening) return;
    void api.suspendHotkeys(true);
    const mods = (e: KeyboardEvent) =>
      [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Win"].filter(
        Boolean,
      ) as string[];
    const accept = (m: string[], key: string) => {
      const safeAlone = /^F\d+$/.test(key) || key.startsWith("Num") || ["Insert", "Pause", "ScrollLock", "CapsLock", "PrintScreen", "Home", "End", "PageUp", "PageDown"].includes(key);
      const strong = m.some((x) => x !== "Shift");
      if (!strong && !safeAlone) {
        setHeld(`Add Ctrl or Alt`);
        return;
      }
      onChange([...m, key].join("+"));
      setListening(false);
    };
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") {
        setListening(false);
        return;
      }
      const key = keyName(e);
      const m = mods(e);
      if (!key) {
        setHeld(m.join("+"));
        return;
      }
      accept(m, key);
    };
    void api.listenForHotkey(true);
    const stopCombo = on("hotkey-combo", (combo) => {
      const parts = combo.split("+");
      const key = parts.pop();
      if (key) accept(parts, key);
    });
    const up = (e: KeyboardEvent) => setHeld(mods(e).join("+"));
    const cancel = () => setListening(false);
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", cancel);
      stopCombo();
      void api.listenForHotkey(false);
      setHeld("");
      void api.suspendHotkeys(false);
    };
  }, [listening, onChange]);

  return (
    <button
      type="button"
      aria-label={`${label}: ${value || "not set"}`}
      onClick={() => setListening(true)}
      onBlur={() => setListening(false)}
      className={cn(
        "flex h-8 min-w-38 items-center justify-center gap-1 rounded-md border px-2.5 text-sm transition-colors",
        listening
          ? "border-accent-fg bg-accent-soft text-accent-fg"
          : bad
            ? "border-warn/60 bg-raised"
            : "border-line bg-raised hover:bg-hover",
      )}
    >
      {listening ? (
        (held && (SHOWN[held] ?? held)) || "Press keys…"
      ) : value ? (
        value.split("+").map((k) => <Kbd key={k}>{SHOWN[k] ?? k}</Kbd>)
      ) : (
        <span className="text-faint">Not set</span>
      )}
    </button>
  );
}

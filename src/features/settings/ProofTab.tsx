import { useEffect, useState } from "react";
import { EyeOff, HardDrive, Keyboard, MonitorPause, PanelRight, X } from "lucide-react";
import { useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { pinColors } from "@/lib/theme";
import type { InputLive } from "@/lib/types";
import { Recorder } from "./HotkeysTab";
import { Board, layoutOf, proofConfig, PROOF_KEYS, sideOf, useColors, useLive } from "./InputOverlayTab";
import { NowPlayingScene } from "./NowPlayingScene";
import { Group, Row, Toggle, useSettings } from "./parts";

const pad = (n: number, w = 2) => String(n).padStart(w, "0");

/** The local date and time to a tenth of a second with the UTC offset, as `proof::clock_text`. */
function clockText(d: Date) {
  const day = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${Math.floor(d.getMilliseconds() / 100)}`;
  const offset = Math.round(-d.getTimezoneOffset() / 15) * 15;
  const h = Math.floor(Math.abs(offset) / 60);
  const m = Math.abs(offset) % 60;
  const zone = offset === 0 ? "UTC" : `UTC${offset < 0 ? "-" : "+"}${h}${m ? `:${pad(m)}` : ""}`;
  return `${day} ${time} ${zone}`;
}

/** A ticking clock for the sample picture. */
function useClock() {
  const [now, setNow] = useState(() => clockText(new Date()));
  useEffect(() => {
    const timer = window.setInterval(() => setNow(clockText(new Date())), 100);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

const lit = (codes: string[]) => PROOF_KEYS.map((k) => (codes.includes(k.code) ? 1 : 0));

/** A made-up moment of play for the picture while Proof mode is off: strafing right and clicking. */
const SAMPLE: InputLive = {
  keys: lit(["KeyW", "KeyD", "ShiftLeft"]),
  left: 1,
  right: 0,
  wheel: 0,
  trail: Array.from({ length: 14 }, (_, i) => {
    const t = i / 13;
    return [-0.75 + 1.1 * t, 0.65 - 1.25 * t * t, t] as [number, number, number];
  }),
  distance: "3.48 m",
  cps: [7, 1],
  note: null,
  muted: false,
  /* A side button held, and a letter outside the block a moment ago. */
  chips: [
    { name: "M4", level: 1, show: 1, slot: 0 },
    { name: "H", level: 0, show: 1, slot: 1 },
  ],
};

export function ProofTab() {
  const [s, patch] = useSettings();
  const on = s.proof.enabled;
  const go = useApp((x) => x.go);
  const problems = useApp((x) => x.hotkeyProblems);
  const colors = useColors();
  const config = proofConfig(s.inputOverlay);
  const layout = layoutOf(config.keys, true, true, true, sideOf(s.inputOverlay));
  const live = useLive(on, "proof");
  const clock = useClock();
  const shown: InputLive = on && live.clock ? live : { ...SAMPLE, clock };
  const combo = s.hotkeys.toggleProof;
  const problem = problems.find((p) => p.action === "toggleProof" && p.combo === combo);

  return (
    <>
      <Group
        title="Proof mode"
        description="Puts every gameplay key, your clicks per second, your mouse movement and the date and time into your clips and recordings, so anyone watching can see what your hands were doing."
      >
        <Toggle
          label="Proof mode"
          hint="Supporting evidence for an appeal or a report. A video can still be edited, so it can't certify anything on its own."
          checked={on}
          onChange={(v) =>
            patch((d) => {
              d.proof = { ...d.proof, enabled: v };
            })
          }
        />
        <Toggle
          label="Hide on fast typing"
          hint="Hides keys while you type in a chat you opened with a click. Without it, only / or Enter hides keys. It reacts when you tap 4 different keys outside the block in a quick row. Keys you hold or press together never set it off."
          checked={s.proof.clickChatGuard}
          onChange={(v) =>
            patch((d) => {
              d.proof = { ...d.proof, clickChatGuard: v };
            })
          }
        />
        <Row
          label="Preview"
          stacked
          hint={
            on
              ? "Live. Input pauses while Hindsight is in front, just as it does in a clip when you leave the game."
              : "A sample of what goes into every clip and recording. Not shown on your screen while you play."
          }
        >
          <div className="l-pin relative grid min-h-36 w-full place-items-center overflow-hidden rounded-xl px-6 py-7 ring-1 ring-line" style={pinColors(colors)}>
            <NowPlayingScene top hud={false} />
            <Board
              layout={layout}
              config={config}
              live={shown}
              colors={colors}
              className="relative h-auto max-w-full"
              style={{ width: layout.width * 1.1, opacity: config.opacity / 100 }}
            />
          </div>
        </Row>
        <Row label="Hotkey" hint={problem && !problem.shared ? problem.reason : "Turns Proof mode on or off, even inside a game."}>
          <Recorder
            value={combo}
            bad={!!problem && !problem.shared}
            label="Proof mode on or off"
            onChange={(v) =>
              patch((d) => {
                d.hotkeys.toggleProof = v;
              })
            }
          />
          <IconButton
            label="Remove"
            size="sm"
            disabled={!combo}
            onClick={() =>
              patch((d) => {
                d.hotkeys.toggleProof = "";
              })
            }
          >
            <X />
          </IconButton>
        </Row>
        <Row label="Look" hint="Its corner, size, opacity and colors come from the input overlay.">
          <Button size="sm" variant="secondary" onClick={() => go("settings", "input-overlay")}>
            Input overlay settings
          </Button>
        </Row>
      </Group>

      <Group title="What stays private" description="Built so nothing you type ends up in a clip.">
        <Point icon={<MonitorPause />} title="Only while the game is in front">
          Keys, clicks and mouse movement pause as soon as another window is in front, and the clock says so.
        </Point>
        <Point icon={<EyeOff />} title="Hidden while typing">
          Opening the chat with / or Enter hides all keys and chips until you send with Enter, press Esc or click. The mouse still shows.{" "}
          {s.proof.clickChatGuard
            ? "Fast-typing detection is on. Tapping 4 different keys outside the block in a quick row also hides keys. The first 3 and any left-hand letters still show until then, and short words like \"ok\" or \"gg\" never set it off."
            : "If you open the chat by clicking it instead, keys you type will show unless you turn on \"Hide on fast typing\" above, or open chat with / or Enter."}
        </Point>
        <Point icon={<Keyboard />} title="Gameplay keys in the picture">
          The left-hand block is always drawn. Nothing else on the keyboard gets a place of its own.
        </Point>
        <Point icon={<PanelRight />} title="Other keys pop up beside it">
          Every key and button outside the block shows by its real name as a small chip beside the overlay and fades a second after you let go: letters,
          7 to 0, punctuation, Backspace, F1 to F12, the arrows, the number pad, right Shift, Ctrl and Alt, and the side mouse buttons M4 and M5. Letters and
          punctuation are named the way your keyboard layout types them, so a German Z shows as Z.
        </Point>
        <Point icon={<HardDrive />} title="Nothing saved">
          What you press only exists as the picture in the video. It is never written to a file or a log, and no list of your apps is recorded.
        </Point>
      </Group>
    </>
  );
}

function Point({ icon, title, children }: { icon: React.ReactNode; title: string; children: React.ReactNode }) {
  return (
    <div className="flex gap-3 border-b border-line px-4 py-2.5 last:border-0">
      <span className="mt-1 text-dim [&>svg]:size-4">{icon}</span>
      <div className="min-w-0">
        <p className="text-base">{title}</p>
        <p className="mt-0.5 text-sm text-dim">{children}</p>
      </div>
    </div>
  );
}

import { useQuery } from "@tanstack/react-query";
import { Mark } from "@/app/Frame";
import { attempt, useApp } from "@/app/store";
import { Button } from "@/components/ui/button";
import { api, errorText, type CaptureFault } from "@/lib/api";
import { FlaskConical } from "lucide-react";
import { versionLabel } from "@/lib/format";
import { showWhatsNew } from "@/features/whatsnew/WhatsNew";
import { Group, Row } from "./parts";

const FAULTS: { kind: CaptureFault; label: string; expect: string }[] = [
  { kind: "freeze", label: "Freeze", expect: "Pictures stop arriving. Capture reopens itself within 5 seconds." },
  { kind: "black", label: "Go black", expect: "Every picture turns black. Capture reopens itself within about 8 seconds." },
  { kind: "lost", label: "Lose access", expect: "Windows takes the capture away. It is reopened at once." },
  { kind: "device", label: "Reset GPU", expect: "The graphics device is lost. Capture starts over within a few seconds." },
  { kind: "display", label: "Display change", expect: "As if the resolution changed. Capture gets a fresh start." },
];

function RecoveryTest() {
  const toast = useApp((s) => s.toast);
  const run = async (f: (typeof FAULTS)[number]) => {
    try {
      await api.simulateCaptureFault(f.kind);
      toast({ level: "info", title: `Simulated: ${f.label}`, detail: f.expect });
    } catch (e) {
      toast({ level: "error", title: "Could not run the test", detail: errorText(e) });
    }
  };
  return (
    <div className="flex flex-wrap gap-2">
      {FAULTS.map((f) => (
        <Button key={f.kind} size="sm" title={f.expect} onClick={() => void run(f)}>
          {f.label}
        </Button>
      ))}
    </div>
  );
}

export function AboutTab() {
  const { data } = useQuery({ queryKey: ["app-info"], queryFn: api.appInfo });
  const { data: encoders } = useQuery({ queryKey: ["encoders"], queryFn: api.encoders });
  return (
    <>
      <div className="flex items-center gap-4">
        <div className="grid size-16 place-items-center rounded-xl border border-line bg-card">
          <Mark className="size-10" />
        </div>
        <div className="flex-1">
          <h1 className="text-xl font-semibold">Hindsight</h1>
          <p className="text-sm text-dim">Version {versionLabel(data?.version)}</p>
        </div>
        <Button disabled={!data} onClick={() => data && showWhatsNew(data.version)}>
          What's new
        </Button>
      </div>
      <div className="flex gap-3 rounded-xl border border-warn/40 bg-warn/8 px-4 py-3">
        <FlaskConical className="mt-0.5 size-4 shrink-0 text-warn" />
        <div>
          <p className="text-base font-medium">Hindsight is in beta</p>
          <p className="mt-0.5 text-sm text-dim">
            Bugs may occur. If something goes wrong, the log under Troubleshooting below shows what
            happened.
          </p>
        </div>
      </div>
      <Group title="This computer">
        <Row
          label="Video encoders"
          hint={(encoders ?? []).map((e) => e.label).join(", ") || "Looking…"}
        />
        <Row
          label="FFmpeg"
          hint={
            data?.ffmpeg ?? "Not found. Importing, thumbnails, and exporting need it; recording does not."
          }
        />
        <Row label="Settings and library database" hint={data?.dataDir}>
          <Button
            disabled={!data}
            onClick={() =>
              data && void attempt("Could not open the folder", () => api.openPath(data.dataDir))
            }
          >
            Open folder
          </Button>
        </Row>
      </Group>
      <Group title="Troubleshooting">
        <Row
          label="Test capture recovery"
          hint="Makes the running capture fail the way it can after hours: it stops, turns black, or loses the GPU. It should recover on its own, and the log says what happened."
          stacked
        >
          <RecoveryTest />
        </Row>
        <Row label="Log" hint="Capture errors, display changes, and every time capture was reopened, with times.">
          <Button
            disabled={!data}
            onClick={() => data && void attempt("Could not open the folder", () => api.openPath(data.logDir))}
          >
            Open folder
          </Button>
        </Row>
      </Group>
      <p className="text-sm text-dim">
        Everything stays on this computer. Hindsight has no account and never goes online. It uses
        FFmpeg for imports and exports, under the GPL.
      </p>
    </>
  );
}

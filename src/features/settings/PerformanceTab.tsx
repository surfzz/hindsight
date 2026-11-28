import { Segmented } from "@/components/ui/form";
import { applyPreset, PRESETS } from "./presets";
import { Group, Row, Toggle, useSettings } from "./parts";

export function PerformanceTab() {
  const [s, patch] = useSettings();
  return (
    <>
      <Group title="Performance">
        <Row
          label="Mode"
          hint={PRESETS.find((p) => p.value === s.recording.preset)?.text}
        >
          <Segmented
            label="Mode"
            value={s.recording.preset}
            onChange={(v) => patch((d) => applyPreset(d, v))}
            options={PRESETS.map((p) => ({ value: p.value, label: p.label }))}
          />
        </Row>
        <Toggle
          label="Performance panel"
          hint="CPU, memory, GPU, recording rate, dropped frames, and buffer. Measured once a second, only while visible."
          checked={s.general.showPerformance}
          onChange={(v) =>
            patch((d) => {
              d.general.showPerformance = v;
            })
          }
        />
      </Group>
      <Group title="What Hindsight does to stay out of the way">
        <ul className="flex flex-col gap-2 p-4 pl-8 text-sm text-dim [&_li]:list-disc [&_li]:marker:text-faint">
          <li>Frames stay on the graphics card: scaling, color conversion, and encoding all happen there.</li>
          <li>With Active game selected, nothing is captured until a game is in the foreground.</li>
          <li>The replay lives in memory. Saving writes it out once, without encoding it again.</li>
          <li>Closing this window releases its memory. Only the recorder stays.</li>
          <li>Thumbnails, waveforms, and exports run at low priority, two small jobs or one export at a time.</li>
        </ul>
      </Group>
    </>
  );
}

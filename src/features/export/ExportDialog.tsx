import { open as openFolder } from "@tauri-apps/plugin-dialog";
import { Cpu, FolderOpen, Share, Zap } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { attempt } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Input, NumberInput, Segmented, Select, Switch } from "@/components/ui/form";
import { Spinner } from "@/components/ui/misc";
import { frameSize, projectDuration } from "@/features/editor/model/layout";
import { useEditor } from "@/features/editor/model/store";
import { AspectPicker } from "@/features/editor/panels/Inspector";
import { renderTexts } from "@/features/editor/preview/text";
import { api } from "@/lib/api";
import { bitrate, bytes, duration } from "@/lib/format";
import { useDebounced } from "@/lib/hooks";
import type { ExportFormat, ExportSettings } from "@/lib/types";

const KEY = "export-settings-v2";
const OLD_KEY = "export-settings";

/** Resolution and frame rate 0 mean "the same as the clips". */
const defaults: ExportSettings = {
  resolution: 0,
  fps: 0,
  format: "h264",
  quality: "high",
  bitrateKbps: 40000,
  hardware: true,
};

function remembered(): ExportSettings {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved) return { ...defaults, ...JSON.parse(saved) };
    // Older versions saved 1080p 60 FPS as the default, which shrank 1440p
    // recordings. Only the format and encoder choice carry over.
    const old = JSON.parse(localStorage.getItem(OLD_KEY) ?? "{}") as Partial<ExportSettings>;
    return {
      ...defaults,
      ...(old.format ? { format: old.format } : {}),
      ...(typeof old.hardware === "boolean" ? { hardware: old.hardware } : {}),
    };
  } catch {
    return defaults;
  }
}

function suggestName(project: string) {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${project} ${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}-${p(d.getMinutes())}`;
}

export function ExportDialog({ onClose }: { onClose: () => void }) {
  const doc = useEditor((s) => s.doc);
  const project = useEditor((s) => s.project);
  const edit = useEditor((s) => s.edit);
  const [s, setS] = useState<ExportSettings>(remembered);
  const [name, setName] = useState(() => suggestName(project?.name ?? "Video"));
  const [folder, setFolder] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const { data: info } = useQuery({ queryKey: ["app-info"], queryFn: api.appInfo });
  const settled = useDebounced(s, 150);
  const { data: estimate, isFetching } = useQuery({
    queryKey: ["estimate", doc, settled],
    queryFn: () => api.estimateExport(doc, settled),
    placeholderData: (p) => p,
    gcTime: 0,
  });
  const set = (patch: Partial<ExportSettings>) => setS((x) => ({ ...x, ...patch }));
  const [w, h] = frameSize(doc.aspect, s.resolution, doc);
  const [ow, oh] = frameSize(doc.aspect, 0, doc);
  const size = (r: number) => frameSize(doc.aspect, r, doc).join("×");
  const sourceFps = Math.max(0, ...doc.clips.map((c) => c.fps || 0));
  const length = projectDuration(doc);
  const target = folder ?? info?.exportsDir ?? "";

  useEffect(() => {
    try {
      localStorage.setItem(KEY, JSON.stringify(s));
    } catch {
    }
  }, [s]);

  const start = async () => {
    setStarting(true);
    const id = await attempt("The export could not start", async () => {
      await useEditor.getState().flush();
      const texts = await renderTexts(doc.texts, w, h);
      return api.startExport({
        name: name.trim() || "Video",
        projectId: project?.id ?? null,
        doc,
        settings: s,
        texts,
        folder,
      });
    });
    setStarting(false);
    if (id !== undefined) onClose();
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => !open && onClose()}
      title="Export"
      className="w-[min(800px,calc(100vw-48px))]"
      footer={
        <>
          <span className="mr-auto flex items-center gap-2 text-sm text-dim">
            {estimate ? (
              <>
                <span className="num text-ink">About {bytes(estimate.bytes)}</span>
                <span className="text-faint">·</span>
                {estimate.hardware ? (
                  <Zap className="size-3.5 text-accent-fg" />
                ) : (
                  <Cpu className="size-3.5 text-warn" />
                )}
                {estimate.encoder}
              </>
            ) : (
              isFetching && <Spinner />
            )}
          </span>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon={starting ? <Spinner className="text-current" /> : <Share />}
            disabled={starting || length <= 0}
            onClick={() => void start()}
          >
            Export
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-[minmax(0,1fr)_230px] gap-7 pb-2">
        <div className="flex flex-col gap-4">
          <Row label="Name">
            <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} aria-label="Name" />
          </Row>
          <Row label="Save to">
            <div className="flex gap-2">
              <Input readOnly value={target} title={target} aria-label="Folder" className="text-dim" />
              <IconButton
                label="Choose folder"
                variant="secondary"
                onClick={() =>
                  void attempt("Could not open the folder picker", () =>
                    openFolder({ directory: true, defaultPath: target || undefined }),
                  ).then((f) => f && setFolder(f))
                }
              >
                <FolderOpen />
              </IconButton>
            </div>
          </Row>
          <Row label="Resolution">
            <Segmented
              label="Resolution"
              className="w-full"
              value={s.resolution}
              onChange={(resolution) => set({ resolution })}
              options={[
                { value: 0, label: "Original", title: `${ow}×${oh}, the size of your clips` },
                { value: 720, label: "720p", title: size(720) },
                { value: 1080, label: "1080p", title: size(1080) },
                { value: 1440, label: "1440p", title: size(1440) },
                { value: 2160, label: "4K", title: size(2160) },
              ]}
            />
          </Row>
          <p className="-mt-2 pl-[96px] text-xs text-faint">
            {s.resolution === 0
              ? `${w}×${h}, the same as your clips`
              : s.resolution < oh - 8
                ? `${w}×${h}, smaller than your clips (${ow}×${oh})`
                : `${w}×${h}`}
          </p>
          <Row label={doc.motionBlur.enabled ? `Frame rate · motion blur sets ${doc.motionBlur.fps}` : "Frame rate"}>
            <Segmented
              label="Frame rate"
              className="w-full"
              disabled={doc.motionBlur.enabled}
              value={doc.motionBlur.enabled ? doc.motionBlur.fps : s.fps}
              onChange={(fps) => set({ fps })}
              options={[
                {
                  value: 0,
                  label: "Original",
                  title: sourceFps ? `About ${Math.round(sourceFps)} fps, like your clips` : "Like your clips",
                },
                { value: 30, label: "30 fps" },
                { value: 60, label: "60 fps" },
              ]}
            />
          </Row>
          <Row label="Format">
            <Select<ExportFormat>
              label="Format"
              className="w-full"
              value={s.format}
              onChange={(format) => set({ format })}
              options={[
                { value: "h264", label: "MP4 (H.264)", hint: "Plays everywhere" },
                { value: "hevc", label: "MP4 (H.265/HEVC)", hint: "Smaller files, newer devices" },
                { value: "webm", label: "WebM", hint: "For the web. AV1 on supported GPUs, otherwise VP9" },
              ]}
            />
          </Row>
          <Row label="Quality">
            <Segmented
              label="Quality"
              className="w-full"
              value={s.quality}
              onChange={(quality) => set({ quality })}
              options={[
                { value: "low", label: "Low" },
                { value: "medium", label: "Medium" },
                { value: "high", label: "High" },
                { value: "custom", label: "Custom" },
              ]}
            />
          </Row>
          {s.quality === "custom" && (
            <Row label="Bitrate">
              <NumberInput
                label="Bitrate"
                value={s.bitrateKbps / 1000}
                min={0.5}
                max={200}
                step={1}
                digits={1}
                suffix="Mbps"
                className="w-36 [&_input]:pr-13"
                onCommit={(v) => set({ bitrateKbps: Math.round(v * 1000) })}
              />
            </Row>
          )}
          <Row label="Hardware">
            <label className="flex h-8 items-center gap-3 text-sm text-dim">
              <Switch
                label="Use the graphics card"
                checked={s.hardware}
                onChange={(hardware) => set({ hardware })}
              />
              Encode on the graphics card
            </label>
          </Row>
        </div>
        <div className="flex flex-col gap-4">
          <AspectPicker value={doc.aspect} onChange={(aspect) => edit((d) => ({ ...d, aspect }))} />
          <dl className="rounded-lg border border-line bg-card px-3.5 py-1.5 text-sm">
            <Fact k="Size">
              {w}×{h}
            </Fact>
            <Fact k="Length">{duration(length)}</Fact>
            <Fact k="Frame rate">{estimate ? `${+estimate.fps.toFixed(2)} fps` : "…"}</Fact>
            <Fact k="Video">{estimate ? bitrate(estimate.kbps) : "…"}</Fact>
            <Fact k="Audio">{s.format === "webm" ? "Opus 160 kbps" : "AAC 192 kbps"}</Fact>
          </dl>
          <p className="text-xs text-faint">
            Exports run in the background, one at a time, and pause while you play a captured game.
          </p>
          <UpscaleNote output={h} original={oh} chosen={s.resolution} />
        </div>
      </div>
    </Dialog>
  );
}

function UpscaleNote({ output, original, chosen }: { output: number; original: number; chosen: number }) {
  if (chosen === 0 || output <= original + 8) return null;
  return (
    <p className="text-xs text-warn">
      Your clips are {original}p. Exporting larger makes a bigger file without more detail.
    </p>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[84px_minmax(0,1fr)] items-center gap-3">
      <span className="text-sm text-dim">{label}</span>
      {children}
    </div>
  );
}

function Fact({ k, children }: { k: string; children: ReactNode }) {
  return (
    <div className="flex justify-between gap-3 border-b border-line py-1.5 last:border-0">
      <dt className="text-dim">{k}</dt>
      <dd className="num">{children}</dd>
    </div>
  );
}

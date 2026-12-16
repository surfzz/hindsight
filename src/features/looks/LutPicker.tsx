import { open as openFiles } from "@tauri-apps/plugin-dialog";
import { useQuery } from "@tanstack/react-query";
import { Ellipsis, FileUp, Palette, PencilLine, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { attempt, useApp } from "@/app/store";
import { IconButton } from "@/components/ui/button";
import { confirm, prompt } from "@/components/ui/dialog";
import { Select } from "@/components/ui/form";
import { Menu } from "@/components/ui/menu";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { applyToPixels, forgetTable, LUT_EXTENSIONS, loadTable } from "@/lib/luts";
import { queryClient } from "@/lib/query";
import type { LutInfo } from "@/lib/types";

const NONE = "none";

export function useLuts() {
  return useQuery({ queryKey: ["luts"], queryFn: api.luts, staleTime: Infinity });
}

/** Asks for a LUT file, copies it in, and says what went wrong when it cannot. */
export async function importLut(): Promise<LutInfo | undefined> {
  const picked = await attempt("Could not open the file picker", () =>
    openFiles({
      multiple: false,
      title: "Import a LUT",
      filters: [
        { name: "LUT files", extensions: LUT_EXTENSIONS },
        { name: "All files", extensions: ["*"] },
      ],
    }),
  );
  if (!picked || typeof picked !== "string") return undefined;
  const info = await attempt("This LUT could not be added", () => api.importLut(picked));
  if (!info) return undefined;
  await queryClient.invalidateQueries({ queryKey: ["luts"] });
  useApp.getState().toast({ level: "success", title: `Added the look "${info.name}"` });
  return info;
}

async function renameLut(lut: LutInfo) {
  const name = await prompt({ title: "Rename look", label: "Name", value: lut.name, confirm: "Rename" });
  if (!name?.trim()) return;
  await attempt("Could not rename the look", () => api.renameLut(lut.id, name));
  await queryClient.invalidateQueries({ queryKey: ["luts"] });
}

/** Removes a look. `onRemoved` takes it off whatever used it. */
async function removeLut(lut: LutInfo, onRemoved: () => void) {
  const ok = await confirm({
    title: `Remove "${lut.name}"?`,
    body: "Games and clips that use it go back to no look. Videos you already saved or exported keep it.",
    confirm: "Remove",
    danger: true,
  });
  if (!ok) return;
  const done = await attempt("Could not remove the look", async () => {
    await api.removeLut(lut.id);
    return true;
  });
  if (!done) return;
  forgetTable(lut.id);
  onRemoved();
  // Per-game colours that used it go back to no look.
  useApp.getState().patchSettings((d) => {
    for (const c of d.recording.gameColors ?? []) {
      if (c.lut === lut.id) c.lut = "";
    }
  });
  await queryClient.invalidateQueries({ queryKey: ["luts"] });
}

/**
 * Picks one of the imported looks, with import, rename and remove next to it. A look that is
 * picked but no longer there shows as missing, so nothing changes silently.
 */
export function LutPicker({
  value,
  onChange,
  label,
  className,
}: {
  value: string;
  onChange: (id: string) => void;
  label: string;
  className?: string;
}) {
  const { data: luts = [], isSuccess } = useLuts();
  const current = luts.find((l) => l.id === value);
  const missing = !!value && isSuccess && !current;
  const options = [
    { value: NONE, label: "None" },
    ...luts.map((l) => ({ value: l.id, label: l.name, hint: l.format.toUpperCase() })),
    ...(missing ? [{ value, label: "Missing look", disabled: true }] : []),
  ];
  return (
    <div className={cn("flex min-w-0 items-center gap-1.5", className)}>
      <Select
        label={label}
        icon={<Palette />}
        className="min-w-0 flex-1"
        value={value || NONE}
        onChange={(v) => onChange(v === NONE ? "" : v)}
        options={options}
      />
      <IconButton
        label="Import a LUT file"
        onClick={() =>
          void importLut().then((info) => {
            if (info) onChange(info.id);
          })
        }
      >
        <FileUp />
      </IconButton>
      <Menu
        items={[
          {
            label: "Rename…",
            icon: <PencilLine />,
            disabled: !current,
            onSelect: () => current && void renameLut(current),
          },
          {
            label: "Remove from Hindsight…",
            icon: <Trash2 />,
            danger: true,
            disabled: !current,
            onSelect: () => current && void removeLut(current, () => onChange("")),
          },
        ]}
      >
        <IconButton label="Look options" disabled={!current}>
          <Ellipsis />
        </IconButton>
      </Menu>
    </div>
  );
}

/** A short note under the picker when the picked look is gone. */
export function MissingLook({ value }: { value: string }) {
  const { data: luts, isSuccess } = useLuts();
  if (!value || !isSuccess || luts?.some((l) => l.id === value)) return null;
  return (
    <p className="text-xs text-warn">
      This look was removed from Hindsight. Pick another one or choose None.
    </p>
  );
}

const W = 320;
const H = 180;

/** A stand-in picture with skin, sky, foliage and neutral greys, drawn here: nothing bundled. */
function swatch(g: CanvasRenderingContext2D) {
  const hue = g.createLinearGradient(0, 0, W, 0);
  ["#d9442b", "#e8a33c", "#e9d65a", "#4fae4a", "#2f8fbf", "#3e4fc4", "#9a48b8"].forEach((c, i, a) =>
    hue.addColorStop(i / (a.length - 1), c),
  );
  g.fillStyle = hue;
  g.fillRect(0, 0, W, H * 0.62);
  const shade = g.createLinearGradient(0, 0, 0, H * 0.62);
  shade.addColorStop(0, "rgba(255,255,255,0.35)");
  shade.addColorStop(0.5, "rgba(255,255,255,0)");
  shade.addColorStop(1, "rgba(0,0,0,0.45)");
  g.fillStyle = shade;
  g.fillRect(0, 0, W, H * 0.62);
  const grey = g.createLinearGradient(0, 0, W, 0);
  grey.addColorStop(0, "#000");
  grey.addColorStop(1, "#fff");
  g.fillStyle = grey;
  g.fillRect(0, H * 0.62, W, H * 0.2);
  ["#f1c7a8", "#d9a07a", "#a8714f", "#6e4630"].forEach((c, i) => {
    g.fillStyle = c;
    g.fillRect((i * W) / 4, H * 0.82, W / 4, H * 0.18);
  });
}

/**
 * A small picture with a look on it: the clip thumbnail when there is one, else a stand-in.
 * With `split`, the left half stays as it was, so before and after sit side by side.
 */
export function LookThumb({
  src,
  lut,
  strength,
  filter,
  split,
  className,
}: {
  src: string | null;
  lut: string;
  strength: number;
  filter?: string;
  split?: boolean;
  className?: string;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let live = true;
    const canvas = ref.current;
    const g = canvas?.getContext("2d", { willReadFrequently: true });
    if (!canvas || !g) return;
    const paint = async (img: HTMLImageElement | null) => {
      if (img) {
        const k = Math.max(W / img.naturalWidth, H / img.naturalHeight);
        const w = img.naturalWidth * k;
        const h = img.naturalHeight * k;
        g.drawImage(img, (W - w) / 2, (H - h) / 2, w, h);
      } else {
        swatch(g);
      }
      const x = split ? W / 2 : 0;
      let ok = true;
      if (lut && strength > 0.001) {
        try {
          const table = await loadTable(lut);
          if (!live) return;
          const part = g.getImageData(x, 0, W - x, H);
          applyToPixels(table, strength, part.data);
          g.putImageData(part, x, 0);
        } catch {
          ok = false;
        }
      }
      // The sliders come after the look, like in the capture and the export.
      if (filter) {
        const copy = document.createElement("canvas");
        copy.width = W - x;
        copy.height = H;
        copy.getContext("2d")?.drawImage(canvas, x, 0, W - x, H, 0, 0, W - x, H);
        g.filter = filter;
        g.drawImage(copy, x, 0);
        g.filter = "none";
      }
      if (live) setFailed(!ok);
    };
    if (!src) {
      void paint(null);
    } else {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.decoding = "async";
      img.onload = () => live && void paint(img);
      img.onerror = () => live && void paint(null);
      img.src = src;
    }
    return () => {
      live = false;
    };
  }, [src, lut, strength, split, filter]);
  const labels = split && ((lut && strength > 0.001) || !!filter) && !failed;
  return (
    <div className={cn("relative aspect-video overflow-hidden rounded-lg bg-stage", className)}>
      <canvas ref={ref} width={W} height={H} className="size-full" />
      {labels && (
        <>
          <span className="absolute bottom-1 left-1 rounded bg-black/55 px-1.5 text-[10px] leading-4 text-white">
            Before
          </span>
          <span className="absolute right-1 bottom-1 rounded bg-black/55 px-1.5 text-[10px] leading-4 text-white">
            After
          </span>
        </>
      )}
      {failed && (
        <span className="absolute inset-x-1 bottom-1 rounded bg-black/55 px-1.5 text-center text-[10px] leading-4 text-white">
          Look missing
        </span>
      )}
    </div>
  );
}

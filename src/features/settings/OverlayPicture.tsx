import { open as openFiles } from "@tauri-apps/plugin-dialog";
import { useQuery } from "@tanstack/react-query";
import { ImagePlus, TriangleAlert } from "lucide-react";
import { useRef, type PointerEvent } from "react";
import { attempt } from "@/app/store";
import { Button } from "@/components/ui/button";
import { Segmented, Slider } from "@/components/ui/form";
import { api } from "@/lib/api";
import type { OverlayPicture as Picture, PicturePreview, Settings } from "@/lib/types";
import { Group, Row, Toggle, useSettings } from "./parts";

const DEFAULT: Picture = {
  enabled: false,
  path: "",
  position: "bottom-right",
  x: 0.5,
  y: 0.5,
  size: 12,
  opacity: 1,
  margin: 2,
};

const SPOTS: { value: Picture["position"]; label: string }[] = [
  { value: "top-left", label: "Top left" },
  { value: "top-right", label: "Top right" },
  { value: "bottom-left", label: "Bottom left" },
  { value: "bottom-right", label: "Bottom right" },
  { value: "custom", label: "Custom" },
];

const EXTENSIONS = ["png", "apng", "jpg", "jpeg", "webp", "gif", "bmp"];

/** The same placement the capture pipeline uses, in percent of a 16:9 frame. */
export function placement(p: Picture, ratio: number, aspect = 16 / 9) {
  const [x, y] =
    p.position === "custom"
      ? [p.x, p.y]
      : [p.position.endsWith("left") ? 0 : 1, p.position.startsWith("top") ? 0 : 1];
  const w = p.size;
  const h = (w * aspect) / ratio;
  const mx = p.margin;
  const my = p.margin * aspect;
  return {
    left: x * 100 - x * w + (1 - 2 * x) * mx,
    top: y * 100 - y * h + (1 - 2 * y) * my,
    width: w,
    height: h,
  };
}

/** Says what capture keeps of a moving picture, and when it had to be made smaller to stay light. */
function moving(image: PicturePreview) {
  const m = image.moving;
  if (!m) return "";
  const seconds = Number((m.loopMs / 1000).toFixed(2));
  const frames = `Moving picture: ${m.frames} frame${m.frames === 1 ? "" : "s"}, ${seconds} s loop.`;
  const longest = Math.max(image.width, image.height);
  const kept = Math.max(m.keptWidth, m.keptHeight);
  if (kept >= longest) return frames;
  // Up to 1024 pixels is the usual limit; anything smaller keeps all frames in memory.
  const why = kept < Math.min(longest, 1024) - 1 ? ` so all frames fit in ${Math.ceil(m.megabytes)} MB` : "";
  return `${frames} Kept at ${m.keptWidth}×${m.keptHeight}${why}.`;
}

function fileName(path: string) {
  return path.split(/[\\/]/).pop() ?? path;
}

function Preview({ p, image, onMove }: { p: Picture; image?: PicturePreview; onMove: (x: number, y: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const move = (e: PointerEvent) => {
    const r = box.current?.getBoundingClientRect();
    if (!r || !dragging.current) return;
    const clamp = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 1000) / 1000;
    onMove(clamp((e.clientX - r.left) / r.width), clamp((e.clientY - r.top) / r.height));
  };
  const at = image ? placement(p, image.width / image.height) : null;
  return (
    <div
      ref={box}
      className="relative aspect-video w-72 shrink-0 cursor-crosshair touch-none overflow-hidden rounded-lg ring-1 ring-line select-none"
      title="Drag to place the picture anywhere"
      onPointerDown={(e) => {
        dragging.current = true;
        e.currentTarget.setPointerCapture(e.pointerId);
        move(e);
      }}
      onPointerMove={move}
      onPointerUp={() => {
        dragging.current = false;
      }}
      style={{
        background:
          "linear-gradient(160deg, #3b82f6 0%, #22c55e 35%, #eab308 60%, #ef4444 85%), linear-gradient(0deg, #000, #fff)",
        backgroundBlendMode: "multiply",
      }}
    >
      {image && at && (
        <img
          src={image.dataUrl}
          alt=""
          draggable={false}
          className="pointer-events-none absolute"
          style={{
            left: `${at.left}%`,
            top: `${at.top}%`,
            width: `${at.width}%`,
            height: `${at.height}%`,
            opacity: p.opacity,
          }}
        />
      )}
    </div>
  );
}

export function OverlayPicture() {
  const [s, patch] = useSettings();
  const p = s.recording.picture ?? DEFAULT;
  const path = p.path.trim();
  const { data: image, error } = useQuery({
    queryKey: ["picture-preview", path],
    queryFn: () => api.picturePreview(path),
    enabled: p.enabled && !!path,
    retry: false,
    staleTime: 0,
  });
  const change = (recipe: (d: Picture) => void) =>
    patch((d: Settings) => {
      d.recording.picture = { ...DEFAULT, ...d.recording.picture };
      recipe(d.recording.picture);
    });
  const choose = async () => {
    const picked = await attempt("Could not open the file picker", () =>
      openFiles({
        multiple: false,
        title: "Choose a picture",
        defaultPath: path || undefined,
        filters: [{ name: "Pictures", extensions: EXTENSIONS }],
      }),
    );
    if (!picked) return false;
    change((d) => {
      d.path = picked;
      d.enabled = true;
    });
    return true;
  };
  const problem = p.enabled && path && error ? String(error).replace(/^Overlay picture: /, "") : null;

  return (
    <Group
      title="Overlay picture"
      description="A logo or watermark on top of what you capture, like an image source in a streaming app."
    >
      <Toggle
        label="Put a picture on my clips"
        hint="Burned into new clips and recordings while capture runs. It can't be removed later, and clips you already have stay as they are."
        checked={p.enabled}
        onChange={(v) => {
          if (v && !path) {
            void choose();
            return;
          }
          change((d) => {
            d.enabled = v;
          });
        }}
      />
      {p.enabled && (
        <>
          <div className="flex gap-4 border-b border-line px-4 py-3.5">
            <Preview
              p={p}
              image={problem ? undefined : image}
              onMove={(x, y) =>
                change((d) => {
                  d.position = "custom";
                  d.x = x;
                  d.y = y;
                })
              }
            />
            <div className="flex min-w-0 flex-1 flex-col gap-2">
              <p className="truncate text-base" title={path}>
                {path ? fileName(path) : "No picture chosen"}
              </p>
              {problem ? (
                <p className="flex items-start gap-1.5 text-sm text-warn" role="alert">
                  <TriangleAlert className="mt-0.5 size-4 shrink-0" />
                  <span>
                    Can't use this picture: {problem}. New clips are saved without it until you choose another.
                  </span>
                </p>
              ) : image?.moving ? (
                <p className="text-sm text-dim">
                  {moving(image)} It keeps moving in your clips, even when the game picture stands still. Drag in the
                  preview to place it anywhere.
                </p>
              ) : (
                <p className="text-sm text-dim">
                  Transparency is kept, and animated GIF, PNG and WebP pictures move. Large pictures are made smaller
                  once, when they load. Drag in the preview to place it anywhere.
                </p>
              )}
              <div>
                <Button icon={<ImagePlus />} onClick={() => void choose()}>
                  {path ? "Change picture" : "Choose picture"}
                </Button>
              </div>
            </div>
          </div>
          <Row label="Position">
            <Segmented
              label="Position"
              size="sm"
              value={p.position}
              onChange={(v) =>
                change((d) => {
                  d.position = v;
                })
              }
              options={SPOTS}
            />
          </Row>
          <Row label="Size" hint="Width, as a share of the video's width.">
            <Slider
              label="Picture size"
              className="w-48"
              min={2}
              max={50}
              step={1}
              value={p.size}
              onChange={(v) =>
                change((d) => {
                  d.size = v;
                })
              }
            />
            <span className="num w-11 text-right text-sm text-dim">{Math.round(p.size)}%</span>
          </Row>
          <Row label="Opacity">
            <Slider
              label="Picture opacity"
              className="w-48"
              min={0.05}
              max={1}
              step={0.01}
              value={p.opacity}
              onChange={(v) =>
                change((d) => {
                  d.opacity = Math.round(v * 100) / 100;
                })
              }
            />
            <span className="num w-11 text-right text-sm text-dim">{Math.round(p.opacity * 100)}%</span>
          </Row>
          <Row label="Margin" hint="Room from the edges of the video.">
            <Slider
              label="Picture margin"
              className="w-48"
              min={0}
              max={10}
              step={0.5}
              value={p.margin}
              onChange={(v) =>
                change((d) => {
                  d.margin = v;
                })
              }
            />
            <span className="num w-11 text-right text-sm text-dim">{p.margin}%</span>
          </Row>
        </>
      )}
    </Group>
  );
}

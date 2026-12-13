import { api, media } from "@/lib/api";

/** One decoded frame of a picture, with where it sits in one pass of the animation. */
interface Frame {
  image: ImageBitmap;
  at: number;
  duration: number;
}

export interface Picture {
  width: number;
  height: number;
  frames: Frame[];
  /** Length of one pass in seconds; 0 for a still picture. */
  loop: number;
  animated: boolean;
}

// WebCodecs' image decoder; typed here because not every TypeScript lib has it.
interface DecodedFrame {
  image: VideoFrame;
}
interface Decoder {
  tracks: { ready: Promise<void>; selectedTrack: { frameCount: number; animated: boolean } | null };
  completed: Promise<void>;
  decode(o: { frameIndex: number }): Promise<DecodedFrame>;
  close(): void;
}
interface DecoderClass {
  new (init: { data: ArrayBuffer; type: string }): Decoder;
  isTypeSupported(type: string): Promise<boolean>;
}

const MIME: Record<string, string> = {
  gif: "image/gif",
  png: "image/png",
  apng: "image/png",
  webp: "image/webp",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  bmp: "image/bmp",
};

/** All frames together stay under about 240 MB of memory. */
const PIXEL_BUDGET = 60_000_000;
const LONG_SIDE = 1280;

function mimeOf(path: string) {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return MIME[ext] ?? "image/png";
}

/** Browsers and FFmpeg both play a frame that asks for 10 ms or less for 100 ms. */
export function frameSeconds(micros: number | null | undefined) {
  const ms = (micros ?? 0) / 1000;
  return ms <= 10 ? 0.1 : ms / 1000;
}

function fit(w: number, h: number, frames: number) {
  const pixels = Math.max(1, w * h);
  const byBudget = Math.sqrt(PIXEL_BUDGET / Math.max(1, frames) / pixels);
  const k = Math.min(1, LONG_SIDE / Math.max(w, h), byBudget);
  return { w: Math.max(1, Math.round(w * k)), h: Math.max(1, Math.round(h * k)) };
}

async function decode(path: string): Promise<Picture> {
  const token = await api.registerPicture(path);
  const response = await fetch(media.image(token));
  if (!response.ok) throw new Error((await response.text()) || "The picture could not be read.");
  const data = await response.arrayBuffer();
  const type = mimeOf(path);
  const Decoder = (window as unknown as { ImageDecoder?: DecoderClass }).ImageDecoder;
  if (Decoder && (await Decoder.isTypeSupported(type).catch(() => false))) {
    const decoder = new Decoder({ data, type });
    try {
      await decoder.tracks.ready;
      await decoder.completed.catch(() => undefined);
      const count = Math.max(1, decoder.tracks.selectedTrack?.frameCount ?? 1);
      const frames: Frame[] = [];
      let width = 0;
      let height = 0;
      let at = 0;
      for (let i = 0; i < count; i++) {
        const { image } = await decoder.decode({ frameIndex: i });
        try {
          if (i === 0) {
            width = image.displayWidth;
            height = image.displayHeight;
          }
          const size = fit(width, height, count);
          const bitmap = await createImageBitmap(image, {
            resizeWidth: size.w,
            resizeHeight: size.h,
            resizeQuality: "high",
          });
          const duration = count > 1 ? frameSeconds(image.duration) : 0;
          frames.push({ image: bitmap, at, duration });
          at += duration;
        } finally {
          image.close();
        }
      }
      const animated = frames.length > 1;
      return { width, height, frames, loop: animated ? at : 0, animated };
    } finally {
      decoder.close();
    }
  }
  // Without the decoder only the first frame can be shown.
  const bitmap = await createImageBitmap(new Blob([data], { type }));
  return {
    width: bitmap.width,
    height: bitmap.height,
    frames: [{ image: bitmap, at: 0, duration: 0 }],
    loop: 0,
    animated: false,
  };
}

const cache = new Map<string, Promise<Picture>>();

export function loadPicture(path: string) {
  let p = cache.get(path);
  if (!p) {
    p = decode(path);
    cache.set(path, p);
    // A failed read can be tried again later, say after the file comes back.
    p.catch(() => cache.delete(path));
  }
  return p;
}

/** The frame to show `local` seconds into the item, looping the animation. */
export function frameAt(p: Picture, local: number) {
  if (!p.animated || p.loop <= 0) return 0;
  const t = ((local % p.loop) + p.loop) % p.loop;
  let lo = 0;
  let hi = p.frames.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (p.frames[mid].at <= t) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

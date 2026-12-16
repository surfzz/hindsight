import { blurFrames, colorFilter } from "../model/types";
import { media as mediaUrl } from "@/lib/api";
import { clamp } from "@/lib/format";
import { LookRenderer, loadTable, loadedTable } from "@/lib/luts";
import {
  activeIndex,
  aspectRatio,
  clipGap,
  covers,
  fadeLevel,
  layout,
  nextIndex,
  placement,
  type Placed,
} from "../model/layout";
import { usePlayback, type MediaEntry } from "../model/store";
import type { Doc, MusicClip, TimelineClip } from "../model/types";

const POOL = 4;
const PRELOAD = 4;
/** How far past a clip's end the clock steps when its video has ended. */
const PAST = 0.002;

interface SideTrack {
  el: HTMLAudioElement;
  gain: GainNode;
}

class Player {
  readonly root = document.createElement("div");
  private readonly blur = document.createElement("canvas");
  private readonly frame = document.createElement("div");
  readonly video = document.createElement("video");
  private readonly trail = document.createElement("canvas");
  private trailFrames = 1;
  private trailOn = false;
  private trailFresh = true;
  private readonly shade = document.createElement("div");
  /** The clip's LUT, drawn over the video on the graphics card; made when first needed. */
  private look: LookRenderer | null = null;
  private lookOn = false;
  private lookWant = "";
  private lookLoop = false;
  private gain: GainNode | null = null;
  private sides: SideTrack[] | null = null;
  private sideToken = "";
  clipId = "";
  src = "";
  token = "";
  private pending: number | null = null;
  private blurAt = 0;
  private blurRatio = 0;
  lastUsed = 0;

  constructor(
    parent: HTMLElement,
    private readonly audio: () => { ctx: AudioContext; out: GainNode },
  ) {
    Object.assign(this.root.style, {
      position: "absolute",
      inset: "0",
      overflow: "hidden",
      visibility: "hidden",
      background: "#000",
    });
    Object.assign(this.blur.style, {
      position: "absolute",
      inset: "-14%",
      width: "128%",
      height: "128%",
      filter: "blur(5.5cqmin) brightness(0.8)",
      display: "none",
    });
    this.blur.width = 64;
    this.blur.height = 64;
    Object.assign(this.frame.style, { position: "absolute", overflow: "hidden" });
    Object.assign(this.video.style, {
      position: "absolute",
      objectFit: "fill",
      maxWidth: "none",
    });
    Object.assign(this.shade.style, {
      position: "absolute",
      inset: "0",
      background: "#000",
      opacity: "0",
      pointerEvents: "none",
    });
    this.video.crossOrigin = "anonymous";
    this.video.playsInline = true;
    this.video.preload = "auto";
    this.video.disablePictureInPicture = true;
    this.video.addEventListener("seeked", () => {
      this.applyPending();
      this.paintLook();
      this.repaintBlur();
      this.trailFresh = true;
    });
    Object.assign(this.trail.style, { position: "absolute", display: "none", pointerEvents: "none" });
    this.video.addEventListener("loadeddata", () => {
      this.paintLook();
      this.repaintBlur();
    });
    this.video.addEventListener("play", () => this.runLook());
    this.frame.append(this.video, this.trail);
    this.root.append(this.blur, this.frame, this.shade);
    parent.append(this.root);
  }

  load(token: string) {
    if (this.token === token) return;
    this.token = token;
    this.pending = null;
    this.video.src = mediaUrl.play(token);
    this.video.load();
    this.dropSides();
  }

  seek(t: number) {
    const v = this.video;
    if (v.readyState === 0) {
      this.pending = t;
      v.addEventListener("loadedmetadata", () => this.applyPending(), { once: true });
      return;
    }
    if (v.seeking) {
      this.pending = t;
      return;
    }
    const target = clamp(t, 0, Math.max(0, (v.duration || t) - 0.001));
    if (Math.abs(v.currentTime - target) > 0.002) v.currentTime = target;
  }

  private applyPending() {
    if (this.pending === null) return;
    const t = this.pending;
    this.pending = null;
    this.seek(t);
  }

  get ready() {
    return this.video.readyState >= 3 && !this.video.seeking;
  }

  place(c: TimelineClip, ratio: number, blur: boolean) {
    const r = placement(c, ratio);
    const pct = (n: number) => `${n * 100}%`;
    Object.assign(this.frame.style, {
      left: pct(r.x),
      top: pct(r.y),
      width: pct(r.w),
      height: pct(r.h),
    });
    const color = colorFilter(c.color);
    const box = {
      width: pct(1 / c.crop.w),
      height: pct(1 / c.crop.h),
      left: pct(-c.crop.x / c.crop.w),
      top: pct(-c.crop.y / c.crop.h),
      filter: color,
    };
    Object.assign(this.video.style, box);
    Object.assign(this.trail.style, box);
    this.setLook(c, box);
    this.blur.style.filter = `blur(5.5cqmin) brightness(0.8) ${color}`.trim();
    const show = blur && !covers(r);
    this.blur.style.display = show ? "block" : "none";
    this.blurRatio = show ? ratio : 0;
    if (show) this.paintBlur(ratio);
  }

  setTrail(frames: number, on: boolean) {
    this.trailFrames = frames;
    const want = on && frames >= 2;
    if (want === this.trailOn) return;
    this.trailOn = want;
    this.trail.style.display = want ? "block" : "none";
    if (!want) return;
    this.trailFresh = true;
    const v = this.video as HTMLVideoElement & {
      requestVideoFrameCallback?: (cb: () => void) => number;
    };
    const draw = () => {
      if (!this.trailOn) return;
      const w = Math.max(2, Math.round(v.videoWidth / 2));
      const h = Math.max(2, Math.round(v.videoHeight / 2));
      if (this.trail.width !== w || this.trail.height !== h) {
        this.trail.width = w;
        this.trail.height = h;
        this.trailFresh = true;
      }
      const g = this.trail.getContext("2d", { alpha: false });
      if (g && v.readyState >= 2) {
        g.globalAlpha = this.trailFresh ? 1 : 2 / (this.trailFrames + 1);
        g.drawImage(this.lookOn && this.paintLook() ? this.look!.canvas : v, 0, 0, w, h);
        this.trailFresh = false;
      }
      if (v.requestVideoFrameCallback) v.requestVideoFrameCallback(draw);
      else requestAnimationFrame(draw);
    };
    draw();
  }

  private paintBlur(ratio: number) {
    const now = performance.now();
    const { videoWidth: sw, videoHeight: sh } = this.video;
    if (now - this.blurAt < 60 || this.video.readyState < 2 || !sw || !sh) return;
    this.blurAt = now;
    const g = this.blur.getContext("2d", { alpha: false });
    if (!g) return;
    const w = Math.min(sw, sh * ratio);
    const h = Math.min(sh, sw / ratio);
    const x = (sw - w) / 2;
    const y = (sh - h) / 2;
    if (this.lookOn && this.look) {
      const k = this.look.canvas.width / sw;
      const from = this.look.canvas;
      g.drawImage(from, x * k, y * k, w * k, h * k, 0, 0, 64, 64);
      g.drawImage(from, x * k, y * k, w * k, h * k, 7, 7, 50, 50);
      return;
    }
    g.drawImage(this.video, x, y, w, h, 0, 0, 64, 64);
    g.drawImage(this.video, x, y, w, h, 7, 7, 50, 50);
  }

  /** Shows the clip's LUT over the video, or takes it away. The table loads once, then it draws. */
  private setLook(c: TimelineClip, box: Record<string, string>) {
    const id = c.lut && c.lutStrength > 0.001 ? c.lut : "";
    this.lookWant = id;
    const table = id ? loadedTable(id) : undefined;
    if (id && !table) {
      void loadTable(id)
        .then(() => {
          if (this.lookWant === id) this.setLook(c, box);
        })
        .catch(() => undefined);
    }
    const want = !!table;
    if (want && !this.look) {
      this.look = new LookRenderer();
      Object.assign(this.look.canvas.style, { position: "absolute", pointerEvents: "none" });
      this.video.after(this.look.canvas);
    }
    if (want && this.look?.ok) {
      this.look.setLook(table!, c.lutStrength);
      Object.assign(this.look.canvas.style, box, { display: "block" });
      this.lookOn = true;
      this.paintLook();
      this.runLook();
    } else {
      this.lookOn = false;
      if (this.look) this.look.canvas.style.display = "none";
    }
  }

  /** Draws the current video frame through the look. False when there is nothing to draw. */
  private paintLook(): boolean {
    const v = this.video;
    if (!this.lookOn || !this.look || v.readyState < 2 || !v.videoWidth) return false;
    const scale = Math.min(1, 1920 / Math.max(v.videoWidth, v.videoHeight));
    const w = Math.max(2, Math.round(v.videoWidth * scale));
    const h = Math.max(2, Math.round(v.videoHeight * scale));
    const ok = this.look.draw(v, w, h);
    if (!ok) {
      this.lookOn = false;
      this.look.canvas.style.display = "none";
    }
    return ok;
  }

  /** Keeps the look in step with the playing video, one draw per new frame. */
  private runLook() {
    if (this.lookLoop || !this.lookOn) return;
    this.lookLoop = true;
    const v = this.video as HTMLVideoElement & {
      requestVideoFrameCallback?: (cb: () => void) => number;
    };
    const step = () => {
      if (!this.lookOn || v.paused) {
        this.lookLoop = false;
        this.paintLook();
        return;
      }
      if (!this.trailOn) this.paintLook();
      if (v.requestVideoFrameCallback) v.requestVideoFrameCallback(step);
      else requestAnimationFrame(step);
    };
    step();
  }

  private repaintBlur() {
    if (this.blurRatio > 0) {
      this.blurAt = 0;
      this.paintBlur(this.blurRatio);
    }
  }

  setShade(level: number, color = "#000") {
    this.shade.style.opacity = String(level);
    this.shade.style.background = color;
  }

  effect(style: Partial<Record<"opacity" | "transform" | "clipPath" | "maskImage", string>>) {
    this.root.style.opacity = style.opacity ?? "1";
    this.root.style.transform = style.transform ?? "";
    this.root.style.clipPath = style.clipPath ?? "";
    this.root.style.maskImage = style.maskImage ?? "";
  }

  show(z: number) {
    this.root.style.visibility = "visible";
    this.root.style.zIndex = String(z);
  }

  hide() {
    this.setTrail(1, false);
    this.root.style.visibility = "hidden";
  }

  play(rate: number) {
    this.video.playbackRate = clamp(rate, 0.0625, 16);
    if (this.video.paused) void this.video.play().catch(() => undefined);
  }

  pause() {
    if (!this.video.paused) this.video.pause();
    this.sides?.forEach((s) => s.el.pause());
  }

  mix(c: TimelineClip, level: number, playing: boolean) {
    const { ctx, out } = this.audio();
    if (!this.gain) {
      this.gain = ctx.createGain();
      ctx.createMediaElementSource(this.video).connect(this.gain).connect(out);
    }
    const base = c.muted ? 0 : c.volume * level;
    const rebalanced = Math.abs(c.gameVolume - 1) > 0.005 || Math.abs(c.micVolume - 1) > 0.005;
    const two = c.audioTracks === 2;
    const three = c.audioTracks >= 3 && rebalanced;
    set(this.gain, ctx, three ? 0 : two ? base * c.gameVolume : base);
    if (!two && !three) {
      this.sides?.forEach((s) => s.el.pause());
      return;
    }
    if (!this.sides || this.sideToken !== this.token) {
      this.dropSides();
      this.sideToken = this.token;
      this.sides = (two ? [1] : [1, 2]).map((track) => this.side(track, ctx, out));
    }
    const levels = two ? [c.micVolume] : [c.gameVolume, c.micVolume];
    for (const [i, s] of this.sides.entries()) {
      set(s.gain, ctx, base * levels[i]);
      s.el.playbackRate = this.video.playbackRate;
      if (Math.abs(s.el.currentTime - this.video.currentTime) > 0.08) {
        s.el.currentTime = this.video.currentTime;
      }
      if (playing && s.el.paused && !this.video.paused) void s.el.play().catch(() => undefined);
      if (!playing) s.el.pause();
    }
  }

  private side(track: number, ctx: AudioContext, out: GainNode): SideTrack {
    const el = new Audio();
    el.crossOrigin = "anonymous";
    el.preload = "auto";
    el.src = mediaUrl.audio(this.token, track);
    const gain = ctx.createGain();
    ctx.createMediaElementSource(el).connect(gain).connect(out);
    return { el, gain };
  }

  private dropSides() {
    this.sides?.forEach((s) => {
      s.el.pause();
      s.el.removeAttribute("src");
      s.el.load();
      s.gain.disconnect();
    });
    this.sides = null;
    this.sideToken = "";
  }

  destroy() {
    this.pause();
    this.dropSides();
    this.gain?.disconnect();
    this.video.removeAttribute("src");
    this.video.load();
    this.look?.destroy();
    this.look = null;
    this.root.remove();
  }
}

function set(node: GainNode, ctx: AudioContext, value: number) {
  if (Math.abs(node.gain.value - value) > 0.0005) {
    node.gain.setTargetAtTime(value, ctx.currentTime, 0.012);
  }
}

class MusicPlayer {
  readonly el = new Audio();
  readonly gain: GainNode;

  constructor(token: string, ctx: AudioContext, out: GainNode) {
    this.el.crossOrigin = "anonymous";
    this.el.preload = "auto";
    this.el.src = mediaUrl.file(token);
    this.gain = ctx.createGain();
    ctx.createMediaElementSource(this.el).connect(this.gain).connect(out);
  }

  sync(m: MusicClip, t: number, playing: boolean, rate: number, ctx: AudioContext) {
    const local = t - m.start;
    const inside = local >= 0 && local < m.duration;
    if (!inside || !playing) {
      this.el.pause();
      return;
    }
    const source = Math.max(0.1, m.sourceDuration);
    const want = (m.in + local) % source;
    set(this.gain, ctx, m.volume * fadeLevel(local, m.duration, m.fadeIn, m.fadeOut));
    this.el.playbackRate = rate;
    const off = Math.abs(this.el.currentTime - want);
    if (off > 0.12 && off < source - 0.12) this.el.currentTime = want;
    if (this.el.paused) void this.el.play().catch(() => undefined);
  }

  destroy() {
    this.el.pause();
    this.el.removeAttribute("src");
    this.el.load();
    this.gain.disconnect();
  }
}

export class PreviewEngine {
  private players: Player[] = [];
  private music = new Map<string, MusicPlayer>();
  private doc: Doc | null = null;
  private media: Record<string, MediaEntry> = {};
  private raf = 0;
  private ctx: AudioContext | null = null;
  private master: GainNode | null = null;
  private stalledAt = 0;
  private last = 0;

  constructor(private readonly stage: HTMLElement) {
    document.addEventListener("visibilitychange", this.onVisibility);
  }

  private readonly onVisibility = () => {
    if (document.hidden && usePlayback.getState().playing) this.pause();
  };

  private readonly audio = () => {
    if (!this.ctx || !this.master) {
      this.ctx = new AudioContext({ latencyHint: "interactive" });
      this.master = this.ctx.createGain();
      const limiter = this.ctx.createDynamicsCompressor();
      limiter.threshold.value = -1;
      limiter.ratio.value = 20;
      limiter.attack.value = 0.002;
      limiter.release.value = 0.06;
      limiter.knee.value = 0;
      this.master.connect(limiter).connect(this.ctx.destination);
    }
    return { ctx: this.ctx, out: this.master };
  };

  update(doc: Doc, media: Record<string, MediaEntry>) {
    this.doc = doc;
    this.media = media;
    const total = layout(doc).duration;
    const { time, playing } = usePlayback.getState();
    if (time > total) usePlayback.setState({ time: total });
    for (const [id, p] of this.music) {
      if (!doc.music.some((m) => m.id === id)) {
        p.destroy();
        this.music.delete(id);
      }
    }
    if (!playing) this.render(Math.min(time, total), false);
  }

  get duration() {
    return this.doc ? layout(this.doc).duration : 0;
  }

  seek(t: number) {
    const time = clamp(t, 0, this.duration);
    usePlayback.setState({ time });
    const { playing } = usePlayback.getState();
    if (playing) for (const p of this.players) p.clipId = "";
    this.render(time, playing, true);
  }

  toggle() {
    if (usePlayback.getState().playing) this.pause();
    else this.play();
  }

  play() {
    if (this.duration <= 0) return;
    const { time } = usePlayback.getState();
    if (time >= this.duration - 0.03) this.seek(0);
    void this.audio().ctx.resume();
    usePlayback.setState({ playing: true });
    this.last = performance.now();
    this.stalledAt = 0;
    cancelAnimationFrame(this.raf);
    this.render(usePlayback.getState().time, true, true);
    this.raf = requestAnimationFrame(this.tick);
  }

  pause() {
    cancelAnimationFrame(this.raf);
    for (const p of this.players) p.pause();
    for (const m of this.music.values()) m.el.pause();
    usePlayback.setState({ playing: false, buffering: false });
    this.render(usePlayback.getState().time, false, true);
  }

  private readonly tick = (now: number) => {
    const state = usePlayback.getState();
    if (!state.playing || !this.doc) return;
    const l = layout(this.doc);
    let t = state.time;
    const elapsed = Math.min(0.1, (now - this.last) / 1000);
    this.last = now;
    const item = l.items[activeIndex(l, t)];
    const player = item && this.players.find((p) => p.clipId === item.clip.id);
    if (item && player && this.entry(item.clip)) {
      const v = player.video;
      if (player.ready && !v.paused) {
        const at = item.start + (v.currentTime - item.clip.in) / item.clip.speed;
        // Step just past the end so the clock moves on into a gap or past the last clip.
        t = v.ended ? item.end + PAST : Math.max(t - 0.25, Math.min(at, item.end + 0.05));
        this.stalledAt = 0;
        if (state.buffering) usePlayback.setState({ buffering: false });
      } else {
        this.stalledAt ||= now;
        if (v.ended) t = item.end + PAST;
        if (now - this.stalledAt > 250 && !state.buffering) usePlayback.setState({ buffering: true });
      }
    } else {
      t += elapsed * state.rate;
    }
    if (t >= l.duration - 0.004) {
      usePlayback.setState({ time: l.duration });
      this.pause();
      return;
    }
    usePlayback.setState({ time: t });
    this.render(t, true);
    this.raf = requestAnimationFrame(this.tick);
  };

  private entry(c: TimelineClip) {
    const e = this.media[c.path];
    return e?.state === "ready" ? e.media : null;
  }

  private acquire(item: Placed, previous: Placed | undefined, playing: boolean): Player | null {
    const m = this.entry(item.clip);
    if (!m) return null;
    const mine = this.players.find((p) => p.clipId === item.clip.id && p.token === m.token);
    if (mine) return mine;
    if (playing && previous && this.continues(previous.clip, item.clip)) {
      const p = this.players.find((x) => x.clipId === previous.clip.id);
      if (p) {
        p.clipId = item.clip.id;
        return p;
      }
    }
    const l = this.doc ? layout(this.doc) : { items: [] as Placed[] };
    const near = new Set(
      l.items.filter((i) => Math.abs(i.index - item.index) <= 1).map((i) => i.clip.id),
    );
    let p =
      this.players.find((x) => x.token === m.token && !near.has(x.clipId)) ??
      (this.players.length < POOL
        ? undefined
        : [...this.players]
            .filter((x) => !near.has(x.clipId))
            .sort((a, b) => a.lastUsed - b.lastUsed)[0]);
    if (!p) {
      p = new Player(this.stage, this.audio);
      this.players.push(p);
    }
    p.pause();
    p.hide();
    p.clipId = item.clip.id;
    p.load(m.token);
    p.seek(item.clip.in);
    return p;
  }

  private continues(a: TimelineClip, b: TimelineClip) {
    return (
      clipGap(b) === 0 &&
      a.path === b.path &&
      a.speed === b.speed &&
      b.transition.type === "none" &&
      Math.abs(a.out - b.in) < 0.03
    );
  }

  private render(t: number, playing: boolean, force = false) {
    const doc = this.doc;
    if (!doc) return;
    const l = layout(doc);
    const { rate, volume } = usePlayback.getState();
    const ratio = aspectRatio(doc.aspect);
    const i = activeIndex(l, t);
    const visible = new Set<Player>();
    if (i >= 0) {
      const current = l.items[i];
      const next = l.items[i + 1];
      const inTransition = next !== undefined && next.overlap > 0 && t >= next.start;
      const a = this.acquire(current, l.items[i - 1], playing);
      const p = inTransition ? clamp((t - next.start) / next.overlap, 0, 1) : 0;
      const b = inTransition ? this.acquire(next, current, playing) : null;
      const trail = (item: Placed) => blurFrames(doc.motionBlur, item.clip.fps, item.clip.speed * rate);
      if (a) {
        this.drive(a, current, t, playing, rate, force);
        a.place(current.clip, ratio, doc.background === "blur");
        a.setTrail(trail(current), playing);
        visible.add(a);
      }
      if (b && next) {
        this.drive(b, next, t, playing, rate, force);
        b.place(next.clip, ratio, doc.background === "blur");
        b.setTrail(trail(next), playing);
        visible.add(b);
      }
      this.compose(a, current, b, next, p, t);
      if (a) a.mix(current.clip, this.level(current, t) * (inTransition ? 1 - p : 1), playing);
      if (b && next) b.mix(next.clip, this.level(next, t) * p, playing);
      if (!inTransition && next && next.start - t < PRELOAD) {
        if (!(playing && this.continues(current.clip, next.clip))) {
          const n = this.acquire(next, current, false);
          if (n && n !== a) {
            n.pause();
            if (!n.video.seeking && Math.abs(n.video.currentTime - next.clip.in) > 0.01) {
              n.seek(next.clip.in);
            }
            visible.delete(n);
            n.hide();
          }
        }
      }
    } else {
      // In a gap or after the last clip the frame stays black. The next clip
      // gets ready in the background so it starts on time.
      const n = l.items[nextIndex(l, t)];
      if (n && n.start - t < PRELOAD) {
        const p = this.acquire(n, undefined, false);
        if (p) {
          p.pause();
          if (!p.video.seeking && Math.abs(p.video.currentTime - n.clip.in) > 0.01) p.seek(n.clip.in);
        }
      }
    }
    for (const p of this.players) {
      if (visible.has(p)) {
        p.lastUsed = performance.now();
      } else {
        p.hide();
        p.pause();
      }
    }
    this.renderMusic(doc, t, playing, rate);
    if (this.master && this.ctx) set(this.master, this.ctx, doc.masterVolume * volume);
  }

  private level(item: Placed, t: number) {
    return fadeLevel(t - item.start, item.duration, item.clip.fadeIn, item.clip.fadeOut);
  }

  private drive(p: Player, item: Placed, t: number, playing: boolean, rate: number, force: boolean) {
    const want = clamp(
      item.clip.in + (t - item.start) * item.clip.speed,
      item.clip.in,
      Math.max(item.clip.in, item.clip.out - 0.001),
    );
    if (!playing) {
      p.pause();
      p.seek(want);
      return;
    }
    const off = Math.abs(p.video.currentTime - want);
    if (force ? off > 0.03 : off > 0.35) p.seek(want);
    p.play(item.clip.speed * rate);
  }

  private compose(
    a: Player | null,
    current: Placed,
    b: Player | null,
    next: Placed | undefined,
    p: number,
    t: number,
  ) {
    const shadeOf = (item: Placed) => 1 - this.level(item, t);
    if (a) {
      a.show(1);
      a.effect({});
      a.setShade(shadeOf(current));
    }
    if (!b || !next) return;
    b.show(2);
    b.effect({});
    b.setShade(shadeOf(next));
    const pct = (n: number) => `${(n * 100).toFixed(3)}%`;
    switch (next.clip.transition.type) {
      case "crossfade":
        b.effect({ opacity: String(p) });
        break;
      case "dipBlack":
      case "dipWhite": {
        const color = next.clip.transition.type === "dipWhite" ? "#fff" : "#000";
        if (p < 0.5) {
          a?.setShade(Math.max(shadeOf(current), p * 2), color);
          b.effect({ opacity: "0" });
        } else b.setShade(Math.max(shadeOf(next), (1 - p) * 2), color);
        break;
      }
      case "wipeLeft":
        b.effect({ clipPath: `inset(0 0 0 ${pct(1 - p)})` });
        break;
      case "slideLeft":
        a?.effect({ transform: `translateX(-${pct(p)})` });
        b.effect({ transform: `translateX(${pct(1 - p)})` });
        break;
      case "slideUp":
        a?.effect({ transform: `translateY(-${pct(p)})` });
        b.effect({ transform: `translateY(${pct(1 - p)})` });
        break;
      case "circle":
        b.effect({
          maskImage: `radial-gradient(circle farthest-corner, #000 ${pct((p - 0.5) * 3)}, transparent ${pct((p - 0.5) * 3 + 1)})`,
        });
        break;
      case "none":
        break;
    }
  }

  private renderMusic(doc: Doc, t: number, playing: boolean, rate: number) {
    for (const m of doc.music) {
      const entry = this.media[m.path];
      if (entry?.state !== "ready") continue;
      let player = this.music.get(m.id);
      const near = t > m.start - PRELOAD && t < m.start + m.duration;
      if (!player) {
        if (!near || !playing) continue;
        const { ctx, out } = this.audio();
        player = new MusicPlayer(entry.media.token, ctx, out);
        this.music.set(m.id, player);
      }
      if (this.ctx) player.sync(m, t, playing, rate, this.ctx);
    }
  }

  destroy() {
    document.removeEventListener("visibilitychange", this.onVisibility);
    cancelAnimationFrame(this.raf);
    usePlayback.setState({ playing: false, buffering: false });
    this.players.forEach((p) => p.destroy());
    this.players = [];
    this.music.forEach((m) => m.destroy());
    this.music.clear();
    void this.ctx?.close();
    this.ctx = null;
    this.master = null;
  }
}

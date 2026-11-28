import { useEffect, useLayoutEffect, type RefObject } from "react";

export class Position {
  private readonly listeners = new Set<(t: number) => void>();

  constructor(public value: number) {}

  set(t: number) {
    if (t === this.value) return;
    this.value = t;
    this.listeners.forEach((f) => f(t));
  }

  subscribe(f: (t: number) => void) {
    this.listeners.add(f);
    f(this.value);
    return () => void this.listeners.delete(f);
  }
}

export function usePosition(position: Position, show: (t: number) => void) {
  useLayoutEffect(() => position.subscribe(show), [position, show]);
}

const JUMP = 0.12;

export function useFollow(
  video: RefObject<HTMLVideoElement | null>,
  playing: boolean,
  position: Position,
  onTick: (v: HTMLVideoElement) => void,
) {
  useEffect(() => {
    if (!playing) return;
    let raf = 0;
    let before = performance.now();
    let estimate = video.current?.currentTime ?? position.value;
    const tick = (now: number) => {
      const v = video.current;
      if (v && !v.seeking) {
        const elapsed = Math.min(0.1, Math.max(0, (now - before) / 1000));
        estimate += elapsed * v.playbackRate;
        const error = v.currentTime - estimate;
        estimate = Math.abs(error) > JUMP ? v.currentTime : estimate + error * 0.12;
        position.set(Math.max(0, estimate));
        onTick(v);
      } else if (v) {
        estimate = v.currentTime;
      }
      before = now;
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing, video, position, onTick]);
}

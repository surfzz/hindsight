import { useEffect, type RefObject } from "react";

const DRIFT = 0.06;

export function useExtraTrack(
  video: RefObject<HTMLVideoElement | null>,
  src: string | null,
  videoSrc: string | null,
) {
  useEffect(() => {
    const v = video.current;
    if (!v || !src || !videoSrc) return;
    const el = new Audio();
    el.preload = "auto";
    el.src = src;
    const follow = () => {
      el.volume = v.volume;
      el.muted = v.muted;
      el.playbackRate = v.playbackRate;
    };
    const align = (tolerance: number) => {
      const end = Number.isFinite(el.duration) ? el.duration : Infinity;
      const want = Math.min(v.currentTime, end);
      if (Math.abs(el.currentTime - want) > tolerance) el.currentTime = want;
    };
    const stop = () => el.pause();
    const sync = () => {
      follow();
      if (v.paused || v.seeking || v.ended) {
        stop();
        return;
      }
      align(0.01);
      void el.play().catch(() => undefined);
    };
    const on: [keyof HTMLMediaElementEventMap, () => void][] = [
      ["playing", sync],
      ["seeked", sync],
      ["pause", stop],
      ["waiting", stop],
      ["seeking", stop],
      ["ended", stop],
      ["volumechange", follow],
      ["ratechange", follow],
    ];
    for (const [event, f] of on) v.addEventListener(event, f);
    el.addEventListener("canplay", sync);
    const timer = window.setInterval(() => {
      if (!v.paused && !el.paused) align(DRIFT);
    }, 500);
    sync();
    return () => {
      window.clearInterval(timer);
      for (const [event, f] of on) v.removeEventListener(event, f);
      el.removeEventListener("canplay", sync);
      stop();
      el.removeAttribute("src");
      el.load();
    };
  }, [video, src, videoSrc]);
}

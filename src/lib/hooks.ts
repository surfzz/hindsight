import { useEffect, useRef, useState, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import type { ClipFilter, LiveStats } from "./types";

export function useClips(filter: ClipFilter, enabled = true) {
  return useQuery({
    queryKey: ["clips", filter],
    queryFn: () => api.clips(filter),
    placeholderData: (previous) => previous,
    enabled,
  });
}

export const useStats = () =>
  useQuery({ queryKey: ["library", "stats"], queryFn: api.libraryStats });

export const useStorage = () =>
  useQuery({ queryKey: ["library", "storage"], queryFn: api.storageInfo });

export const useCollections = () =>
  useQuery({ queryKey: ["library", "collections"], queryFn: api.collections });

export const useProjects = (limit?: number) =>
  useQuery({
    queryKey: ["library", "projects", limit ?? 0],
    queryFn: () => api.projects(limit),
  });

export function useLive(intervalMs = 1000) {
  const [live, setLive] = useState<LiveStats | null>(null);
  useEffect(() => {
    let timer: number | undefined;
    let alive = true;
    let run = 0;
    const tick = async () => {
      const mine = ++run;
      window.clearTimeout(timer);
      if (!document.hidden) {
        const next = await api.live().catch(() => null);
        if (alive && next) setLive(next);
      }
      if (!alive || mine !== run) return;
      const pause = document.hasFocus() ? intervalMs : Math.max(intervalMs, 5000);
      timer = window.setTimeout(tick, pause);
    };
    const now = () => void tick();
    now();
    window.addEventListener("focus", now);
    return () => {
      alive = false;
      window.clearTimeout(timer);
      window.removeEventListener("focus", now);
    };
  }, [intervalMs]);
  return live;
}

export function useSize<T extends HTMLElement>(): [RefObject<T | null>, { width: number; height: number }] {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      setSize({ width: el.clientWidth, height: el.clientHeight });
    });
    observer.observe(el);
    setSize({ width: el.clientWidth, height: el.clientHeight });
    return () => observer.disconnect();
  }, []);
  return [ref, size];
}

export function useLatest<T>(value: T) {
  const ref = useRef(value);
  ref.current = value;
  return ref;
}

export function useDebounced<T>(value: T, ms: number) {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(t);
  }, [value, ms]);
  return v;
}

export function isTyping(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null;
  if (!t) return false;
  if (t.isContentEditable || t.tagName === "TEXTAREA") return true;
  if (t.tagName === "INPUT") {
    return !["range", "checkbox", "radio", "button"].includes((t as HTMLInputElement).type);
  }
  return false;
}

/** A number that glides to each new value over a short time, like a tape counter, then stops.
 * It runs once per change (no loop), and jumps straight to the value when motion is reduced or
 * the window is in the background, so it costs nothing while a game is played. */
export function useTween(value: number, { ms = 360, from }: { ms?: number; from?: number } = {}) {
  const [shown, setShown] = useState(from ?? value);
  const current = useRef(from ?? value);
  useEffect(() => {
    const start = current.current;
    const still =
      start === value ||
      !Number.isFinite(start) ||
      document.documentElement.hasAttribute("data-idle") ||
      matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (still) {
      current.current = value;
      setShown(value);
      return;
    }
    const began = performance.now();
    let frame = requestAnimationFrame(function step(now) {
      const t = Math.min(1, (now - began) / ms);
      // Ease out (cubic), so the count settles softly on the new value.
      const v = start + (value - start) * (1 - (1 - t) ** 3);
      current.current = v;
      setShown(v);
      if (t < 1) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [value, ms]);
  return shown;
}

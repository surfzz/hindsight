import { useCallback, useEffect, useRef, useState, type RefObject } from "react";

const HIDE_DELAY_MS = 2500;

export async function toggleFullscreen(el: HTMLElement | null) {
  if (document.fullscreenElement) await document.exitFullscreen();
  else await el?.requestFullscreen();
}

export function useFullscreen(target: RefObject<HTMLElement | null>, playing: boolean) {
  const [full, setFull] = useState(false);
  const [visible, setVisible] = useState(true);
  const hovering = useRef(false);
  const timer = useRef<number | undefined>(undefined);

  const clearTimer = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
  }, []);

  const scheduleHide = useCallback(() => {
    clearTimer();
    if (!full || !playing || hovering.current) return;
    timer.current = window.setTimeout(() => setVisible(false), HIDE_DELAY_MS);
  }, [clearTimer, full, playing]);

  const showControls = useCallback(() => {
    setVisible(true);
    scheduleHide();
  }, [scheduleHide]);

  useEffect(() => {
    const onChange = () => {
      const active = document.fullscreenElement === target.current;
      setFull(active);
      setVisible(true);
      if (!active) clearTimer();
    };
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, [clearTimer, target]);

  useEffect(() => {
    if (!full) return;
    if (!playing || hovering.current) {
      clearTimer();
      setVisible(true);
    } else {
      scheduleHide();
    }
    return clearTimer;
  }, [clearTimer, full, playing, scheduleHide]);

  const setHovering = useCallback(
    (h: boolean) => {
      hovering.current = h;
      if (h) {
        clearTimer();
        setVisible(true);
      } else {
        scheduleHide();
      }
    },
    [clearTimer, scheduleHide],
  );

  const toggle = useCallback(() => toggleFullscreen(target.current), [target]);

  return { full, visible, showControls, setHovering, toggle };
}

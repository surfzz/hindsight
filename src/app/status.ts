import { useEffect, useState } from "react";
import { useLive } from "@/lib/hooks";
import type { Status } from "@/lib/types";
import { useApp } from "./store";

export type Tone = "off" | "idle" | "live" | "rec" | "bad";

export function describe(s: Status): { title: string; detail: string; tone: Tone } {
  const name = s.target?.name ?? "";
  switch (s.state) {
    case "off":
      return { title: "Capture off", detail: "Nothing is being recorded", tone: "off" };
    case "waiting":
      return { title: "Ready", detail: s.message ?? "Waiting for a game", tone: "idle" };
    case "starting":
      return { title: "Starting", detail: name, tone: "idle" };
    case "buffering":
      return { title: "Capturing", detail: name, tone: "live" };
    case "recording":
      return { title: "Recording", detail: name, tone: "rec" };
    case "paused":
      return { title: "Paused", detail: name, tone: "rec" };
    case "error":
      return { title: "Capture problem", detail: s.message ?? "", tone: "bad" };
  }
}

export function useRecordingClock(status: Status | null) {
  const [now, setNow] = useState(0);
  const rec = status?.recording ?? null;
  useEffect(() => {
    if (!rec) return;
    setNow(rec.seconds);
    if (rec.paused) return;
    const started = performance.now();
    const timer = window.setInterval(
      () => setNow(rec.seconds + (performance.now() - started) / 1000),
      500,
    );
    return () => window.clearInterval(timer);
  }, [rec?.path, rec?.paused, rec?.seconds, rec]);
  return rec ? now : 0;
}

export function useStatus(): Status | null {
  const pushed = useApp((s) => s.status);
  const setStatus = useApp((s) => s.setStatus);
  const live = useLive(2000);
  useEffect(() => {
    const seen = useApp.getState().status;
    if (live && seen && live.status.state !== seen.state) setStatus(live.status);
  }, [live, setStatus]);
  return pushed && { ...pushed, buffered: live?.status.buffered ?? pushed.buffered };
}

import { bitrate, bytes, duration } from "@/lib/format";
import { cn } from "@/lib/cn";
import { useStorage } from "@/lib/hooks";
import { describe, useRecordingClock, type Tone } from "./status";
import { useApp } from "./store";

const dots: Record<Tone, string> = {
  off: "bg-faint",
  idle: "bg-warn-dot",
  live: "bg-ok",
  rec: "bg-rec",
  bad: "bg-rec",
};

const CODEC: Record<string, string> = { h264: "H.264", hevc: "HEVC", av1: "AV1" };

/**
 * The slim bar along the bottom of the Cutroom layout, like the one on an editing bay: the
 * capture state, the replay length, the video settings and the free disk space, in small mono.
 * It reads what the app already has (the pushed status and the storage query), so it adds no
 * polling of its own; the only timer is the recording clock, and only while recording.
 */
export function StatusBar() {
  const status = useApp((s) => s.status);
  const replay = useApp((s) => s.settings?.recording.replaySeconds);
  const elapsed = useRecordingClock(status);
  const { data: storage } = useStorage();
  if (!status) return <footer className="l-status" />;
  const d = describe(status);
  const s = status.session;
  const rec = status.recording;
  const video = s
    ? [`${s.height}p${s.fps}`, CODEC[s.codec] ?? s.codec.toUpperCase(), s.encoder, bitrate(s.bitrateKbps)]
    : [];
  return (
    <footer className="l-status" aria-label="Status">
      <span className="l-status-item">
        <span className={cn("size-1.5 shrink-0 rounded-full", dots[d.tone])} aria-hidden="true" />
        <span className="text-ink">{d.title}</span>
      </span>
      {rec ? (
        <span className="l-status-item text-rec">
          Rec {duration(elapsed)}
          {rec.paused && " (paused)"}
        </span>
      ) : (
        status.state !== "off" && replay !== undefined && <span className="l-status-item">Replay {replay} s</span>
      )}
      {video.length > 0 && <span className="l-status-item truncate">{video.join(" · ")}</span>}
      {storage && (
        <span className="l-status-item ml-auto" title={storage.libraryDir}>
          {bytes(storage.diskFree)} free
        </span>
      )}
    </footer>
  );
}

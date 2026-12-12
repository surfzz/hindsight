import { CircleAlert, CircleCheck, CircleSlash, FolderOpen, Play, X } from "lucide-react";
import { useEffect } from "react";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { Meter, Spinner } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { bytes, duration, fileName } from "@/lib/format";
import type { ExportJob } from "@/lib/types";

export function ExportTray() {
  const jobs = useApp((s) => s.exports);
  const raised = useApp((s) => s.settings?.general.showPerformance ?? false);
  const route = useApp((s) => s.route);
  if (jobs.length === 0) return null;
  const side = raised && route !== "editor" ? "left-4" : "right-4";
  const place = route === "editor" ? "top-15 right-3 w-67" : `bottom-4 w-84 ${side}`;
  return (
    <section
      aria-label="Exports"
      className={`absolute z-40 flex flex-col gap-2 ${place}`}
    >
      {jobs.slice(-4).map((j) => (
        <Job key={j.id} job={j} />
      ))}
    </section>
  );
}

function Job({ job }: { job: ExportJob }) {
  const remove = useApp((s) => s.removeExport);
  const openViewer = useApp((s) => s.openViewer);
  const active = job.state === "running" || job.state === "queued";
  const dismiss = () => {
    remove(job.id);
    void api.dismissExport(job.id);
  };
  const finished = job.state === "done" || job.state === "cancelled";
  useEffect(() => {
    if (!finished) return;
    const t = window.setTimeout(dismiss, 20_000);
    return () => window.clearTimeout(t);
  }, [finished, job.id]);
  return (
    <div className="animate-in rounded-lg border border-line-strong bg-raised p-3 shadow-xl shadow-shade/50">
      <div className="flex items-center gap-2.5">
        {job.state === "running" && <Spinner className="text-accent-fg" />}
        {job.state === "queued" && <Spinner />}
        {job.state === "done" && (
          <CircleCheck data-export-done={job.id} className="size-4 text-ok" />
        )}
        {job.state === "failed" && <CircleAlert className="size-4 text-rec" />}
        {job.state === "cancelled" && <CircleSlash className="size-4 text-faint" />}
        <p className="min-w-0 flex-1 truncate text-sm font-medium" title={job.path}>
          {fileName(job.path)}
        </p>
        {active ? (
          <Button size="sm" variant="ghost" onClick={() => void api.cancelExport(job.id)}>
            Cancel
          </Button>
        ) : (
          <IconButton label="Dismiss" size="sm" onClick={dismiss}>
            <X />
          </IconButton>
        )}
      </div>
      {job.state === "running" && (
        <>
          <Meter className="mt-2" value={job.progress} />
          <p className="num mt-1.5 flex justify-between text-xs text-dim">
            <span>
              {Math.round(job.progress * 100)}%
              {job.speed > 0 && <span className="text-faint"> · {job.speed.toFixed(1)}×</span>}
            </span>
            <span>
              {job.remaining !== null && !job.paused && `${duration(Math.max(1, job.remaining))} left`}
              {job.bytes > 0 && <span className="text-faint"> · {bytes(job.bytes)}</span>}
            </span>
          </p>
          <p className="text-xs text-faint">
            {job.paused ? "Paused while you play" : job.encoder}
          </p>
        </>
      )}
      {job.state === "queued" && <p className="mt-1 pl-6.5 text-xs text-dim">Waiting its turn</p>}
      {job.state === "cancelled" && <p className="mt-1 pl-6.5 text-xs text-dim">Cancelled</p>}
      {job.state === "failed" && (
        <p className="mt-1 pl-6.5 text-xs break-words text-dim">{job.error}</p>
      )}
      {job.state === "done" && (
        <div className="mt-2 flex items-center gap-2">
          <span className="num flex-1 pl-6.5 text-xs text-dim">{bytes(job.bytes)}</span>
          {job.clipId !== null && (
            <Button size="sm" icon={<Play />} onClick={() => openViewer(job.clipId ?? 0)}>
              Play
            </Button>
          )}
          <Button
            size="sm"
            icon={<FolderOpen />}
            onClick={() => void attempt("Could not open the folder", () => api.revealPath(job.path))}
          >
            Show file
          </Button>
        </div>
      )}
    </div>
  );
}

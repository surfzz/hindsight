import { Minimize2, RefreshCw, Trash2 } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { shrinkClips } from "@/features/library/actions";
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { attempt, useApp } from "@/app/store";
import { Button } from "@/components/ui/button";
import { confirm } from "@/components/ui/dialog";
import { NumberInput, Segmented, Select } from "@/components/ui/form";
import { Meter, Spinner } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { bytes, plural } from "@/lib/format";
import { useStorage } from "@/lib/hooks";
import { Group, Row, SaveLocation, Toggle, useSettings } from "./parts";

export function StorageTab() {
  const [s, patch] = useSettings();
  const { data } = useStorage();
  const go = useApp((x) => x.go);
  const toast = useApp((x) => x.toast);
  const queries = useQueryClient();
  const [busy, setBusy] = useState<"scan" | "cache" | null>(null);
  const st = s.storage;
  const refresh = () =>
    window.setTimeout(() => void queries.invalidateQueries({ queryKey: ["library", "storage"] }), 400);

  return (
    <>
      <Group title="Usage">
        {data ? (
          <div className="p-4">
            <div className="flex items-baseline justify-between">
              <span>
                <span className="num text-2xl font-medium">{bytes(data.library.totalBytes)}</span>
                <span className="ml-2 text-sm text-dim">
                  used{data.limitBytes ? ` of ${bytes(data.limitBytes)}` : ""}
                </span>
              </span>
              <span className="text-sm text-dim">
                {bytes(data.diskFree)} free of {bytes(data.diskTotal)}
              </span>
            </div>
            <Meter
              className="mt-3 h-2"
              value={data.library.totalBytes / Math.max(1, data.limitBytes || data.diskFree + data.library.totalBytes)}
              tone={data.limitBytes > 0 && data.library.totalBytes > data.limitBytes ? "warn" : "accent"}
            />
            <dl className="mt-4 grid grid-cols-4 gap-3 text-sm">
              <Part label="Clips" count={data.library.clipCount} size={data.library.clipBytes} />
              <Part label="Recordings" count={data.library.recordingCount} size={data.library.recordingBytes} />
              <Part label="Exports" count={data.library.exportCount} size={data.library.exportBytes} />
              <Part label="Cache" size={data.cacheBytes} />
            </dl>
          </div>
        ) : (
          <div className="grid h-28 place-items-center">
            <Spinner />
          </div>
        )}
        <Row label="Saved clips" hint="Browse, sort by size, and delete.">
          <Button onClick={() => go("clips")}>My Clips</Button>
          <Button onClick={() => go("recordings")}>Recordings</Button>
        </Row>
      </Group>

      <Group title="Location">
        <SaveLocation />
        <Row
          label="Find missing videos"
          hint="Adds videos in the save location that are not listed, for example after a reinstall."
        >
          <Button
            icon={busy === "scan" ? <Spinner /> : <RefreshCw />}
            disabled={busy !== null}
            onClick={async () => {
              setBusy("scan");
              const n = await attempt("The scan failed", api.rescanLibrary);
              setBusy(null);
              if (n !== undefined) {
                toast({
                  level: "success",
                  title: n ? `Added ${plural(n, "video")}` : "Everything is already listed",
                });
              }
            }}
          >
            Scan
          </Button>
        </Row>
      </Group>

      <Group
        title="Limits and cleanup"
        description="Removed clips go to the Recycle Bin. Clips in a collection are never removed."
      >
        <Row label="Maximum storage" hint="0 means no limit.">
          <NumberInput
            label="Maximum storage"
            className="w-28"
            value={st.maxGb}
            min={0}
            max={20000}
            step={10}
            suffix="GB"
            onCommit={(v) => {
              patch((d) => {
                d.storage.maxGb = Math.round(v);
              });
              refresh();
            }}
          />
        </Row>
        <Toggle
          label="Clean up automatically"
          hint={
            data && data.cleanupCount > 0
              ? `Would remove ${plural(data.cleanupCount, "clip")} (${bytes(data.cleanupBytes)}) right now.`
              : "Removes the oldest clips once the limit is reached."
          }
          checked={st.autoCleanup}
          onChange={async (v) => {
            if (v && data && data.cleanupCount > 0) {
              const ok = await confirm({
                title: "Turn on automatic cleanup?",
                body: `${plural(data.cleanupCount, "clip")} (${bytes(data.cleanupBytes)}) will be moved to the Recycle Bin.`,
                confirm: "Turn on",
                danger: true,
              });
              if (!ok) return;
            }
            patch((d) => {
              d.storage.autoCleanup = v;
            });
          }}
        />
        <Row label="Delete clips after">
          <Select
            label="Delete clips after"
            className="w-36"
            value={String(st.cleanupDays)}
            onChange={(v) => {
              patch((d) => {
                d.storage.cleanupDays = Number(v);
              });
              refresh();
            }}
            options={[
              { value: "0", label: "Never" },
              { value: "7", label: "7 days" },
              { value: "14", label: "14 days" },
              { value: "30", label: "30 days" },
              { value: "90", label: "90 days" },
            ]}
          />
        </Row>
        <Toggle
          label="Keep favorites"
          checked={st.keepFavorites}
          onChange={(v) => {
            patch((d) => {
              d.storage.keepFavorites = v;
            });
            refresh();
          }}
        />
        <Toggle
          label="Include recordings"
          hint="Off means only replay clips are cleaned up."
          checked={st.cleanupRecordings}
          onChange={(v) => {
            patch((d) => {
              d.storage.cleanupRecordings = v;
            });
            refresh();
          }}
        />
        <Row label="Clean up now">
          <Button
            variant="danger"
            icon={<Trash2 />}
            disabled={!data || data.cleanupCount === 0}
            onClick={async () => {
              const ok = await confirm({
                title: `Remove ${plural(data?.cleanupCount ?? 0, "clip")}?`,
                body: `${bytes(data?.cleanupBytes ?? 0)} will be moved to the Recycle Bin.`,
                confirm: "Remove",
                danger: true,
              });
              if (ok) await attempt("Cleanup failed", api.runCleanup);
            }}
          >
            Clean up
          </Button>
        </Row>
      </Group>

      <ShrinkGroup />

      <Group title="Replay buffer">
        <Row
          label="Keep the buffer"
          hint={
            {
              auto: "In memory, or on disk when this PC is short on memory.",
              memory: "Nothing is written to disk until you save a clip.",
              disk: "Uses little memory, but writes to disk all the time while capturing.",
            }[st.bufferStorage]
          }
        >
          <Segmented
            label="Keep the buffer"
            value={st.bufferStorage}
            onChange={(v) =>
              patch((d) => {
                d.storage.bufferStorage = v;
              })
            }
            options={[
              { value: "auto", label: "Automatic" },
              { value: "memory", label: "In memory" },
              { value: "disk", label: "On disk" },
            ]}
          />
        </Row>
        <Row
          label="Maximum buffer size"
          hint="If the replay length does not fit, the oldest seconds are dropped."
        >
          <NumberInput
            label="Maximum buffer size"
            className="w-28"
            value={st.bufferMaxMb}
            min={64}
            max={16384}
            step={64}
            suffix="MB"
            onCommit={(v) =>
              patch((d) => {
                d.storage.bufferMaxMb = Math.round(v);
              })
            }
          />
        </Row>
        <Row label="Thumbnail and preview cache" hint="Rebuilt when needed.">
          <Button
            icon={busy === "cache" ? <Spinner /> : undefined}
            disabled={busy !== null}
            onClick={async () => {
              setBusy("cache");
              await attempt("The cache could not be cleared", api.clearCache);
              setBusy(null);
              void queries.invalidateQueries({ queryKey: ["library"] });
            }}
          >
            Clear cache
          </Button>
        </Row>
      </Group>
    </>
  );
}

function Part({ label, count, size }: { label: string; count?: number; size: number }) {
  return (
    <div>
      <dt className="text-dim">
        {label}
        {count !== undefined && <span className="num ml-1.5 text-xs text-faint">{count}</span>}
      </dt>
      <dd className="num mt-0.5">{bytes(size)}</dd>
    </div>
  );
}

function ShrinkGroup() {
  const [s, patch] = useSettings();
  const { data, refetch } = useQuery({ queryKey: ["shrink-info"], queryFn: api.shrinkInfo, staleTime: 0 });
  const [running, setRunning] = useState(false);
  const days = s.storage.shrinkAfterDays;
  return (
    <Group
      title="Make clips smaller"
      description="Clips are recorded generously so that recording never costs frames. Encoded again afterwards, they take about half the space and look the same."
    >
      <Row
        label={
          !data
            ? "Looking…"
            : data.candidates > 0
              ? `${plural(data.candidates, "clip")} could be about half the size`
              : "All clips are as small as they get"
        }
        hint={
          data
            ? data.encoder
              ? `${data.candidates > 0 ? `They take ${bytes(data.candidateBytes)} now. ` : ""}Uses ${data.encoder} on your graphics card.`
              : "Needs a graphics card that encodes AV1 or HEVC (NVIDIA GTX 10 series, AMD RX 5000, Intel Arc, or newer)."
            : undefined
        }
      >
        <Button
          icon={running ? <Spinner className="size-4" /> : <Minimize2 />}
          disabled={!data?.encoder || !data.candidates || running}
          onClick={async () => {
            if (!data) return;
            setRunning(true);
            await shrinkClips([], { count: data.candidates, bytes: data.candidateBytes });
            setRunning(false);
            void refetch();
          }}
        >
          {running ? "Working…" : "Make smaller"}
        </Button>
      </Row>
      <Row
        label="Automatically"
        hint="Clips older than this are made smaller in the background, only while no game is being captured."
        disabled={!data?.encoder}
      >
        <Select
          label="Make clips smaller automatically"
          className="w-40"
          disabled={!data?.encoder}
          value={String(days)}
          onChange={(v) =>
            patch((d) => {
              d.storage.shrinkAfterDays = Number(v);
            })
          }
          options={[
            { value: "0", label: "Never" },
            { value: "1", label: "After 1 day" },
            { value: "3", label: "After 3 days" },
            { value: "7", label: "After a week" },
            { value: "30", label: "After a month" },
          ]}
        />
      </Row>
    </Group>
  );
}

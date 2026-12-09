import { open as openFolder } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import type { ReactNode } from "react";
import { attempt, useApp } from "@/app/store";
import { Button, IconButton } from "@/components/ui/button";
import { Switch } from "@/components/ui/form";
import { api } from "@/lib/api";
import { cn } from "@/lib/cn";
import { useStorage } from "@/lib/hooks";
import { queryClient } from "@/lib/query";
import type { Settings } from "@/lib/types";

export function useSettings(): [Settings, (recipe: (s: Settings) => void) => void] {
  const settings = useApp((s) => s.settings);
  const patch = useApp((s) => s.patchSettings);
  if (!settings) throw new Error("Settings are not loaded yet");
  return [settings, patch];
}

export function Group({
  title,
  description,
  action,
  children,
}: {
  title: string;
  description?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section>
      <div className="mb-2 flex min-h-7 items-end justify-between gap-4 px-1">
        <div>
          <h2 className="text-base font-semibold">{title}</h2>
          {description && <p className="mt-0.5 text-sm text-dim">{description}</p>}
        </div>
        {action}
      </div>
      <div className="glass rounded-xl border border-line bg-card">{children}</div>
    </section>
  );
}

export function Row({
  label,
  hint,
  children,
  stacked,
  disabled,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children?: ReactNode;
  stacked?: boolean;
  disabled?: boolean;
}) {
  return (
    <div
      className={cn(
        "flex min-h-13 gap-x-6 gap-y-2.5 border-b border-line px-4 py-2.5 last:border-0",
        stacked ? "flex-col" : "items-center justify-between",
        disabled && "opacity-45",
      )}
    >
      <div className="min-w-0">
        <p className="text-base">{label}</p>
        {hint && <p className="mt-0.5 text-sm text-balance text-dim">{hint}</p>}
      </div>
      {children && (
        <div className={cn("flex items-center gap-2.5", !stacked && "shrink-0")}>{children}</div>
      )}
    </div>
  );
}

export function Toggle({
  label,
  hint,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  hint?: ReactNode;
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <Row label={label} hint={hint} disabled={disabled}>
      <Switch label={label} checked={checked} onChange={onChange} disabled={disabled} />
    </Row>
  );
}

export function SaveLocation() {
  const [, patch] = useSettings();
  const { data } = useStorage();
  const change = async () => {
    const folder = await attempt("Could not open the folder picker", () =>
      openFolder({ directory: true, defaultPath: data?.libraryDir }),
    );
    if (!folder) return;
    patch((d) => {
      d.storage.libraryDir = folder;
    });
    window.setTimeout(() => {
      void queryClient.invalidateQueries({ queryKey: ["library", "storage"] });
      void queryClient.invalidateQueries({ queryKey: ["app-info"] });
    }, 400);
  };
  return (
    <Row label="Save location" hint={<span className="select-text">{data?.libraryDir}</span>}>
      <Button onClick={() => void change()}>Change</Button>
      <IconButton
        label="Open folder"
        variant="secondary"
        onClick={() =>
          data && void attempt("Could not open the folder", () => api.openPath(data.libraryDir))
        }
      >
        <FolderOpen />
      </IconButton>
    </Row>
  );
}

import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { cn } from "@/lib/cn";
import { layoutInfo } from "@/lib/layouts";
import { StatusBar } from "./StatusBar";
import { useApp } from "./store";

const win = getCurrentWindow();

export function Mark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" className={className} aria-hidden="true">
      <path
        d="M7.6 13.3a9 9 0 1 0 6.2-6"
        fill="none"
        stroke="var(--accent-fg)"
        strokeWidth="3"
        strokeLinecap="butt"
      />
      <path d="M15.6 3 8.2 7.6l7.2 4.6z" fill="var(--accent-fg)" />
      <circle cx="16" cy="16" r="4" fill="var(--ink)" />
    </svg>
  );
}

export function Frame({
  start,
  notch,
  children,
}: {
  start?: ReactNode;
  notch?: ReactNode;
  children: ReactNode;
}) {
  // Settings > Layouts moves the page buttons; src/layouts.css does the rest of each look.
  const frame = useApp((s) => layoutInfo(s.settings?.general.layout).frame);
  if (frame === "rail") {
    return (
      <div data-wave-root className="app-fill l-frame relative isolate flex h-full flex-col">
        <div className="flex min-h-0 flex-1">
          <aside data-tauri-drag-region className="l-rail flex shrink-0 flex-col">
            <div data-tauri-drag-region className="l-brand flex items-center">
              <Mark className="pointer-events-none size-5 shrink-0" />
              <span className="l-word pointer-events-none">Hindsight</span>
            </div>
            {notch}
          </aside>
          <div className="l-body relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden panel-fill">
            <header data-tauri-drag-region className="l-head flex shrink-0 items-center gap-2.5">
              {start}
            </header>
            <main className="relative min-h-0 flex-1">{children}</main>
          </div>
        </div>
        <StatusBar />
        <WindowButtons />
      </div>
    );
  }
  return (
    <div data-wave-root className="app-fill relative isolate flex h-full flex-col p-2">
      <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl panel-fill">
        <header data-tauri-drag-region className="flex h-13 shrink-0 items-center gap-2.5 pl-4">
          <Mark className="pointer-events-none size-5 shrink-0" />
          {start ?? (
            <span className="pointer-events-none text-sm font-semibold tracking-tight">Hindsight</span>
          )}
        </header>
        <main className="relative min-h-0 flex-1">{children}</main>
      </div>
      {notch && (
        <div className="pointer-events-none absolute inset-x-0 top-2 z-20 flex justify-center">
          {notch}
        </div>
      )}
      <WindowButtons />
    </div>
  );
}

function WindowButtons() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const read = () => void win.isMaximized().then(setMaximized);
    read();
    const stop = win.onResized(read);
    return () => void stop.then((fn) => fn());
  }, []);
  return (
    <div className="island-corner absolute top-0 right-0 z-30 flex h-10 pl-1.5">
      <Control label="Minimize" onClick={() => void win.minimize()}>
        <Minus />
      </Control>
      <Control label={maximized ? "Restore" : "Maximize"} onClick={() => void win.toggleMaximize()}>
        {maximized ? <Copy className="-scale-x-100" /> : <Square className="!size-3" />}
      </Control>
      <Control label="Close" danger onClick={() => void win.close()}>
        <X />
      </Control>
    </div>
  );
}

function Control({
  label,
  danger,
  onClick,
  children,
}: {
  label: string;
  danger?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-label={label}
      onClick={onClick}
      className="group grid h-full w-10 place-items-center last:w-12 last:pr-1.5"
    >
      <span
        className={cn(
          "grid h-7 w-8.5 place-items-center rounded-full text-chrome-dim transition-colors duration-100 [&_svg]:size-3.5",
          danger
            ? "group-hover:bg-[#e81123] group-hover:text-white"
            : "group-hover:bg-tint/9 group-hover:text-ink",
        )}
      >
        {children}
      </span>
    </button>
  );
}

import {
  Gauge,
  Hand,
  HardDrive,
  Info,
  Keyboard,
  LayoutDashboard,
  Mic,
  MousePointerClick,
  Music2,
  SlidersHorizontal,
  Video,
} from "lucide-react";
import type { ReactNode } from "react";
import { useApp } from "@/app/store";
import { cn } from "@/lib/cn";
import { AboutTab } from "./AboutTab";
import { AudioTab } from "./AudioTab";
import { GeneralTab } from "./GeneralTab";
import { HotkeysTab } from "./HotkeysTab";
import { InputOverlayTab } from "./InputOverlayTab";
import { LayoutsTab } from "./LayoutsTab";
import { NowPlayingTab } from "./NowPlayingTab";
import { PerformanceTab } from "./PerformanceTab";
import { ProofTab } from "./ProofTab";
import { RecordingTab } from "./RecordingTab";
import { StorageTab } from "./StorageTab";

const tabs: { id: string; label: string; icon: ReactNode; view: () => ReactNode }[] = [
  { id: "general", label: "General", icon: <SlidersHorizontal />, view: () => <GeneralTab /> },
  { id: "layouts", label: "Layouts", icon: <LayoutDashboard />, view: () => <LayoutsTab /> },
  { id: "recording", label: "Recording", icon: <Video />, view: () => <RecordingTab /> },
  { id: "audio", label: "Audio", icon: <Mic />, view: () => <AudioTab /> },
  { id: "now-playing", label: "Now playing", icon: <Music2 />, view: () => <NowPlayingTab /> },
  { id: "input-overlay", label: "Input overlay", icon: <MousePointerClick />, view: () => <InputOverlayTab /> },
  { id: "proof", label: "Proof mode", icon: <Hand />, view: () => <ProofTab /> },
  { id: "hotkeys", label: "Hotkeys", icon: <Keyboard />, view: () => <HotkeysTab /> },
  { id: "storage", label: "Storage", icon: <HardDrive />, view: () => <StorageTab /> },
  { id: "performance", label: "Performance", icon: <Gauge />, view: () => <PerformanceTab /> },
  { id: "about", label: "About", icon: <Info />, view: () => <AboutTab /> },
];

export function SettingsPage() {
  const tab = useApp((s) => s.settingsTab);
  const go = useApp((s) => s.go);
  const problems = useApp((s) => s.hotkeyProblems.filter((p) => !p.shared).length);
  const current = tabs.find((t) => t.id === tab) ?? tabs[0];
  return (
    <div className="flex h-full">
      <nav className="flex w-46 shrink-0 flex-col gap-0.5 px-2.5 pt-2 pb-5">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            aria-current={t.id === current.id ? "page" : undefined}
            onClick={() => go("settings", t.id)}
            className={cn(
              "flex h-8 items-center gap-2.5 rounded-md px-2.5 text-left text-sm transition-colors [&_svg]:size-4",
              t.id === current.id ? "bg-raised font-medium" : "text-dim hover:bg-tint/5 hover:text-ink",
            )}
          >
            {t.icon}
            <span className="flex-1">{t.label}</span>
            {t.id === "hotkeys" && problems > 0 && <span className="size-2 rounded-full bg-warn-dot" />}
          </button>
        ))}
      </nav>
      <div key={current.id} className="flex min-w-0 flex-1 animate-page overflow-y-auto px-9 pt-2 pb-6 [scrollbar-gutter:stable]">
        {/* The spare room is split so the column sits in the middle of the window, not of
            the space beside the menu; the right spacer gives way first when room runs out. */}
        <div className="flex-[1_1_0]" />
        <div className="flex max-w-180 min-w-0 flex-[0_1_45rem] flex-col gap-8 pb-10">{current.view()}</div>
        <div className="flex-[1_40_11.5rem]" />
      </div>
    </div>
  );
}

import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { DialogHost } from "@/components/ui/dialog";
import { ClipViewer } from "@/features/library/ClipViewer";
import { EditorPage } from "@/features/editor/EditorPage";
import { ExportTray } from "@/features/export/ExportTray";
import { HomePage } from "@/features/home/HomePage";
import { ClipsPage } from "@/features/library/ClipsPage";
import { PerfPanel } from "@/features/perf/PerfPanel";
import { RecordingsPage } from "@/features/recordings/RecordingsPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { api, on } from "@/lib/api";
import { Frame } from "./Frame";
import { Notch, StatusMenu } from "./Notch";
import { finishLoading } from "./splash";
import { useApp } from "./store";
import { Toasts } from "./Toasts";

export function App() {
  const [ready, setReady] = useState(false);
  const route = useApp((s) => s.route);
  const viewer = useApp((s) => s.viewer);
  const showPerf = useApp((s) => s.settings?.general.showPerformance ?? false);
  const queries = useQueryClient();

  useEffect(() => {
    const store = useApp.getState();
    const stops = [
      on("status", store.setStatus),
      on("settings-changed", (s) => {
        const current = useApp.getState().settings;
        if (JSON.stringify(current) !== JSON.stringify(s)) store.setSettings(s);
      }),
      on("hotkey-problems", store.setHotkeyProblems),
      on("notice", (n) => store.toast(n)),
      on("export", store.setExport),
      on("library-changed", () => {
        void queries.invalidateQueries({ queryKey: ["clips"] });
        void queries.invalidateQueries({ queryKey: ["library"] });
      }),
    ];
    void (async () => {
      const [settings, status, exports, problems] = await Promise.all([
        api.settings(),
        api.status(),
        api.exports(),
        api.hotkeyProblems(),
      ]);
      store.setSettings(settings);
      store.setStatus(status);
      store.setExports(exports);
      store.setHotkeyProblems(problems);
      setReady(true);
    })();
    return () => stops.forEach((stop) => stop());
  }, [queries]);

  useEffect(() => {
    if (ready) requestAnimationFrame(finishLoading);
  }, [ready]);

  if (!ready) return null;
  return (
    <>
      <Frame start={<StatusMenu />} notch={<Notch />}>
        <div key={route} className="h-full animate-page">
          {route === "home" && <HomePage />}
          {route === "clips" && <ClipsPage />}
          {route === "editor" && <EditorPage />}
          {route === "recordings" && <RecordingsPage />}
          {route === "settings" && <SettingsPage />}
        </div>
        {showPerf && <PerfPanel />}
        <ExportTray />
      </Frame>
      {viewer && <ClipViewer />}
      <DialogHost />
      <Toasts />
    </>
  );
}

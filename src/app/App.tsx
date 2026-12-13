import { lazy, Suspense, useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { DialogHost } from "@/components/ui/dialog";
import { ExportTray } from "@/features/export/ExportTray";
import { HomePage } from "@/features/home/HomePage";
import { ClipsPage } from "@/features/library/ClipsPage";
import { PerfPanel } from "@/features/perf/PerfPanel";
import { WhatsNew } from "@/features/whatsnew/WhatsNew";
import { api, on } from "@/lib/api";
import { ExportShimmer } from "./ExportShimmer";
import { Frame } from "./Frame";
import { Notch, StatusMenu } from "./Notch";
import { finishLoading } from "./splash";
import { useApp } from "./store";
import { Toasts } from "./Toasts";

// Pages that are not the first screen load in their own pieces, so start-up has less to read.
// They are fetched in the background soon after start, so opening them stays instant.
const pages = {
  editor: () => import("@/features/editor/EditorPage"),
  recordings: () => import("@/features/recordings/RecordingsPage"),
  settings: () => import("@/features/settings/SettingsPage"),
  viewer: () => import("@/features/library/ClipViewer"),
};
const EditorPage = lazy(() => pages.editor().then((m) => ({ default: m.EditorPage })));
const RecordingsPage = lazy(() => pages.recordings().then((m) => ({ default: m.RecordingsPage })));
const SettingsPage = lazy(() => pages.settings().then((m) => ({ default: m.SettingsPage })));
const ClipViewer = lazy(() => pages.viewer().then((m) => ({ default: m.ClipViewer })));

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
    if (!ready) return;
    requestAnimationFrame(finishLoading);
    const warm = window.setTimeout(() => {
      for (const load of Object.values(pages)) void load().catch(() => {});
    }, 1500);
    return () => window.clearTimeout(warm);
  }, [ready]);

  if (!ready) return null;
  return (
    <>
      <Frame start={<StatusMenu />} notch={<Notch />}>
        <Suspense fallback={null}>
          <div key={route} className="h-full animate-page">
            {route === "home" && <HomePage />}
            {route === "clips" && <ClipsPage />}
            {route === "editor" && <EditorPage />}
            {route === "recordings" && <RecordingsPage />}
            {route === "settings" && <SettingsPage />}
          </div>
        </Suspense>
        {showPerf && <PerfPanel />}
        <ExportTray />
      </Frame>
      {viewer && (
        <Suspense fallback={null}>
          <ClipViewer />
        </Suspense>
      )}
      <WhatsNew />
      <DialogHost />
      <Toasts />
      <ExportShimmer />
    </>
  );
}

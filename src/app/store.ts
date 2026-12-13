import { create } from "zustand";
import { applyTheme, inputThemeColors, whenThemeSettles } from "@/lib/theme";
import { api, errorText } from "@/lib/api";
import type { ExportJob, HotkeyProblem, Settings, Status } from "@/lib/types";

export type Route = "home" | "clips" | "editor" | "recordings" | "settings";

export interface Toast {
  id: number;
  level: "info" | "success" | "error";
  title: string;
  detail?: string | null;
  action?: { label: string; run: () => void };
}

interface AppStore {
  route: Route;
  settingsTab: string;
  go: (route: Route, settingsTab?: string) => void;

  viewer: { id: number; list: number[] } | null;
  openViewer: (id: number, list?: number[]) => void;
  closeViewer: () => void;

  status: Status | null;
  setStatus: (s: Status) => void;

  settings: Settings | null;
  setSettings: (s: Settings) => void;
  patchSettings: (recipe: (draft: Settings) => void) => void;

  hotkeyProblems: HotkeyProblem[];
  setHotkeyProblems: (p: HotkeyProblem[]) => void;


  exports: ExportJob[];
  setExport: (j: ExportJob) => void;
  setExports: (j: ExportJob[]) => void;
  removeExport: (id: number) => void;

  toasts: Toast[];
  toast: (t: Omit<Toast, "id">) => void;
  dismissToast: (id: number) => void;
}

let toastId = 1;
let saveTimer: number | undefined;

// The input overlay is drawn in the app's theme colours, so it gets them whenever they change.
whenThemeSettles(() => void api.inputOverlayTheme(inputThemeColors()).catch(() => {}));

export const useApp = create<AppStore>((set, get) => ({
  route: "home",
  settingsTab: "general",
  go: (route, settingsTab) =>
    set((s) => ({ route, settingsTab: settingsTab ?? s.settingsTab, viewer: null })),

  viewer: null,
  openViewer: (id, list) => set({ viewer: { id, list: list ?? [id] } }),
  closeViewer: () => set({ viewer: null }),

  status: null,
  setStatus: (status) => set({ status }),

  settings: null,
  setSettings: (settings) => {
    applyTheme(settings.general);
    set({ settings });
  },
  patchSettings: (recipe) => {
    const current = get().settings;
    if (!current) return;
    const next = structuredClone(current);
    recipe(next);
    get().setSettings(next);
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      const latest = get().settings;
      if (!latest) return;
      api.updateSettings(latest).catch((e) =>
        get().toast({ level: "error", title: "Settings were not saved", detail: errorText(e) }),
      );
    }, 180);
  },

  hotkeyProblems: [],
  setHotkeyProblems: (hotkeyProblems) => set({ hotkeyProblems }),


  exports: [],
  setExport: (job) =>
    set((s) => ({
      exports: s.exports.some((j) => j.id === job.id)
        ? s.exports.map((j) => (j.id === job.id ? job : j))
        : [...s.exports, job],
    })),
  setExports: (exports) => set({ exports }),
  removeExport: (id) => set((s) => ({ exports: s.exports.filter((j) => j.id !== id) })),

  toasts: [],
  toast: (t) => {
    const id = toastId++;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { ...t, id }] }));
    const ms = t.level === "error" || t.action ? 8000 : 4500;
    window.setTimeout(() => get().dismissToast(id), ms);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

export async function attempt<T>(title: string, run: () => Promise<T>): Promise<T | undefined> {
  try {
    return await run();
  } catch (e) {
    useApp.getState().toast({ level: "error", title, detail: errorText(e) });
    return undefined;
  }
}

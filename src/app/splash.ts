import { api } from "@/lib/api";

declare global {
  interface Window {
    /** Set by public/boot.js once it has shown the window with the loading screen on it. */
    __hsShown?: boolean;
  }
}

/** Fades the loading screen from index.html out over the app, which is ready underneath. */
export function finishLoading() {
  // Without the loading screen (it failed to load) the window still waits to be shown.
  if (!window.__hsShown) void api.uiReady().catch(() => undefined);
  const splash = document.getElementById("splash");
  if (!splash || splash.dataset.done !== undefined) return;
  splash.dataset.done = "";
  const remove = () => splash.remove();
  splash.addEventListener("transitionend", remove, { once: true });
  window.setTimeout(remove, 400);
}

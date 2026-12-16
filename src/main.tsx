import { QueryClientProvider } from "@tanstack/react-query";
import { Tooltip } from "radix-ui";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { ErrorBoundary } from "./app/ErrorBoundary";
import { queryClient } from "./lib/query";
import "./styles.css";
import "./layouts.css";

window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea")) e.preventDefault();
});
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => e.preventDefault());
// Mark the window idle while it is hidden or unfocused, so looping CSS
// decorations can pause (see html[data-idle] in styles.css).
const markIdle = (idle: boolean) => document.documentElement.toggleAttribute("data-idle", idle);
window.addEventListener("focus", () => markIdle(document.hidden));
window.addEventListener("blur", () => markIdle(true));
document.addEventListener("visibilitychange", () => markIdle(document.hidden || !document.hasFocus()));
markIdle(document.hidden || !document.hasFocus());
window.addEventListener("keydown", (e) => {
  const reload = e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r");
  const browser = e.ctrlKey && ["p", "f", "g", "j", "u"].includes(e.key.toLowerCase());
  if (!import.meta.env.DEV && (reload || browser)) e.preventDefault();
});

createRoot(document.getElementById("root")!).render(
  <ErrorBoundary>
    <QueryClientProvider client={queryClient}>
      <Tooltip.Provider delayDuration={350} skipDelayDuration={150}>
        <App />
      </Tooltip.Provider>
    </QueryClientProvider>
  </ErrorBoundary>,
);

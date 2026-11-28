import { QueryClientProvider } from "@tanstack/react-query";
import { Tooltip } from "radix-ui";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { ErrorBoundary } from "./app/ErrorBoundary";
import { queryClient } from "./lib/query";
import "./styles.css";

window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea")) e.preventDefault();
});
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => e.preventDefault());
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

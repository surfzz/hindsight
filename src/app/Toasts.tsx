import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { cn } from "@/lib/cn";
import { useApp } from "./store";

const icons = { info: Info, success: CircleCheck, error: CircleAlert };
const tones = { info: "text-accent-fg", success: "text-ok", error: "text-rec" };

export function Toasts() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismissToast);
  return (
    <div
      role="status"
      aria-live="polite"
      className="pointer-events-none fixed right-4 bottom-4 z-100 flex w-84 flex-col gap-2"
    >
      {toasts.map((t) => {
        const Icon = icons[t.level];
        return (
          <div
            key={t.id}
            className="pointer-events-auto flex animate-in gap-2.5 rounded-lg border border-line-strong bg-raised p-3 shadow-xl shadow-shade/50"
          >
            <Icon className={cn("mt-px size-4 shrink-0", tones[t.level])} />
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">{t.title}</p>
              {t.detail && (
                <p className="mt-0.5 text-sm break-words whitespace-pre-line text-dim">{t.detail}</p>
              )}
              {t.action && (
                <button
                  type="button"
                  className="mt-1.5 text-sm font-medium text-accent-fg hover:underline"
                  onClick={() => {
                    t.action?.run();
                    dismiss(t.id);
                  }}
                >
                  {t.action.label}
                </button>
              )}
            </div>
            <button
              type="button"
              aria-label="Dismiss"
              className="-mt-0.5 -mr-0.5 grid size-5 shrink-0 place-items-center rounded-sm text-faint hover:bg-hover hover:text-ink"
              onClick={() => dismiss(t.id)}
            >
              <X className="size-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}

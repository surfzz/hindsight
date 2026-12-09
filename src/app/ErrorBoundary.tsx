import { Component, type ReactNode } from "react";
import { finishLoading } from "./splash";

export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch() {
    // Shows the window and takes the loading screen away, so the message is seen.
    finishLoading();
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="flex h-full flex-col items-center justify-center gap-4 p-10 text-center" data-tauri-drag-region>
        <p className="text-xl font-semibold">The interface ran into a problem</p>
        <p className="max-w-lg text-sm text-dim">
          Recording is not affected, and your projects are saved. Reload to continue.
        </p>
        <pre className="max-w-xl overflow-auto rounded-lg border border-line bg-card p-3 text-left text-xs text-faint select-text">
          {error.message}
        </pre>
        <button
          type="button"
          className="h-9 rounded-md bg-accent px-4 font-medium text-accent-ink"
          onClick={() => window.location.reload()}
        >
          Reload
        </button>
      </div>
    );
  }
}

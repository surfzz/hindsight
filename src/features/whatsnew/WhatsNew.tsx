import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { create } from "zustand";
import { useApp } from "@/app/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { api } from "@/lib/api";
import { type Release, unseen, upTo } from "./notes";

const useWhatsNew = create<{ releases: Release[] | null }>(() => ({ releases: null }));

/** Opens "What's new" by hand, for example from Settings > About. */
export function showWhatsNew(version: string) {
  const releases = upTo(version).slice(0, 3);
  if (releases.length > 0) useWhatsNew.setState({ releases });
}

/** Shows what changed, once, on the first start after an update. */
export function WhatsNew() {
  const releases = useWhatsNew((s) => s.releases);
  const seen = useApp((s) => s.settings?.seenVersion);
  const { data } = useQuery({ queryKey: ["app-info"], queryFn: api.appInfo });
  const version = data?.version;
  const checked = useRef(false);

  useEffect(() => {
    if (checked.current || seen === undefined || !version) return;
    checked.current = true;
    if (seen === version) return;
    const fresh = unseen(seen, version);
    if (fresh.length > 0) useWhatsNew.setState({ releases: fresh });
    else markSeen(version);
  }, [seen, version]);

  const close = () => {
    useWhatsNew.setState({ releases: null });
    if (version && useApp.getState().settings?.seenVersion !== version) markSeen(version);
  };

  return (
    <Dialog
      open={releases !== null}
      onOpenChange={(open) => !open && close()}
      title="What's new"
      description={version ? `Hindsight ${version}` : undefined}
      className="w-[min(520px,calc(100vw-48px))]"
      footer={
        <Button variant="primary" onClick={close}>
          Got it
        </Button>
      }
    >
      <div className="grid gap-5 pb-1">
        {(releases ?? []).map((r) => (
          <section key={r.version} className="grid gap-3">
            {(releases?.length ?? 0) > 1 && (
              <h3 className="num text-xs font-medium tracking-wide text-faint uppercase">{r.version}</h3>
            )}
            <ul className="grid gap-3">
              {r.items.map((item) => (
                <li key={item.title} className="flex gap-3">
                  <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-accent" />
                  <div>
                    <p className="text-sm font-medium">{item.title}</p>
                    <p className="mt-0.5 text-sm text-dim">{item.text}</p>
                  </div>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </Dialog>
  );
}

function markSeen(version: string) {
  useApp.getState().patchSettings((s) => {
    s.seenVersion = version;
  });
}

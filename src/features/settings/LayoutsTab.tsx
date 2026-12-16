import { Check } from "lucide-react";
import { cn } from "@/lib/cn";
import { LAYOUTS, layoutInfo, type LayoutInfo } from "@/lib/layouts";
import { gradientOf } from "@/lib/theme";
import type { Settings } from "@/lib/types";
import { ACCENTS, THEMES } from "./GeneralTab";
import { Group, Row, Toggle, useSettings } from "./parts";

type Colors = { app: string; panel: string; card: string; accent: string };

/** The user's own theme and accent, for previews of Classic and of layouts with their colours off. */
function themeColors(g: Settings["general"]): Colors {
  const accent = ACCENTS.find((a) => a.value === g.accent)?.color ?? "#4c7dff";
  if (g.theme === "gradient") {
    const grad = gradientOf(g);
    return {
      app: grad.css,
      panel: grad.light ? "rgb(255 255 255 / 0.5)" : "rgb(0 0 0 / 0.45)",
      card: grad.light ? "rgb(0 0 0 / 0.08)" : "rgb(255 255 255 / 0.12)",
      accent,
    };
  }
  const [app, panel, card] = (THEMES.find((t) => t.value === g.theme) ?? THEMES[0]).colors;
  return { app, panel, card, accent };
}

/** A small sketch of the window in a layout: where the page buttons sit, in its colours. */
function Sketch({ layout, colors }: { layout: LayoutInfo; colors: Colors }) {
  const { app, panel, card, accent } = colors;
  const cards = (
    <span className="grid flex-1 grid-cols-3 content-start gap-1 p-1.5">
      <span className="col-span-3 h-4 rounded-[3px]" style={{ background: card, boxShadow: `inset 2px 0 0 ${accent}` }} />
      {[0, 1, 2].map((i) => (
        <span key={i} className="h-4 rounded-[3px]" style={{ background: card }} />
      ))}
    </span>
  );
  if (layout.frame === "rail") {
    return (
      <span className="flex h-20 flex-col" style={{ background: app }}>
        <span className="flex min-h-0 flex-1">
          <span className="flex w-4.5 shrink-0 flex-col items-center gap-1 pt-1">
            <span className="size-1.5 self-center rounded-full" style={{ background: accent }} />
            {[0, 1, 2, 3].map((i) => (
              <span key={i} className="relative h-1.5 w-2.5 rounded-[2px]" style={{ background: i === 0 ? card : undefined }}>
                {i === 0 && (
                  <span className="absolute inset-y-px -left-[3px] w-[1.5px] rounded-r-full" style={{ background: accent }} />
                )}
              </span>
            ))}
          </span>
          <span className="flex flex-1 flex-col">
            <span className="h-2.5 shrink-0" />
            <span className="mr-1 flex flex-1 flex-col overflow-hidden rounded-md" style={{ background: panel }}>
              {cards}
            </span>
          </span>
        </span>
        <span className="h-1.5 shrink-0" />
      </span>
    );
  }
  return (
    <span className="flex h-20 p-1" style={{ background: app }}>
      <span className="relative flex flex-1 flex-col rounded-md pt-2" style={{ background: panel }}>
        <span className="absolute top-0 left-1/2 flex h-2.5 w-2/5 -translate-x-1/2 items-center justify-center rounded-b-md" style={{ background: app }}>
          <span className="h-1 w-2.5 rounded-full" style={{ background: accent }} />
        </span>
        {cards}
      </span>
    </span>
  );
}

export function LayoutsTab() {
  const [s, patch] = useSettings();
  const g = s.general;
  const current = layoutInfo(g.layout);
  const own = g.layoutColors !== false;
  const mine = themeColors(g);
  return (
    <>
      <Group
        title="Layout"
        description="How the window is arranged and styled. Every page, button and setting stays the same in each one, and you can switch back any time."
      >
        <Row label="Layout" stacked hint={`${current.label}: ${current.blurb}`}>
          <div
            className="grid w-full grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-2.5"
            role="radiogroup"
            aria-label="Layout"
          >
            {LAYOUTS.map((l) => {
              const chosen = l.id === current.id;
              const colors = l.swatch && own ? l.swatch : mine;
              return (
                <button
                  key={l.id}
                  type="button"
                  role="radio"
                  aria-checked={chosen}
                  title={l.blurb}
                  onClick={() =>
                    patch((d) => {
                      d.general.layout = l.id;
                    })
                  }
                  className={cn(
                    "overflow-hidden rounded-lg border text-left transition-colors",
                    chosen ? "border-accent-fg" : "border-line hover:border-line-strong",
                  )}
                >
                  <Sketch layout={l} colors={colors} />
                  <span className="flex items-center gap-1.5 px-2.5 py-1.5 text-sm">
                    <span className="min-w-0 flex-1 truncate">{l.label}</span>
                    {chosen && (
                      <span className="flex shrink-0 items-center gap-1 text-xs font-medium text-accent-fg">
                        <Check className="size-3.5" strokeWidth={2.5} />
                        In use
                      </span>
                    )}
                  </span>
                </button>
              );
            })}
          </div>
        </Row>
        <Toggle
          label="Use the layout's own colors"
          hint={
            current.id === "classic"
              ? "Classic always uses your theme and accent color from General."
              : own
                ? `${current.label} brings its own colors. Turn this off to keep your theme and accent color from General.`
                : `${current.label} uses your theme and accent color from General.`
          }
          checked={own}
          disabled={current.id === "classic"}
          onChange={(v) =>
            patch((d) => {
              d.general.layoutColors = v;
            })
          }
        />
      </Group>
    </>
  );
}

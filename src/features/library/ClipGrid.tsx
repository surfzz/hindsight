import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useLayoutEffect, useMemo, useRef, type MouseEvent } from "react";
import { useApp } from "@/app/store";
import { isTyping, useSize } from "@/lib/hooks";
import { layoutMetrics } from "@/lib/layouts";
import type { Clip } from "@/lib/types";
import { ClipCard } from "./ClipCard";

const GAP = 14;
/** The narrowest a card gets at each thumbnail size. */
export const CARD_WIDTH = { small: 168, medium: 222, large: 320 } as const;
export type CardSize = keyof typeof CARD_WIDTH;
// The card's border and inner padding around the thumbnail (per side), and the height of the text
// under it plus the bottom padding and border, come from the layout (layoutMetrics).
/** A group heading, with the room above it. */
const HEADING = 46;
/** Bottom room while the floating selection bar shows: its offset and height, plus 16px. */
const BAR_ROOM = 96;

/** A run of clips under one heading, such as one day or one game. */
export type Section = { key: string; label: string; detail?: string; from: number; count: number };

type Row = { kind: "heading"; section: Section; first: boolean } | { kind: "cards"; from: number; to: number };

/** Where each list was scrolled to, so coming back to the library puts you where you were. */
const scrolls = new Map<string, number>();

export function ClipGrid({
  clips,
  sections,
  size: cardSize = "medium",
  scrollKey,
  selection,
  onOpen,
  onToggle,
  padding = 24,
}: {
  clips: Clip[];
  sections?: Section[];
  size?: CardSize;
  scrollKey?: string;
  selection?: Set<number>;
  onOpen: (clip: Clip) => void;
  onToggle?: (clip: Clip, e: MouseEvent) => void;
  padding?: number;
}) {
  const [outer, size] = useSize<HTMLDivElement>();
  const scroller = useRef<HTMLDivElement>(null);
  const inner = Math.max(0, size.width - padding * 2 - 11);
  const { inset: INSET, caption: CAPTION } = layoutMetrics(useApp((s) => s.settings?.general.layout));
  const min = CARD_WIDTH[cardSize];
  const columns = Math.max(1, Math.floor((inner + GAP) / (min + GAP)));
  const width = (inner - GAP * (columns - 1)) / columns;
  const rowHeight = Math.ceil(((width - INSET * 2) * 9) / 16) + INSET + CAPTION;

  const rows = useMemo(() => {
    const out: Row[] = [];
    const parts: Section[] = sections?.length ? sections : [{ key: "all", label: "", from: 0, count: clips.length }];
    parts.forEach((s, n) => {
      if (sections?.length) out.push({ kind: "heading", section: s, first: n === 0 });
      for (let i = s.from; i < s.from + s.count; i += columns) {
        out.push({ kind: "cards", from: i, to: Math.min(i + columns, s.from + s.count) });
      }
    });
    return out;
  }, [sections, clips.length, columns]);
  // Which row each clip sits in, and each clip's place in the list, for the arrow keys.
  const rowOf = useMemo(() => {
    const out = new Int32Array(clips.length);
    rows.forEach((r, i) => {
      if (r.kind === "cards") for (let c = r.from; c < r.to; c++) out[c] = i;
    });
    return out;
  }, [rows, clips.length]);
  const indexOf = useMemo(() => new Map(clips.map((c, i) => [c.id, i])), [clips]);

  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => {
      const r = rows[i];
      return r.kind === "heading" ? (r.first ? HEADING - 12 : HEADING) : rowHeight + GAP;
    },
    overscan: 2,
    getItemKey: (i) => {
      const r = rows[i];
      return r.kind === "heading" ? `h-${r.section.key}` : `${columns}-${clips[r.from]?.id ?? i}`;
    },
  });
  const key = `${columns}-${rowHeight}-${rows.length}-${sections?.map((s) => `${s.key}:${s.count}`).join(",") ?? ""}`;
  const last = useRef(key);
  if (last.current !== key) {
    last.current = key;
    virtual.measure();
  }

  // Put the list back where it was for this view, once it has a size.
  const restored = useRef<string | undefined>(undefined);
  const ready = size.width > 0 && rows.length > 0;
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || !ready || scrollKey === undefined || restored.current === scrollKey) return;
    restored.current = scrollKey;
    el.scrollTop = scrolls.get(scrollKey) ?? 0;
  }, [ready, scrollKey]);

  const focusClip = (index: number) => {
    const el = scroller.current;
    const clip = clips[index];
    if (!el || !clip) return;
    virtual.scrollToIndex(rowOf[index], { align: "auto" });
    let tries = 0;
    const find = () => {
      const card = el.querySelector<HTMLElement>(`[data-clip="${clip.id}"] [data-open]`);
      if (card) card.focus({ preventScroll: true });
      else if (tries++ < 6) requestAnimationFrame(find);
    };
    requestAnimationFrame(find);
  };
  const keys = useRef({ focusClip, rows, rowOf, indexOf, clips, virtual });
  keys.current = { focusClip, rows, rowOf, indexOf, clips, virtual };

  // Arrow keys move between cards, Home and End jump to the ends. Enter or Space opens the
  // focused card (or picks it while picking several).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || isTyping(e) || useApp.getState().viewer) return;
      if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) return;
      if (document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')) return;
      const k = keys.current;
      if (!k.clips.length) return;
      const el = scroller.current;
      const active = document.activeElement as HTMLElement | null;
      const inside = !!active && !!el?.contains(active);
      if (!inside && active && active !== document.body) return;
      const id = Number(active?.closest<HTMLElement>("[data-clip]")?.dataset.clip);
      const at = k.indexOf.get(id);
      e.preventDefault();
      if (at === undefined) {
        // Nothing focused yet: start from the first card in view.
        const first = k.virtual
          .getVirtualItems()
          .map((v) => k.rows[v.index])
          .find((r) => r.kind === "cards" && (r.from >= 0));
        k.focusClip(first && first.kind === "cards" ? first.from : 0);
        return;
      }
      const end = k.clips.length - 1;
      let next = at;
      if (e.key === "ArrowLeft") next = Math.max(0, at - 1);
      else if (e.key === "ArrowRight") next = Math.min(end, at + 1);
      else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = end;
      else {
        const row = k.rowOf[at];
        const here = k.rows[row];
        const column = here.kind === "cards" ? at - here.from : 0;
        const step = e.key === "ArrowDown" ? 1 : -1;
        let r = row + step;
        while (r >= 0 && r < k.rows.length && k.rows[r].kind !== "cards") r += step;
        const there = k.rows[r];
        if (there?.kind === "cards") next = Math.min(there.from + column, there.to - 1);
        else next = step > 0 ? end : at;
      }
      k.focusClip(next);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // After the viewer closes, the clip you were last looking at is focused and in view.
  useEffect(
    () =>
      useApp.subscribe((s, before) => {
        if (before.viewer && !s.viewer) {
          const at = keys.current.indexOf.get(before.viewer.id);
          if (at !== undefined) keys.current.focusClip(at);
        }
      }),
    [],
  );

  return (
    <div ref={outer} className="h-full min-h-0">
      <div
        ref={scroller}
        className="h-full overflow-y-auto"
        style={{ scrollbarGutter: "stable" }}
        onScroll={(e) => scrollKey !== undefined && scrolls.set(scrollKey, e.currentTarget.scrollTop)}
      >
        <div
          className="relative"
          style={{
            height: virtual.getTotalSize() + 8,
            margin: `4px ${padding}px ${selection?.size ? BAR_ROOM : padding}px`,
          }}
        >
          {size.width > 0 &&
            virtual.getVirtualItems().map((v) => {
              const row = rows[v.index];
              if (row.kind === "heading") {
                return (
                  <div
                    key={v.key}
                    className="absolute inset-x-0 flex items-end gap-2 pb-2.5 pl-0.5"
                    style={{ transform: `translateY(${v.start}px)`, height: v.size }}
                  >
                    <h2 className="truncate text-sm font-semibold">{row.section.label}</h2>
                    {row.section.detail && (
                      <span className="num shrink-0 text-xs text-dim">{row.section.detail}</span>
                    )}
                  </div>
                );
              }
              return (
                <div
                  key={v.key}
                  className="absolute inset-x-0 grid"
                  style={{
                    transform: `translateY(${v.start}px)`,
                    gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
                    gap: GAP,
                    height: rowHeight,
                  }}
                >
                  {clips.slice(row.from, row.to).map((clip) => (
                    <ClipCard
                      key={clip.id}
                      clip={clip}
                      selected={selection?.has(clip.id)}
                      selecting={(selection?.size ?? 0) > 0}
                      onOpen={onOpen}
                      onToggle={onToggle}
                    />
                  ))}
                </div>
              );
            })}
        </div>
      </div>
    </div>
  );
}

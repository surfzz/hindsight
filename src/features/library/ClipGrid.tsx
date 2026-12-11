import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef, type MouseEvent } from "react";
import { useSize } from "@/lib/hooks";
import type { Clip } from "@/lib/types";
import { ClipCard } from "./ClipCard";

const GAP = 14;
const MIN = 222;
/** The card's border and inner padding around the thumbnail, per side. */
const INSET = 7;
/** Height of the text under the thumbnail, plus the bottom padding and border. */
const CAPTION = 76;
/** Bottom room while the floating selection bar shows: its offset and height, plus 16px. */
const BAR_ROOM = 96;

export function ClipGrid({
  clips,
  selection,
  onOpen,
  onToggle,
  padding = 24,
}: {
  clips: Clip[];
  selection?: Set<number>;
  onOpen: (clip: Clip) => void;
  onToggle?: (clip: Clip, e: MouseEvent) => void;
  padding?: number;
}) {
  const [outer, size] = useSize<HTMLDivElement>();
  const scroller = useRef<HTMLDivElement>(null);
  const inner = Math.max(0, size.width - padding * 2 - 11);
  const columns = Math.max(1, Math.floor((inner + GAP) / (MIN + GAP)));
  const width = (inner - GAP * (columns - 1)) / columns;
  const rowHeight = Math.ceil(((width - INSET * 2) * 9) / 16) + INSET + CAPTION;
  const rows = Math.ceil(clips.length / columns);
  const virtual = useVirtualizer({
    count: rows,
    getScrollElement: () => scroller.current,
    estimateSize: () => rowHeight + GAP,
    overscan: 2,
    getItemKey: (i) => `${columns}-${clips[i * columns]?.id ?? i}`,
  });
  const key = `${columns}-${rowHeight}`;
  const last = useRef(key);
  if (last.current !== key) {
    last.current = key;
    virtual.measure();
  }
  return (
    <div ref={outer} className="h-full min-h-0">
      <div ref={scroller} className="h-full overflow-y-auto" style={{ scrollbarGutter: "stable" }}>
        <div
          className="relative"
          style={{
            height: virtual.getTotalSize() + 8,
            margin: `4px ${padding}px ${selection?.size ? BAR_ROOM : padding}px`,
          }}
        >
          {size.width > 0 &&
            virtual.getVirtualItems().map((row) => (
              <div
                key={row.key}
                className="absolute inset-x-0 grid"
                style={{
                  transform: `translateY(${row.start}px)`,
                  gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
                  gap: GAP,
                  height: rowHeight,
                }}
              >
                {clips.slice(row.index * columns, (row.index + 1) * columns).map((clip) => (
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
            ))}
        </div>
      </div>
    </div>
  );
}

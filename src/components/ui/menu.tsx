import { ContextMenu as RContext, DropdownMenu as RMenu } from "radix-ui";
import { Check, ChevronRight } from "lucide-react";
import type { ReactNode, SyntheticEvent } from "react";
import { cn } from "@/lib/cn";
import { Kbd } from "./misc";

export type MenuEntry =
  | {
      label: string;
      icon?: ReactNode;
      shortcut?: string;
      danger?: boolean;
      disabled?: boolean;
      checked?: boolean;
      onSelect: () => void;
    }
  | { label: string; icon?: ReactNode; items: MenuEntry[]; disabled?: boolean }
  | "separator";

const content =
  "z-90 min-w-48 animate-in overflow-hidden rounded-lg border border-line-strong bg-raised p-1 shadow-xl shadow-shade/50";
const row =
  "flex cursor-default items-center gap-2.5 rounded-md px-2 py-1.5 text-sm outline-none data-[disabled]:opacity-40 data-[highlighted]:bg-hover [&_svg]:size-3.5 [&_svg]:shrink-0";

const contained = {
  onClick: (e: SyntheticEvent) => e.stopPropagation(),
  onPointerDown: (e: SyntheticEvent) => e.stopPropagation(),
  onDoubleClick: (e: SyntheticEvent) => e.stopPropagation(),
};

type Parts = typeof RMenu | typeof RContext;

function Entries({ items, parts }: { items: MenuEntry[]; parts: Parts }) {
  const M = parts as typeof RMenu;
  return (
    <>
      {items.map((item, i) => {
        if (item === "separator") {
          return <M.Separator key={i} className="mx-1 my-1 h-px bg-line" />;
        }
        if ("items" in item) {
          return (
            <M.Sub key={i}>
              <M.SubTrigger disabled={item.disabled} className={cn(row, "data-[state=open]:bg-hover")}>
                <span className="text-faint">{item.icon}</span>
                <span className="flex-1">{item.label}</span>
                <ChevronRight className="text-faint" />
              </M.SubTrigger>
              <M.Portal>
                <M.SubContent
                  className={cn(content, "max-h-80 overflow-y-auto")}
                  sideOffset={4}
                  collisionPadding={10}
                  {...contained}
                >
                  <Entries items={item.items} parts={parts} />
                </M.SubContent>
              </M.Portal>
            </M.Sub>
          );
        }
        return (
          <M.Item
            key={i}
            disabled={item.disabled}
            onSelect={item.onSelect}
            className={cn(row, item.danger && "text-rec data-[highlighted]:bg-rec-soft")}
          >
            <span className={item.danger ? undefined : "text-faint"}>
              {item.checked === undefined ? (
                item.icon
              ) : (
                <Check className={cn("text-accent-fg", !item.checked && "opacity-0")} />
              )}
            </span>
            <span className="flex-1">{item.label}</span>
            {item.shortcut && <Kbd>{item.shortcut}</Kbd>}
          </M.Item>
        );
      })}
    </>
  );
}

export function Menu({
  items,
  children,
  align = "end",
}: {
  items: MenuEntry[];
  children: ReactNode;
  align?: "start" | "center" | "end";
}) {
  return (
    <RMenu.Root modal={false}>
      <RMenu.Trigger asChild>{children}</RMenu.Trigger>
      <RMenu.Portal>
        <RMenu.Content
          align={align}
          sideOffset={5}
          collisionPadding={10}
          className={content}
          {...contained}
        >
          <Entries items={items} parts={RMenu} />
        </RMenu.Content>
      </RMenu.Portal>
    </RMenu.Root>
  );
}

export function ContextMenu({ items, children }: { items: MenuEntry[]; children: ReactNode }) {
  return (
    <RContext.Root modal={false}>
      <RContext.Trigger asChild>{children}</RContext.Trigger>
      <RContext.Portal>
        <RContext.Content
          collisionPadding={10}
          className={content}
          {...contained}
        >
          <Entries items={items} parts={RContext} />
        </RContext.Content>
      </RContext.Portal>
    </RContext.Root>
  );
}

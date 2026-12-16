import type { ReactNode } from "react";
import { LoaderCircle } from "lucide-react";
import { cn } from "@/lib/cn";

export function Kbd({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <kbd
      className={cn(
        "num inline-flex h-[18px] items-center rounded-sm border border-line-strong bg-tint/5 px-1.5 text-2xs text-dim",
        className,
      )}
    >
      {children}
    </kbd>
  );
}

/** A placeholder in the shape of something that is still loading. */
export function Skeleton({ className }: { className?: string }) {
  return <div aria-hidden="true" className={cn("skeleton rounded-md", className)} />;
}

export function Spinner({ className }: { className?: string }) {
  return <LoaderCircle className={cn("size-4 animate-spin text-faint", className)} />;
}

export function Badge({
  children,
  tone = "neutral",
  className,
}: {
  children: ReactNode;
  tone?: "neutral" | "accent" | "rec" | "ok" | "warn";
  className?: string;
}) {
  const tones = {
    neutral: "bg-tint/7 text-dim",
    accent: "bg-accent-soft text-accent-fg",
    rec: "bg-rec-soft text-rec",
    ok: "bg-ok/15 text-ok",
    warn: "bg-warn/15 text-warn",
  };
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center gap-1 rounded-sm px-1.5 text-xs font-medium whitespace-nowrap",
        tones[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}

export function EmptyState({
  icon,
  title,
  children,
  action,
}: {
  icon: ReactNode;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="flex h-full min-h-48 animate-fade flex-col items-center justify-center gap-3 px-6 text-center">
      <div className="grid size-12 place-items-center rounded-xl border border-line bg-card text-faint [&_svg]:size-5.5">
        {icon}
      </div>
      <div>
        <p className="font-medium">{title}</p>
        {children && <p className="mx-auto mt-1 max-w-sm text-sm text-balance text-dim">{children}</p>}
      </div>
      {action}
    </div>
  );
}

export function Meter({
  value,
  tone = "accent",
  className,
}: {
  value: number;
  tone?: "accent" | "rec" | "warn" | "ok";
  className?: string;
}) {
  const tones = { accent: "bg-accent-fg", rec: "bg-rec", warn: "bg-warn", ok: "bg-ok" };
  return (
    <div data-l="meter" className={cn("h-1.5 overflow-hidden rounded-full bg-tint/8", className)}>
      <div
        className={cn("h-full rounded-full transition-[width] duration-300", tones[tone])}
        style={{ width: `${Math.min(100, Math.max(0, value * 100))}%` }}
      />
    </div>
  );
}

export function SectionTitle({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="mb-2.5 flex h-7 items-center justify-between gap-3">
      <h2 className="text-base font-semibold">{children}</h2>
      {action}
    </div>
  );
}

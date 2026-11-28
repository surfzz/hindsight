import { Select as RSelect, Slider as RSlider, Switch as RSwitch } from "radix-ui";
import { Check, ChevronDown, Search } from "lucide-react";
import { useEffect, useRef, useState, type InputHTMLAttributes, type ReactNode } from "react";
import { cn } from "@/lib/cn";

export function Switch({
  checked,
  onChange,
  disabled,
  label,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  label: string;
}) {
  return (
    <RSwitch.Root
      checked={checked}
      onCheckedChange={onChange}
      disabled={disabled}
      aria-label={label}
      className="relative h-5 w-9 shrink-0 rounded-full bg-tint/15 transition-colors duration-150 disabled:opacity-40 data-[state=checked]:accent-fill"
    >
      <RSwitch.Thumb className="block size-4 translate-x-0.5 rounded-full bg-white shadow-sm transition-[translate,background-color] duration-150 ease-out data-[state=checked]:translate-x-4.5 data-[state=checked]:bg-accent-ink" />
    </RSwitch.Root>
  );
}

export interface Option<V extends string> {
  value: V;
  label: ReactNode;
  hint?: string;
  disabled?: boolean;
}

export function Select<V extends string>({
  value,
  onChange,
  options,
  label,
  className,
  placeholder,
  disabled,
  icon,
}: {
  value: V;
  onChange: (v: V) => void;
  options: Option<V>[];
  label: string;
  className?: string;
  placeholder?: string;
  disabled?: boolean;
  icon?: ReactNode;
}) {
  return (
    <RSelect.Root value={value} onValueChange={(v) => onChange(v as V)} disabled={disabled}>
      <RSelect.Trigger
        aria-label={label}
        className={cn(
          "inline-flex h-8 min-w-0 items-center gap-2 rounded-md border border-line bg-raised pr-2 pl-2.5 text-sm transition-colors hover:bg-hover disabled:opacity-40 data-[placeholder]:text-faint",
          className,
        )}
      >
        {icon && <span className="shrink-0 text-faint [&_svg]:size-3.5">{icon}</span>}
        <span className="min-w-0 flex-1 truncate text-left">
          <RSelect.Value placeholder={placeholder} />
        </span>
        <RSelect.Icon className="shrink-0 text-faint">
          <ChevronDown className="size-3.5" />
        </RSelect.Icon>
      </RSelect.Trigger>
      <RSelect.Portal>
        <RSelect.Content
          position="popper"
          sideOffset={5}
          collisionPadding={10}
          className="z-90 max-h-[min(22rem,var(--radix-select-content-available-height))] min-w-(--radix-select-trigger-width) animate-in overflow-hidden rounded-lg border border-line-strong bg-raised shadow-xl shadow-shade/50"
        >
          <RSelect.Viewport className="p-1">
            {options.map((o) => (
              <RSelect.Item
                key={o.value}
                value={o.value}
                disabled={o.disabled}
                className="flex cursor-default items-center gap-2 rounded-md py-1.5 pr-2 pl-7 text-sm outline-none data-[disabled]:opacity-40 data-[highlighted]:bg-hover relative"
              >
                <RSelect.ItemIndicator className="absolute left-2 text-accent-fg">
                  <Check className="size-3.5" />
                </RSelect.ItemIndicator>
                <span className="min-w-0 flex-1">
                  <RSelect.ItemText>{o.label}</RSelect.ItemText>
                  {o.hint && <span className="block text-xs text-faint">{o.hint}</span>}
                </span>
              </RSelect.Item>
            ))}
          </RSelect.Viewport>
        </RSelect.Content>
      </RSelect.Portal>
    </RSelect.Root>
  );
}

export function Slider({
  value,
  onChange,
  onCommit,
  min,
  max,
  step,
  label,
  className,
  disabled,
  origin,
}: {
  value: number;
  onChange: (v: number) => void;
  onCommit?: (v: number) => void;
  min: number;
  max: number;
  step: number;
  label: string;
  className?: string;
  disabled?: boolean;
  origin?: number;
}) {
  return (
    <RSlider.Root
      value={[value]}
      onValueChange={([v]) => onChange(v)}
      onValueCommit={([v]) => onCommit?.(v)}
      min={min}
      max={max}
      step={step}
      disabled={disabled}
      onDoubleClick={() => {
        if (origin !== undefined) {
          onChange(origin);
          onCommit?.(origin);
        }
      }}
      className={cn(
        "relative flex h-5 w-full touch-none items-center select-none data-[disabled]:opacity-40",
        className,
      )}
    >
      <RSlider.Track className="relative h-1 grow rounded-full bg-tint/12">
        <RSlider.Range className="absolute h-full rounded-full bg-accent-fg" />
      </RSlider.Track>
      <RSlider.Thumb
        aria-label={label}
        className="block size-3.5 rounded-full bg-white shadow-sm ring-1 shadow-shade/50 ring-black/10 transition-transform hover:scale-110"
      />
    </RSlider.Root>
  );
}

export function Segmented<V extends string | number>({
  value,
  onChange,
  options,
  label,
  className,
  size = "md",
  disabled,
}: {
  value: V;
  onChange: (v: V) => void;
  options: { value: V; label: ReactNode; title?: string; disabled?: boolean }[];
  label: string;
  className?: string;
  size?: "sm" | "md";
  disabled?: boolean;
}) {
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className={cn("inline-flex rounded-md border border-line bg-field p-0.5", className)}
    >
      {options.map((o) => (
        <button
          key={String(o.value)}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          title={o.title}
          disabled={disabled || o.disabled}
          onClick={() => onChange(o.value)}
          className={cn(
            "flex flex-1 items-center justify-center gap-1.5 rounded-sm font-medium whitespace-nowrap transition-colors duration-120 disabled:opacity-35 [&_svg]:size-3.5",
            size === "sm" ? "h-6 px-2 text-xs" : "h-7 px-2.5 text-sm",
            o.value === value ? "bg-chosen text-ink shadow-sm shadow-shade/40" : "text-dim hover:text-ink",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Input({ className, ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      spellCheck={false}
      className={cn(
        "h-8 w-full min-w-0 rounded-md border border-line bg-field px-2.5 text-sm transition-colors placeholder:text-faint hover:border-line-strong focus:border-accent-fg focus:outline-none",
        className,
      )}
      {...props}
    />
  );
}

export function SearchInput({
  value,
  onChange,
  placeholder,
  className,
}: {
  value: string;
  onChange: (v: string) => void;
  placeholder: string;
  className?: string;
}) {
  return (
    <div className={cn("relative", className)}>
      <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
      <Input
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        aria-label={placeholder}
        className="pl-8"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onChange("");
            e.currentTarget.blur();
          }
        }}
      />
    </div>
  );
}

export function NumberInput({
  value,
  onCommit,
  min,
  max,
  step = 1,
  digits = 0,
  suffix,
  label,
  className,
}: {
  value: number;
  onCommit: (v: number) => void;
  min: number;
  max: number;
  step?: number;
  digits?: number;
  suffix?: string;
  label: string;
  className?: string;
}) {
  const [text, setText] = useState(value.toFixed(digits));
  const focused = useRef(false);
  useEffect(() => {
    if (!focused.current) setText(value.toFixed(digits));
  }, [value, digits]);
  const commit = () => {
    focused.current = false;
    const parsed = Number.parseFloat(text.replace(",", "."));
    const next = Number.isFinite(parsed) ? Math.min(max, Math.max(min, parsed)) : value;
    setText(next.toFixed(digits));
    if (next !== value) onCommit(next);
  };
  return (
    <div className={cn("relative", className)}>
      <Input
        aria-label={label}
        inputMode="decimal"
        value={text}
        onFocus={(e) => {
          focused.current = true;
          e.currentTarget.select();
        }}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            const dir = e.key === "ArrowUp" ? 1 : -1;
            const next = Math.min(max, Math.max(min, value + dir * step * (e.shiftKey ? 10 : 1)));
            setText(next.toFixed(digits));
            onCommit(next);
          }
        }}
        className={cn("num text-right", suffix ? "pr-9" : undefined)}
      />
      {suffix && (
        <span className="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 text-xs text-faint">
          {suffix}
        </span>
      )}
    </div>
  );
}

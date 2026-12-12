import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { cn } from "@/lib/cn";
import { Tip } from "./tooltip";

type Variant = "primary" | "secondary" | "ghost" | "danger" | "record";
type Size = "sm" | "md" | "lg";

const variants: Record<Variant, string> = {
  primary: "accent-fill hover:bg-accent-hover active:bg-accent",
  secondary: "bg-raised text-ink border border-line hover:bg-hover active:bg-raised",
  ghost: "text-dim hover:bg-raised hover:text-ink active:bg-hover",
  danger: "bg-rec-soft text-rec hover:bg-rec hover:text-white",
  record: "bg-rec text-white hover:brightness-110 active:brightness-95",
};

const sizes: Record<Size, string> = {
  sm: "h-7 px-2.5 text-sm gap-1.5 rounded-md [&_svg]:size-3.5",
  md: "h-8 px-3 text-sm gap-2 rounded-md [&_svg]:size-4",
  lg: "h-10 px-4 text-base gap-2 rounded-lg [&_svg]:size-4.5",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: Size;
  icon?: ReactNode;
  ref?: Ref<HTMLButtonElement>;
}

export function Button({
  variant = "secondary",
  size = "md",
  icon,
  className,
  children,
  type = "button",
  ...props
}: ButtonProps) {
  return (
    <button
      type={type}
      className={cn(
        "inline-flex shrink-0 items-center justify-center font-medium whitespace-nowrap",
        "transition-[background-color,color,filter,opacity,scale] duration-120 active:scale-[0.97]",
        "disabled:pointer-events-none disabled:opacity-40",
        variants[variant],
        sizes[size],
        className,
      )}
      {...props}
    >
      {icon}
      {children}
    </button>
  );
}

export interface IconButtonProps extends Omit<ButtonProps, "icon"> {
  label: string;
  shortcut?: string;
  active?: boolean;
  side?: "top" | "bottom" | "left" | "right";
}

export function IconButton({
  label,
  shortcut,
  active,
  side,
  size = "md",
  variant = "ghost",
  className,
  ...props
}: IconButtonProps) {
  const box = { sm: "size-7 px-0", md: "size-8 px-0", lg: "size-10 px-0" }[size];
  return (
    <Tip label={label} shortcut={shortcut} side={side}>
      <Button
        aria-label={label}
        aria-pressed={active}
        variant={variant}
        size={size}
        className={cn(box, active && "is-on bg-accent-soft text-accent-fg hover:text-accent-fg", className)}
        {...props}
      />
    </Tip>
  );
}

import { Dialog as RDialog } from "radix-ui";
import { X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { create } from "zustand";
import { cn } from "@/lib/cn";
import { Button, IconButton } from "./button";
import { Input } from "./form";

export function Dialog({
  open,
  onOpenChange,
  title,
  description,
  children,
  footer,
  className,
  bare,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  footer?: ReactNode;
  className?: string;
  bare?: boolean;
}) {
  return (
    <RDialog.Root open={open} onOpenChange={onOpenChange}>
      <RDialog.Portal>
        <RDialog.Overlay className="fixed inset-0 z-50 animate-fade bg-black/65" />
        <RDialog.Content
          aria-describedby={undefined}
          onEscapeKeyDown={(e) => {
            if (document.fullscreenElement) {
              e.preventDefault();
              void document.exitFullscreen();
            }
          }}
          onOpenAutoFocus={(e) => {
            const box = e.currentTarget as HTMLElement;
            if (box.querySelector("input, textarea")) return;
            e.preventDefault();
            box.focus();
          }}
          className={cn(
            "fixed top-1/2 left-1/2 z-60 flex max-h-[calc(100vh-72px)] w-[min(460px,calc(100vw-48px))] -translate-1/2 animate-in flex-col overflow-hidden rounded-xl border border-line-strong bg-panel shadow-2xl shadow-shade/60 focus:outline-none",
            className,
          )}
        >
          {bare ? (
            <>
              <RDialog.Title className="sr-only">{title}</RDialog.Title>
              {children}
            </>
          ) : (
            <>
              <header className="flex items-start gap-3 px-5 pt-4.5 pb-1">
                <div className="min-w-0 flex-1">
                  <RDialog.Title className="text-lg font-semibold">{title}</RDialog.Title>
                  {description && <p className="mt-1 text-sm text-dim">{description}</p>}
                </div>
                <IconButton
                  label="Close"
                  size="sm"
                  className="-mt-0.5 -mr-1.5"
                  onClick={() => onOpenChange(false)}
                >
                  <X />
                </IconButton>
              </header>
              <div className="min-h-0 flex-1 overflow-y-auto px-5 py-3">{children}</div>
              {footer && (
                <footer className="flex items-center justify-end gap-2 border-t border-line px-5 py-3.5">
                  {footer}
                </footer>
              )}
            </>
          )}
        </RDialog.Content>
      </RDialog.Portal>
    </RDialog.Root>
  );
}

interface ConfirmRequest {
  title: string;
  body?: ReactNode;
  confirm: string;
  danger?: boolean;
}

interface PromptRequest {
  title: string;
  label: string;
  value?: string;
  confirm: string;
}

interface Asking {
  confirm: (ConfirmRequest & { resolve: (ok: boolean) => void }) | null;
  prompt: (PromptRequest & { resolve: (value: string | null) => void }) | null;
}

const useAsking = create<Asking>(() => ({ confirm: null, prompt: null }));

export function confirm(request: ConfirmRequest): Promise<boolean> {
  return new Promise((resolve) => useAsking.setState({ confirm: { ...request, resolve } }));
}

export function prompt(request: PromptRequest): Promise<string | null> {
  return new Promise((resolve) => useAsking.setState({ prompt: { ...request, resolve } }));
}

export function DialogHost() {
  const { confirm: c, prompt: p } = useAsking();
  const [text, setText] = useState("");
  useEffect(() => {
    if (p) setText(p.value ?? "");
  }, [p]);
  const answerConfirm = (ok: boolean) => {
    c?.resolve(ok);
    useAsking.setState({ confirm: null });
  };
  const answerPrompt = (value: string | null) => {
    p?.resolve(value);
    useAsking.setState({ prompt: null });
  };
  return (
    <>
      <Dialog
        open={c !== null}
        onOpenChange={(open) => !open && answerConfirm(false)}
        title={c?.title ?? ""}
        footer={
          <>
            <Button onClick={() => answerConfirm(false)}>Cancel</Button>
            <Button
              variant={c?.danger ? "danger" : "primary"}
              onClick={() => answerConfirm(true)}
              autoFocus
            >
              {c?.confirm}
            </Button>
          </>
        }
      >
        <div className="pb-1 text-sm text-dim">{c?.body}</div>
      </Dialog>
      <Dialog
        open={p !== null}
        onOpenChange={(open) => !open && answerPrompt(null)}
        title={p?.title ?? ""}
        footer={
          <>
            <Button onClick={() => answerPrompt(null)}>Cancel</Button>
            <Button
              variant="primary"
              disabled={!text.trim()}
              onClick={() => answerPrompt(text.trim())}
            >
              {p?.confirm}
            </Button>
          </>
        }
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (text.trim()) answerPrompt(text.trim());
          }}
        >
          <label className="block pb-1 text-sm text-dim">
            <span className="mb-1.5 block">{p?.label}</span>
            <Input
              autoFocus
              value={text}
              onChange={(e) => setText(e.target.value)}
              onFocus={(e) => e.currentTarget.select()}
              maxLength={120}
            />
          </label>
        </form>
      </Dialog>
    </>
  );
}

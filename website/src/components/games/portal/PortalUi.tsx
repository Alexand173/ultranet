"use client";

import { AlertTriangle, Check, Circle, Copy, Info, Lock, Loader2, Minus } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import type { StepStatus } from "@/lib/games-portal.types";

/**
 * The portal's small vocabulary, in the site's existing visual language: ink panels, hairline
 * platinum borders, mono labels, one accent.
 *
 * There is no component library here and none is introduced — these are the class strings the `/games`
 * storefront already uses, gathered so a step cannot drift from another step by retyping them.
 */

export function Panel({
  title,
  eyebrow,
  description,
  actions,
  /** The heading level this panel occupies. The step panel is an `h2` under the page's `h1`; panels inside a step
   * are `h3`. Getting this wrong skips a level, which a screen reader announces as a broken outline. */
  level = 3,
  children,
}: {
  title?: string;
  eyebrow?: string;
  description?: ReactNode;
  actions?: ReactNode;
  level?: 2 | 3;
  children: ReactNode;
}) {
  const Heading = level === 2 ? "h2" : "h3";
  return (
    <section className="border border-platinum/10 bg-ink-black/70">
      {(title || eyebrow || actions) && (
        <header className="flex flex-col gap-3 border-b border-platinum/10 px-5 py-4 sm:flex-row sm:items-start sm:justify-between">
          <div className="min-w-0">
            {eyebrow && (
              <p className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">{eyebrow}</p>
            )}
            {title && (
              <Heading className="mt-1 font-space-grotesk text-base font-bold uppercase tracking-[0.08em] text-platinum">
                {title}
              </Heading>
            )}
            {description && <div className="mt-2 max-w-prose text-sm leading-6 text-platinum/70">{description}</div>}
          </div>
          {actions && <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div>}
        </header>
      )}
      <div className="px-5 py-5">{children}</div>
    </section>
  );
}

export function Field({
  label,
  hint,
  error,
  children,
  htmlFor,
}: {
  label: string;
  hint?: ReactNode;
  error?: string | null;
  children: ReactNode;
  htmlFor?: string;
}) {
  return (
    <div className="min-w-0">
      <label htmlFor={htmlFor} className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">
        {label}
      </label>
      <div className="mt-2">{children}</div>
      {hint && !error && <p className="mt-2 text-xs leading-5 text-platinum-muted">{hint}</p>}
      {error && (
        <p role="alert" className="mt-2 text-xs leading-5 text-amber-300">
          {error}
        </p>
      )}
    </div>
  );
}

const INPUT_CLASS =
  "w-full border border-platinum/15 bg-ink-black px-3 py-2.5 font-mono text-xs text-platinum placeholder:text-platinum-muted focus:border-cyan-glow focus:outline-none focus-visible:ring-1 focus-visible:ring-cyan-glow disabled:opacity-50";

export function TextInput(props: React.InputHTMLAttributes<HTMLInputElement>) {
  const { className, ...rest } = props;
  return <input {...rest} className={`${INPUT_CLASS} ${className ?? ""}`} />;
}

export function TextArea(props: React.TextareaHTMLAttributes<HTMLTextAreaElement>) {
  const { className, ...rest } = props;
  return <textarea {...rest} className={`${INPUT_CLASS} min-h-24 resize-y leading-5 ${className ?? ""}`} />;
}

export function Select(props: React.SelectHTMLAttributes<HTMLSelectElement>) {
  const { className, children, ...rest } = props;
  return (
    <select {...rest} className={`${INPUT_CLASS} ${className ?? ""}`}>
      {children}
    </select>
  );
}

export function Button({
  variant = "ghost",
  busy = false,
  children,
  className,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "ghost" | "danger";
  busy?: boolean;
}) {
  const base =
    "inline-flex min-h-11 items-center justify-center gap-2 px-4 py-2.5 font-mono text-[10px] font-bold uppercase tracking-[0.14em] transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-cyan-glow focus-visible:ring-offset-2 focus-visible:ring-offset-ink-black disabled:cursor-not-allowed disabled:opacity-50";
  const variants = {
    primary: "border border-cyan-glow bg-cyan-glow text-ink-black hover:bg-cyan-glow/90",
    ghost: "border border-platinum/15 text-platinum-muted hover:border-platinum/40 hover:text-platinum",
    danger: "border border-amber-300/40 text-amber-200 hover:border-amber-300/70",
  } as const;
  return (
    <button {...rest} disabled={rest.disabled || busy} className={`${base} ${variants[variant]} ${className ?? ""}`}>
      {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />}
      {children}
    </button>
  );
}

const STATUS_STYLES: Record<StepStatus, { icon: typeof Check; className: string; label: string }> = {
  complete: { icon: Check, className: "text-cyan-glow", label: "Done" },
  pending: { icon: Circle, className: "text-platinum/70", label: "Next" },
  blocked: { icon: Lock, className: "text-amber-300", label: "Blocked" },
  failed: { icon: AlertTriangle, className: "text-amber-300", label: "Refused" },
  reference: { icon: Minus, className: "text-platinum-muted", label: "Reference" },
};

export function StatusGlyph({ status }: { status: StepStatus }) {
  const style = STATUS_STYLES[status];
  const Icon = style.icon;
  return <Icon className={`h-3.5 w-3.5 shrink-0 ${style.className}`} aria-hidden="true" />;
}

export function StatusLabel({ status }: { status: StepStatus }) {
  const style = STATUS_STYLES[status];
  return (
    <span className={`font-mono text-[10px] uppercase tracking-[0.14em] ${style.className}`}>{style.label}</span>
  );
}

export function Callout({
  tone = "info",
  title,
  children,
}: {
  tone?: "info" | "warning" | "error";
  title: string;
  children?: ReactNode;
}) {
  const tones = {
    info: "border-platinum/15 bg-platinum/[0.03]",
    warning: "border-amber-400/30 bg-amber-400/[0.06]",
    error: "border-amber-300/40 bg-amber-300/[0.08]",
  } as const;
  const toneClass = tone === "info" ? "text-platinum-muted" : "text-amber-300";
  const Icon = tone === "info" ? Info : AlertTriangle;
  return (
    <div className={`border px-4 py-3 ${tones[tone]}`}>
      <p className={`flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.16em] ${toneClass}`}>
        <Icon className="h-3.5 w-3.5" aria-hidden="true" />
        {title}
      </p>
      {children && <div className="mt-2 text-sm leading-6 text-platinum/70">{children}</div>}
    </div>
  );
}

/** A copy control that only ever says "copied" after the clipboard confirmed it. */
export function CopyButton({ value, label = "Copy" }: { value: string; label?: string }) {
  const [state, setState] = useState<"idle" | "copied" | "error">("idle");
  const handle = async () => {
    try {
      if (!navigator.clipboard) throw new Error("clipboard unavailable");
      await navigator.clipboard.writeText(value);
      setState("copied");
    } catch {
      setState("error");
    }
  };
  const Icon = state === "copied" ? Check : state === "error" ? AlertTriangle : Copy;
  return (
    <button
      type="button"
      onClick={() => void handle()}
      className="inline-flex min-h-9 items-center gap-2 border border-platinum/15 px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted transition-colors hover:border-cyan-glow/60 hover:text-cyan-glow focus:outline-none focus-visible:ring-2 focus-visible:ring-cyan-glow focus-visible:ring-offset-2 focus-visible:ring-offset-ink-black"
      aria-label={`${label} to the clipboard`}
    >
      <Icon className="h-3.5 w-3.5" aria-hidden="true" />
      {state === "copied" ? "Copied" : state === "error" ? "Copy failed" : label}
    </button>
  );
}

export function CodeBlock({ code, caption }: { code: string; caption?: string }) {
  return (
    <figure className="min-w-0">
      <div className="relative border border-platinum/10 bg-ink-black">
        <div className="flex items-center justify-between gap-3 border-b border-platinum/10 px-3 py-2">
          <figcaption className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
            {caption ?? "shell"}
          </figcaption>
          <CopyButton value={code} />
        </div>
        <pre className="overflow-x-auto px-3 py-3 font-mono text-[11px] leading-5 text-platinum/70">
          <code>{code}</code>
        </pre>
      </div>
    </figure>
  );
}

export function KeyValue({ items }: { items: Array<{ label: string; value: ReactNode; copy?: string }> }) {
  return (
    <dl className="grid gap-x-6 gap-y-3 sm:grid-cols-2">
      {items.map((item) => (
        <div key={item.label} className="min-w-0">
          <dt className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">{item.label}</dt>
          <dd className="mt-1 flex min-w-0 items-center gap-2">
            <span className="min-w-0 break-all font-mono text-xs text-platinum/85">{item.value}</span>
            {item.copy && <CopyButton value={item.copy} label="Copy" />}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export function EmptyState({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="border border-dashed border-platinum/20 px-6 py-10 text-center">
      <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">{title}</p>
      {children && <p className="mx-auto mt-3 max-w-md text-sm leading-6 text-platinum/70">{children}</p>}
    </div>
  );
}

/** A refusal, in the service's words, with the code kept so a developer can quote it. */
export function RefusalNotice({ message, code }: { message: string; code: string }) {
  const id = useId();
  return (
    <div role="alert" aria-describedby={id} className="border border-amber-300/40 bg-amber-300/[0.08] px-4 py-3">
      <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-amber-300">Refused · {code}</p>
      <p id={id} className="mt-1 break-words text-sm leading-6 text-platinum/85">
        {message}
      </p>
    </div>
  );
}

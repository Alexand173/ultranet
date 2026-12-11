"use client";

import { consentLabel } from "@/lib/consent";
import { useConsent } from "./ConsentProvider";

/**
 * The way back in.
 *
 * The banner can be dismissed without a choice and is out of the document once a
 * choice exists, so there has to be a permanent, keyboard-reachable control that
 * opens it again — otherwise "withdraw your consent" would be a claim with no
 * route to it. It is a strip after the page content rather than a floating
 * button because the bottom corners are already taken (wallet pill at
 * bottom-left, GlobalCoin at bottom-right) and the top row is a fixed 80px nav.
 */
export default function ConsentSettingsBar() {
  const { choice, ready, openSettings } = useConsent();

  // Nothing until the stored value has been read, so the label never shows a
  // state the visitor did not pick while hydrating.
  if (!ready) return null;

  return (
    <aside
      aria-label="Privacy settings"
      className="border-t border-platinum/10 bg-ink-black"
    >
      <div className="mx-auto flex max-w-7xl flex-col gap-3 px-6 py-4 sm:flex-row sm:items-center sm:justify-between">
        <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">
          Privacy // Analytics:{" "}
          <span className="text-platinum">{consentLabel(choice)}</span>
        </p>
        <button
          type="button"
          onClick={openSettings}
          className="inline-flex min-h-11 items-center justify-center self-start border border-platinum/30 px-4 font-mono text-[10px] font-bold uppercase tracking-[0.16em] text-platinum transition-colors hover:border-cyan-glow hover:text-cyan-glow focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-cyan-glow focus-visible:ring-offset-2 focus-visible:ring-offset-ink-black sm:self-auto"
        >
          Change consent
        </button>
      </div>
    </aside>
  );
}

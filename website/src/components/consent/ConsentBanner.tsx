"use client";

import { useEffect, useRef } from "react";
import { cn } from "@/lib/utils";
import { useConsent } from "./ConsentProvider";

/**
 * Non-modal on purpose.
 *
 * A dialog with a focus trap would take the document's first focusable element
 * away from the skip link, which `layout.tsx` treats as a rule. This is a region
 * instead: it sits at the bottom, it is reachable by tab, and it never traps the
 * visitor. Escape closes it without recording a choice, and the privacy bar at
 * the end of the page keeps a way back in.
 */
export default function ConsentBanner() {
  const { choice, ready, bannerOpen, decide, dismissBanner } = useConsent();
  const headingRef = useRef<HTMLParagraphElement>(null);

  const visible = ready && (bannerOpen || choice === null);
  // Only a banner the visitor asked for takes focus; on first load it must not
  // move focus away from where the browser put it.
  const openedByUser = bannerOpen;

  useEffect(() => {
    if (visible && openedByUser) headingRef.current?.focus();
  }, [visible, openedByUser]);

  useEffect(() => {
    if (!visible) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") dismissBanner();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [visible, dismissBanner]);

  if (!visible) return null;

  // Both buttons carry the same classes: neither is the filled primary, so
  // rejecting is neither hidden nor a smaller target than accepting.
  const actionClass = cn(
    "inline-flex min-h-11 items-center justify-center border border-platinum/40 px-5",
    "font-mono text-[11px] font-bold uppercase tracking-[0.16em] text-platinum",
    "transition-colors hover:border-cyan-glow hover:text-cyan-glow",
    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-cyan-glow",
    "focus-visible:ring-offset-2 focus-visible:ring-offset-ink-black",
  );

  return (
    <div
      role="region"
      aria-labelledby="consent-heading"
      aria-describedby="consent-detail"
      className="fixed inset-x-0 bottom-0 z-[97] border-t border-cyan-glow/40 bg-ink-black/95 backdrop-blur-md"
    >
      <div className="mx-auto flex max-w-7xl flex-col gap-5 px-6 py-5 md:flex-row md:items-start md:justify-between md:gap-10">
        <div className="min-w-0">
          <p
            ref={headingRef}
            id="consent-heading"
            tabIndex={-1}
            className="font-mono text-[11px] font-bold uppercase tracking-[0.2em] text-cyan-glow focus:outline-none"
          >
            Analytics consent
          </p>
          <p
            id="consent-detail"
            className="mt-2 max-w-2xl text-xs leading-relaxed text-platinum-muted"
          >
            Google Analytics 4 is off and its container is not loaded. Accepting loads it: GA4
            sets <code className="font-mono text-[11px] text-platinum">_ga</code> cookies and
            records page views. Rejecting leaves it off. Advertising and personalisation signals
            stay denied either way. The choice can be changed from the privacy bar at the end of
            every page.
          </p>
          {choice !== null && (
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-platinum/50">
              Current: {choice === "granted" ? "analytics on" : "analytics off"}
            </p>
          )}
        </div>

        <div className="flex shrink-0 flex-col gap-3 sm:flex-row">
          <button type="button" className={actionClass} onClick={() => decide("denied")}>
            Reject analytics
          </button>
          <button type="button" className={actionClass} onClick={() => decide("granted")}>
            Accept analytics
          </button>
        </div>
      </div>
    </div>
  );
}

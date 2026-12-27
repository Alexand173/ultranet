import type { Metadata } from "next";
import { Suspense } from "react";
import DevelopersPortal from "@/components/games/portal/DevelopersPortal";

export const metadata: Metadata = {
  title: "Developer Portal | UltraNet games",
  description:
    "Publish a game on UltraNet in thirteen steps: connect the browser-held wallet, choose the AppChain you own, register the listing, declare hosting and ULTRA usage, submit a verifier, publish, fund the reward pool and monitor. Every change is signed in your browser by the chain owner.",
};

/**
 * The portal is a client workflow because every change is signed in the browser, and it reads the current step
 * from the query string so a reload keeps the developer where they were. `useSearchParams` needs a Suspense
 * boundary; the fallback is the same shell with nothing loaded, not a spinner that hides a layout shift.
 */
export default function GamesDevelopersPage() {
  return (
    <Suspense
      fallback={
        <main id="main-content" tabIndex={-1} className="mx-auto w-full max-w-7xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
          <p className="font-mono text-[11px] uppercase tracking-[0.28em] text-cyan-glow">APPS_// DEVELOPER PORTAL</p>
          <h1 className="mt-3 font-space-grotesk text-4xl font-bold uppercase tracking-tight text-platinum sm:text-5xl">
            Publish a game on UltraNet
          </h1>
          <p className="mt-4 max-w-3xl text-base leading-7 text-platinum/70">Loading the thirteen steps.</p>
        </main>
      }
    >
      <DevelopersPortal />
    </Suspense>
  );
}

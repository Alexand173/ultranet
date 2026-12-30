"use client";

import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useCallback, useMemo } from "react";
import Link from "next/link";
import { ArrowLeft, LockKeyhole } from "lucide-react";
import { PortalProvider, usePortal } from "@/components/games/portal/portal-context";
import { Panel, StatusGlyph, StatusLabel } from "@/components/games/portal/PortalUi";
import IdentitySteps from "@/components/games/portal/steps/IdentitySteps";
import CatalogSteps from "@/components/games/portal/steps/CatalogSteps";
import PoolStep from "@/components/games/portal/steps/PoolStep";
import ReferenceSteps from "@/components/games/portal/steps/ReferenceSteps";
import VerifierSteps from "@/components/games/portal/steps/VerifierSteps";
import MonitorStep from "@/components/games/portal/steps/MonitorStep";
import { mergePortalQuery } from "@/lib/games-portal";
import {
  ACTION_STEP_COUNT,
  completedActionCount,
  PORTAL_STEPS,
  stepById,
  stepStates,
  type PortalStepId,
  type StepState,
} from "@/lib/games-portal.types";

/**
 * The developer portal shell: thirteen steps, one panel at a time, and a navigation rail that says where you are and
 * what is stopping you.
 *
 * The step lives in the query string (`?step=hosting&chain=1&game=…`), so a reload keeps the developer where they
 * were, the back button works, and a link can be sent to a colleague. Nothing about *progress* is in the URL:
 * that comes from the service on every load, which is why a refresh can never make a refused change look done.
 */

const STEP_IDS: readonly PortalStepId[] = PORTAL_STEPS.map((step) => step.id);

function isStepId(value: string | null): value is PortalStepId {
  return value !== null && (STEP_IDS as readonly string[]).includes(value);
}

function readChainParam(value: string | null): number | null {
  if (!value) return null;
  const parsed = Number(value);
  return Number.isInteger(parsed) && parsed > 0 ? parsed : null;
}

export default function DevelopersPortal() {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();

  const stepParam = searchParams.get("step");
  const step: PortalStepId = isStepId(stepParam) ? stepParam : "wallet";
  const chainParam = readChainParam(searchParams.get("chain"));
  const gameParam = searchParams.get("game");

  const replaceParams = useCallback(
    (updates: Record<string, string | null>) => {
      // The URL is the source of truth, read at the moment of writing: two updates in one tick must build on
      // each other, not both on the snapshot this render captured.
      const current = typeof window === "undefined" ? searchParams.toString() : window.location.search;
      const query = mergePortalQuery(current, updates);
      router.replace(query ? `${pathname}?${query}` : pathname, { scroll: false });
    },
    [pathname, router, searchParams],
  );

  const onChainSelected = useCallback(
    (chainId: number | null) => replaceParams({ chain: chainId === null ? null : String(chainId), game: null }),
    [replaceParams],
  );

  const onGameSelected = useCallback(
    // A game belongs to one chain, so when a game is adopted its chain is written with it: a deep link to a game
    // is not a link to a game whose chain the page has forgotten. Clearing the game (no `chainId` argument)
    // leaves the chain alone — selecting a chain clears its game, and that must not clear the chain too.
    (gameId: string | null, chainId?: number | null) => {
      const updates: Record<string, string | null> = { game: gameId };
      if (chainId !== undefined) updates.chain = chainId === null ? null : String(chainId);
      replaceParams(updates);
    },
    [replaceParams],
  );

  const onSelectStep = useCallback(
    (next: PortalStepId) => replaceParams({ step: next }),
    [replaceParams],
  );

  return (
    <PortalProvider
      initialChainId={chainParam}
      initialGameId={gameParam}
      onChainSelected={onChainSelected}
      onGameSelected={onGameSelected}
    >
      <PortalBody step={step} onSelectStep={onSelectStep} />
    </PortalProvider>
  );
}

function PortalBody({ step, onSelectStep }: { step: PortalStepId; onSelectStep: (step: PortalStepId) => void }) {
  const portal = usePortal();

  const facts = useMemo(
    () => ({
      sessionLive: portal.phase === "live",
      sessionExpired: portal.phase === "expired",
      walletAddress: portal.walletAddress,
      chainSelected: portal.chainId !== null,
      ownsChain: portal.ownsChain,
      game: portal.game,
      configured: portal.configured,
      verifier: portal.verifier,
      published: portal.game !== null && portal.game.publishedAt !== null,
      // Read, not remembered: a claim that was refused leaves the pool at whatever the service still holds, and
      // a pool this page could not read reports `null` rather than "nothing funded".
      poolFunded: portal.pool === null ? null : portal.pool.funded > 0,
      catalogUnreadable: portal.catalogError !== null && portal.game === null,
    }),
    [
      portal.catalogError,
      portal.chainId,
      portal.configured,
      portal.game,
      portal.ownsChain,
      portal.phase,
      portal.pool,
      portal.verifier,
      portal.walletAddress,
    ],
  );

  const states = useMemo(() => stepStates(facts), [facts]);
  const done = completedActionCount(states);
  const definition = stepById(step);
  const state = states[step];

  return (
    <main id="main-content" tabIndex={-1} className="mx-auto w-full max-w-7xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      <Link
        href="/games"
        className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow"
      >
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" /> All games
      </Link>

      <header className="mt-6 border-b border-platinum/10 pb-8">
        <p className="font-mono text-[11px] uppercase tracking-[0.28em] text-cyan-glow">APPS_// DEVELOPER PORTAL</p>
        <h1 className="mt-3 font-space-grotesk text-4xl font-bold uppercase tracking-tight text-platinum sm:text-5xl">
          Publish a game on UltraNet
        </h1>
        <p className="mt-4 max-w-3xl text-base leading-7 text-platinum/70">
          Thirteen steps, from the key in your browser to a listing players can see and a pool that pays for it.
          Every change to a game is signed here, by the key that owns its AppChain, and checked against the ledger
          by the service. UltraNet never holds your key and never signs for you.
        </p>
        <div className="mt-5 flex flex-wrap items-center gap-x-6 gap-y-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
          <span>
            Actions complete: {done} of {ACTION_STEP_COUNT}
          </span>
          <span>
            Step {definition.number} of {PORTAL_STEPS.length}
          </span>
          <span className="inline-flex items-center gap-2">
            <LockKeyhole className="h-3 w-3" aria-hidden="true" /> Key stays in this browser
          </span>
        </div>
      </header>

      <div className="mt-8 grid gap-8 lg:grid-cols-[19rem_minmax(0,1fr)] lg:gap-10">
        <nav aria-label="Developer portal steps" className="lg:sticky lg:top-24 lg:self-start">
          <ol className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:flex lg:flex-col lg:gap-1">
            {PORTAL_STEPS.map((entry) => (
              <li key={entry.id} className="min-w-0">
                <StepNavItem
                  number={entry.number}
                  title={entry.title}
                  status={states[entry.id]}
                  active={entry.id === step}
                  onSelect={() => onSelectStep(entry.id)}
                />
              </li>
            ))}
          </ol>
        </nav>

        <div className="min-w-0">
          <Panel
            level={2}
            eyebrow={`Step ${definition.number} of ${PORTAL_STEPS.length}`}
            title={definition.title}
            description={definition.purpose}
            actions={
              <span className="flex items-center gap-2">
                <StatusGlyph status={state.status} />
                <StatusLabel status={state.status} />
              </span>
            }
          >
            <p className="text-sm leading-6 text-platinum/70">{state.reason}</p>
          </Panel>

          <div className="mt-6">
            <StepBody step={step} />
          </div>
        </div>
      </div>
    </main>
  );
}

function StepNavItem({
  number,
  title,
  status,
  active,
  onSelect,
}: {
  number: number;
  title: string;
  status: StepState;
  active: boolean;
  onSelect: () => void;
}) {
  const classes = active
    ? "border-cyan-glow bg-cyan-glow/10 text-cyan-glow"
    : "border-platinum/10 text-platinum-muted hover:border-platinum/30 hover:text-platinum";
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={active ? "step" : undefined}
      className={`flex w-full items-center gap-2 border px-2.5 py-2 text-left transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-cyan-glow ${classes}`}
    >
      <span className="font-mono text-[10px] tabular-nums opacity-70">{String(number).padStart(2, "0")}</span>
      <span className="min-w-0 flex-1 truncate font-mono text-[10px] uppercase tracking-[0.12em]">{title}</span>
      <StatusGlyph status={status.status} />
    </button>
  );
}

function StepBody({ step }: { step: PortalStepId }) {
  switch (step) {
    case "wallet":
    case "chain":
      return <IdentitySteps step={step} />;
    case "game":
    case "hosting":
    case "token":
    case "publish":
      return <CatalogSteps step={step} />;
    case "pool":
      return <PoolStep />;
    case "sdk":
    case "events":
    case "anchoring":
      return <ReferenceSteps step={step} />;
    case "verifier":
    case "tests":
      return <VerifierSteps step={step} />;
    case "monitor":
      return <MonitorStep />;
    default:
      return null;
  }
}

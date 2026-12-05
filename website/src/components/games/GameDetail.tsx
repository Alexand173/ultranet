"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Cpu,
  ExternalLink,
  Server,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import GameCover from "@/components/games/GameCover";
import {
  GamesRequestError,
  catalogEconomicsSummary,
  endpointLaunchable,
  endpointStatusLabel,
  fetchGame,
  formatPublishedDate,
} from "@/lib/games";
import type { GameEconomics, GameSummary } from "@/lib/games.types";

type DetailState =
  | { kind: "loading" }
  | { kind: "live"; game: GameSummary; economics: GameEconomics }
  | { kind: "missing" }
  | { kind: "unavailable" };

interface GameDetailProps {
  gameId: string;
}

function formatObserved(at: number): string {
  return new Date(at * 1000).toLocaleString("en-GB", {
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function observedBy(source: GameSummary["endpointSource"]): string {
  return source === "announcement"
    ? "reported by its owner"
    : source === "probe"
      ? "checked by UltraNet"
      : "source not recorded";
}

function hostOf(endpoint: string): string {
  try {
    return new URL(endpoint).host;
  } catch {
    return "the owner's server";
  }
}

export default function GameDetail({ gameId }: GameDetailProps) {
  const [state, setState] = useState<DetailState>({ kind: "loading" });

  useEffect(() => {
    let mounted = true;
    const controller = new AbortController();
    const load = async () => {
      try {
        const { game, economics } = await fetchGame(gameId, controller.signal);
        if (mounted) setState({ kind: "live", game, economics });
      } catch (error) {
        if (!mounted) return;
        // The service answers 404 for a game that is not published or has been disabled, so a missing game
        // and a withdrawn game look the same to a player — which is the point.
        const status = error instanceof GamesRequestError ? error.status : 0;
        setState({ kind: status === 404 ? "missing" : "unavailable" });
      }
    };
    void load();
    return () => {
      mounted = false;
      controller.abort();
    };
  }, [gameId]);

  if (state.kind === "loading") {
    return (
      <div
        className="mx-auto w-full max-w-6xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28"
        aria-busy="true"
        aria-live="polite"
      >
        <p className="sr-only">Loading this game.</p>
        <div className="aspect-[21/9] w-full animate-pulse border border-platinum/10 bg-platinum/[0.03]" />
        <div className="mt-6 h-32 animate-pulse border border-platinum/10 bg-platinum/[0.02]" />
      </div>
    );
  }

  if (state.kind === "missing" || state.kind === "unavailable") {
    return (
      <div className="mx-auto w-full max-w-3xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
        <Link
          href="/games"
          className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow"
        >
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" /> All games
        </Link>
        <div role="status" className="mt-8 border border-dashed border-platinum/20 px-6 py-14 text-center">
          <AlertTriangle className="mx-auto h-8 w-8 text-platinum-muted" aria-hidden="true" />
          <h1 className="mt-4 font-space-grotesk text-2xl font-bold uppercase tracking-[0.1em] text-platinum">
            {state.kind === "missing" ? "No such game" : "Catalog unavailable"}
          </h1>
          <p className="mx-auto mt-3 max-w-md text-sm leading-6 text-platinum/70">
            {state.kind === "missing"
              ? "This game is not published, or its owner has withdrawn it. Unpublished games have no page."
              : "The games service did not answer, so this page cannot say whether the game is still offered."}
          </p>
        </div>
      </div>
    );
  }

  const { game, economics } = state;
  const ownerHosted = game.hosting === "owner_hosted";
  const HostingIcon = ownerHosted ? Server : Cpu;
  const launchable = endpointLaunchable(game.endpointStatus);
  const observed = game.endpointCheckedAt;
  const statusTone =
    game.endpointStatus === "healthy"
      ? "text-cyan-glow"
      : game.endpointStatus === "unknown"
        ? "text-platinum/75"
        : "text-amber-300";
  const statusDot =
    game.endpointStatus === "healthy"
      ? "bg-cyan-glow"
      : game.endpointStatus === "unknown"
        ? "bg-platinum/40"
        : "bg-amber-300";

  return (
    <div className="mx-auto w-full max-w-6xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      <Link
        href="/games"
        className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow"
      >
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" /> All games
      </Link>

      {/* Artwork first: the page's one large object, with the title in a plate over it. */}
      <div className="relative mt-4 border border-platinum/10">
        <GameCover game={game} size="hero" className="aspect-[16/9] w-full sm:aspect-[21/9]" />
        <div className="relative -mt-px border-t border-platinum/10 bg-ink-black p-5 sm:absolute sm:inset-x-0 sm:bottom-0 sm:border-t-0 sm:bg-gradient-to-t sm:from-ink-black sm:via-ink-black/90 sm:to-transparent sm:p-6">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[10px] uppercase tracking-[0.16em]">
            <span className="text-cyan-glow">{game.categoryLabel}</span>
            {game.chainId !== null ? (
              <span className="text-platinum-muted">AppChain #{game.chainId}</span>
            ) : null}
            <span className="text-platinum-muted">Published {formatPublishedDate(game.publishedAt)}</span>
          </div>
          <h1 className="mt-2 font-space-grotesk text-4xl font-bold uppercase leading-none tracking-tight text-platinum sm:text-5xl">
            {game.name}
          </h1>
        </div>
      </div>

      {/* Availability: where it runs, whether that server answered, and the one action that leaves the site. */}
      <section
        aria-labelledby="game-availability"
        className="mt-4 flex flex-col gap-4 border border-platinum/10 bg-ink-black px-5 py-4 lg:flex-row lg:items-center lg:justify-between"
      >
        <h2 id="game-availability" className="sr-only">
          Availability
        </h2>
        <div className="flex flex-wrap items-center gap-x-5 gap-y-2 font-mono text-[11px]">
          <span className="flex items-center gap-2 text-platinum/85">
            <HostingIcon className="h-4 w-4 text-cyan-glow/60" aria-hidden="true" />
            {game.hostingLabel}
          </span>
          {ownerHosted ? (
            game.endpoint ? (
              <span className="flex flex-wrap items-center gap-2">
                <span aria-hidden="true" className={`inline-block h-1.5 w-1.5 ${statusDot}`} />
                <span className="text-platinum-muted">Server</span>
                <span className={statusTone}>{endpointStatusLabel(game.endpointStatus)}</span>
                {observed !== null ? (
                  <span className="text-platinum-muted">
                    {observedBy(game.endpointSource)}, {formatObserved(observed)}
                  </span>
                ) : null}
              </span>
            ) : (
              // Owner-hosted, but the endpoint this client was given is not one a player can be sent to.
              // Reporting the other hosting model here would be a statement about where the game runs.
              <span className="text-platinum-muted">endpoint not usable</span>
            )
          ) : game.hosting === "ultranet_hosted" ? (
            <span className="text-platinum-muted">runtime not open in this build</span>
          ) : (
            <span className="text-platinum-muted">hosting not reported</span>
          )}
          <span className="flex items-center gap-1.5 text-platinum/75">
            {game.resultsVerified ? (
              <ShieldCheck className="h-3.5 w-3.5 text-cyan-glow/70" aria-hidden="true" />
            ) : (
              <ShieldAlert className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            {game.resultsVerified ? "results verified" : "results not verified"}
          </span>
        </div>

        {ownerHosted ? (
          game.endpoint ? (
            launchable ? (
              <a
                href={game.endpoint}
                target="_blank"
                rel="noopener noreferrer nofollow"
                className="inline-flex shrink-0 items-center justify-center gap-2 border border-cyan-glow bg-cyan-glow px-5 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-ink-black transition-opacity hover:opacity-90"
              >
                Launch on {hostOf(game.endpoint)}
                <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
              </a>
            ) : (
              <p role="status" className="max-w-sm text-sm leading-6 text-amber-300/85 lg:text-right">
                {game.endpointStatus === "timeout"
                  ? "No answer within the check's timeout."
                  : game.endpointStatus === "invalid_response"
                    ? "The server answered, but not in the form this catalog reads."
                    : "The owner's server is not answering, so there is nowhere to send a player."}
              </p>
            )
          ) : (
            <p role="status" className="max-w-sm text-sm leading-6 text-amber-300/85 lg:text-right">
              The registered endpoint is not one a player can be sent to, so there is nothing to open.
            </p>
          )
        ) : null}
      </section>

      <div className="mt-6 grid gap-6 lg:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)]">
        <div className="space-y-6">
          <section aria-labelledby="game-about" className="border border-platinum/10 bg-ink-black p-5">
            <h2 id="game-about" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
              About
            </h2>
            <p className="mt-3 text-base leading-7 text-platinum/80">
              {game.description || "The owner has not written a description yet."}
            </p>
          </section>

          <section aria-labelledby="game-hosting" className="border border-platinum/10 bg-ink-black p-5">
            <h2 id="game-hosting" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
              Hosting and launch
            </h2>
            <dl className="mt-3 space-y-3 font-mono text-[12px] leading-5">
              <div className="flex flex-wrap justify-between gap-2">
                <dt className="text-platinum-muted">Hosting model</dt>
                <dd className="text-platinum/85">{game.hostingLabel}</dd>
              </div>
              {ownerHosted ? (
                <>
                  <div className="flex flex-wrap justify-between gap-2">
                    <dt className="text-platinum-muted">Endpoint</dt>
                    <dd className="break-all text-right text-platinum/85">{game.endpoint ?? "not usable by a player"}</dd>
                  </div>
                  <div className="flex flex-wrap justify-between gap-2">
                    <dt className="text-platinum-muted">Last check</dt>
                    <dd className={statusTone}>
                      {observed === null
                        ? "never checked"
                        : `${endpointStatusLabel(game.endpointStatus)} · ${formatObserved(observed)}`}
                    </dd>
                  </div>
                </>
              ) : (
                <div className="flex flex-wrap justify-between gap-2">
                  <dt className="text-platinum-muted">Runtime</dt>
                  <dd className="text-platinum/85">Not open in this build</dd>
                </div>
              )}
              <div className="flex flex-wrap justify-between gap-2">
                <dt className="text-platinum-muted">Platforms</dt>
                <dd className="text-platinum/85">Not specified in the catalog</dd>
              </div>
              <div className="flex flex-wrap justify-between gap-2">
                <dt className="text-platinum-muted">Publisher</dt>
                <dd className="text-platinum/85">
                  <Link
                    href="/games/developers"
                    className="text-cyan-glow/80 underline decoration-dotted underline-offset-4 hover:text-cyan-glow"
                  >
                    not part of the public catalog yet
                  </Link>
                </dd>
              </div>
            </dl>
            {ownerHosted ? (
              <p className="mt-4 text-sm leading-6 text-platinum/60">
                UltraNet lists this game and verifies its results. It does not operate the owner&apos;s server or
                hold its credentials, and a failed check does not withdraw the listing.
              </p>
            ) : null}
          </section>
        </div>

        <div className="space-y-6">
          <section aria-labelledby="game-identity" className="border border-platinum/10 bg-ink-black p-5">
            <h2 id="game-identity" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
              Identity
            </h2>
            <dl className="mt-3 space-y-3 font-mono text-[11px] leading-5">
              <div>
                <dt className="text-platinum-muted">Game id</dt>
                <dd className="mt-1 break-all text-platinum/85">{game.gameId}</dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="text-platinum-muted">AppChain</dt>
                <dd className="text-platinum/85">{game.chainId === null ? "Unavailable" : `#${game.chainId}`}</dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="text-platinum-muted">Published</dt>
                <dd className="text-platinum/85">{formatPublishedDate(game.publishedAt)}</dd>
              </div>
            </dl>
          </section>

          <section aria-labelledby="game-ultra" className="border border-platinum/10 bg-ink-black p-5">
            <h2 id="game-ultra" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
              $ULTRA
            </h2>
            <p className="mt-3 font-space-grotesk text-lg font-bold text-platinum">{game.tokenLabel}</p>
            <p className="mt-2 text-sm leading-6 text-platinum/70">{catalogEconomicsSummary(economics)}</p>
            <p className="mt-3 text-sm leading-6 text-platinum/60">
              A game declares its token model; the deployment decides whether that model is switched on. Nothing
              is charged and nothing is paid until the platform enables the flow.
            </p>
          </section>

          <section aria-labelledby="game-verification" className="border border-platinum/10 bg-ink-black p-5">
            <h2
              id="game-verification"
              className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted"
            >
              Result verification
            </h2>
            <div className="mt-3 flex items-start gap-2">
              {game.resultsVerified ? (
                <>
                  <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-cyan-glow" aria-hidden="true" />
                  <p className="text-sm leading-6 text-platinum/80">
                    An approved deterministic module judges this game&apos;s results. It runs the same way on both
                    hosting models.
                  </p>
                </>
              ) : (
                <>
                  <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" aria-hidden="true" />
                  <p className="text-sm leading-6 text-platinum/80">
                    Not independently verified yet. This game cannot earn ULTRA rewards until its verifier is
                    approved, whichever server it runs on.
                  </p>
                </>
              )}
            </div>
          </section>

          <section aria-labelledby="game-artwork-note" className="border border-dashed border-platinum/15 p-5">
            <h2
              id="game-artwork-note"
              className="flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted"
            >
              <Sparkles className="h-3.5 w-3.5" aria-hidden="true" /> Artwork
            </h2>
            <p className="mt-2 text-sm leading-6 text-platinum/60">
              Drawn by the store from this game&apos;s id and genre. The catalog does not carry an artwork file yet.
            </p>
          </section>
        </div>
      </div>

      <footer className="mt-10 flex flex-wrap items-center justify-between gap-4 border-t border-platinum/10 pt-6">
        <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
          Owner-operated game?{" "}
          <Link
            href="/games/developers"
            className="text-cyan-glow/80 underline decoration-dotted underline-offset-4 hover:text-cyan-glow"
          >
            Read the contract
          </Link>
        </p>
        <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
          Status reflects the games service, not this page.
        </p>
      </footer>
    </div>
  );
}

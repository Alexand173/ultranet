"use client";

import Link from "next/link";
import { Cpu, ExternalLink, Server, ShieldAlert, ShieldCheck } from "lucide-react";
import GameCover from "@/components/games/GameCover";
import { endpointStatusLabel, formatPublishedDate } from "@/lib/games";
import type { GameSummary } from "@/lib/games.types";

interface GameCardProps {
  game: GameSummary;
  /** `shelf` is a card inside a section rail; `grid` is a card in the full catalog. Same fields, same order. */
  variant?: "shelf" | "grid";
}

/**
 * One game, as a store listing.
 *
 * Every line is a field the service returned, in the same order on every card so two listings can be
 * compared without opening them: where it runs, what ULTRA does, whether anything verifies the results, and
 * when it was published. No rating, price, player count or studio is shown, because the catalog carries
 * none — inventing one is the failure this store exists to avoid.
 */
export default function GameCard({ game, variant = "grid" }: GameCardProps) {
  const HostingIcon = game.hosting === "owner_hosted" ? Server : Cpu;
  // The listing's declared scheme is the fallback. A built-in game's runtime is the authority, because a native
  // game is judged by this build's engine and never by a verifier row.
  const verified = game.runtime ? game.runtime.verified : game.resultsVerified;
  const verificationText = game.runtime
    ? game.runtime.verified
      ? game.runtime.verification === "native"
        ? "Verified natively"
        : "Results verified"
      : game.runtime.verification === "native"
        ? "Engine identity differs"
        : "Verifier not approved"
    : game.resultsVerified
      ? "Results verified"
      : "Not independently verified";
  const unreachable =
    game.hosting === "owner_hosted" &&
    (game.endpointStatus === "unavailable" ||
      game.endpointStatus === "timeout" ||
      game.endpointStatus === "invalid_response");

  return (
    <article className="group relative flex h-full flex-col border border-platinum/10 bg-ink-black transition-colors hover:border-cyan-glow/50 focus-within:border-cyan-glow/50">
      <div className="relative">
        <GameCover game={game} size={variant === "shelf" ? "thumb" : "card"} className="aspect-[16/9] w-full" />
        {unreachable ? (
          // The only thing a card may add beyond its fields: the owner's server was asked and did not answer.
          <p className="absolute left-3 top-3 flex items-center gap-1.5 border border-amber-300/40 bg-ink-black/85 px-2 py-1 font-mono text-[10px] uppercase tracking-[0.12em] text-amber-300">
            <span aria-hidden="true" className="inline-block h-1.5 w-1.5 bg-amber-300" />
            {endpointStatusLabel(game.endpointStatus)}
          </p>
        ) : null}
      </div>

      <div className="flex flex-1 flex-col gap-3 px-4 py-3.5">
        <div>
          <p className="font-mono text-[10px] uppercase tracking-[0.18em] text-cyan-glow/70">{game.categoryLabel}</p>
          <h3 className="mt-1.5 font-space-grotesk text-base font-bold leading-snug text-platinum sm:text-lg">
            {/* The card's whole surface is the link target, so it is one tab stop with one label. */}
            <Link
              href={`/games/${game.gameId}`}
              className="after:absolute after:inset-0 after:content-[''] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-cyan-glow"
            >
              <span className="line-clamp-2">{game.name}</span>
            </Link>
          </h3>
        </div>

        {/* Inside a <dl>, each div may hold only dt and dd — so every icon lives inside its dd. */}
        <dl className="mt-auto space-y-1.5 font-mono text-[11px] leading-5">
          <div>
            <dt className="sr-only">Hosting</dt>
            <dd className="flex items-center gap-2 text-platinum-muted">
              <HostingIcon className="h-3.5 w-3.5 shrink-0 text-cyan-glow/50" aria-hidden="true" />
              <span className="truncate">{game.hostingLabel}</span>
              {game.hosting === "owner_hosted" && game.endpoint ? (
                <ExternalLink className="h-3 w-3 shrink-0" aria-label="opens on the owner's own server" />
              ) : null}
            </dd>
          </div>
          <div>
            <dt className="sr-only">ULTRA utility</dt>
            <dd className="flex items-center gap-2">
              <span aria-hidden="true" className="font-mono text-[10px] text-cyan-glow/60">
                $ULTRA
              </span>
              <span
                className={
                  game.token === "none" && !game.runtime?.rewards.enabled
                    ? "truncate text-platinum/60"
                    : "truncate text-platinum/85"
                }
              >
                {game.tokenLabel}
              </span>
            </dd>
          </div>
          <div>
            <dt className="sr-only">Verification</dt>
            <dd className="flex items-center gap-2 text-platinum-muted">
              {verified ? (
                <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-cyan-glow/70" aria-hidden="true" />
              ) : (
                <ShieldAlert className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              )}
              <span className="truncate">{verificationText}</span>
            </dd>
          </div>
        </dl>
      </div>

      <div className="flex items-center justify-between gap-3 border-t border-platinum/10 px-4 py-2.5 font-mono text-[10px] uppercase tracking-[0.1em] text-platinum-muted">
        <span className="truncate">{game.chainId === null ? "APPCHAIN // —" : `APPCHAIN #${game.chainId}`}</span>
        <span className="shrink-0">{formatPublishedDate(game.publishedAt)}</span>
      </div>
    </article>
  );
}

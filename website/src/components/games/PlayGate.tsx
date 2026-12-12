"use client";

import { useCallback, useEffect, useMemo, useState } from "react";
import { useRouter } from "next/navigation";
import { ExternalLink, Loader2, Lock, LockKeyhole, Play } from "lucide-react";
import { useWalletSession } from "@/components/wallet/WalletSessionProvider";
import { providerSigner } from "@/lib/games-admin-signing";
import { internalLaunchPath, launchTarget, lockOfferable, playErrorMessage, playReadiness } from "@/lib/games-play";
import {
  logoutGamesSession,
  requestGamesChallenge,
  sessionEndingReason,
  verifyGamesChallenge,
  type GamesSession,
} from "@/lib/games-session";
import type { GameSummary } from "@/lib/games.types";

/**
 * The one action on a game's page that needs a wallet.
 *
 * The page itself is public: this button is what asks for a signature, and it asks at the moment a player says
 * they want to play, not when they arrive. A refused or cancelled signature leaves the page exactly as it was
 * and never opens the game — the only thing a launch changes is a new tab to the owner's server.
 *
 * The session this creates is the games session (`/api/games/auth/*`), which proves one address and grants no
 * authority over any game. Developer operations are a different page, behind a different set of signed proofs.
 */
export default function PlayGate({ game }: { game: GameSummary }) {
  const router = useRouter();
  const { walletAddress, sessionState, localProvider, lock } = useWalletSession();
  const [session, setSession] = useState<GamesSession | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const signer = useMemo(() => (localProvider ? providerSigner(localProvider) : null), [localProvider]);

  // A locked wallet ends this session too, on the same rule the portal uses: while the key is held the session
  // stands — a signature in flight must be allowed to finish — and the moment it is wiped the token is dropped
  // here and the service is asked to revoke it. Without this, locking and unlocking the same wallet came straight
  // back to "ready" on a token minted before the lock, which is exactly the re-prove a lock exists to force.
  //
  // The revocation is a request, not a guarantee: a lock is a local event and the service is never told about it,
  // so if this call fails the token stays live until its own expiry. Dropping it here is what the page can
  // promise; the hour-long lifetime is what bounds the rest.
  useEffect(() => {
    const reason = sessionEndingReason(session, {
      unlocked: sessionState === "unlocked",
      address: walletAddress,
    });
    if (!session || !reason) return;
    const { token } = session;
    setSession(null);
    // Best effort, as in the portal: the service answers logout the same way whether or not the token was live,
    // so a failure here is nothing to report and must not keep the button saying a session exists.
    void logoutGamesSession(token).catch(() => undefined);
  }, [session, sessionState, walletAddress]);

  const target = launchTarget(game);
  // A built-in game is played on this site, so PLAY changes route instead of opening a tab. The two are kept apart
  // because one is a path on this origin and the other is the owner's URL: opening the wrong one either takes a
  // player off the site for no reason, or asks the router to navigate to an absolute URL.
  const internal = internalLaunchPath(game);
  const readiness = playReadiness(game, session, {
    address: walletAddress,
    unlocked: sessionState === "unlocked",
  });

  const launch = useCallback((url: string) => {
    window.open(url, "_blank", "noopener,noreferrer");
  }, []);

  const play = useCallback(async () => {
    setError(null);
    if (readiness.kind === "blocked") {
      setError(readiness.reason);
      return;
    }
    if (readiness.kind === "unlock") {
      setError("Unlock the browser wallet first. The challenge is signed with its key, so a locked wallet cannot play.");
      return;
    }
    if (readiness.kind === "ready") {
      if (internal) {
        router.push(internal);
        return;
      }
      if (target) launch(target);
      return;
    }
    // `sign-in`: a wallet is unlocked and there is no live session for it.
    const address = walletAddress;
    if (!signer || !address) {
      setError("Unlock the browser wallet first. The challenge is signed with its key.");
      return;
    }
    setPending(true);
    try {
      const challenge = await requestGamesChallenge(address);
      const created = await verifyGamesChallenge(challenge, signer);
      setSession(created);
      // Only after the service has issued a session does the game open. A failure below opens nothing.
      if (target) launch(target);
    } catch (caught) {
      // A refused or cancelled signature lands here. Nothing is launched and the session is dropped, so a
      // second attempt starts from the challenge again rather than reusing a token the service never issued.
      setSession(null);
      setError(playErrorMessage(caught));
    } finally {
      setPending(false);
    }
  }, [internal, launch, readiness, router, signer, target, walletAddress]);

  const label =
    readiness.kind === "blocked"
      ? "Unavailable"
      : pending
        ? "Signing in"
        : session && readiness.kind === "ready"
          ? "Play"
          : "Play";

  const hint =
    readiness.kind === "ready"
      ? internal
        ? "This game runs here. The play page asks the wallet for the session, then loads the board."
        : "A session is live. This opens the owner's server in a new tab."
      : readiness.kind === "sign-in"
        ? "Sign the challenge with your wallet, then the game opens."
        : readiness.kind === "unlock"
          ? "Unlock your browser wallet to play. Browsing needs no wallet."
          : readiness.reason;

  return (
    <div className="shrink-0 lg:text-right">
      <button
        type="button"
        onClick={() => void play()}
        disabled={pending}
        aria-busy={pending}
        className="inline-flex items-center justify-center gap-2 border border-cyan-glow bg-cyan-glow px-5 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-ink-black transition-opacity hover:opacity-90 disabled:cursor-wait disabled:opacity-70"
      >
        {pending ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
        ) : readiness.kind === "unlock" ? (
          <Lock className="h-3.5 w-3.5" aria-hidden="true" />
        ) : internal ? (
          <Play className="h-3.5 w-3.5" aria-hidden="true" />
        ) : (
          <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
        )}
        {label}
      </button>
      {/* The lock lives on the page the session belongs to: pressing it wipes the key here, and the effect above
          drops the session and asks the service to revoke it in the same breath. A locked wallet has nothing to
          lock, so that wallet is not offered the control. */}
      {lockOfferable({ address: walletAddress, unlocked: sessionState === "unlocked" }) ? (
        <button
          type="button"
          onClick={lock}
          aria-label="Lock wallet: wipe the key from this tab and end the play session"
          className="mt-2 inline-flex min-h-11 items-center gap-2 border border-platinum/15 px-4 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum/55 transition-colors hover:border-cyan-glow/60 hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-offset-2 focus:ring-offset-ink-black"
        >
          <LockKeyhole className="h-3.5 w-3.5" aria-hidden="true" /> Lock wallet
        </button>
      ) : null}
      <p className="mt-2 max-w-sm text-xs leading-5 text-platinum/60 lg:ml-auto">{hint}</p>
      {error ? (
        <p role="alert" className="mt-2 max-w-sm border border-amber-300/40 px-3 py-2 text-sm leading-6 text-amber-300/90 lg:ml-auto">
          {error}
        </p>
      ) : null}
    </div>
  );
}

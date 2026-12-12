import { runtimePath } from "@/lib/builtin-games";
import { endpointLaunchable } from "@/lib/games";
import { sessionProblem, type GamesSession } from "@/lib/games-session";
import { isGamesApiError } from "@/lib/games-transport";
import type { GameSummary } from "@/lib/games.types";

/**
 * What has to happen before a player can be sent into a game.
 *
 * Browsing and opening a game's page are public: nothing here runs until `PLAY` is pressed. At that moment the
 * answer is one of four, and the whole point of keeping it a pure function is that the page can be tested
 * without a wallet, a network or a browser.
 */
export type PlayReadiness =
  /** A live session for the connected wallet: `PLAY` goes straight through. */
  | { kind: "ready" }
  /** No session yet, but the wallet is unlocked: sign in, then launch. */
  | { kind: "sign-in" }
  /** The wallet is locked (or absent): unlock it first, then sign in. */
  | { kind: "unlock" }
  /** There is nothing to open, and signing in would not change that. */
  | { kind: "blocked"; reason: string };

export interface PlayWallet {
  /** The address the browser is holding, if a wallet is stored at all. */
  address: string | null;
  /** Whether the stored key is unlocked in this tab. A locked wallet cannot sign. */
  unlocked: boolean;
}

/** The URL a player is sent to, or `null` when the endpoint is not one a player may be sent to. */
export function launchTarget(game: GameSummary): string | null {
  return endpointLaunchable(game.endpointStatus) ? game.endpoint : null;
}

/**
 * Where a built-in game is played on this site, or `null` when this site does not play it.
 *
 * Only a platform-hosted listing of a game in the built-in table resolves: a catalog game switched to
 * `owner_hosted` runs on its owner's server, and a game this build has no runtime for is not played here at all.
 */
export function internalLaunchPath(game: GameSummary): string | null {
  if (game.hosting !== "ultranet_hosted") return null;
  return runtimePath(game.gameId);
}

/**
 * What PLAY opens: a page on this site for a built-in game, or the owner's server for an owner-hosted one.
 *
 * Two kinds rather than one string, because they are opened differently — a route change rather than a new tab — and
 * a page that guessed which it had would either send a player off-site or navigate to `https://…` as a path.
 */
export type PlayLaunch = { kind: "internal"; path: string } | { kind: "external"; url: string };

export function playLaunch(game: GameSummary): PlayLaunch | null {
  const internal = internalLaunchPath(game);
  if (internal) return { kind: "internal", path: internal };
  const target = launchTarget(game);
  return target === null ? null : { kind: "external", url: target };
}

/**
 * Decide what `PLAY` must do, given the game, the session and the wallet.
 *
 * Order matters: a missing endpoint is refused before anything is asked of the player, so a page never
 * prompts for a signature it cannot use.
 */
export function playReadiness(
  game: GameSummary,
  session: GamesSession | null,
  wallet: PlayWallet,
  now = Math.floor(Date.now() / 1000),
): PlayReadiness {
  const target = launchTarget(game);
  const internal = internalLaunchPath(game);
  if (!internal && (game.hosting !== "owner_hosted" || !target)) {
    return {
      kind: "blocked",
      reason:
        game.hosting === "owner_hosted"
          ? "This game's server is not answering, so there is nowhere to send a player."
          : "This game's runtime is not open in this build, so it cannot be played here.",
    };
  }
  if (!wallet.address) {
    return { kind: "unlock" };
  }
  // A locked wallet is not signed in, whatever token the page may still be holding. A session is a bearer
  // credential — the service checks the token, not a signature — so treating one as live while the key is out of
  // memory would launch on a session nobody can prove, and would quietly survive a lock.
  if (!wallet.unlocked) {
    return { kind: "unlock" };
  }
  // A built-in game is played on this site, and the page that proves the wallet is the play page itself: a session
  // lives in memory and cannot cross a route, so a token minted here would be gone before the board is asked for.
  // PLAY therefore needs only a key it can sign with, and the play page runs the same challenge.
  if (internal) {
    return { kind: "ready" };
  }
  // A session naming a different wallet is not this player's session. Treating it as one would sign someone in
  // as somebody else, which is the one thing a session exists to prevent.
  if (session && session.address.toLowerCase() === wallet.address.toLowerCase()) {
    return sessionProblem(session, now) === null ? { kind: "ready" } : { kind: "sign-in" };
  }
  return { kind: "sign-in" };
}

/**
 * Whether a game page offers the wallet lock.
 *
 * Nothing to lock unless a key is unlocked here: a locked wallet has already had its key wiped, and offering the
 * control would imply one is still being held. The page offers it so a player can end the session from the page
 * the session belongs to, rather than navigating to the portfolio to do it — and ending it is what stops `PLAY`
 * from going through on a session nobody can prove.
 */
export function lockOfferable(wallet: PlayWallet): boolean {
  return wallet.unlocked && wallet.address !== null;
}

/** The message a failed `PLAY` shows. A failure never launches the game. */
export function playErrorMessage(error: unknown): string {
  if (isGamesApiError(error)) {
    // `auth_failed` is the service's single answer for an unknown, expired, replayed or over-attempted
    // challenge, so the message says what the player can do rather than guessing which one it was.
    if (error.code === "auth_failed" || error.code === "auth_required") {
      return "The wallet did not sign in. Try again: every attempt signs a fresh challenge.";
    }
    if (error.message.trim() !== "") return error.message;
  }
  if (error instanceof Error && error.message.trim() !== "") return error.message;
  return "The sign-in could not be completed, so the game was not started.";
}

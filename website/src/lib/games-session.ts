import { hexToBytes } from "@/lib/wallet-crypto";
import type { GameAdminSigner } from "@/lib/games-admin-signing";
import { gamesPost, isGamesApiError, isRecord } from "@/lib/games-transport";

/**
 * The games wallet session: a challenge, a signature over its digest, and a token.
 *
 * What it proves: that whoever is holding the browser controls the key behind one address. What it does **not**
 * do: grant any authority over a game. Every catalogue change is authorised separately by a signature over that
 * change, and the service checks that signature against the ledger's owner of the AppChain — so a stolen session
 * could not configure, publish or republish anything.
 *
 * The token lives in memory only. Reloading the page signs the developer out, which is the honest outcome: a
 * token in `localStorage` would survive a reload and quietly report a session the service may already have
 * revoked.
 */

export const GAMES_SESSION_PURPOSE = "play" as const;

export interface GamesChallenge {
  challengeId: string;
  address: string;
  purpose: string;
  issuedAt: number;
  expiresAt: number;
  /** The 32 bytes the wallet signs, hex. The service validates its own preimage; a client never rebuilds it. */
  digest: string;
}

export interface GamesSession {
  token: string;
  address: string;
  expiresAt: number;
}

const ADDRESS_PATTERN = /^[0-9a-f]{64}$/;
const DIGEST_PATTERN = /^[0-9a-f]{64}$/;

export class GamesSessionError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "GamesSessionError";
  }
}

function readInteger(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

export function isUltraAddress(value: unknown): value is string {
  return typeof value === "string" && ADDRESS_PATTERN.test(value);
}

/** Ask for a challenge. The address must be the connected wallet's own, because the service signs it into the digest. */
export async function requestGamesChallenge(address: string, signal?: AbortSignal): Promise<GamesChallenge> {
  if (!isUltraAddress(address)) throw new GamesSessionError("That is not an UltraNet address.");
  const payload = await gamesPost(
    "/api/games/auth/challenge",
    { address, purpose: GAMES_SESSION_PURPOSE },
    { signal },
  );
  if (!isRecord(payload)) throw new GamesSessionError("The games service returned an unreadable challenge.");
  const challengeId = typeof payload.challenge_id === "string" ? payload.challenge_id : "";
  const digest = typeof payload.digest === "string" ? payload.digest : "";
  const expiresAt = readInteger(payload.expires_at);
  if (!challengeId || !DIGEST_PATTERN.test(digest) || expiresAt === null) {
    throw new GamesSessionError("The games service returned a challenge this client cannot sign.");
  }
  return {
    challengeId,
    address,
    purpose: typeof payload.purpose === "string" ? payload.purpose : GAMES_SESSION_PURPOSE,
    issuedAt: readInteger(payload.issued_at) ?? 0,
    expiresAt,
    digest,
  };
}

/**
 * Sign the challenge digest and exchange it for a token.
 *
 * The wallet is handed the 32 bytes and nothing else. A wrong key produces a signature the service refuses with
 * `auth_failed`, which is the only answer it gives for an unknown, expired, replayed or over-attempted challenge
 * — deliberately, so a probe cannot tell those apart.
 */
export async function verifyGamesChallenge(
  challenge: GamesChallenge,
  signer: GameAdminSigner,
): Promise<GamesSession> {
  if (!DIGEST_PATTERN.test(challenge.digest)) {
    throw new GamesSessionError("That challenge cannot be signed: its digest is not 32 bytes.");
  }
  const signed = await signer(hexToBytes(challenge.digest));
  const payload = await gamesPost("/api/games/auth/verify", {
    challenge_id: challenge.challengeId,
    public_key: signed.publicKey,
    signature: signed.signature,
  });
  if (!isRecord(payload)) throw new GamesSessionError("The games service returned an unreadable session.");
  const token = typeof payload.token === "string" ? payload.token : "";
  const address = typeof payload.address === "string" ? payload.address : "";
  const expiresAt = readInteger(payload.expires_at);
  if (!token || !isUltraAddress(address) || expiresAt === null) {
    throw new GamesSessionError("The games service returned a session this client cannot use.");
  }
  return { token, address, expiresAt };
}

/**
 * End the session. The service revokes the token server-side and answers the same way whether or not it was
 * live, so a caller cannot use logout to discover whether a token exists.
 */
export async function logoutGamesSession(token: string): Promise<void> {
  if (!token) return;
  await gamesPost("/api/games/auth/logout", undefined, { sessionToken: token });
}

export function sessionRemainingSeconds(session: GamesSession, now = Math.floor(Date.now() / 1000)): number {
  return Math.max(0, session.expiresAt - now);
}

/**
 * What the wallet looks like to a session: whether a key is held in memory at all, and whose it is.
 *
 * Two plain facts rather than the provider's own state type, so this rule stays a function of what the page can
 * observe and reads here without a component in scope.
 */
export interface WalletStanding {
  /** True only while a key is unlocked in memory. A lock, a wipe, and the startup read are all false. */
  unlocked: boolean;
  address: string | null;
}

/** The session ended because no unlocked key could prove it any more. */
export const WALLET_LOCKED_NOTICE =
  "The wallet is locked, so the games session has ended. Unlock it and sign in again with the challenge.";

/** The session ended because the unlocked key is not the one it was issued to. */
export const WALLET_CHANGED_NOTICE = "The unlocked wallet changed. Sign in again with the new key.";

/**
 * Whether a session must end now that the wallet stands as given, and the sentence the page gives for it.
 *
 * The provider is the one place a lock lands: `lock()` performs it at once, and a lock asked for while a
 * signature is in flight is held until `endSigning()` performs it. Both arrive here as "not unlocked", so a
 * session can never outlive the key it names — and equally never ends while that key is still held, which would
 * abort a change that is halfway through being signed.
 */
export function sessionEndingReason(session: GamesSession | null, wallet: WalletStanding): string | null {
  if (!session) return null;
  if (!wallet.unlocked || !wallet.address) return WALLET_LOCKED_NOTICE;
  if (wallet.address !== session.address) return WALLET_CHANGED_NOTICE;
  return null;
}

/**
 * The one refusal a developer can meet before any signature exists, said in the developer's terms.
 *
 * The service refuses the rewards wallet by name, because that wallet pays players: crediting it would queue a
 * payout its own signer has to refuse, and a refusal pauses payments for everyone. Its words are exact but read
 * as a rejection of the wallet rather than of the use, so the page says what it means instead. The match is on
 * the service's own phrase; if that wording changes this returns `null` and the caller keeps the service's
 * message, which is never wrong.
 */
export const REWARDS_WALLET_NOTICE =
  "That address is the rewards wallet that pays players, so it cannot sign in, register a game or play. Unlock the key that owns your AppChain instead.";

export function signInRefusal(error: unknown): string | null {
  return isGamesApiError(error) && /rewards wallet/i.test(error.message) ? REWARDS_WALLET_NOTICE : null;
}

/**
 * Whether the session may still be used. `now` is a parameter so a test can move the clock rather than wait.
 *
 * There is no refresh: the service issues a one-hour token and the honest recovery is to sign in again, which
 * re-proves the key. A client-side "refresh" would be inventing a session the service never granted.
 */
export function sessionProblem(
  session: GamesSession | null,
  now = Math.floor(Date.now() / 1000),
): string | null {
  if (!session) return "Sign in with the wallet to start.";
  if (session.expiresAt <= now) return "The session expired. Sign in again: the key is re-proved, not extended.";
  return null;
}

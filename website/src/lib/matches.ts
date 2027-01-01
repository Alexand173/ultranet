import { gamesGet, gamesPost, isRecord } from "@/lib/games-transport";
import {
  type DigestProof,
  type MatchEventKind,
  type MatchSide,
} from "@/lib/match-signing";

/**
 * The player-versus-player surface of the games service, as the browser uses it.
 *
 * A match is a row keyed by `(game, match_id)` and driven by four signed writes: a declaration (twice — once to
 * create, once to accept), a stake each, a start, and a ply per move, with one closing event. Every route here
 * except the two reads is authenticated by a Dilithium proof in the body; none of them uses the wallet session, and
 * the service says so at each handler.
 *
 * This module is the wire only: it builds no signature (that is `match-signing.ts`), holds no rules (that is
 * `chess-rules.ts`), and decides nothing about money (the stake is `match-stake.ts`). What it does do is refuse a
 * body it cannot read rather than defaulting a field: `verified` and `state` are the two facts a player is shown, and
 * a missing one is not "false".
 */

/** The route family. `{game}` is the registry identity, not the catalog listing the page is opened with. */
export function matchPath(gameId: string, matchId: string): string {
  return `/api/games/matches/${encodeURIComponent(gameId)}/${encodeURIComponent(matchId)}`;
}

export function matchMovesPath(gameId: string, matchId: string): string {
  return `${matchPath(gameId, matchId)}/moves`;
}

export function matchStartPath(gameId: string, matchId: string): string {
  return `${matchPath(gameId, matchId)}/start`;
}

export function matchMovePath(gameId: string, matchId: string): string {
  return `${matchPath(gameId, matchId)}/move`;
}

export const MATCH_DECLARE_PATH = "/api/games/matches";
export const SIGNED_EVENT_PATH = "/api/games/events";

export const MATCH_ADDRESS_PATTERN = /^[0-9a-f]{64}$/;
export const MATCH_ID_PATTERN = /^[a-z0-9_-]{16,64}$/;
export const MATCH_NONCE_PATTERN = /^[0-9a-f]{16,64}$/;

/** The rulesets a match may be filed under. Random is single-player only and is not one of them. */
export type MatchMode = "classic" | "anti";

/** The mode a row names, or Classic when the answer predates the field. */
export function readMode(value: unknown): MatchMode {
  if (value === undefined || value === null) return "classic";
  if (value === "classic" || value === "anti") return value;
  throw new MatchError(`The games service reported a ruleset this client does not know: ${String(value)}.`);
}

export class MatchError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "MatchError";
  }
}

/** What a PvP write names: the registry game id, the chain it plays on, and the match. */
export interface MatchIdentity {
  readonly gameId: string;
  readonly chainId: number;
  readonly matchId: string;
}

/** A proof as the wire carries it: hex, because the service reads a string there. */
export interface WireProof {
  readonly public_key: string;
  readonly signature: string;
}

export interface MatchDeclarationRequest {
  readonly action: "create" | "join";
  readonly game_id: string;
  readonly chain_id: number;
  readonly match_id: string;
  readonly white: string;
  readonly black: string;
  /**
   * The ruleset this declaration names, or `undefined` for the `v1` message, which is Classic.
   *
   * It has to be the same value the signature covered: the service rebuilds the message from the row and the request,
   * and a body that named a different ruleset than the bytes would be refused rather than guessed at.
   */
  readonly mode?: MatchMode;
  readonly nonce: string;
  readonly timestamp: number;
  readonly proof: WireProof;
}

export interface MatchStartRequest {
  readonly chain_id: number;
  readonly nonce: string;
  readonly timestamp: number;
  readonly proof: WireProof;
}

export interface MatchMoveRequest {
  readonly chain_id: number;
  readonly ply: number;
  readonly move: string;
  readonly nonce: string;
  readonly timestamp: number;
  readonly proof: WireProof;
}

export interface SignedEventRequest {
  readonly game_id: string;
  readonly chain_id: number;
  readonly match_id: string;
  readonly kind: MatchEventKind;
  readonly side: MatchSide;
  readonly payload: string;
  readonly state_commitment: string;
  readonly white: string;
  readonly black: string;
  readonly nonce: string;
  readonly timestamp: number;
  readonly proofs: readonly WireProof[];
}

/** A match as the service describes it. `state` drives every screen; nothing local may contradict it. */
export interface MatchReport {
  readonly game: string;
  readonly matchId: string;
  readonly chainId: number;
  readonly white: string;
  readonly black: string;
  /**
   * The ruleset the match is played under, from the row the service keeps.
   *
   * Read here rather than chosen locally: a joiner has to see it **before** signing, and the board, the transcript's
   * payload and the receipt all have to agree with it. An answer from a deployment that predates modes carries no
   * field, and that is Classic — which is exactly what such a match was.
   */
  readonly mode: MatchMode;
  readonly state: "pending" | "active" | "playing" | "settled";
  readonly outcome: string | null;
  /** The two stakes, by colour: `held`, `charged`, `released`, or null when that side has not staked. */
  readonly whiteStake: string | null;
  readonly blackStake: string | null;
}

export interface MatchMovesReport {
  readonly matchId: string;
  readonly plies: number;
  readonly matchState: string;
  readonly moves: readonly string[];
  /** The service's own word. False means it did not confirm this transcript, and no board may be drawn from it. */
  readonly verified: boolean;
  readonly reason: string | null;
  readonly turn: "white" | "black" | null;
  readonly outcome: string | null;
}

export interface MatchEventReport {
  readonly kind: string;
  readonly outcome: string | null;
  readonly authenticated: boolean;
  readonly verified: boolean;
}

function text(value: unknown, field: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new MatchError(`The games service answered without "${field}".`);
  }
  return value;
}

function optionalText(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value : null;
}

function integer(value: unknown, field: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new MatchError(`The games service answered without a whole "${field}".`);
  }
  return value;
}

function reason(answer: unknown, field: string): string | null {
  if (!isRecord(answer)) return null;
  return optionalText(answer[field]);
}

export function readMatchReport(answer: unknown): MatchReport {
  if (!isRecord(answer)) throw new MatchError("The games service returned a body this client cannot read.");
  const stakes = isRecord(answer.stakes) ? answer.stakes : {};
  const state = text(answer.state, "state");
  if (state !== "pending" && state !== "active" && state !== "playing" && state !== "settled") {
    throw new MatchError(`The service reported a match state this client does not know: ${state}.`);
  }
  return {
    game: optionalText(answer.game) ?? "",
    matchId: text(answer.match_id, "match_id"),
    chainId: integer(answer.chain_id, "chain_id"),
    white: text(answer.white, "white"),
    black: text(answer.black, "black"),
    mode: readMode(answer.mode),
    state,
    outcome: optionalText(answer.outcome),
    whiteStake: optionalText(stakes.white),
    blackStake: optionalText(stakes.black),
  };
}

/**
 * A transcript. `turn` and `outcome` are absent unless the service verified it, which is exactly the distinction a
 * board needs: an unverified transcript is a list of strings somebody claimed, not a position.
 */
export function readMovesReport(answer: unknown): MatchMovesReport {
  if (!isRecord(answer)) throw new MatchError("The games service returned a body this client cannot read.");
  const moves = Array.isArray(answer.moves)
    ? answer.moves.filter((move): move is string => typeof move === "string")
    : null;
  if (moves === null) throw new MatchError('The games service answered without "moves".');
  const turn = optionalText(answer.turn);
  if (turn !== null && turn !== "white" && turn !== "black") {
    throw new MatchError(`The service reported a turn this client does not know: ${turn}.`);
  }
  const verified = answer.verified === true;
  return {
    matchId: text(answer.match_id, "match_id"),
    plies: integer(answer.plies, "plies"),
    matchState: optionalText(answer.match_state) ?? "",
    moves,
    verified,
    reason: optionalText(answer.reason),
    // A turn the service did not vouch for is not a turn this client may draw from.
    turn: verified ? turn : null,
    outcome: verified ? optionalText(answer.outcome) : null,
  };
}

export function readEventReport(answer: unknown): MatchEventReport {
  if (!isRecord(answer)) throw new MatchError("The games service returned a body this client cannot read.");
  return {
    kind: optionalText(answer.kind) ?? "",
    outcome: optionalText(answer.outcome),
    authenticated: answer.authenticated === true,
    verified: answer.verified === true,
  };
}

/** The declaration: `create` to open a match as White, `join` to accept one as Black. */
export async function declareMatch(
  body: MatchDeclarationRequest,
  post: typeof gamesPost = gamesPost,
): Promise<MatchReport> {
  if (!MATCH_ADDRESS_PATTERN.test(body.white) || !MATCH_ADDRESS_PATTERN.test(body.black)) {
    throw new MatchError("Both players of a match have to be UltraNet addresses.");
  }
  if (body.white === body.black) throw new MatchError("A wallet cannot play itself.");
  if (!MATCH_ID_PATTERN.test(body.match_id)) {
    throw new MatchError("A match id is 16 to 64 characters of a-z, 0-9, - or _.");
  }
  if (!MATCH_NONCE_PATTERN.test(body.nonce)) {
    throw new MatchError("A declaration nonce is 16 to 64 lowercase hexadecimal characters.");
  }
  if (!/^[0-9a-f]+$/.test(body.proof.public_key) || !/^[0-9a-f]+$/.test(body.proof.signature)) {
    throw new MatchError("A declaration carries one proof, as hex.");
  }
  return readMatchReport(await post(MATCH_DECLARE_PATH, body));
}

export async function readMatch(
  identity: MatchIdentity,
  get: typeof gamesGet = gamesGet,
  signal?: AbortSignal,
): Promise<MatchReport> {
  return readMatchReport(await get(matchPath(identity.gameId, identity.matchId), { signal }));
}

export async function readMatchMoves(
  identity: MatchIdentity,
  get: typeof gamesGet = gamesGet,
  signal?: AbortSignal,
): Promise<MatchMovesReport> {
  return readMovesReport(await get(matchMovesPath(identity.gameId, identity.matchId), { signal }));
}

/** One ply. The service checks the ply number and the mover's colour; it does not judge legality (the referee does, on read). */
export async function submitMatchMove(
  identity: MatchIdentity,
  body: MatchMoveRequest,
  post: typeof gamesPost = gamesPost,
): Promise<{ matchId: string; ply: number; by: string; plies: number }> {
  // The game and the match are in the path, and `MoveRequest` refuses unknown fields: repeating them in the body is
  // answered with "the request body is not the JSON this route accepts", which says nothing about which field was
  // wrong.
  const answer = await post(matchMovePath(identity.gameId, identity.matchId), body);
  if (!isRecord(answer)) throw new MatchError("The games service returned a body this client cannot read.");
  return {
    matchId: optionalText(answer.match_id) ?? identity.matchId,
    ply: integer(answer.ply, "ply"),
    by: optionalText(answer.by) ?? "",
    plies: integer(answer.plies, "plies"),
  };
}

export async function startMatch(
  identity: MatchIdentity,
  body: MatchStartRequest,
  post: typeof gamesPost = gamesPost,
): Promise<MatchReport> {
  // As for a ply: `MatchStartRequest` carries the signature and nothing about the match, which the path already
  // names, and it refuses unknown fields.
  return readMatchReport(await post(matchStartPath(identity.gameId, identity.matchId), body));
}

/** Resign, agree a draw, or report the result — the only route that settles a match and moves the stake. */
export async function submitSignedEvent(
  body: SignedEventRequest,
  post: typeof gamesPost = gamesPost,
): Promise<MatchEventReport> {
  return readEventReport(await post(SIGNED_EVENT_PATH, body));
}

/** The refusal code the service gave, if this was a refusal at all. */
export function refusalCode(error: unknown): string | null {
  if (!isRecord(error)) return null;
  const code = (error as { code?: unknown }).code;
  return typeof code === "string" ? code : null;
}

/** A proof as the wire wants it. Exists so callers cannot accidentally send the wallet's byte-array shape. */
export function wireProof(proof: DigestProof): WireProof {
  return { public_key: proof.publicKey, signature: proof.signature };
}

export { reason as answerField };

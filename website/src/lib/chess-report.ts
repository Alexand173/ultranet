import { sha3_256 } from "@noble/hashes/sha3.js";
import { toHex } from "@/lib/chess-result";
import type { GamesSession } from "@/lib/games-session";
import { gamesPost, isRecord } from "@/lib/games-transport";

/**
 * Reporting a finished Ultra Chess game to the games service.
 *
 * `POST /api/games/chess/results` takes the `result/v1` payload — not the ABI frame — together with the address
 * that played it, and replays it through the shipped referee before it records anything. A payload the board does
 * not support is refused, which is the point: a claim the referee contradicts never becomes a receipt at all.
 * Whether a receipt comes back `verified` is the service's own answer — an approval that names the referee which
 * replayed it — and this file neither assumes one nor upgrades it.
 *
 * What this file does not do: decide the result. It sends what `chess-rules.ts` already decided and reads the
 * service's answer back without improving it. `verified`, `outcome` and `reason` are the service's words, and the
 * page shows them as given.
 */

export const CHESS_RESULT_PATH = "/api/games/chess/results";
/** The service's published floor for a reported game (`GAMES_CHESS_MIN_PLIES`, default 10). */
export const MIN_CHESS_PLIES = 10;

/**
 * Whether this finished game may be reported **now**.
 *
 * A refusal and a retry are different things, and the page used to confuse them: a rejection cleared the "already
 * started" flag, the effect re-ran because the in-flight flag had changed, and the same game was posted again — for
 * as long as the service kept refusing it. A refusal about a specific game (`game_id_conflict`, a rewards wallet the
 * service will not pay, a floor it applies) does not become true on a retry, so `refused` is terminal here and an
 * explicit retry is the only way past it.
 *
 * Everything else is a precondition that can legitimately change while the page is open — the session arrives, the
 * wallet unlocks — which is why they are read on every run rather than remembered.
 */
export function shouldSendReport(state: {
  /** The game is still being played. */
  readonly ongoing: boolean;
  /** The finished game is a win for White, the only result the service records. */
  readonly whiteWon: boolean;
  readonly plies: number;
  readonly signedIn: boolean;
  /** The session's address is the wallet's: a result may only be filed by the key that played. */
  readonly addressMatches: boolean;
  /** A submission was already started for this game. */
  readonly started: boolean;
  readonly inFlight: boolean;
  readonly reported: boolean;
  /** The service's own sentence for a refusal that a retry cannot fix. */
  readonly refused: string | null;
}): boolean {
  if (state.ongoing || !state.whiteWon) return false;
  if (!state.signedIn || !state.addressMatches) return false;
  if (state.plies < MIN_CHESS_PLIES) return false;
  // Terminal, and checked before the "started" flag: a refusal is remembered as a refusal, not as a re-runnable gap.
  if (state.refused !== null) return false;
  if (state.started || state.inFlight || state.reported) return false;
  return true;
}
/** `game_id` is the game's own id, not the registry identity of Ultra Chess. */
const GAME_ID_PATTERN = /^[A-Za-z0-9_-]{16,64}$/;
const ADDRESS_PATTERN = /^[0-9a-f]{64}$/;
const HEX_PATTERN = /^(?:[0-9a-f]{2})+$/;

/**
 * A name for one game, not for the listing it was played under.
 *
 * `game_id` is unique in the service: the first result to claim an id owns it, a second report under the same id
 * is a duplicate, and a different wallet reporting it is refused with `game_id_conflict`. The catalog listing id
 * is the same for every game ever played, so it cannot be the report's name. Thirty-two hex characters: inside
 * `GAME_ID_PATTERN`, and short enough to stay a name.
 */
export function newChessGameId(random: Pick<Crypto, "getRandomValues"> = crypto): string {
  const bytes = new Uint8Array(16);
  random.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * The three modes a browser reports.
 *
 * All three are reportable now: `result/v2` carries the variant in a byte, and the mode names the same ruleset the
 * payload names. The service refuses a report whose two disagree, so this list and the payload's variant have to be
 * decided together — see `buildResultPayload`'s `variant`.
 */
export type ReportedChessMode = "classic" | "random" | "anti";

export interface ChessResultRequest {
  readonly address: string;
  readonly game_id: string;
  readonly mode: ReportedChessMode;
  readonly result: "player_win";
  readonly plies: number;
  readonly payload: string;
  readonly app?: string;
}

/** The service's answer, kept as it came: nothing here is re-derived. */
export interface ChessResultReport {
  readonly game: string;
  readonly win: boolean;
  /** Whether an approved verifier proved the win: `false` is a recorded claim, `true` a judged result. */
  readonly verified: boolean;
  /** `rewarded`, `recorded`, or `null` when the submission was not a win. */
  readonly outcome: string | null;
  readonly rewardUnits: number;
  readonly reason: string | null;
  readonly message: string | null;
  readonly duplicate: boolean;
  readonly balanceUnits: number;
  /** SHA3-256 of the payload that was sent, so the receipt can be matched to the bytes and not to a summary. */
  readonly payloadSha3: string;
  /**
   * When this answer was read, in milliseconds since the epoch.
   *
   * The service's reply carries no timestamp — `WinResponse` has no such field, only the stored row's `created_at`
   * — so the honest label a player can be shown is "reported at", on this device's clock. A claim filed before an
   * approval and a judged win filed after it were otherwise indistinguishable, which is exactly how a paid game
   * came to be read as a broken one.
   */
  readonly reportedAt: number;
}

/** Why a report could not be sent, or an answer could not be read. */
export class ChessReportError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "ChessReportError";
  }
}

export interface ReportChessResultInput {
  readonly session: GamesSession;
  readonly address: string;
  readonly gameId: string;
  readonly mode: ReportedChessMode;
  /** Plies the board actually played; it must be the payload's own move count. */
  readonly plies: number;
  /** The payload, hex: `result/v1` for Classic, `result/v2` with the mode's variant for Random and Anti-Chess. */
  readonly payloadHex: string;
}

/**
 * Send one reported win, or refuse before the network when the request could not be accepted.
 *
 * The local checks are the service's own published rules, repeated so a player is not told "no" after a signature
 * and a round trip. The service checks them again — this is not a substitute, only an earlier answer.
 */
export async function reportChessResult(
  input: ReportChessResultInput,
  post: typeof gamesPost = gamesPost,
): Promise<ChessResultReport> {
  const address = input.address.trim().toLowerCase();
  if (!ADDRESS_PATTERN.test(address)) throw new ChessReportError("An address is 64 hexadecimal characters.");
  if (input.session.address.toLowerCase() !== address) {
    throw new ChessReportError("The session belongs to a different wallet than the one reporting this game.");
  }
  if (!GAME_ID_PATTERN.test(input.gameId)) {
    throw new ChessReportError("game_id must be 16 to 64 letters, digits, - or _.");
  }
  if (input.mode !== "classic" && input.mode !== "random" && input.mode !== "anti") {
    throw new ChessReportError("A report names Classic, Random or Anti-Chess.");
  }
  if (!Number.isInteger(input.plies) || input.plies < MIN_CHESS_PLIES) {
    throw new ChessReportError(`A reported game needs at least ${MIN_CHESS_PLIES} plies.`);
  }
  if (!HEX_PATTERN.test(input.payloadHex)) {
    throw new ChessReportError("The payload is not a hex byte string.");
  }

  const body: ChessResultRequest = {
    address,
    game_id: input.gameId,
    mode: input.mode,
    result: "player_win",
    plies: input.plies,
    payload: input.payloadHex,
    app: "website",
  };
  const answer = await post(CHESS_RESULT_PATH, body, { sessionToken: input.session.token });
  return readChessResultReport(answer, input.payloadHex);
}

/**
 * Read the service's answer, refusing a body that does not say what this client needs.
 *
 * `verified` and `outcome` are the two facts a player is shown; a body missing either is not a receipt this page
 * can honestly display, so it is an error rather than a default. `success: false` is already turned into a
 * `GamesApiError` by the transport, and is refused here too so the reader cannot be used as a half-parser.
 */
export function readChessResultReport(
  answer: unknown,
  payloadHex: string,
  now: () => number = Date.now,
): ChessResultReport {
  if (!isRecord(answer)) throw new ChessReportError("The games service returned a body this client cannot read.");
  if (answer.success === false) throw new ChessReportError("The games service refused the reported result.");
  if (typeof answer.win !== "boolean") throw new ChessReportError("The service's answer does not say whether this was a win.");
  if (typeof answer.verified !== "boolean") {
    throw new ChessReportError("The service's answer does not say whether the result was verified.");
  }
  const game = typeof answer.game === "string" ? answer.game : "chess";
  return {
    game,
    win: answer.win,
    verified: answer.verified,
    outcome: readText(answer.outcome),
    rewardUnits: readInteger(answer.reward_units),
    reason: readText(answer.reason),
    message: readText(answer.message),
    duplicate: answer.duplicate === true,
    balanceUnits: readInteger(answer.balance_units),
    payloadSha3: toHex(sha3_256(hexToBytes(payloadHex))),
    reportedAt: now(),
  };
}

function readText(value: unknown): string | null {
  return typeof value === "string" && value.trim() !== "" ? value : null;
}

function readInteger(value: unknown): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : 0;
}

function hexToBytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

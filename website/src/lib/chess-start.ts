import { parseFen, type Position } from "@/lib/chess-rules";
import type { GamesSession } from "@/lib/games-session";
import { gamesPost, isRecord } from "@/lib/games-transport";

/**
 * The Random start the service issues to a wallet, once per UTC day.
 *
 * Random mode is ordinary chess from a shuffled back rank, and the shuffle has to be the service's: a position the
 * client invents is a position the player chose, which is how a "Random" game becomes a mate in one. The route
 * answers with the six-field FEN it stored, and the report must carry that same string back.
 *
 * Asking twice is expected, not an error: the second answer is the position already issued, with `reused: true`.
 * This module validates what came back with the same parser the board uses, so a body the rules cannot read is a
 * failure here and never a game that starts from a position nobody can play.
 */

export const CHESS_START_PATH = "/api/games/chess/start";

const ADDRESS_PATTERN = /^[0-9a-f]{64}$/;
const DAY_PATTERN = /^\d{4}-\d{2}-\d{2}$/;

/** A start the service issued: the day it belongs to, the FEN, and the position that FEN describes. */
export interface ChessStart {
  readonly day: string;
  readonly fen: string;
  /** True when this wallet already had today's start and this is the one issued then. */
  readonly reused: boolean;
  readonly issuedAt: number;
  /** The same FEN, parsed by the rules the board plays. A FEN the rules refuse never reaches this field. */
  readonly position: Position;
}

/** Why a start could not be asked for, or an answer could not be used. */
export class ChessStartError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "ChessStartError";
  }
}

export interface ChessStartRequest {
  readonly session: GamesSession;
  /** The wallet whose start is wanted. Must be the session's own wallet. */
  readonly address: string;
}

/**
 * Ask for this wallet's start for today.
 *
 * The session is the whole authority: a start is a position a result will be judged from, so the service files it
 * against the address the token proves and refuses a token that names a different wallet.
 */
export async function requestChessStart(
  input: ChessStartRequest,
  post: typeof gamesPost = gamesPost,
): Promise<ChessStart> {
  const address = input.address.trim().toLowerCase();
  if (!ADDRESS_PATTERN.test(address)) throw new ChessStartError("An address is 64 hexadecimal characters.");
  if (input.session.address.toLowerCase() !== address) {
    throw new ChessStartError("The session belongs to a different wallet than the one asking for a start.");
  }
  const answer = await post(CHESS_START_PATH, { address }, { sessionToken: input.session.token });
  return readChessStart(answer);
}

/**
 * Read the service's answer, refusing anything this page could not honestly play.
 *
 * `fen`, `day` and `reused` are all load-bearing: without a day the start cannot be said to belong to today,
 * without `reused` the page would claim a fresh deal it did not get, and a FEN the rules refuse is not a board.
 */
export function readChessStart(answer: unknown): ChessStart {
  if (!isRecord(answer)) throw new ChessStartError("The games service returned a body this client cannot read.");
  if (answer.success === false) throw new ChessStartError("The games service refused to issue a Random start.");

  const fen = typeof answer.fen === "string" ? answer.fen.trim() : "";
  if (fen === "") throw new ChessStartError("The service's answer carries no starting position.");
  const position = parseFen(fen);
  if (position === null) {
    throw new ChessStartError("The service issued a position the rules cannot read, so it cannot be played.");
  }

  const day = typeof answer.day === "string" ? answer.day : "";
  if (!DAY_PATTERN.test(day)) throw new ChessStartError("The service's answer does not name the UTC day it belongs to.");
  if (typeof answer.reused !== "boolean") {
    throw new ChessStartError("The service's answer does not say whether this start was already issued.");
  }

  const issuedAt = answer.issued_at;
  return {
    day,
    fen,
    reused: answer.reused,
    issuedAt: typeof issuedAt === "number" && Number.isSafeInteger(issuedAt) && issuedAt >= 0 ? issuedAt : 0,
    position,
  };
}

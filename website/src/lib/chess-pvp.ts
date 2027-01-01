import {
  newGame,
  parseFen,
  parseSquare,
  playableMoves,
  playMove,
  squareName,
  START_FEN,
  VARIANT_ANTI,
  VARIANT_CLASSIC,
  PROMOTION_BISHOP,
  PROMOTION_KNIGHT,
  PROMOTION_QUEEN,
  PROMOTION_ROOK,
  WHITE,
  type ChessGame,
  type Move,
  type Position,
  type Promotion,
} from "@/lib/chess-rules";
import type { MatchMode, MatchMovesReport, MatchReport } from "@/lib/matches";

/**
 * What a PvP screen needs to know, as pure functions.
 *
 * The rules of a networked chess game are not the rules of chess: they are what a *ply number*, a *colour*, a
 * *match state* and a *claim code* mean. Those are the parts that go wrong quietly — a board that plays Black's
 * fourth move on White's turn, a report offered to the loser with the winner's claim, a code formatted one way and
 * compared another — so they live here, away from the component, where they can be tested without a browser.
 */

/** A code the phone can print and a person can retype: the match id itself, in groups of four. */
export const MATCH_CODE_HEX_LENGTH = 16;
export const MATCH_CODE_GROUP = 4;

/** The claim byte a `result/v1` payload carries, matching `CLAIM_WIN/LOSS/DRAW` in the payload encoder. */
export const CLAIM_WIN = 1;
export const CLAIM_LOSS = 2;
export const CLAIM_DRAW = 3;

export type MatchColour = "white" | "black";

/** The colour that owns a ply. Odd plies are White's, because White moves first and one ply is one move. */
export function plyColour(ply: number): MatchColour {
  if (!Number.isInteger(ply) || ply < 1) throw new Error("A ply is numbered from 1.");
  return ply % 2 === 1 ? "white" : "black";
}

/** The colour `side` the payload encodes: 0 White, 1 Black. */
export function sideOf(colour: MatchColour): 0 | 1 {
  return colour === "white" ? 0 : 1;
}

export function colourOfSide(side: number): MatchColour {
  return side === 0 ? "white" : "black";
}

/** The other colour. */
export function otherColour(colour: MatchColour): MatchColour {
  return colour === "white" ? "black" : "white";
}

/** A match id, grouped for reading: `a1b2 c3d4 e5f6 a7b8`. Never stored this way. */
export function formatMatchCode(matchId: string): string {
  const clean = normaliseMatchCode(matchId);
  if (clean.length < MATCH_CODE_GROUP) return clean;
  const groups: string[] = [];
  for (let index = 0; index < clean.length; index += MATCH_CODE_GROUP) {
    groups.push(clean.slice(index, index + MATCH_CODE_GROUP));
  }
  return groups.join(" ");
}

/** What somebody typed, as the id it names: spaces and dashes removed, lower-cased. */
export function normaliseMatchCode(text: string): string {
  return text.replace(/[\s-]+/g, "").toLowerCase();
}

/**
 * Whether this is a code this client will try.
 *
 * The service accepts 16 to 64 characters of `[a-z0-9_-]`; the phone issues 16 hex. A page that refused anything but
 * its own shape would refuse a match the phone had created, so this accepts the service's shape — but a code with
 * anything else in it is refused here rather than after a signature.
 */
export function isMatchCode(text: string): boolean {
  return /^[a-z0-9_-]{16,64}$/.test(normaliseMatchCode(text));
}

/** A fresh id, in the shape the phone issues, so either client can join the other's match. */
export function newMatchId(random: Pick<Crypto, "getRandomValues"> = crypto): string {
  const bytes = new Uint8Array(MATCH_CODE_HEX_LENGTH / 2);
  random.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** UCI, the wire's name for a move: `e2e4`, or `e7e8q` when a pawn promotes. */
export function uciOf(move: Move): string {
  const base = `${squareName(move.from)}${squareName(move.to)}`;
  return move.promotion === undefined || move.promotion === 0 ? base : `${base}${promotionLetter(move.promotion)}`;
}

function promotionLetter(code: Promotion): string {
  if (code === PROMOTION_QUEEN) return "q";
  if (code === PROMOTION_ROOK) return "r";
  if (code === PROMOTION_BISHOP) return "b";
  if (code === PROMOTION_KNIGHT) return "n";
  throw new Error("A move promotes to a queen, rook, bishop or knight.");
}

/** The inverse: a wire move, as the rules module spells one, or null when it is not UCI at all. */
export function moveFromUci(uci: string): Move | null {
  const match = /^([a-h][1-8])([a-h][1-8])([qrbn])?$/.exec(uci.trim().toLowerCase());
  if (match === null) return null;
  const from = parseSquare(match[1]);
  const to = parseSquare(match[2]);
  if (from === null || to === null) return null;
  const letter = match[3];
  if (letter === undefined) return { from, to, promotion: 0 };
  const promotion =
    letter === "q"
      ? PROMOTION_QUEEN
      : letter === "r"
        ? PROMOTION_ROOK
        : letter === "b"
          ? PROMOTION_BISHOP
          : PROMOTION_KNIGHT;
  return { from, to, promotion };
}

/**
 * The board a verified transcript describes, or null when it cannot be replayed.
 *
 * Null is a real answer: the service checks authorship and replays the game with its own referee, so a transcript it
 * *did* verify should always fold. If it does not, the honest thing to draw is nothing — a partially folded board
 * would be a position neither player ever had.
 */
export function boardFromTranscript(game: ChessGame, moves: readonly string[]): ChessGame | null {
  let current = game;
  for (const uci of moves) {
    const move = moveFromUci(uci);
    if (move === null) return null;
    // `playMove` answers "is this a chess move"; the ruleset also decides which of those a player may play. In
    // Anti-Chess a quiet move that leaves a capture on the board is refused by the referee, so a board that folded it
    // would be a position neither player had — the ply has to be one `playableMoves` offers.
    const offered = playableMoves(current.position).some(
      (allowed) => allowed.from === move.from && allowed.to === move.to && allowed.promotion === move.promotion,
    );
    if (!offered) return null;
    const next = playMove(current, move);
    if (next === null) return null;
    current = next;
  }
  return current;
}

/**
 * The board a match is played on: the standard position under the match's own ruleset.
 *
 * The ruleset comes from the match row, never from a local choice: the board, the payload the referee is given and
 * the receipt have to be about the same game. An Anti-Chess start is the standard position as the anti rules spell
 * it — no castling rights — which is what the payload encoder insists on.
 */
export function boardForMode(mode: MatchMode): ChessGame {
  const start = parseFen(START_FEN, mode === "anti" ? VARIANT_ANTI : VARIANT_CLASSIC);
  if (start === null) throw new Error("The standard start is not a position these rules can read.");
  return newGame(start);
}

/** Which colour the transcript says is to move, or null while it cannot be trusted. */
export function turnOf(report: MatchMovesReport): MatchColour | null {
  if (!report.verified) return null;
  return report.turn;
}

/** Whether the game is over, by the service's word and not by a local adjudication. */
export function isFinished(report: MatchMovesReport | null): boolean {
  if (report === null || !report.verified) return false;
  return report.outcome !== null && report.outcome !== "ongoing";
}

/** The winner of a decided game, or "draw", or null while it runs. */
export function winnerOf(report: MatchMovesReport | null): MatchColour | "draw" | null {
  if (report === null || !report.verified) return null;
  if (report.outcome === "white_wins") return "white";
  if (report.outcome === "black_wins") return "black";
  if (report.outcome === "draw") return "draw";
  return null;
}

/** The claim a side files for a decided game: win, loss or draw, from that side's point of view. */
export function claimFor(result: MatchColour | "draw", side: MatchColour): number {
  if (result === "draw") return CLAIM_DRAW;
  return result === side ? CLAIM_WIN : CLAIM_LOSS;
}

/** Which colour a wallet plays in this match, or null when it is neither player. */
export function colourOfPlayer(match: MatchReport, address: string): MatchColour | null {
  const wallet = address.trim().toLowerCase();
  if (wallet.length === 0) return null;
  if (match.white.toLowerCase() === wallet) return "white";
  if (match.black.toLowerCase() === wallet) return "black";
  return null;
}

/**
 * Whether this wallet opening `match` has an acceptance to sign, rather than a match to re-open.
 *
 * A declaration names both wallets, so the wallet that is about to accept is *already* `black` in the row it read.
 * "This wallet is a player" is therefore not the same question as "there is nothing left to sign": a `pending`
 * match with this wallet as Black is exactly the state that needs a signature to leave. Answering the first
 * question in place of the second left every match waiting for an acceptance nobody was asked to send.
 *
 * The creator (`white`) is always reopening, and so is anybody opening a match that is no longer `pending`.
 */
export function needsAcceptance(match: MatchReport, address: string): boolean {
  return match.state === "pending" && colourOfPlayer(match, address) === "black";
}

/** Whether both sides have staked, which is the one thing a start needs. */
export function bothStakesHeld(match: MatchReport): boolean {
  return match.whiteStake === "held" && match.blackStake === "held";
}

/** Which stake state belongs to a colour, whatever the other side is doing. */
export function stakeOf(match: MatchReport, colour: MatchColour): string | null {
  return colour === "white" ? match.whiteStake : match.blackStake;
}

/**
 * The result this side may file, or null when there is nothing to file.
 *
 * Mirrors `pvpReportOffer` on the phone: offered only when the service verified a decided game that is still
 * `playing` — once it is settled, a second event is refused, and the button would only offer a refusal.
 */
export function reportOffer(
  report: MatchMovesReport | null,
  match: MatchReport | null,
  side: MatchColour,
): { claim: number; label: string } | null {
  if (report === null || match === null) return null;
  if (!report.verified || !isFinished(report)) return null;
  if (match.state !== "playing") return null;
  const result = winnerOf(report);
  if (result === null) return null;
  const claim = claimFor(result, side);
  return {
    claim,
    label: claim === CLAIM_DRAW ? "Agree the draw" : claim === CLAIM_WIN ? "Report your win" : "Report your loss",
  };
}

/** The sentence a player is shown for the match's own state. States come from the service, never from local guessing. */
export function matchStateSentence(match: MatchReport, side: MatchColour | null): string {
  switch (match.state) {
    case "pending":
      return "Waiting for the other wallet to accept.";
    case "active":
      return bothStakesHeld(match)
        ? "Both stakes are held. Either player can start."
        : side !== null && stakeOf(match, side) === "held"
          ? "Your stake is held. Waiting for the other one."
          : "Both wallets are bound. The stakes are not up yet.";
    case "playing":
      return "Game in progress.";
    case "settled":
      return "This match has a result.";
    default:
      return "This match is in a state this page cannot read.";
  }
}

/** The board a PvP game starts from: PvP is Classic only, so the start is the standard position. */
export function pvpSideToMove(position: Position): MatchColour {
  return position.sideToMove === WHITE ? "white" : "black";
}

import {
  BLACK,
  BISHOP,
  KING,
  KNIGHT,
  PAWN,
  QUEEN,
  ROOK,
  applyMove,
  colourOf,
  isInCheck,
  kindOf,
  playableMoves,
  pieceAt,
  positionKey,
  type ChessGame,
  type Colour,
  type Move,
  type Position,
} from "@/lib/chess-rules";
import type { PlayMode } from "@/lib/chess-ui";

/**
 * The browser's chess opponent.
 *
 * A deterministic negamax with alpha-beta pruning, played on the **same** rules module the board uses: every move
 * it returns came out of `playableMoves`, so the engine cannot offer a move the referee would refuse — including
 * a quiet move in a ruleset that compels a capture. It has no opening
 * book and no tablebase — it looks a few plies ahead and prefers material, which is enough to answer a human and
 * nothing more.
 *
 * Determinism is a decision, not an accident: ties are broken by the order `legalMoves` prints, never by a random
 * number. A test can then pin the move it chooses, which is the only way to notice that an evaluation change altered
 * its play.
 *
 * The search is asynchronous and yields between root moves. A depth-3 alpha-beta search over this rules module can
 * take a fraction of a second, and a fraction of a second spent synchronously is a frozen board: the piece the human
 * just moved would not repaint until the reply was ready. `yieldTo` is injectable so a unit test can run the same
 * search without a timer.
 */

/** Who is across the board. `computer` means the page plays Black and the visitor plays White. */
export type Opponent = "computer" | "two";

/**
 * Which rulesets the browser opponent plays.
 *
 * All three. Anti-Chess is not Classic with a different tint — it rewards losing material and ends when a side
 * cannot move — so it gets its own evaluation and its own terminal score rather than a shared one with a sign
 * flipped late. Both are in this file, and both are asked of the same `playableMoves`, so the engine cannot offer a
 * capture the ruleset does not force or a move the referee would refuse.
 */
export function aiPlays(mode: PlayMode): boolean {
  return mode === "classic" || mode === "random" || mode === "anti";
}

/** The side the computer plays. White is the visitor, in every mode. */
export const COMPUTER_SIDE: Colour = BLACK;

/**
 * Whether the computer owes a reply on this board, right now.
 *
 * Pure, and asked by the component before it starts a search: the search is not free, and a board that is White's, a
 * finished game, or a two-player match must schedule nothing. `thinking` guards the same thing one ply later — a
 * search already running must not be started a second time by a re-render.
 */
export function engineOwesReply(input: {
  opponent: Opponent;
  mode: PlayMode;
  game: ChessGame;
  ongoing: boolean;
  thinking: boolean;
}): boolean {
  return (
    input.opponent === "computer" &&
    aiPlays(input.mode) &&
    input.ongoing &&
    !input.thinking &&
    input.game.position.sideToMove === COMPUTER_SIDE
  );
}

/**
 * Whether a reply computed for `startedAt` may be applied to `current`.
 *
 * The answer to a search is only ever valid for the board it was computed on. An undo, a new game, a mode change or a
 * resignation can all land while the search runs, and applying its move to the newer board would be a move the human
 * never faced. The position key is compared rather than a move count, because a different game can reach the same
 * depth.
 */
export function replyIsCurrent(startedAt: Position, current: Position): boolean {
  if (startedAt === current) return true;
  // The key the rules module already defines over the whole position — pieces, side to move, castling rights, the en
  // passant square, the clocks and the variant. Nothing about the board is left out, so nothing can drift through.
  return positionKey(startedAt) === positionKey(current);
}

const PIECE_VALUE: Readonly<Record<number, number>> = {
  [PAWN]: 100,
  [KNIGHT]: 320,
  [BISHOP]: 330,
  [ROOK]: 500,
  [QUEEN]: 900,
  [KING]: 0,
};

/** Big enough that no material swing outranks it, small enough to stay inside a 32-bit int. */
const MATE = 100_000;

/** Central squares are worth a little more than the rim: enough to develop rather than shuffle. */
function centreBonus(file: number, rank: number): number {
  const fileDistance = Math.min(Math.abs(file - 3), Math.abs(file - 4));
  const rankDistance = Math.min(Math.abs(rank - 3), Math.abs(rank - 4));
  return (3 - fileDistance) * 2 + (3 - rankDistance) * 2;
}

/**
 * How good the position is for the side to move, in centipawns.
 *
 * Material first, a small central bonus second. No king safety and no pawn structure: a deeper evaluation would need
 * a deeper search to be worth anything, and this engine is meant to be legible.
 */
export function evaluate(position: Position): number {
  const me = position.sideToMove;
  let score = 0;
  for (let square = 0; square < 64; square++) {
    const pieceByte = pieceAt(position, square);
    if (pieceByte === 0) continue;
    const value = PIECE_VALUE[kindOf(pieceByte)] ?? 0;
    const file = square % 8;
    const rank = Math.floor(square / 8);
    const centred = kindOf(pieceByte) === PAWN ? centreBonus(file, rank) / 2 : centreBonus(file, rank);
    score += colourOf(pieceByte) === me ? value + centred : -(value + centred);
  }
  return score;
}

/**
 * How good the position is for the side to move in Anti-Chess, in centipawns.
 *
 * The same material table, with the sign of your own pieces reversed: your pieces are what you are trying to lose,
 * so holding a queen is the worst thing on the board. No central bonus — a square is worth nothing to a side that
 * wants to be captured — and no separate term for mobility, because the ruleset already forbids skipping a capture,
 * which makes `playableMoves` the whole of "what the rules will let me do next".
 */
export function evaluateAnti(position: Position): number {
  const me = position.sideToMove;
  let score = 0;
  for (let square = 0; square < 64; square++) {
    const pieceByte = pieceAt(position, square);
    if (pieceByte === 0) continue;
    const value = PIECE_VALUE[kindOf(pieceByte)] ?? 0;
    score += colourOf(pieceByte) === me ? -value : value;
  }
  return score;
}

interface SearchContext {
  nodes: number;
  maxNodes: number;
  deadline: number;
  aborted: boolean;
  now: () => number;
  /** Anti-Chess scores and ends differently, so the ruleset travels with the search rather than a flag. */
  anti: boolean;
}

/** The leaf score for `position`, in the terms of the ruleset being played. */
function leafScore(context: SearchContext, position: Position): number {
  return context.anti ? evaluateAnti(position) : evaluate(position);
}

/** Negamax with alpha-beta pruning. Returns the score for `position.sideToMove`. */
function search(position: Position, depth: number, alpha: number, beta: number, context: SearchContext): number {
  if (context.nodes >= context.maxNodes || context.now() >= context.deadline) {
    context.aborted = true;
    return leafScore(context, position);
  }
  context.nodes++;

  const moves = playableMoves(position);
  if (moves.length === 0) {
    if (context.anti) {
      // Anti-Chess ends the other way round: the side that cannot move has won, by having no pieces left or no legal
      // move. `+MATE` is the whole of it, and the sooner it arrives the better, which is what `depth` encodes.
      return MATE + depth;
    }
    // No move and in check is mate: worse the sooner it arrives, which is what `depth` encodes. No move and no check
    // is stalemate, worth nothing.
    return isInCheck(position) ? -(MATE + depth) : 0;
  }
  if (depth <= 0) return leafScore(context, position);

  let best = -Infinity;
  for (const move of moves) {
    const score = -search(applyMove(position, move), depth - 1, -beta, -alpha, context);
    if (score > best) best = score;
    if (best > alpha) alpha = best;
    if (alpha >= beta) break;
    if (context.aborted) break;
  }
  return best;
}

export interface ChooseMoveOptions {
  /** Plies to look ahead. Three is the default: enough to see a free piece and a mate in one. */
  depth?: number;
  /** A hard ceiling on positions visited, so a pathological board cannot run long. */
  maxNodes?: number;
  /** A wall-clock ceiling, checked between moves. */
  budgetMs?: number;
  /** Runs between root moves. Injected by tests so the search is synchronous there. */
  yieldTo?: () => Promise<void>;
  now?: () => number;
}

/**
 * The move the computer plays in `game`, or `null` when there is none — a finished position, or a ruleset the browser
 * opponent does not play.
 */
export async function chooseMove(game: ChessGame, mode: PlayMode, options: ChooseMoveOptions = {}): Promise<Move | null> {
  if (!aiPlays(mode)) return null;

  const root = game.position;
  const moves = playableMoves(root);
  if (moves.length === 0) return null;
  // A forced move needs no search, and returning it keeps a mate-in-one position from being scored instead of played.
  if (moves.length === 1) return moves[0];

  const depth = options.depth ?? 3;
  const yieldTo = options.yieldTo ?? (() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
  const now = options.now ?? (() => Date.now());
  const context: SearchContext = {
    nodes: 0,
    maxNodes: options.maxNodes ?? 80_000,
    deadline: now() + (options.budgetMs ?? 700),
    aborted: false,
    now,
    anti: mode === "anti",
  };

  let best = moves[0];
  let bestScore = -Infinity;

  for (let ply = 1; ply <= depth; ply++) {
    let alpha = -Infinity;
    let roundBest: Move | null = null;
    let roundScore = -Infinity;

    for (const move of moves) {
      const score = -search(applyMove(root, move), ply - 1, -Infinity, -alpha, context);
      if (score > roundScore) {
        roundScore = score;
        roundBest = move;
      }
      if (score > alpha) alpha = score;
      // Yield between root moves: each subtree is small, so the board can repaint between them.
      await yieldTo();
      if (context.aborted) break;
    }

    // A partial depth is still worth playing when it finished at least one root move.
    if (roundBest !== null) {
      best = roundBest;
      bestScore = roundScore;
    }
    if (context.aborted) break;
    // A found mate is not improved by looking deeper, and the search is the only thing the visitor is waiting on.
    if (bestScore >= MATE) break;
  }

  return best;
}

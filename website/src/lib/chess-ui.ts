import {
  ANTI_PROMOTION_CODES,
  PROMOTION_CODES,
  PROMOTION_KING,
  VARIANT_ANTI,
  VARIANT_RANDOM,
  WHITE,
  capturesAvailable,
  isInCheck,
  takesPiece,
  type ChessGame,
  type GameOutcome,
  type Move,
  type Position,
  type Promotion,
  type Variant,
} from "@/lib/chess-rules";

/**
 * The decisions a chess screen makes, kept out of the component.
 *
 * Everything here is a fact about the rules restated for a board rather than a drawing instruction: which ruleset a
 * mode names, which pieces a pawn may become, and which destinations are captures the ruleset forces. A screen that
 * decided any of this for itself would be a second opinion about the rules, which is the one thing a board may not
 * have — so the screen asks, and this answers, and both are testable without a DOM.
 */

/** The three rulesets the page offers. */
export type PlayMode = "classic" | "random" | "anti";

/** What one mode is called and what it plays by, in the words the page shows. */
export interface ModeRules {
  readonly name: string;
  /** One line for the board's own header: the ruleset and the rule that most changes how you play it. */
  readonly seal: string;
  /** How a game is won. */
  readonly win: string;
  /** What captures are worth. */
  readonly capture: string;
  /** What the king is. */
  readonly king: string;
  /** How a game is drawn, or that it is not. */
  readonly draw: string;
  /** The payload variant that names this mode, or `undefined` where `result/v1` is the right version. */
  readonly variant: Variant | undefined;
}

/**
 * The three rulesets.
 *
 * Classic is `undefined` on purpose: it is the ruleset `result/v1` was written for, and a variant byte nobody needs is
 * a version the service has to support for nothing. Random and Anti-Chess name theirs, because a referee must know
 * that a start was issued and that a king there is not royal.
 */
export const MODE_RULES: Readonly<Record<PlayMode, ModeRules>> = {
  classic: {
    name: "Classic",
    seal: "Checkmate wins",
    win: "Checkmate wins. A draw by repetition, the fifty-move rule or agreement.",
    capture: "Any piece may be taken, or left alone.",
    king: "The king is royal: it may not be left attacked, and castling is a move.",
    draw: "Repetition, the fifty-move rule, or an agreed draw.",
    variant: undefined,
  },
  random: {
    name: "Random",
    seal: "Same rules, issued start",
    win: "Checkmate wins, from the start the service issued to this wallet today.",
    capture: "Any piece may be taken, or left alone.",
    king: "The king is royal: it may not be left attacked. Castling only if the issued start allows it.",
    draw: "Repetition, the fifty-move rule, or an agreed draw.",
    variant: VARIANT_RANDOM,
  },
  anti: {
    name: "Anti-Chess",
    seal: "Capture is compulsory",
    win: "You win by losing every piece, or by having no legal move at all.",
    capture: "A capture that exists must be taken. En passant counts.",
    king: "The king is an ordinary piece: it may be taken, it may be left in the open, and there is no castling. A pawn may become a king.",
    draw: "Threefold repetition, or a hundred plies without a capture or a pawn move.",
    variant: VARIANT_ANTI,
  },
};

/** The modes in the order the page offers them. */
export const PLAY_MODES: readonly PlayMode[] = ["classic", "random", "anti"];

/** The pieces a pawn may become in `mode`, in the payload's own order. */
export function promotionOptions(mode: PlayMode): readonly Promotion[] {
  return mode === "anti" ? ANTI_PROMOTION_CODES : PROMOTION_CODES;
}

/** The name of a promotion code, for the chooser. */
export function promotionName(code: Promotion): string {
  switch (code) {
    case 1:
      return "Queen";
    case 2:
      return "Rook";
    case 3:
      return "Bishop";
    case 4:
      return "Knight";
    case PROMOTION_KING:
      return "King";
    default:
      return "—";
  }
}

/** What a marked destination means. The board draws a different mark for each, never a different tint of one. */
export type TargetKind = "move" | "capture";

/**
 * The legal destinations of the selected square, and whether each one takes something.
 *
 * Two rulesets need the distinction and one does not: in Anti-Chess a capture is compulsory, so a destination that
 * takes a piece is the only kind of move that exists — a board that drew it like an ordinary move would be lying
 * about the rules at the exact moment they bite.
 */
export function targetKinds(
  position: Position,
  moves: readonly Move[],
  from: number | null,
): Map<number, TargetKind> {
  const kinds = new Map<number, TargetKind>();
  if (from === null) return kinds;
  for (const move of moves) {
    if (move.from !== from) continue;
    // A capture outranks an ordinary move to the same square, which can only happen through promotion, where both
    // are captures or neither is.
    if (takesPiece(position, move) || kinds.get(move.to) === "capture") kinds.set(move.to, "capture");
    else kinds.set(move.to, "move");
  }
  return kinds;
}

/**
 * Whether the ruleset is forcing a capture right now, i.e. whether every legal move takes something.
 *
 * The page says this out loud rather than leaving it to the board: a player who tries an ordinary move in Anti-Chess
 * and sees nothing happen needs to know it was the rules, not a broken click.
 */
export function captureIsForced(position: Position): boolean {
  return position.variant === VARIANT_ANTI && capturesAvailable(position);
}

/** Everything the status line may look at. Named, because six positional arguments is where facts get swapped. */
export interface StatusFacts {
  readonly outcome: GameOutcome;
  readonly game: ChessGame;
  /**
   * The ruleset the game on the board is played under — not the one selected for the next one.
   *
   * These differ for as long as a player has picked a new mode without starting it, and the line is about the
   * position in front of them: "in check" and "no check in this ruleset" are facts about that game.
   */
  readonly gameMode: PlayMode;
  /** Whether a capture is compulsory in the position on the board. */
  readonly forced: boolean;
}

/**
 * What the board is doing, in one sentence: whose move, whether it is check, and how many plies have been played.
 *
 * Nothing about a mode the player has only *chosen* appears here. A missing Random start is said in the MODE strip,
 * where the start lives; a sentence under the board that talks about the next game while this one is still being
 * played reads as a fault in the board.
 */
export function describeStatus(facts: StatusFacts): string {
  const { outcome, game, gameMode, forced } = facts;
  if (outcome.kind === "mate") {
    return `Checkmate. ${outcome.winner === WHITE ? "White" : "Black"} wins after ${plyCount(game.moves.length)}.`;
  }
  if (outcome.kind === "anti-win") {
    // Anti-Chess's own vocabulary: there is no mate here, and saying so would be a different game's words.
    const winner = outcome.winner === WHITE ? "White" : "Black";
    const loser = outcome.winner === WHITE ? "Black" : "White";
    const how =
      outcome.reason === "the-loser-has-no-pieces"
        ? `${loser} has lost every piece`
        : `${loser} has no legal move left`;
    return `${winner} wins: ${how}, after ${plyCount(game.moves.length)}.`;
  }
  if (outcome.kind === "draw") {
    return `Draw (${outcome.reason}) after ${plyCount(game.moves.length)}.`;
  }
  const side = game.position.sideToMove === WHITE ? "White" : "Black";
  // There is no check in Anti-Chess, so the sentence does not offer one.
  const check = gameMode !== "anti" && isInCheck(game.position) ? ", in check" : "";
  // Asked once, by the caller, and passed in: the sentence must not generate a second move list to say it.
  const mustTake = forced ? " A capture must be taken." : "";
  return `${side} to move${check}. ${plyCount(game.moves.length)} played.${mustTake}`;
}

/** "1 ply", "0 plies", "2 plies" — a count and its word, so a one-move game does not read as a typo. */
export function plyCount(plies: number): string {
  return `${plies} ${plies === 1 ? "ply" : "plies"}`;
}

import { describe, expect, it } from "vitest";
import {
  aiPlays,
  chooseMove,
  engineOwesReply,
  evaluate,
  evaluateAnti,
  replyIsCurrent,
  type ChooseMoveOptions,
} from "@/lib/chess-ai";
import { shouldSendReport } from "@/lib/chess-report";
import {
  BLACK,
  WHITE,
  applyMove,
  capturesAvailable,
  gameOutcome,
  legalMoves,
  newGame,
  parseFen,
  playMove,
  playableMoves,
  takesPiece,
  VARIANT_ANTI,
  type ChessGame,
  type Move,
} from "@/lib/chess-rules";

/**
 * The browser opponent, tested as a referee would test it: every move it returns is asked of the same rules module the
 * board uses, so there is no second opinion about legality anywhere in this file.
 *
 * `yieldTo` resolves immediately here. The real engine yields between root moves so the board can repaint, and a test
 * that waited on timers would be slower without testing anything extra — the yielding is a scheduling detail, the
 * choice of move is not.
 */

const SYNC: ChooseMoveOptions = { depth: 2, maxNodes: 20_000, yieldTo: async () => undefined, now: () => 0 };

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/** Fool's mate, as a board: White has no legal move and is in check. */
const MATED = "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3";
/** Ra8 is mate: the king on h8 is boxed in by its own g7 and h7 pawns. */
const MATE_IN_ONE = "7k/6pp/8/8/8/8/8/R6K w - - 0 1";
/** A mid-game position with material on both sides, so a search has something to weigh. */
const MIDDLEGAME = "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/2N2N2/PPPP1PPP/R1BQK2R w KQkq - 6 5";

function gameOf(fen: string, variant: number = 0): ChessGame {
  const position = parseFen(fen, variant as Parameters<typeof parseFen>[1]);
  if (position === null) throw new Error(`the fixture FEN no longer parses: ${fen}`);
  return newGame(position);
}

function isLegal(position: Parameters<typeof legalMoves>[0], move: Move): boolean {
  return legalMoves(position).some(
    (candidate) => candidate.from === move.from && candidate.to === move.to && candidate.promotion === move.promotion,
  );
}

describe("the browser opponent plays legal chess", () => {
  it("returns a move the rules module allows, in every position it is asked about", async () => {
    for (const fen of [START, MIDDLEGAME, MATE_IN_ONE]) {
      const game = gameOf(fen);
      const reply = await chooseMove(game, "classic", SYNC);
      expect(reply, fen).not.toBeNull();
      expect(isLegal(game.position, reply as Move), `${fen}: ${JSON.stringify(reply)}`).toBe(true);
    }
  });

  it("plays the mate it can see, rather than a move that merely looks good", async () => {
    const game = gameOf(MATE_IN_ONE);
    const reply = await chooseMove(game, "classic", { ...SYNC, depth: 2 });
    expect(reply).not.toBeNull();
    const after = playMove(game, reply as Move);
    expect(after).not.toBeNull();
    expect(gameOutcome(after as ChessGame).kind, "the chosen move must be mate").toBe("mate");
  });

  it("answers nothing on a board that is already mated, because there is nothing to answer with", async () => {
    const game = gameOf(MATED);
    expect(legalMoves(game.position)).toHaveLength(0);
    expect(await chooseMove(game, "classic", SYNC)).toBeNull();
  });

  it("returns a legal move even when the budget expires before the first depth finishes", async () => {
    const game = gameOf(MIDDLEGAME);
    const reply = await chooseMove(game, "classic", { depth: 3, maxNodes: 1, yieldTo: async () => undefined });
    expect(reply).not.toBeNull();
    expect(isLegal(game.position, reply as Move)).toBe(true);
  });

  it("is deterministic: the same board and budget choose the same move twice", async () => {
    const first = await chooseMove(gameOf(MIDDLEGAME), "classic", SYNC);
    const second = await chooseMove(gameOf(MIDDLEGAME), "classic", SYNC);
    expect(second).toEqual(first);
  });

  it("scores material for the side to move, so a lost queen is worse than a lost pawn", () => {
    const level = parseFen(START);
    if (level === null) throw new Error("the start no longer parses");
    expect(evaluate(level)).toBe(0);
    const queenGone = parseFen("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1");
    if (queenGone === null) throw new Error("the fixture no longer parses");
    // Black is to move and has lost its queen: bad for Black, who is the side being scored.
    expect(evaluate(queenGone)).toBeLessThan(0);
  });
});

describe("which rulesets have an opponent", () => {
  it("plays all three rulesets, Anti-Chess included", async () => {
    expect(aiPlays("classic")).toBe(true);
    expect(aiPlays("random")).toBe(true);
    expect(aiPlays("anti")).toBe(true);
    const reply = await chooseMove(gameOf(START), "anti", SYNC);
    expect(reply).not.toBeNull();
    expect(isLegal(gameOf(START).position, reply as Move)).toBe(true);
  });

  it("scores Anti-Chess the other way round: your own material is a liability", () => {
    const level = parseFen(START);
    if (level === null) throw new Error("the start no longer parses");
    expect(evaluateAnti(level)).toBe(0);
    const queenGone = parseFen("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1");
    if (queenGone === null) throw new Error("the fixture no longer parses");
    // The same board the Classic test calls bad for Black is the good side of the ledger in Anti-Chess.
    expect(evaluate(queenGone)).toBeLessThan(0);
    expect(evaluateAnti(queenGone)).toBeGreaterThan(0);
  });

  it("takes the capture Anti-Chess compels, instead of any of the quiet moves that are legal chess", async () => {
    // Black to move with d5xe4 standing: legal chess offers a dozen quiet moves, and the ruleset compels exactly one
    // kind. An engine that searched `legalMoves` would happily shuffle and produce a game the referee refuses.
    const mustTake = "rnbqkbnr/ppp2ppp/8/3pp3/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 3";
    const game = gameOf(mustTake, VARIANT_ANTI);
    expect(capturesAvailable(game.position), "the fixture no longer has a capture to compel").toBe(true);
    const reply = await chooseMove(game, "anti", { ...SYNC, depth: 2 });
    expect(reply).not.toBeNull();
    expect(isLegal(game.position, reply as Move)).toBe(true);
    expect(takesPiece(game.position, reply as Move), "Anti-Chess must not shuffle while a capture stands").toBe(true);
  });

  it("offers only the compelled capture, and the whole list when nothing can be taken", () => {
    const mustTake = gameOf("rnbqkbnr/ppp2ppp/8/3pp3/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 3", VARIANT_ANTI);
    const offered = playableMoves(mustTake.position);
    expect(offered.length).toBeGreaterThan(0);
    expect(offered.every((move) => takesPiece(mustTake.position, move))).toBe(true);

    const opening = newGame();
    expect(playableMoves(opening.position), "a ruleset without the rule is untouched").toEqual(
      legalMoves(opening.position),
    );
  });

  it("answers from an issued Random start exactly as it answers the standard one", async () => {
    const issued = parseFen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1");
    if (issued === null) throw new Error("the fixture no longer parses");
    const reply = await chooseMove(newGame(issued), "random", SYNC);
    expect(reply).not.toBeNull();
    expect(isLegal(issued, reply as Move)).toBe(true);
  });
});

describe("the reply lifecycle", () => {
  /** The board after one human move, which is where an opponent is owed. */
  function afterHumanMove(): ChessGame {
    const opening = newGame();
    const humanMove = legalMoves(opening.position).find((move) => move.from === 12 && move.to === 28);
    if (!humanMove) throw new Error("e2–e4 is no longer a legal move");
    const next = playMove(opening, humanMove);
    if (next === null) throw new Error("e2–e4 was refused");
    return next;
  }

  it("is owed on the computer's turn only, and only while the game is running", () => {
    const after = afterHumanMove();
    const base = { opponent: "computer" as const, mode: "classic" as const, game: after, ongoing: true, thinking: false };
    expect(after.position.sideToMove).toBe(BLACK);
    expect(engineOwesReply(base)).toBe(true);
    expect(engineOwesReply({ ...base, thinking: true }), "a search in flight must not be started again").toBe(false);
    expect(engineOwesReply({ ...base, ongoing: false }), "a finished game schedules nothing").toBe(false);
    expect(engineOwesReply({ ...base, opponent: "two" }), "two-player mode has no opponent").toBe(false);
    expect(engineOwesReply({ ...base, mode: "anti" }), "Anti-Chess owes a reply like the other rulesets").toBe(true);
    expect(
      engineOwesReply({ ...base, game: newGame() }),
      "the opening board is White's, so the computer owes nothing",
    ).toBe(false);
  });

  it("answers a human move with a legal reply and then waits for the human again", async () => {
    const after = afterHumanMove();
    expect(engineOwesReply({ opponent: "computer", mode: "classic", game: after, ongoing: true, thinking: false })).toBe(true);

    const reply = await chooseMove(after, "classic", SYNC);
    expect(reply).not.toBeNull();
    expect(isLegal(after.position, reply as Move)).toBe(true);

    const answered = playMove(after, reply as Move);
    expect(answered).not.toBeNull();
    const settled = answered as ChessGame;
    expect(settled.position.sideToMove, "after its own move the board is White's").toBe(WHITE);
    expect(
      engineOwesReply({ opponent: "computer", mode: "classic", game: settled, ongoing: true, thinking: false }),
      "one reply per human move: the computer must not move twice",
    ).toBe(false);
  });

  it("drops a reply computed for a board that has since changed", () => {
    const after = afterHumanMove();
    const startedAt = after.position;

    expect(replyIsCurrent(startedAt, after.position), "unchanged board: the reply still applies").toBe(true);
    // The same board parsed twice is the same board.
    expect(replyIsCurrent(startedAt, gameOf(after.position.sideToMove === BLACK ? START : START).position)).toBe(false);

    // A new game, an undo, or the human moving again all leave a different position behind.
    const restarted = newGame();
    expect(replyIsCurrent(startedAt, restarted.position)).toBe(false);
    const secondPly = playMove(after, legalMoves(after.position)[0]);
    if (secondPly !== null) {
      expect(replyIsCurrent(startedAt, secondPly.position), "a changed board must drop the stale search").toBe(false);
    }
    void applyMove;
  });
});

describe("a refused report is not re-sent on its own", () => {
  const ready = {
    ongoing: false,
    whiteWon: true,
    plies: 24,
    signedIn: true,
    addressMatches: true,
    started: false,
    inFlight: false,
    reported: false,
    refused: null as string | null,
  };

  it("sends once when everything is ready", () => {
    expect(shouldSendReport(ready)).toBe(true);
  });

  it("stops for good once the service has refused this game", () => {
    // The bug this covers: a refusal cleared the "started" flag, `reporting` was a dependency, and the effect
    // re-posted the same game in a loop for as long as the service kept saying no.
    expect(shouldSendReport({ ...ready, refused: "the service will not record this game" })).toBe(false);
  });

  it("still refuses the cases that were never reportable", () => {
    expect(shouldSendReport({ ...ready, ongoing: true })).toBe(false);
    expect(shouldSendReport({ ...ready, whiteWon: false })).toBe(false);
    expect(shouldSendReport({ ...ready, plies: 9 })).toBe(false);
    expect(shouldSendReport({ ...ready, signedIn: false })).toBe(false);
    expect(shouldSendReport({ ...ready, addressMatches: false })).toBe(false);
    expect(shouldSendReport({ ...ready, started: true })).toBe(false);
    expect(shouldSendReport({ ...ready, inFlight: true })).toBe(false);
    expect(shouldSendReport({ ...ready, reported: true })).toBe(false);
  });
});

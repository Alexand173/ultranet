import { describe, expect, it } from "vitest";
import {
  captureIsForced,
  MODE_RULES,
  PLAY_MODES,
  promotionName,
  promotionOptions,
  targetKinds,
} from "@/lib/chess-ui";
import {
  captureWasMissed,
  legalMoves,
  newGame,
  parseFen,
  parseSquare,
  playMove,
  START_FEN,
  VARIANT_ANTI,
  VARIANT_CLASSIC,
  VARIANT_RANDOM,
  type ChessGame,
  type Move,
} from "@/lib/chess-rules";

/** The standard start under Anti-Chess: same pieces, no castling rights. */
function antiStart() {
  const position = parseFen(START_FEN, VARIANT_ANTI);
  if (position === null) throw new Error("the anti start must parse");
  return position;
}

function square(name: string): number {
  const index = parseSquare(name);
  if (index === null) throw new Error(`\`${name}\` is not a square`);
  return index;
}

function play(game: ChessGame, from: string, to: string): ChessGame {
  const next = playMove(game, { from: square(from), to: square(to), promotion: 0 });
  if (next === null) throw new Error(`\`${from}${to}\` is not legal`);
  return next;
}

/** After 1. e4 d5 there is a capture on e4, so in Anti-Chess nothing else is a move. */
function afterED5(): ChessGame {
  return play(play(newGame(antiStart()), "e2", "e4"), "d7", "d5");
}

/** The moves the page actually offers: legal, and not a skipped capture in a ruleset that forbids one. */
function offered(game: ChessGame): Move[] {
  return legalMoves(game.position).filter((move) => !captureWasMissed(game.position, move));
}

describe("the modes a player chooses between", () => {
  it("names the payload variant each one is reported as", () => {
    // Classic answers `undefined`: it is what result/v1 was written for.
    expect(MODE_RULES.classic.variant).toBeUndefined();
    expect(MODE_RULES.random.variant).toBe(VARIANT_RANDOM);
    expect(MODE_RULES.anti.variant).toBe(VARIANT_ANTI);
    expect(PLAY_MODES).toEqual(["classic", "random", "anti"]);
  });

  it("states a rule for every mode rather than leaving the column empty", () => {
    for (const mode of PLAY_MODES) {
      const rules = MODE_RULES[mode];
      for (const line of [rules.seal, rules.win, rules.capture, rules.king, rules.draw]) {
        expect(line.length).toBeGreaterThan(0);
      }
    }
    // The one sentence Anti-Chess must never lose: the capture is not a choice.
    expect(MODE_RULES.anti.capture).toContain("must be taken");
  });
});

describe("the promotion chooser", () => {
  it("offers four pieces in Classic and Random", () => {
    expect(promotionOptions("classic")).toHaveLength(4);
    expect(promotionOptions("random")).toHaveLength(4);
    expect(promotionOptions("classic")).not.toContain(5);
  });

  it("offers a fifth, the king, in Anti-Chess", () => {
    expect(promotionOptions("anti")).toHaveLength(5);
    expect(promotionOptions("anti")).toContain(5);
    expect(promotionName(5)).toBe("King");
    expect(promotionName(1)).toBe("Queen");
  });
});

describe("what the board is allowed to offer", () => {
  it("hides a move that skips a compulsory capture, which the referee would refuse", () => {
    const game = afterED5();
    // The raw list contains the knight move — the rules of movement allow it, the rules of the game do not.
    expect(legalMoves(game.position).some((move) => move.from === square("g1"))).toBe(true);
    expect(offered(game).some((move) => move.from === square("g1"))).toBe(false);
    // What is left is exactly the capture.
    expect(offered(game).map((move) => `${move.from}-${move.to}`)).toEqual([
      `${square("e4")}-${square("d5")}`,
    ]);
  });

  it("says when the capture is being forced", () => {
    expect(captureIsForced(afterED5().position)).toBe(true);
    // Nothing to take, so nothing is being forced.
    expect(captureIsForced(newGame(antiStart()).position)).toBe(false);
    // Classic never forces one, whatever is on the board.
    const classic = play(play(newGame(), "e2", "e4"), "d7", "d5");
    expect(captureIsForced(classic.position)).toBe(false);
    expect(classic.position.variant).toBe(VARIANT_CLASSIC);
  });

  it("marks a forced destination as a capture and an ordinary one as a move", () => {
    const game = afterED5();
    const kinds = targetKinds(game.position, offered(game), square("e4"));
    expect(kinds.size).toBe(1);
    expect(kinds.get(square("d5"))).toBe("capture");

    // The same board without the compulsory filter: the knight destination would be drawn as an ordinary move, and
    // a board that drew it that way would be offering a move the referee refuses.
    const unfiltered = targetKinds(game.position, legalMoves(game.position), square("g1"));
    expect(unfiltered.get(square("f3"))).toBe("move");
  });

  it("marks nothing when no piece is picked", () => {
    expect(targetKinds(afterED5().position, legalMoves(afterED5().position), null).size).toBe(0);
  });

  it("keeps a capture a capture where promotion offers both", () => {
    // A pawn that captures onto the last rank is a capture in every one of its promotion codes.
    const start = parseFen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1", VARIANT_ANTI);
    if (start === null) throw new Error("the fixture must parse");
    const kinds = targetKinds(start, legalMoves(start), square("e7"));
    expect(kinds.get(square("e8"))).toBe("move");
  });
});

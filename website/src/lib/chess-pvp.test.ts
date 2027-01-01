import { describe, expect, it } from "vitest";
import {
  boardForMode,
  boardFromTranscript,
  bothStakesHeld,
  claimFor,
  colourOfPlayer,
  formatMatchCode,
  isFinished,
  isMatchCode,
  matchStateSentence,
  moveFromUci,
  needsAcceptance,
  newMatchId,
  normaliseMatchCode,
  otherColour,
  plyColour,
  reportOffer,
  sideOf,
  stakeOf,
  uciOf,
  winnerOf,
  CLAIM_DRAW,
  CLAIM_LOSS,
  CLAIM_WIN,
} from "@/lib/chess-pvp";
import { newGame, PROMOTION_QUEEN, VARIANT_ANTI, VARIANT_CLASSIC, type Move } from "@/lib/chess-rules";
import type { MatchMovesReport, MatchReport } from "@/lib/matches";

/** Scholar's mate: the shortest game a PvP board will ever be asked to draw. */
const SCHOLARS_MATE = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];

const WHITE_ADDRESS = "1".repeat(64);
const BLACK_ADDRESS = "2".repeat(64);

function match(overrides: Partial<MatchReport> = {}): MatchReport {
  return {
    game: "chess",
    matchId: "abcdef0123456789",
    chainId: 3,
    white: WHITE_ADDRESS,
    black: BLACK_ADDRESS,
    mode: "classic",
    state: "active",
    outcome: null,
    whiteStake: null,
    blackStake: null,
    ...overrides,
  };
}

function transcript(overrides: Partial<MatchMovesReport> = {}): MatchMovesReport {
  return {
    matchId: "abcdef0123456789",
    plies: 7,
    matchState: "playing",
    moves: SCHOLARS_MATE,
    verified: true,
    reason: null,
    turn: "white",
    outcome: "white_wins",
    ...overrides,
  };
}

describe("who owns a ply", () => {
  it("gives the odd plies to White, because White moves first", () => {
    expect(plyColour(1)).toBe("white");
    expect(plyColour(2)).toBe("black");
    expect(plyColour(7)).toBe("white");
    expect(() => plyColour(0)).toThrow();
  });

  it("encodes the side the payload encodes", () => {
    expect(sideOf("white")).toBe(0);
    expect(sideOf("black")).toBe(1);
    expect(otherColour("white")).toBe("black");
  });
});

describe("a match code", () => {
  it("is the id, grouped for reading and never stored that way", () => {
    expect(formatMatchCode("a1b2c3d4e5f6a7b8")).toBe("a1b2 c3d4 e5f6 a7b8");
    expect(normaliseMatchCode("A1B2 C3D4-E5F6 a7b8")).toBe("a1b2c3d4e5f6a7b8");
  });

  it("accepts what the phone issues and what the service accepts", () => {
    expect(isMatchCode("a1b2 c3d4 e5f6 a7b8")).toBe(true);
    // A phone-issued id is what a person retypes; the service also accepts a 36-character uuid-shaped id.
    expect(isMatchCode("3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44")).toBe(true);
    expect(isMatchCode("short")).toBe(false);
    expect(isMatchCode("a1b2c3d4e5f6a7b!")).toBe(false);
  });

  it("is generated in the shape the phone understands", () => {
    const id = newMatchId();
    expect(id).toMatch(/^[0-9a-f]{16}$/);
    expect(newMatchId()).not.toBe(id);
  });
});

describe("the wire's name for a move", () => {
  it("round-trips a quiet move and a promotion", () => {
    const quiet: Move = { from: 12, to: 28, promotion: 0 };
    expect(uciOf(quiet)).toBe("e2e4");
    expect(moveFromUci("e2e4")).toEqual({ from: 12, to: 28, promotion: 0 });

    const promoting: Move = { from: 48, to: 56, promotion: PROMOTION_QUEEN };
    expect(uciOf(promoting)).toBe("a7a8q");
    expect(moveFromUci("a7a8q")).toEqual({ from: 48, to: 56, promotion: PROMOTION_QUEEN });
  });

  it("refuses anything that is not UCI", () => {
    expect(moveFromUci("e2")).toBeNull();
    expect(moveFromUci("i2i4")).toBeNull();
    expect(moveFromUci("e2e4k")).toBeNull();
  });
});

describe("a verified transcript", () => {
  it("folds into the position that was played", () => {
    const game = boardFromTranscript(newGame(), SCHOLARS_MATE);
    expect(game).not.toBeNull();
    expect(game?.moves).toHaveLength(7);
  });

  it("folds to nothing when a move is illegal, rather than to a partial board", () => {
    expect(boardFromTranscript(newGame(), ["e2e5"])).toBeNull();
    expect(boardFromTranscript(newGame(), [...SCHOLARS_MATE, "e1e8"])).toBeNull();
  });
});

describe("a decided game", () => {
  it("names its winner, and only when the service verified it", () => {
    expect(winnerOf(transcript())).toBe("white");
    expect(winnerOf(transcript({ outcome: "black_wins" }))).toBe("black");
    expect(winnerOf(transcript({ outcome: "draw" }))).toBe("draw");
    expect(winnerOf(transcript({ verified: false }))).toBeNull();
    expect(winnerOf(transcript({ outcome: "ongoing" }))).toBeNull();
  });

  it("is finished only when the service said so", () => {
    expect(isFinished(transcript())).toBe(true);
    expect(isFinished(transcript({ outcome: "ongoing" }))).toBe(false);
    expect(isFinished(transcript({ verified: false }))).toBe(false);
    expect(isFinished(null)).toBe(false);
  });
});

describe("the claim a side files", () => {
  it("is win, loss or draw from that side's point of view", () => {
    expect(claimFor("white", "white")).toBe(CLAIM_WIN);
    expect(claimFor("white", "black")).toBe(CLAIM_LOSS);
    expect(claimFor("draw", "white")).toBe(CLAIM_DRAW);
  });

  it("is offered only for a verified, decided, still-playing match", () => {
    expect(reportOffer(transcript(), match({ state: "playing" }), "white")?.claim).toBe(CLAIM_WIN);
    expect(reportOffer(transcript(), match({ state: "playing" }), "black")?.claim).toBe(CLAIM_LOSS);
    // Settled: a second event would be refused with `event_already_recorded`, so no button is offered.
    expect(reportOffer(transcript(), match({ state: "settled" }), "white")).toBeNull();
    // Unverified: the board is not a game yet.
    expect(reportOffer(transcript({ verified: false }), match({ state: "playing" }), "white")).toBeNull();
    // Still running: nothing to report.
    expect(reportOffer(transcript({ outcome: "ongoing" }), match({ state: "playing" }), "white")).toBeNull();
  });
});

describe("who a wallet is in a match", () => {
  it("is decided by the declaration, case-insensitively", () => {
    expect(colourOfPlayer(match(), WHITE_ADDRESS)).toBe("white");
    expect(colourOfPlayer(match(), BLACK_ADDRESS.toUpperCase())).toBe("black");
    expect(colourOfPlayer(match(), "3".repeat(64))).toBeNull();
    expect(colourOfPlayer(match(), "")).toBeNull();
  });

  // The bug this pins: the declaration names both wallets, so the wallet about to accept is already `black` in the
  // row it read. Reading that as "already a player" is what left a created match `pending` for ever — the joiner
  // was told the code was its own match and no acceptance was ever signed.
  it("has an acceptance to sign when it is the named Black of a pending match", () => {
    expect(needsAcceptance(match({ state: "pending" }), BLACK_ADDRESS)).toBe(true);
    expect(needsAcceptance(match({ state: "pending" }), BLACK_ADDRESS.toUpperCase())).toBe(true);
  });

  it("has nothing to sign when it created the match or the match is already agreed", () => {
    expect(needsAcceptance(match({ state: "pending" }), WHITE_ADDRESS)).toBe(false);
    expect(needsAcceptance(match({ state: "active" }), BLACK_ADDRESS)).toBe(false);
    expect(needsAcceptance(match({ state: "playing" }), BLACK_ADDRESS)).toBe(false);
    expect(needsAcceptance(match({ state: "settled" }), BLACK_ADDRESS)).toBe(false);
    expect(needsAcceptance(match({ state: "pending" }), "3".repeat(64))).toBe(false);
  });
});

describe("the stakes", () => {
  it("are both held only when both sides signed one", () => {
    expect(bothStakesHeld(match({ whiteStake: "held", blackStake: "held" }))).toBe(true);
    expect(bothStakesHeld(match({ whiteStake: "held", blackStake: null }))).toBe(false);
    expect(bothStakesHeld(match({ whiteStake: "held", blackStake: "released" }))).toBe(false);
  });

  it("belong to a colour, whichever side is asking", () => {
    const row = match({ whiteStake: "held", blackStake: "released" });
    expect(stakeOf(row, "white")).toBe("held");
    expect(stakeOf(row, "black")).toBe("released");
  });
});

describe("the sentence a player reads", () => {
  it("comes from the service's state, not from a guess", () => {
    expect(matchStateSentence(match({ state: "pending" }), "white")).toContain("Waiting");
    expect(matchStateSentence(match({ state: "active", whiteStake: "held", blackStake: "held" }), "white")).toContain(
      "Both stakes",
    );
    expect(matchStateSentence(match({ state: "playing" }), "white")).toContain("in progress");
    expect(matchStateSentence(match({ state: "settled" }), "white")).toContain("result");
  });
});

describe("the ruleset a match is played under", () => {
  it("starts the board the way the ruleset spells it", () => {
    expect(boardForMode("classic").start.variant).toBe(VARIANT_CLASSIC);
    expect(boardForMode("anti").start.variant).toBe(VARIANT_ANTI);
  });

  it("refuses to fold a ply the ruleset does not offer", () => {
    // `1.e4 d5 2.Nf3`: an ordinary Classic game, and an illegal Anti-Chess one — the e4 pawn can take the d5 pawn, and
    // in Anti-Chess a capture that can be made must be made. The service's referee refuses the same ply, so a board
    // that folded it would draw a position neither player ever had.
    const plies = ["e2e4", "d7d5", "g1f3"];
    expect(boardFromTranscript(boardForMode("classic"), plies)).not.toBeNull();
    expect(boardFromTranscript(boardForMode("anti"), plies)).toBeNull();
  });

  it("still folds a game the ruleset allows in both", () => {
    // `1.e4 d5 2.exd5 Qxd5`: every move after the first two is a capture, so the compulsory-capture rule has nothing
    // to object to. The refusal above is about that one quiet ply, not about the anti rules refusing everything — and
    // the scholar's mate, which this suite folds on a classic board, is exactly a game anti refuses: `Bc4` attacks
    // `f7`, so `Qh5` at ply five leaves a capture on the board.
    const capturing = ["e2e4", "d7d5", "e4d5", "d8d5"];
    expect(boardFromTranscript(boardForMode("anti"), capturing)).not.toBeNull();
    expect(boardFromTranscript(boardForMode("classic"), capturing)).not.toBeNull();
    expect(boardFromTranscript(boardForMode("anti"), SCHOLARS_MATE)).toBeNull();
  });
});

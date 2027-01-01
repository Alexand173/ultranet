import { describe, expect, it, vi } from "vitest";
import {
  declareMatch,
  matchMovePath,
  matchMovesPath,
  matchPath,
  matchStartPath,
  MatchError,
  readMovesReport,
  readMatchReport,
  startMatch,
  submitMatchMove,
  type MatchDeclarationRequest,
} from "@/lib/matches";
import type { gamesPost } from "@/lib/games-transport";

/**
 * The wire, and what this client refuses to read from it.
 *
 * The two facts a PvP screen shows are the match's `state` and whether the service *verified* a transcript. A parser
 * that defaulted either would turn "not confirmed" into "confirmed", so a missing field is an error here rather than
 * a zero value.
 */

const GAME = "530bc94d06453de7d659cf0c5ca53487";
const MATCH = "abcdef0123456789";

const declaration: MatchDeclarationRequest = {
  action: "create",
  game_id: GAME,
  chain_id: 3,
  match_id: MATCH,
  white: "1".repeat(64),
  black: "2".repeat(64),
  nonce: "abcdef0123456789",
  timestamp: 1_800_000_000,
  proof: { public_key: "aa", signature: "bb" },
};

const answer = {
  success: true,
  game: "chess",
  match_id: MATCH,
  chain_id: 3,
  white: "1".repeat(64),
  black: "2".repeat(64),
  state: "active",
  outcome: null,
  stakes: { white: "held", black: null },
};

describe("the routes", () => {
  it("are the service's own, by registry game and match id", () => {
    expect(matchPath(GAME, MATCH)).toBe(`/api/games/matches/${GAME}/${MATCH}`);
    expect(matchMovesPath(GAME, MATCH)).toBe(`/api/games/matches/${GAME}/${MATCH}/moves`);
    expect(matchStartPath(GAME, MATCH)).toBe(`/api/games/matches/${GAME}/${MATCH}/start`);
    expect(matchMovePath(GAME, MATCH)).toBe(`/api/games/matches/${GAME}/${MATCH}/move`);
  });
});

describe("a declaration", () => {
  it("posts the shape the service reads", async () => {
    const post = vi.fn<typeof gamesPost>(async () => answer);
    await declareMatch(declaration, post);
    expect(post).toHaveBeenCalledTimes(1);
    const [path, body] = post.mock.calls[0];
    expect(path).toBe("/api/games/matches");
    expect(body).toMatchObject({
      action: "create",
      game_id: GAME,
      chain_id: 3,
      match_id: MATCH,
      white: "1".repeat(64),
      black: "2".repeat(64),
      proof: { public_key: "aa", signature: "bb" },
    });
  });

  it("refuses locally what the service would refuse after a signature", async () => {
    const post = vi.fn<typeof gamesPost>(async () => answer);
    await expect(declareMatch({ ...declaration, black: declaration.white }, post)).rejects.toBeInstanceOf(MatchError);
    await expect(declareMatch({ ...declaration, white: "not-an-address" }, post)).rejects.toBeInstanceOf(MatchError);
    await expect(declareMatch({ ...declaration, match_id: "short" }, post)).rejects.toBeInstanceOf(MatchError);
    await expect(declareMatch({ ...declaration, nonce: "ABCDEF0123456789" }, post)).rejects.toBeInstanceOf(MatchError);
    await expect(
      declareMatch({ ...declaration, proof: { public_key: "aa", signature: "ZZ" } }, post),
    ).rejects.toBeInstanceOf(MatchError);
    expect(post).not.toHaveBeenCalled();
  });
});

describe("reading a match", () => {
  it("takes the state the service named, with both stakes", () => {
    const report = readMatchReport(answer);
    expect(report.state).toBe("active");
    expect(report.whiteStake).toBe("held");
    expect(report.blackStake).toBeNull();
    expect(report.white).toBe("1".repeat(64));
  });

  it("refuses a state it does not know rather than guessing one", () => {
    expect(() => readMatchReport({ ...answer, state: "paused" })).toThrow(MatchError);
    expect(() => readMatchReport({ ...answer, state: undefined })).toThrow(MatchError);
  });
});

describe("reading a transcript", () => {
  it("keeps the turn and the outcome only when the service verified it", () => {
    const verified = readMovesReport({
      match_id: MATCH,
      plies: 2,
      match_state: "playing",
      moves: ["e2e4", "e7e5"],
      verified: true,
      turn: "white",
      outcome: "ongoing",
    });
    expect(verified.verified).toBe(true);
    expect(verified.turn).toBe("white");
    expect(verified.outcome).toBe("ongoing");

    const unverified = readMovesReport({
      match_id: MATCH,
      plies: 2,
      match_state: "playing",
      moves: ["e2e4", "e7e5"],
      verified: false,
      reason: "the referee refused this transcript",
      turn: "white",
      outcome: "white_wins",
    });
    expect(unverified.verified).toBe(false);
    // An unverified answer carries no position: a board drawn from it would be somebody's claim.
    expect(unverified.turn).toBeNull();
    expect(unverified.outcome).toBeNull();
    expect(unverified.reason).toContain("referee");
  });

  it("refuses a body without moves or with a turn it cannot read", () => {
    expect(() => readMovesReport({ match_id: MATCH, plies: 0, verified: true })).toThrow(MatchError);
    expect(() => readMovesReport({ match_id: MATCH, plies: 1, moves: [], verified: true, turn: "green" })).toThrow(
      MatchError,
    );
  });
});

// The service's `MoveRequest` and `MatchStartRequest` both take the game and the match from the path and both say
// `deny_unknown_fields`. Repeating those two ids in the body is not a harmless extra: it is refused as
// "the request body is not the JSON this route accepts", with no field named, and the match never leaves its lobby.
describe("a ply", () => {
  const ply = {
    chain_id: 3,
    ply: 6,
    move: "d1h5",
    nonce: "abcdef0123456789",
    timestamp: 1_800_000_000,
    proof: { public_key: "aa", signature: "bb" },
  };

  it("travels in a body that carries nothing the route did not ask for", async () => {
    const post = vi.fn<typeof gamesPost>(async () => ({ success: true, match_id: MATCH, ply: 6, by: "white", plies: 6 }));
    await submitMatchMove({ gameId: GAME, chainId: 3, matchId: MATCH }, ply, post);
    const [path, body] = post.mock.calls[0];
    expect(path).toBe(`/api/games/matches/${GAME}/${MATCH}/move`);
    expect(body).toEqual(ply);
    expect(body).not.toHaveProperty("game_id");
    expect(body).not.toHaveProperty("match_id");
  });
});

describe("a start", () => {
  const start = {
    chain_id: 3,
    nonce: "abcdef0123456789",
    timestamp: 1_800_000_000,
    proof: { public_key: "aa", signature: "bb" },
  };

  it("travels in a body that carries nothing the route did not ask for", async () => {
    const post = vi.fn<typeof gamesPost>(async () => ({
      success: true,
      game: GAME,
      match_id: MATCH,
      chain_id: 3,
      white: "1".repeat(64),
      black: "2".repeat(64),
      state: "playing",
      outcome: null,
      white_stake: "held",
      black_stake: "held",
    }));
    await startMatch({ gameId: GAME, chainId: 3, matchId: MATCH }, start, post);
    const [path, body] = post.mock.calls[0];
    expect(path).toBe(`/api/games/matches/${GAME}/${MATCH}/start`);
    expect(body).toEqual(start);
    expect(body).not.toHaveProperty("game_id");
    expect(body).not.toHaveProperty("match_id");
  });
});

describe("the ruleset a match names", () => {
  const report = (extra: Record<string, unknown>) => ({
    game: "chess",
    match_id: "abcdef0123456789",
    chain_id: 3,
    white: "1".repeat(64),
    black: "2".repeat(64),
    state: "pending",
    ...extra,
  });

  it("is read from the service, not chosen here", () => {
    expect(readMatchReport(report({ mode: "anti" })).mode).toBe("anti");
    expect(readMatchReport(report({ mode: "classic" })).mode).toBe("classic");
  });

  it("is Classic for an answer that predates the field", () => {
    // A deployment older than the mode column describes a match that could only have been Classic, so that is what
    // the reader answers — the alternative would be refusing to show a match that exists.
    expect(readMatchReport(report({})).mode).toBe("classic");
  });

  it("refuses a ruleset this client does not play", () => {
    expect(() => readMatchReport(report({ mode: "blitz" }))).toThrow(MatchError);
  });
});

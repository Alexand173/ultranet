import { describe, expect, it } from "vitest";
import {
  buildEventPreimage,
  buildMatchPreimage,
  buildMovePreimage,
  buildStartPreimage,
  carriesSide,
  eventDigest,
  matchDigest,
  moveDigest,
  startDigest,
  stateCommitment,
  timestampWithinWindow,
  MAX_MATCH_PLIES,
  PROOF_WINDOW_SECONDS,
  type MatchEventTerms,
} from "@/lib/match-signing";
import { toHex } from "@/lib/chess-result";

/**
 * The bytes, pinned to the service's own.
 *
 * Every digest below is asserted against a value that was produced *outside* TypeScript: the match and the event
 * against constants in `src/games/matches.rs` and `src/games/event.rs` (which the Rust tests pin in turn, so the
 * service cannot drift either), and the start and the move against an independent implementation of the same layout.
 *
 * That matters more than coverage: a field in the wrong order verifies nowhere and fails with "the event proof did not
 * verify", which names no byte. These tests name the byte.
 */

const GAME = "530bc94d06453de7d659cf0c5ca53487";
const CHAIN = 3;
const MATCH = "abcdef0123456789";
const MATCH_UUID = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44";
const NONCE = "abcdef0123456789";
const TIMESTAMP = 1_800_000_000;
const WHITE = "1".repeat(64);
const BLACK = "2".repeat(64);

describe("the declaration", () => {
  it("is the digest the service pins", () => {
    // `matches.rs::the_canonical_bytes_are_pinned_for_the_clients`.
    const digest = matchDigest({
      gameId: GAME,
      chainId: CHAIN,
      matchId: MATCH,
      white: WHITE,
      black: BLACK,
      nonce: NONCE,
      timestamp: TIMESTAMP,
    });
    expect(toHex(digest)).toBe("2d27831ccd70c076d28e1afc3258389e4cb37f325a9eef2dd21ab6fcc99fd0f3");
  });

  it("starts with its domain and carries every field once", () => {
    const preimage = buildMatchPreimage({
      gameId: GAME,
      chainId: CHAIN,
      matchId: MATCH,
      white: WHITE,
      black: BLACK,
      nonce: NONCE,
      timestamp: TIMESTAMP,
    });
    // 22 domain + 4+32 game + 4 chain + 4+16 match + 4+64 white + 4+64 black + 4+16 nonce + 8 timestamp.
    expect(preimage.length).toBe(22 + 36 + 4 + 20 + 68 + 68 + 20 + 8);
    expect(toHex(preimage.slice(0, 22))).toBe(toHex(new TextEncoder().encode("UltraNet/game-match/v1")));
  });

  it("changes when either player changes", () => {
    const base = { gameId: GAME, chainId: CHAIN, matchId: MATCH, nonce: NONCE, timestamp: TIMESTAMP };
    const one = toHex(matchDigest({ ...base, white: WHITE, black: BLACK }));
    const swapped = toHex(matchDigest({ ...base, white: BLACK, black: WHITE }));
    expect(swapped).not.toBe(one);
  });
});

describe("a declaration that names its ruleset", () => {
  const terms = {
    gameId: GAME,
    chainId: CHAIN,
    matchId: MATCH,
    white: WHITE,
    black: BLACK,
    nonce: NONCE,
    timestamp: TIMESTAMP,
  };

  it("is the digest the service pins, in both rulesets", () => {
    // `matches.rs::a_declaration_that_names_its_ruleset_is_pinned_for_the_clients`, and the same two literals.
    expect(toHex(matchDigest({ ...terms, mode: "classic" }))).toBe(
      "2fb172e9026c42f7fe632b79f9964d3f09082b825a7b42306f1eee12185b06ff",
    );
    expect(toHex(matchDigest({ ...terms, mode: "anti" }))).toBe(
      "d8749af1885cbf82585081108cdff5ba0c623692665f75bf292f2711d6b7ed88",
    );
  });

  it("carries its own domain and the ruleset between the players and the nonce", () => {
    const preimage = buildMatchPreimage({ ...terms, mode: "anti" });
    // 22 domain + 4+32 game + 4 chain + 4+16 match + 4+64 white + 4+64 black + 4+4 mode + 4+16 nonce + 8 timestamp.
    expect(preimage.length).toBe(22 + 36 + 4 + 20 + 68 + 68 + 8 + 20 + 8);
    expect(toHex(preimage.slice(0, 22))).toBe(toHex(new TextEncoder().encode("UltraNet/game-match/v2")));
    // It sits after both players and before the nonce, as `u32le(4) || "anti"`.
    const modeAt = 22 + 36 + 4 + 20 + 68 + 68;
    expect(Array.from(preimage.slice(modeAt, modeAt + 8))).toEqual([4, 0, 0, 0, 0x61, 0x6e, 0x74, 0x69]);
  });

  it("cannot be produced by leaving the ruleset out", () => {
    // The shorter message is Classic by definition, so the same fields without a mode are a different statement and
    // can never be read as agreeing to another ruleset.
    const declared = toHex(matchDigest({ ...terms, mode: "anti" }));
    expect(declared).not.toBe(toHex(matchDigest(terms)));
    // Naming Classic is also not the same bytes as saying nothing, even though both mean Classic.
    expect(toHex(matchDigest({ ...terms, mode: "classic" }))).not.toBe(toHex(matchDigest(terms)));
  });
});

describe("the start", () => {
  it("is the digest an independent implementation produces", () => {
    const digest = startDigest({ gameId: GAME, chainId: CHAIN, matchId: MATCH, nonce: NONCE, timestamp: TIMESTAMP });
    expect(toHex(digest)).toBe("c3fd3fe9092fe0027aaecee660c3f0497b13d5ecfdfdae0d7bcef7cddb701501");
  });

  it("names no players, so it cannot be replayed on another match", () => {
    const preimage = buildStartPreimage({
      gameId: GAME,
      chainId: CHAIN,
      matchId: MATCH,
      nonce: NONCE,
      timestamp: TIMESTAMP,
    });
    expect(preimage.length).toBe(22 + 36 + 4 + 20 + 20 + 8);
  });
});

describe("a ply", () => {
  it("is the digest an independent implementation produces", () => {
    const digest = moveDigest({
      gameId: GAME,
      chainId: CHAIN,
      matchId: MATCH,
      ply: 7,
      move: "e2e4",
      nonce: NONCE,
      timestamp: TIMESTAMP,
    });
    expect(toHex(digest)).toBe("3601fa0817178b4634862b797cda1c043a3410d0107a1bacaa803831540e358e");
  });

  it("puts the ply number inside the signature", () => {
    const base = { gameId: GAME, chainId: CHAIN, matchId: MATCH, move: "e2e4", nonce: NONCE, timestamp: TIMESTAMP };
    expect(toHex(moveDigest({ ...base, ply: 1 }))).not.toBe(toHex(moveDigest({ ...base, ply: 2 })));
  });

  it("refuses a ply or a move the service would refuse", () => {
    const base = { gameId: GAME, chainId: CHAIN, matchId: MATCH, nonce: NONCE, timestamp: TIMESTAMP, ply: 1 };
    expect(() => buildMovePreimage({ ...base, move: "e2e4" })).not.toThrow();
    expect(() => buildMovePreimage({ ...base, move: "e7e8q" })).not.toThrow();
    expect(() => buildMovePreimage({ ...base, move: "E2E4" })).toThrow();
    expect(() => buildMovePreimage({ ...base, move: "e2" })).toThrow();
    expect(() => buildMovePreimage({ ...base, ply: 0, move: "e2e4" })).toThrow();
    expect(() => buildMovePreimage({ ...base, ply: MAX_MATCH_PLIES + 1, move: "e2e4" })).toThrow();
  });
});

describe("the state commitment", () => {
  it("is 32 bytes over the payload, its game, chain and match", () => {
    const payload = "0102030405";
    const commitment = stateCommitment(GAME, CHAIN, MATCH, payload);
    expect(commitment.length).toBe(32);
    expect(toHex(stateCommitment(GAME, CHAIN, MATCH, "0102030406"))).not.toBe(toHex(commitment));
    expect(toHex(stateCommitment(GAME, CHAIN + 1, MATCH, payload))).not.toBe(toHex(commitment));
    expect(toHex(stateCommitment(GAME, CHAIN, MATCH_UUID, payload))).not.toBe(toHex(commitment));
  });

  it("refuses a payload that is not hex bytes", () => {
    expect(() => stateCommitment(GAME, CHAIN, MATCH, "0")).toThrow();
    expect(() => stateCommitment(GAME, CHAIN, MATCH, "zz")).toThrow();
  });
});

describe("an event", () => {
  const terms: MatchEventTerms = {
    kind: "resign",
    gameId: GAME,
    chainId: CHAIN,
    matchId: MATCH_UUID,
    commitment: new Uint8Array(32).fill(0x11),
    white: "aa".repeat(32),
    black: "bb".repeat(32),
    side: 1,
    nonce: "0123456789abcdef",
    timestamp: TIMESTAMP,
  };

  it("is the preimage and the digest the service pins", () => {
    // `event.rs::the_canonical_bytes_are_pinned_for_the_clients`, both constants verbatim.
    // The digest is the service's own constant, produced by Rust from the same fields — a byte in the wrong place
    // would produce a different digest and this would fail with the value it produced instead.
    expect(toHex(eventDigest(terms))).toBe("ba8b688cfb5b3bdda69a675fe4bbea6d7107f23bb1137f48c2c1dbe365d7f936");
    // And the layout: 22 domain + 10 kind + 36 game + 4 chain + 40 match + 32 commitment + 68 + 68 + 1 side + 20 + 8.
    const preimage = buildEventPreimage(terms);
    expect(preimage.length).toBe(22 + 10 + 36 + 4 + 40 + 32 + 68 + 68 + 1 + 20 + 8);
    expect(toHex(preimage.slice(0, 22))).toBe(toHex(new TextEncoder().encode("UltraNet/game-event/v1")));
    // The side byte sits where the layout puts it, and it is the signer's, not a default.
    const sideAt = 22 + 10 + 36 + 4 + 40 + 32 + 68 + 68;
    expect(preimage[sideAt]).toBe(1);
  });

  it("carries the side for a resign or a result, and no side for an agreed draw", () => {
    expect(carriesSide("resign")).toBe(true);
    expect(carriesSide("result")).toBe(true);
    expect(carriesSide("draw_agreed")).toBe(false);
    const draw = { ...terms, kind: "draw_agreed" as const };
    // The draw's preimage is the same bytes minus the side byte, with a five-characters-longer kind name.
    expect(buildEventPreimage(draw).length).toBe(buildEventPreimage(terms).length + 5 - 1);
    expect(toHex(eventDigest(draw))).not.toBe(toHex(eventDigest(terms)));
  });

  it("refuses a commitment that is not 32 bytes", () => {
    expect(() => buildEventPreimage({ ...terms, commitment: new Uint8Array(31) })).toThrow();
  });
});

describe("the proof window", () => {
  it("is the service's own, with room for a slow clock", () => {
    expect(timestampWithinWindow(1_000, 1_000)).toBe(true);
    expect(timestampWithinWindow(1_000 - PROOF_WINDOW_SECONDS + 60, 1_000)).toBe(true);
    expect(timestampWithinWindow(1_000 - PROOF_WINDOW_SECONDS, 1_000)).toBe(false);
    expect(timestampWithinWindow(1_000 + PROOF_WINDOW_SECONDS, 1_000)).toBe(false);
  });
});

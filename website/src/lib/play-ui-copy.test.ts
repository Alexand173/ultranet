import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * The play screens talk to players, not to operators.
 *
 * These are copy guards, and they read the source rather than rendering it: the site has no component test harness,
 * and the failure they prevent is a string creeping back into a panel that a screenshot would not catch in CI. Two
 * rules, both learned by looking at the live page:
 *
 * 1. No wire-format identifier in a player-facing row (`result/v1`), and no statement of internal machinery in a
 *    status strip ("WASM verifier not approved"). A player is told what it means for them.
 * 2. The chess panel must say which of two games it describes: the one on the board, and the one being chosen.
 *    Selecting Random used to leave a strip claiming Classic, because the strip read the selection while its
 *    neighbours read the board.
 */
const chessPlay = readFileSync(join(__dirname, "../components/games/play/ChessPlay.tsx"), "utf8");
const builtinPlay = readFileSync(join(__dirname, "../components/games/play/BuiltinGamePlay.tsx"), "utf8");

describe("the chess panel names the game it describes", () => {
  it("titles the strip with this game, not with a bare Position", () => {
    expect(chessPlay).toContain('<Strip label="This game">');
  });

  it("reads the board from mode and the choice from gameMode", () => {
    // The two rows below the strip describe the game on the board.
    expect(chessPlay).toMatch(/<Row label="Ruleset" value=\{MODE_RULES\[mode\]\.name\} \/>/);
    expect(chessPlay).toContain("MODE_RULES[mode].variant === undefined");
    // The rules block above it describes what is being chosen for the next game.
    expect(chessPlay).toContain("{MODE_RULES[gameMode].name} — {MODE_RULES[gameMode].seal}");
  });
});

describe("no wire formats or internals in a player panel", () => {
  it("does not label a row with the payload version", () => {
    expect(chessPlay).not.toContain('label="Reported as"');
    expect(chessPlay).toContain('label="Result check"');
  });

  it("keeps the payload identifier out of the two rows a player reads", () => {
    // `report.payloadSha3` and the debug block may still name the version; the strip may not.
    const strip = chessPlay.slice(chessPlay.indexOf('<Strip label="This game">'), chessPlay.indexOf("</Strip>"));
    expect(strip).not.toContain("result/v1");
    expect(strip).not.toContain("result/v2");
  });

  it("says what it means for the player instead of naming the module machinery", () => {
    expect(builtinPlay).not.toContain("WASM verifier not approved");
    expect(builtinPlay).toContain("Prizes not enabled yet");
    expect(builtinPlay).not.toContain("Free to play — no entry, no rewards");
    expect(builtinPlay).toContain("No entry fee");
  });
});

describe("the identifiers are detail, not headline", () => {
  it("keeps the two ids inside a disclosure and names them for a reader", () => {
    expect(builtinPlay).toContain("<details");
    expect(builtinPlay).toContain("Identifiers");
    expect(builtinPlay).toContain("Runtime game");
    expect(builtinPlay).not.toContain("Engine identity");
    // Both ids must still be reachable: support needs them.
    expect(builtinPlay).toContain("{builtin.catalogGameId}");
    expect(builtinPlay).toContain("{builtin.registryGameId}");
  });
});

describe("a visitor without a wallet sees the game, not a dead end", () => {
  it("draws the example board, marked as an example and hidden from assistive technology", () => {
    expect(builtinPlay).toContain("EXAMPLE_LEVEL");
    expect(builtinPlay).toContain('aria-hidden="true"');
    expect(builtinPlay).toContain("Example board");
  });
});

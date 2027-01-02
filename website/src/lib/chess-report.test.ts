import { sha3_256 } from "@noble/hashes/sha3.js";
import { describe, expect, it } from "vitest";
import {
  CHESS_RESULT_PATH,
  ChessReportError,
  newChessGameId,
  readChessResultReport,
  reportChessResult,
  type ChessResultRequest,
} from "@/lib/chess-report";
import type { GamesSession } from "@/lib/games-session";

const ADDRESS = "cd".repeat(32);
const GAME_ID = "3ad5f0381149fa50cf608fa87c4e5b48";
const PAYLOAD = "010203000000204e000000000004000d15003424000e1e003b1f00";

function session(overrides: Partial<GamesSession> = {}): GamesSession {
  return { token: "session-token", address: ADDRESS, expiresAt: 1_800_000_000, ...overrides };
}

/** The service's own win body: `WinResponse` with the `success` the envelope adds. */
function answer(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    success: true,
    game: "chess",
    win: true,
    verified: false,
    outcome: "recorded",
    reward_units: 0,
    reason: null,
    message: null,
    duplicate: false,
    balance_units: 0,
    grid: null,
    ...overrides,
  };
}

describe("naming one game", () => {
  it("gives every game its own id, in the shape the service accepts", () => {
    const first = newChessGameId();
    const second = newChessGameId();
    expect(first).toMatch(/^[0-9a-f]{32}$/);
    expect(first).not.toBe(second);
    // The listing id names the game *type*; a report under it can only ever be filed once.
    expect(first).not.toBe(GAME_ID);
  });
});

describe("reading the service's answer", () => {
  it("keeps the service's words rather than improving them", () => {
    const report = readChessResultReport(answer(), PAYLOAD);
    expect(report.game).toBe("chess");
    expect(report.win).toBe(true);
    // The fixture says false, and the reader passes that through unchanged: upgrading it here would be the one lie
    // this page could tell about money.
    expect(report.verified).toBe(false);
    expect(report.outcome).toBe("recorded");
    expect(report.rewardUnits).toBe(0);
    expect(report.duplicate).toBe(false);
    expect(report.reason).toBeNull();
    expect(report.message).toBeNull();
  });

  it("stamps the receipt with when it was read, because the reply carries no time of its own", () => {
    // `WinResponse` has no timestamp field, so a panel that wanted to show "when" had nothing to show — and a claim
    // filed before an approval looked the same as a win filed after it.
    const pinned = 1_800_000_000_000;
    expect(readChessResultReport(answer(), PAYLOAD, () => pinned).reportedAt).toBe(pinned);
    // The default is the device clock, and it is always a number a panel can format rather than a missing field.
    const live = readChessResultReport(answer(), PAYLOAD).reportedAt;
    expect(Number.isFinite(live)).toBe(true);
    expect(Math.abs(live - Date.now())).toBeLessThan(60_000);
  });

  it("carries the digest of the bytes that were sent, so a receipt matches a payload", () => {
    const bytes = new Uint8Array(PAYLOAD.length / 2);
    for (let index = 0; index < bytes.length; index += 1) {
      bytes[index] = Number.parseInt(PAYLOAD.slice(index * 2, index * 2 + 2), 16);
    }
    const expected = [...sha3_256(bytes)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    expect(readChessResultReport(answer(), PAYLOAD).payloadSha3).toBe(expected);
  });

  it("reads a rewarded receipt and a duplicate without inventing either", () => {
    const report = readChessResultReport(
      answer({ outcome: "rewarded", reward_units: 100, duplicate: true, balance_units: 900 }),
      PAYLOAD,
    );
    expect(report.outcome).toBe("rewarded");
    expect(report.rewardUnits).toBe(100);
    expect(report.duplicate).toBe(true);
    expect(report.balanceUnits).toBe(900);
  });

  it("refuses a body that does not say whether the result was verified", () => {
    // The two facts a player is shown are `verified` and `outcome`. A missing one is not defaulted, because a
    // default here would be the page stating something the service never said.
    expect(() => readChessResultReport(answer({ verified: undefined }), PAYLOAD)).toThrow(ChessReportError);
    expect(() => readChessResultReport(answer({ win: undefined }), PAYLOAD)).toThrow(ChessReportError);
    expect(() => readChessResultReport(answer({ verified: "false" }), PAYLOAD)).toThrow(ChessReportError);
    expect(() => readChessResultReport(answer({ success: false }), PAYLOAD)).toThrow(ChessReportError);
    expect(() => readChessResultReport(null, PAYLOAD)).toThrow(ChessReportError);
    expect(() => readChessResultReport([answer()], PAYLOAD)).toThrow(ChessReportError);
  });
});

describe("reporting a win", () => {
  it("posts the payload the board built, on the session's token", async () => {
    const seen: { path: string; body: ChessResultRequest; token: string | null }[] = [];
    const post = async (path: string, body: unknown, options?: { sessionToken?: string | null }) => {
      seen.push({ path, body: body as ChessResultRequest, token: options?.sessionToken ?? null });
      return answer();
    };

    const report = await reportChessResult(
      { session: session(), address: ADDRESS, gameId: GAME_ID, mode: "classic", plies: 11, payloadHex: PAYLOAD },
      post,
    );

    expect(seen).toHaveLength(1);
    expect(seen[0].path).toBe(CHESS_RESULT_PATH);
    expect(seen[0].token).toBe("session-token");
    expect(seen[0].body).toEqual({
      address: ADDRESS,
      game_id: GAME_ID,
      mode: "classic",
      result: "player_win",
      plies: 11,
      payload: PAYLOAD,
      app: "website",
    });
    expect(report.verified).toBe(false);
    expect(report.outcome).toBe("recorded");
  });

  it("reports Anti-Chess, which result/v2 made a mode the service can judge", async () => {
    let body: ChessResultRequest | null = null;
    const post = async (_path: string, sent: unknown) => {
      body = sent as ChessResultRequest;
      return answer();
    };
    await reportChessResult(
      { session: session(), address: ADDRESS, gameId: GAME_ID, mode: "anti", plies: 11, payloadHex: PAYLOAD },
      post,
    );
    // The mode travels as it was given: the service compares it with the payload's variant, so the client may not
    // quietly relabel an anti game as classic to get past its own check.
    expect(body !== null ? (body as ChessResultRequest).mode : null).toBe("anti");
  });

  it("normalises the address but never the game id", async () => {
    let body: ChessResultRequest | null = null;
    const post = async (_path: string, sent: unknown) => {
      body = sent as ChessResultRequest;
      return answer();
    };
    await reportChessResult(
      { session: session(), address: ADDRESS.toUpperCase(), gameId: GAME_ID, mode: "random", plies: 12, payloadHex: PAYLOAD },
      post,
    );
    expect(body).not.toBeNull();
    expect(body !== null ? (body as ChessResultRequest).address : null).toBe(ADDRESS);
    expect(body !== null ? (body as ChessResultRequest).mode : null).toBe("random");
  });

  it("refuses before the network what the service would refuse anyway", async () => {
    let posted = 0;
    const post = async () => {
      posted += 1;
      return answer();
    };
    const refuses = async (overrides: Record<string, unknown>, why: string) => {
      await expect(
        reportChessResult(
          { session: session(), address: ADDRESS, gameId: GAME_ID, mode: "classic", plies: 11, payloadHex: PAYLOAD, ...overrides },
          post,
        ),
        why,
      ).rejects.toThrow(ChessReportError);
    };

    await refuses({ plies: 4 }, "the service's floor is 10 plies");
    await refuses({ plies: 10.5 }, "plies are whole");
    await refuses({ gameId: "short" }, "a game id is 16 to 64 characters");
    await refuses({ gameId: `${"a".repeat(65)}` }, "and no longer than 64");
    await refuses({ mode: "grid" }, "a report names a chess ruleset, and Grid is a different game");
    await refuses({ payloadHex: "0" }, "hex is whole bytes");
    await refuses({ payloadHex: "not hex" }, "and hexadecimal");
    await refuses({ address: "zz".repeat(32) }, "an address is hex");
    await refuses({ address: "ab".repeat(32) }, "a session for one wallet cannot report another");
    await refuses({ session: session({ address: "ef".repeat(32) }) }, "the session's own address must match");
    expect(posted).toBe(0);
  });
});

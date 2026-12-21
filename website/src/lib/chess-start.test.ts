import { describe, expect, it } from "vitest";
import { ChessStartError, readChessStart, requestChessStart, type ChessStartRequest } from "@/lib/chess-start";
import type { GamesSession } from "@/lib/games-session";
import { toFen } from "@/lib/chess-rules";

const ADDRESS = "cd".repeat(32);
const OTHER = "ef".repeat(32);
const RANDOM_FEN = "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";

function session(overrides: Partial<GamesSession> = {}): GamesSession {
  return { token: "session-token", address: ADDRESS, expiresAt: 1_800_000_000, ...overrides };
}

function answer(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    success: true,
    day: "2026-12-21",
    fen: RANDOM_FEN,
    reused: false,
    issued_at: 1_800_000_000,
    ...overrides,
  };
}

describe("reading an issued start", () => {
  it("parses the FEN with the rules the board plays, so the position is the one on the board", () => {
    const start = readChessStart(answer());
    expect(start.day).toBe("2026-12-21");
    expect(start.fen).toBe(RANDOM_FEN);
    expect(start.reused).toBe(false);
    expect(start.issuedAt).toBe(1_800_000_000);
    expect(toFen(start.position)).toBe(RANDOM_FEN);
    // The issued position carries no castling rights, which is what the rules generate for Random.
    expect(start.position.castlingRights).toBe(0);
  });

  it("keeps `reused` as the service said it, because a second ask is not a new deal", () => {
    expect(readChessStart(answer({ reused: true })).reused).toBe(true);
  });

  it("refuses a position the rules cannot read rather than starting a game from it", () => {
    expect(() => readChessStart(answer({ fen: "not a fen" }))).toThrow(ChessStartError);
    expect(() => readChessStart(answer({ fen: "" }))).toThrow(ChessStartError);
    expect(() => readChessStart(answer({ fen: undefined }))).toThrow(ChessStartError);
    // A FEN the parser refuses is refused here too: adjacent kings, no mate in one, but no legal game either.
    expect(() => readChessStart(answer({ fen: "3kK3/8/8/8/8/8/8/8 w - - 0 1" }))).toThrow(ChessStartError);
  });

  it("refuses an answer that does not name its UTC day or its reuse", () => {
    expect(() => readChessStart(answer({ day: "21/12/2026" }))).toThrow(ChessStartError);
    expect(() => readChessStart(answer({ day: undefined }))).toThrow(ChessStartError);
    expect(() => readChessStart(answer({ reused: "false" }))).toThrow(ChessStartError);
    expect(() => readChessStart(answer({ reused: undefined }))).toThrow(ChessStartError);
  });

  it("refuses a refused or unreadable body", () => {
    expect(() => readChessStart(answer({ success: false }))).toThrow(ChessStartError);
    expect(() => readChessStart(null)).toThrow(ChessStartError);
    expect(() => readChessStart([answer()])).toThrow(ChessStartError);
  });
});

describe("asking for a start", () => {
  it("posts the wallet's address on the session's token", async () => {
    const seen: { path: string; body: unknown; token: string | null }[] = [];
    const post = async (path: string, body: unknown, options?: { sessionToken?: string | null }) => {
      seen.push({ path, body, token: options?.sessionToken ?? null });
      return answer();
    };

    const start = await requestChessStart({ session: session(), address: ADDRESS }, post);

    expect(seen).toEqual([{ path: "/api/games/chess/start", body: { address: ADDRESS }, token: "session-token" }]);
    expect(start.fen).toBe(RANDOM_FEN);
  });

  it("normalises the address to the form the service files it under", async () => {
    let body: unknown = null;
    const post = async (_path: string, sent: unknown) => {
      body = sent;
      return answer();
    };
    await requestChessStart({ session: session(), address: ADDRESS.toUpperCase() }, post);
    expect(body).toEqual({ address: ADDRESS });
  });

  it("refuses before the network when the session is not the asking wallet's", async () => {
    let posted = 0;
    const post = async () => {
      posted += 1;
      return answer();
    };
    const refuses = async (input: ChessStartRequest, why: string) => {
      await expect(requestChessStart(input, post), why).rejects.toThrow(ChessStartError);
    };
    await refuses({ session: session(), address: OTHER }, "a session for one wallet cannot ask for another's start");
    await refuses({ session: session({ address: OTHER }), address: ADDRESS }, "and not the other way round");
    await refuses({ session: session(), address: "zz".repeat(32) }, "an address is hex");
    expect(posted).toBe(0);
  });

  it("turns a service refusal into a sentence the page can show", async () => {
    const post = async () => {
      throw new Error("sign in with your wallet first");
    };
    await expect(requestChessStart({ session: session(), address: ADDRESS }, post)).rejects.toThrow(
      "sign in with your wallet first",
    );
  });
});

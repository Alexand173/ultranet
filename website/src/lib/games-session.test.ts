import { afterEach, describe, expect, it, vi } from "vitest";
import {
  GamesSessionError,
  REWARDS_WALLET_NOTICE,
  WALLET_CHANGED_NOTICE,
  WALLET_LOCKED_NOTICE,
  logoutGamesSession,
  requestGamesChallenge,
  sessionEndingReason,
  sessionProblem,
  sessionRemainingSeconds,
  signInRefusal,
  verifyGamesChallenge,
  type GamesChallenge,
  type GamesSession,
} from "@/lib/games-session";
import { GamesApiError } from "@/lib/games-transport";

/**
 * Step 1, at the level a browser can be tested at: the requests it makes, what it puts in them, and how it reads
 * a refusal. There is no jsdom in this repository, so these assert the wire rather than the DOM — which is also
 * where the security property lives: nothing here can carry a private key, because no message has a field for one.
 */

const ADDRESS = "a".repeat(64);
const DIGEST = "b".repeat(64);
const PUBLIC_KEY = "ab".repeat(2_592);
const SIGNATURE = "cd".repeat(4_627);

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

function stubFetch(handler: (url: string, init: RequestInit | undefined) => Response) {
  const calls: Array<{ url: string; init: RequestInit | undefined }> = [];
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input.toString();
    calls.push({ url, init });
    return handler(url, init);
  });
  return calls;
}

const signer = async () => ({ publicKey: PUBLIC_KEY, signature: SIGNATURE });

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("requesting a challenge", () => {
  it("asks for a play-purpose challenge for the connected address", async () => {
    const calls = stubFetch(() =>
      jsonResponse({
        success: true,
        challenge_id: "c".repeat(64),
        address: ADDRESS,
        purpose: "play",
        issued_at: 1_764_000_000,
        expires_at: 1_764_000_120,
        digest: DIGEST,
      }),
    );

    const challenge = await requestGamesChallenge(ADDRESS);
    expect(challenge.challengeId).toBe("c".repeat(64));
    expect(challenge.digest).toBe(DIGEST);
    expect(challenge.expiresAt).toBe(1_764_000_120);

    const body = JSON.parse(String(calls[0].init?.body));
    expect(body).toEqual({ address: ADDRESS, purpose: "play" });
  });

  it("refuses to ask about something that is not an address", async () => {
    const calls = stubFetch(() => jsonResponse({}));
    await expect(requestGamesChallenge("not-an-address")).rejects.toBeInstanceOf(GamesSessionError);
    expect(calls).toHaveLength(0);
  });

  it("refuses a challenge whose digest is not 32 bytes", async () => {
    stubFetch(() => jsonResponse({ success: true, challenge_id: "c".repeat(64), digest: "00", expires_at: 1 }));
    await expect(requestGamesChallenge(ADDRESS)).rejects.toBeInstanceOf(GamesSessionError);
  });

  it("passes the service's own rate-limit message through", async () => {
    stubFetch(() => jsonResponse({ success: false, code: "auth_rate_limited", message: "too many sign-in requests; try again shortly" }, 429));
    await expect(requestGamesChallenge(ADDRESS)).rejects.toMatchObject({
      code: "auth_rate_limited",
      message: "too many sign-in requests; try again shortly",
    });
  });
});

describe("verifying a challenge", () => {
  const challenge: GamesChallenge = {
    challengeId: "c".repeat(64),
    address: ADDRESS,
    purpose: "play",
    issuedAt: 1_764_000_000,
    expiresAt: 1_764_000_120,
    digest: DIGEST,
  };

  it("signs the digest and sends only a public key and a signature", async () => {
    const calls = stubFetch(() =>
      jsonResponse({ success: true, token: "t".repeat(64), address: ADDRESS, expires_at: 1_764_003_600 }),
    );
    const signed: Uint8Array[] = [];
    const session = await verifyGamesChallenge(challenge, async (digest) => {
      signed.push(digest);
      return { publicKey: PUBLIC_KEY, signature: SIGNATURE };
    });

    expect(session.token).toBe("t".repeat(64));
    expect(session.address).toBe(ADDRESS);
    expect(signed[0]).toHaveLength(32);

    const body = JSON.parse(String(calls[0].init?.body));
    expect(Object.keys(body).sort()).toEqual(["challenge_id", "public_key", "signature"]);
    expect(JSON.stringify(body)).not.toContain("secret");
  });

  it("reports an invalid signature as the service reports it", async () => {
    stubFetch(() =>
      jsonResponse({ success: false, code: "auth_failed", message: "the sign-in could not be verified" }, 401),
    );
    await expect(verifyGamesChallenge(challenge, signer)).rejects.toMatchObject({
      code: "auth_failed",
      message: "the sign-in could not be verified",
      status: 401,
    });
  });

  it("refuses a session body it cannot use rather than pretending to be signed in", async () => {
    stubFetch(() => jsonResponse({ success: true, token: "short", address: "nope", expires_at: 1 }));
    await expect(verifyGamesChallenge(challenge, signer)).rejects.toBeInstanceOf(GamesSessionError);
  });
});

describe("expiry", () => {
  const session: GamesSession = { token: "t", address: ADDRESS, expiresAt: 1_000 };

  it("counts down and then reports the session as over", () => {
    expect(sessionRemainingSeconds(session, 900)).toBe(100);
    expect(sessionProblem(session, 999)).toBeNull();
    expect(sessionProblem(session, 1_000)).toContain("expired");
    expect(sessionProblem(null)).toContain("Sign in");
  });

  it("does not go negative", () => {
    expect(sessionRemainingSeconds(session, 9_999)).toBe(0);
  });
});

describe("logout", () => {
  it("sends the session in the header the service reads, and not in the body", async () => {
    const calls = stubFetch(() => jsonResponse({ success: true, signed_out: true }));
    await logoutGamesSession("token-value");

    expect(calls[0].url).toContain("/api/games/auth/logout");
    const headers = calls[0].init?.headers as Record<string, string>;
    expect(headers["X-Wallet-Session"]).toBe("token-value");
    expect(username(headers)).toBeUndefined();
    expect(calls[0].init?.body).toBeUndefined();
  });

  it("does nothing when there is no token, rather than making a request that would 401", async () => {
    const calls = stubFetch(() => jsonResponse({ success: true }));
    await logoutGamesSession("");
    expect(calls).toHaveLength(0);
  });
});

describe("a refusal is never invented", () => {
  it("keeps the service's code for a 413 the client could not have predicted", async () => {
    stubFetch(() => jsonResponse({ success: false, code: "payload_too_large", message: "the request body is larger than the 2162688 bytes this route accepts" }, 413));
    await expect(requestGamesChallenge(ADDRESS)).rejects.toBeInstanceOf(GamesApiError);
  });
});

describe("saying why a sign-in was refused", () => {
  it("turns the rewards-wallet refusal into something the developer can act on", () => {
    const refused = new GamesApiError(
      "that address belongs to the rewards wallet and cannot take part",
      400,
      "invalid_request",
    );
    expect(signInRefusal(refused)).toBe(REWARDS_WALLET_NOTICE);
    expect(REWARDS_WALLET_NOTICE).toMatch(/rewards wallet/);
    expect(REWARDS_WALLET_NOTICE).toMatch(/key that owns your AppChain/);
  });

  it("leaves every other refusal to the service's own words", () => {
    expect(signInRefusal(new GamesApiError("the proof did not verify", 401, "auth_failed"))).toBeNull();
    expect(
      signInRefusal(new GamesApiError("address must be 64 hexadecimal characters", 400, "invalid_request")),
    ).toBeNull();
  });

  it("says nothing when the failure never reached the service", () => {
    expect(signInRefusal(new GamesSessionError("That is not an UltraNet address."))).toBeNull();
    expect(signInRefusal(new Error("Failed to fetch"))).toBeNull();
    expect(signInRefusal(null)).toBeNull();
  });
});

describe("a lock ends the session", () => {
  const live: GamesSession = { token: "e".repeat(32), address: ADDRESS, expiresAt: 2_000 };
  const OTHER = "f".repeat(64);

  it("ends it the moment the wallet is locked, and says so", () => {
    // What `performLock()` leaves behind: the key is wiped, so there is no address to read.
    expect(sessionEndingReason(live, { unlocked: false, address: null })).toBe(WALLET_LOCKED_NOTICE);
    expect(WALLET_LOCKED_NOTICE).toMatch(/wallet is locked/);
    expect(WALLET_LOCKED_NOTICE).toMatch(/sign in again/);
  });

  it("waits for a lock that was deferred until the signature in flight finished", () => {
    // `lock()` during a write sets `pendingLockRef` and returns; `endSigning()` performs the lock once the write
    // is done. While the key is still held the session must stand, because ending it mid-write would abort a
    // change the developer has already committed to.
    expect(sessionEndingReason(live, { unlocked: true, address: ADDRESS })).toBeNull();
    // The moment that deferred lock lands, the standing changes and the session ends — the same outcome as a
    // click, which is why both paths are one rule rather than two.
    expect(sessionEndingReason(live, { unlocked: false, address: null })).toBe(WALLET_LOCKED_NOTICE);
  });

  it("ends it when a different key is unlocked, naming the reason as the key that changed", () => {
    expect(sessionEndingReason(live, { unlocked: true, address: OTHER })).toBe(WALLET_CHANGED_NOTICE);
  });

  it("leaves a session alone while its own wallet is unlocked", () => {
    expect(sessionEndingReason(live, { unlocked: true, address: ADDRESS })).toBeNull();
  });

  it("has nothing to end when there is no session", () => {
    expect(sessionEndingReason(null, { unlocked: false, address: null })).toBeNull();
    expect(sessionEndingReason(null, { unlocked: true, address: ADDRESS })).toBeNull();
  });

  it("treats an unlocked wallet with no address as no wallet at all", () => {
    expect(sessionEndingReason(live, { unlocked: true, address: null })).toBe(WALLET_LOCKED_NOTICE);
  });
});

function username(headers: Record<string, string>): string | undefined {
  // No authorization header is ever set: owner actions are proved by a signature in the body, and a session goes
  // in `X-Wallet-Session`. This helper exists so the assertion above reads as the thing that matters.
  return headers["Authorization"];
}

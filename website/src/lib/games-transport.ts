import { GAMES_API_BASE_URL } from "@/lib/links";

/**
 * How a request to the games service is made, and how a refusal is read.
 *
 * The service answers either `{success: true, ...}` or `{success: false, code, message}`. A client that showed
 * its own guess at why something failed would be inventing the one thing an operator needs to be exact, so the
 * server's own `message` is carried through unchanged and its `code` is kept for branching.
 *
 * Nothing here signs, and nothing here authenticates: a caller supplies the `X-Wallet-Session` header when the
 * route uses one. `credentials` is `omit` — the games service has no cookies of ours to send.
 */

export const GAMES_READ_TIMEOUT_MS = 8_000;
/** A verifier submission can be megabytes of hex. It gets longer than a read, not forever. */
export const GAMES_WRITE_TIMEOUT_MS = 45_000;

/**
 * What is said when `fetch` produced no response at all.
 *
 * Deliberately not "CORS": the browser reports a page address the service refuses, a connection that never
 * opened, an offline device and a blocked request with the same bare `TypeError`, and it says nothing about
 * which one it was. Naming one would be a guess dressed as a diagnosis, so this states the only fact common
 * to all of them — the request was not sent — and the two things a reader can check.
 */
export const UNSENT_REQUEST_MESSAGE =
  "The request was not sent, so nothing was signed in and nothing changed. A blocked connection, a browser " +
  "restriction on this page's address, or an offline device all look the same from here: check the connection " +
  "and that the page is open on ultranetwork.cc, then try again.";

export class GamesApiError extends Error {
  constructor(
    message: string,
    public readonly status: number,
    public readonly code: string,
  ) {
    super(message);
    this.name = "GamesApiError";
  }
}

export function isGamesApiError(error: unknown): error is GamesApiError {
  return error instanceof GamesApiError;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** The service's own words for a refusal, when it gave any. */
function refusal(payload: unknown, status: number): GamesApiError {
  if (isRecord(payload)) {
    const message = typeof payload.message === "string" && payload.message.trim() ? payload.message : null;
    const code = typeof payload.code === "string" && payload.code.trim() ? payload.code : `http_${status}`;
    if (message) return new GamesApiError(message, status, code);
    return new GamesApiError(`The games service refused the request (${status}).`, status, code);
  }
  return new GamesApiError(`The games service returned ${status} without a readable body.`, status, `http_${status}`);
}

async function call(
  method: "GET" | "POST",
  path: string,
  body: unknown,
  timeoutMs: number,
  sessionToken: string | null,
  signal?: AbortSignal,
): Promise<unknown> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const forward = () => controller.abort();
  if (signal) {
    if (signal.aborted) controller.abort();
    else signal.addEventListener("abort", forward, { once: true });
  }

  const headers: Record<string, string> = { Accept: "application/json" };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  // The header the service reads. Not `Authorization`: the reverse proxy strips that one.
  if (sessionToken) headers["X-Wallet-Session"] = sessionToken;

  try {
    const response = await fetch(`${GAMES_API_BASE_URL}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: "omit",
      cache: "no-store",
      signal: controller.signal,
    });
    const payload: unknown = await response.json().catch(() => null);
    if (!response.ok) throw refusal(payload, response.status);
    if (payload === null) {
      throw new GamesApiError("The games service answered with a body this client cannot read.", response.status, "unreadable_response");
    }
    return payload;
  } catch (error) {
    // Our own timer fired while the caller was still waiting: the read did not answer, which is not the same as
    // the service saying no.
    if (
      error instanceof Error &&
      error.name === "AbortError" &&
      controller.signal.aborted &&
      !(signal?.aborted ?? false)
    ) {
      throw new GamesApiError("The games service did not answer in time.", 504, "timeout");
    }
    // No response was produced at all. The browser does not say why, so this reports what is true for every
    // cause rather than asserting one: a page address the service refuses and a dropped connection are
    // indistinguishable here. Status 0 is "no answer", which is not a refusal by the service.
    if (error instanceof TypeError) {
      throw new GamesApiError(UNSENT_REQUEST_MESSAGE, 0, "request_not_sent");
    }
    throw error;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", forward);
  }
}

/**
 * A read. `sessionToken` is sent in `X-Wallet-Session` when given, exactly as `gamesPost` does — the owner's
 * catalog routes need it, and the published ones ignore it.
 */
export function gamesGet(
  path: string,
  options?: { sessionToken?: string | null; signal?: AbortSignal },
): Promise<unknown> {
  return call("GET", path, undefined, GAMES_READ_TIMEOUT_MS, options?.sessionToken ?? null, options?.signal);
}

export function gamesPost(path: string, body: unknown, options?: { sessionToken?: string | null; signal?: AbortSignal }): Promise<unknown> {
  return call("POST", path, body, GAMES_WRITE_TIMEOUT_MS, options?.sessionToken ?? null, options?.signal);
}

/**
 * Whether a failure means the session is gone rather than the request was wrong.
 *
 * `auth_required` is what the service answers for an unknown, expired or revoked token, and it is the only
 * signal a client gets — there is no session read route to poll. Treating a 401 on a session-carrying request as
 * "signed out" is therefore correct and is also the whole of what can be known.
 */
export function isSessionExpired(error: unknown): boolean {
  return isGamesApiError(error) && (error.status === 401 || error.code === "auth_required");
}

export { isRecord };

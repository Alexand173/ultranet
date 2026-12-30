import { sha3_256 } from "@noble/hashes/sha3.js";
import { hexToBytes } from "@/lib/wallet-crypto";

/**
 * The canonical bytes an owner signs to administer a game, and the rules a value must satisfy before it is
 * worth signing.
 *
 * Every function here is a transcription of the service's own code, not a description of it:
 *
 *   src/games/catalog.rs   `admin_digest` (v1: register, update, status, pool-fund) and `config_digest` (v2:
 *                          configure, publish), `check_endpoint`, `check_nonce`, `clean_label`
 *   src/games/verifier.rs  `submit_digest`, the vector commitment, `validate_submission`
 *
 * The reason this file exists at all is that a signature is only useful if both sides agree byte for byte, and
 * the only way to keep two implementations agreeing is to have exactly one of them on each side. No component
 * builds a preimage itself; they all call in here.
 *
 * `lp(x)` is `u32le(byte length) || bytes` — the byte length, not the character count, because Rust's
 * `str::len` counts bytes and a name with an accent in it must hash identically on both sides.
 */

const textEncoder = new TextEncoder();

export const ADMIN_DOMAIN_V1 = "UltraNet/game-admin/v1";
export const ADMIN_DOMAIN_V2 = "UltraNet/game-admin/v2";
export const VERIFIER_DOMAIN = "UltraNet/verifier-admin/v1";
export const VERIFIER_VECTORS_DOMAIN = "UltraNet/verifier-vectors/v1";

/** A proof older or newer than this, against the service's clock, is refused. */
export const PROOF_WINDOW_SECONDS = 300;

export const NAME_MAX_CHARS = 64;
export const DESCRIPTION_MAX_CHARS = 280;
export const ENDPOINT_MAX_CHARS = 300;

/** The adapter ABI's output is exactly this many bytes; a vector that publishes another length is refused. */
export const VERIFIER_OUTPUT_BYTES = 38;
export const MAX_TEST_VECTORS = 64;
export const MAX_VECTOR_BYTES = 1024 * 1024;
export const MAX_SCHEMA_CHARS = 64;

/**
 * The most a verifier submission may weigh. The service's own number: 64 KiB of JSON around two 1 MiB vector
 * budgets. Checked here so an oversized submission is refused before a key touches it.
 */
export const MAX_VERIFIER_SUBMIT_BODY_BYTES = 2 * 1024 * 1024 + 64 * 1024;

export const GAME_ID_PATTERN = /^[0-9a-f]{32}$/;

/**
 * The platform's ceilings on what a reward policy may promise: `check_platform_limits` in `src/games/pools.rs` and
 * the `MAX_*` constants in `src/games/config.rs`.
 *
 * Duplicated here so an impossible proposal is refused before a signature exists, quoting the same numbers the
 * service would. The Grid **completion** ceiling is deliberately absent: it is deployment configuration
 * (`GAMES_GRID_COMPLETION_REWARD_UNITS`, unset in production, so 30 by default), it can change without a rebuild,
 * and only the service knows its value — a copy here would go stale and start blaming the wrong limit.
 */
export const MAX_REWARD_UNITS = 1_000;
export const MAX_REWARDED_PER_PLAYER_PER_DAY = 10;
export const MAX_REWARDED_PER_GAME_PER_DAY = 10_000;

/**
 * The three literals `pools.rs::check_platform_limits` accepts. Closed on purpose: the summary string joins its
 * fields with `|`, and `win,tie` already contains a comma, so free text here would be a way to smuggle a separator
 * into the very string that is signed.
 */
export const POLICY_OUTCOMES = ["win", "tie", "win,tie"] as const;
export type PolicyOutcome = (typeof POLICY_OUTCOMES)[number];
const NONCE_PATTERN = /^[0-9a-f]{16,64}$/;
const HEX_32 = /^[0-9a-f]{64}$/;

export const HOSTING_MODELS = ["ultranet_hosted", "owner_hosted"] as const;
export type HostingModel = (typeof HOSTING_MODELS)[number];

export const TOKEN_MODELS = ["none", "entry", "reward", "entry_and_reward"] as const;
export type TokenModel = (typeof TOKEN_MODELS)[number];

export const GAME_CATEGORIES = [
  "action",
  "puzzle",
  "board",
  "strategy",
  "sports",
  "racing",
  "card",
  "casual",
  "other",
] as const;
export type GameCategory = (typeof GAME_CATEGORIES)[number];

export const VERIFIER_CLASSES = ["replay", "event_state", "independent_execution"] as const;
export type VerifierClass = (typeof VERIFIER_CLASSES)[number];

export interface VerifierVectorCommitment {
  name: string;
  inputHash: string;
  expectedOutputHash: string;
}

// --- canonical encoding ---------------------------------------------------------------------------

function appendUint32LE(target: number[], value: number): void {
  if (!Number.isInteger(value) || value < 0 || value > 0xffff_ffff) {
    throw new Error("Game admin integers must be unsigned 32-bit values.");
  }
  target.push(value & 0xff, (value >>> 8) & 0xff, (value >>> 16) & 0xff, (value >>> 24) & 0xff);
}

function appendUint64LE(target: number[], value: number): void {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error("Game admin integers must be non-negative safe integers.");
  }
  let remaining = BigInt(value);
  for (let index = 0; index < 8; index += 1) {
    target.push(Number(remaining & 0xffn));
    remaining >>= 8n;
  }
}

function appendLengthPrefixed(target: number[], value: string): void {
  const bytes = textEncoder.encode(value);
  appendUint32LE(target, bytes.length);
  for (const byte of bytes) target.push(byte);
}

function appendHex32(target: number[], value: string, what: string): void {
  const bytes = hexToBytes(value.trim());
  if (bytes.length !== 32) throw new Error(`${what} must be 32 bytes of hex.`);
  for (const byte of bytes) target.push(byte);
}

/**
 * The v1 digest. Register, update and status — the three actions whose fields were already fixed when the
 * domain was introduced — plus the two pool actions, which reuse the same shape rather than claiming a v2 of
 * their own:
 *
 * * `pool-fund` signs the transaction hash as `name` and hashes `""` for the description and the status
 *   (`authorize_admin(ACTION_FUND, …, tx_hash, "", "")` in `src/games/pools.rs`);
 * * `policy-propose` signs the pipe-joined terms summary as `name`, with the same two empty fields
 *   (`authorize_admin(ACTION_POLICY_PROPOSE, …, &summary, "", "")`, where `summary` is
 *   `format!("{}|{}|{}|{}|{}", reward_units, eligible_outcomes, per_player_per_day, per_game_per_day, effective_from)`).
 *
 * SHA3-256("UltraNet/game-admin/v1" || lp(action) || u32le(chain_id) || lp(game_id) || lp(name) ||
 *         lp(description) || lp(status) || lp(nonce) || u64le(timestamp))
 */
export function buildAdminDigest(params: {
  action: "register" | "update" | "status" | "pool-fund" | "policy-propose";
  chainId: number;
  gameId: string;
  name: string;
  description: string;
  status: string;
  nonce: string;
  timestamp: number;
}): Uint8Array {
  const preimage: number[] = [];
  for (const byte of textEncoder.encode(ADMIN_DOMAIN_V1)) preimage.push(byte);
  appendLengthPrefixed(preimage, params.action);
  appendUint32LE(preimage, params.chainId);
  for (const part of [params.gameId, params.name, params.description, params.status, params.nonce]) {
    appendLengthPrefixed(preimage, part);
  }
  appendUint64LE(preimage, params.timestamp);
  return sha3_256(new Uint8Array(preimage));
}

/**
 * The v2 digest: configure and publish. A separate domain from v1 on purpose — the fields differ, and a
 * signature for one shape must never verify against the other.
 *
 * Fields an action does not use are passed as `""`, which is what the service hashes too.
 *
 * SHA3-256("UltraNet/game-admin/v2" || lp(action) || u32le(chain_id) || lp(game_id) || lp(hosting_model) ||
 *         lp(endpoint) || lp(category) || lp(token_model) || lp(published) || lp(nonce) || u64le(timestamp))
 */
export function buildConfigDigest(params: {
  action: "configure" | "publish";
  chainId: number;
  gameId: string;
  hostingModel?: string;
  endpoint?: string;
  category?: string;
  tokenModel?: string;
  published?: "true" | "false" | "";
  nonce: string;
  timestamp: number;
}): Uint8Array {
  const preimage: number[] = [];
  for (const byte of textEncoder.encode(ADMIN_DOMAIN_V2)) preimage.push(byte);
  appendLengthPrefixed(preimage, params.action);
  appendUint32LE(preimage, params.chainId);
  for (const part of [
    params.gameId,
    params.hostingModel ?? "",
    params.endpoint ?? "",
    params.category ?? "",
    params.tokenModel ?? "",
    params.published ?? "",
    params.nonce,
  ]) {
    appendLengthPrefixed(preimage, part);
  }
  appendUint64LE(preimage, params.timestamp);
  return sha3_256(new Uint8Array(preimage));
}

/**
 * The commitment over a submission's vectors, in ascending name order.
 *
 * The service computes this over the vectors *in the order given* and requires that order to be the name
 * order, so that a stored set read back by name can be re-derived. Sorting here rather than trusting the
 * caller is what makes that true for every submission this client sends.
 */
export function buildVerifierVectorsDigest(vectors: VerifierVectorCommitment[]): Uint8Array {
  const ordered = [...vectors].sort((left, right) => (left.name < right.name ? -1 : left.name > right.name ? 1 : 0));
  const preimage: number[] = [];
  for (const byte of textEncoder.encode(VERIFIER_VECTORS_DOMAIN)) preimage.push(byte);
  for (const vector of ordered) {
    appendLengthPrefixed(preimage, vector.name);
    appendHex32(preimage, vector.inputHash, `the input hash of ${vector.name}`);
    appendHex32(preimage, vector.expectedOutputHash, `the expected output hash of ${vector.name}`);
  }
  return sha3_256(new Uint8Array(preimage));
}

/**
 * The verifier submission digest. Approval and revocation are deliberately absent: those are operator actions
 * authenticated by a token, never by an owner's wallet key.
 */
export function buildVerifierSubmitDigest(fields: {
  gameId: string;
  chainId: number;
  version: number;
  moduleHash: string;
  abiVersion: number;
  verifierClass: VerifierClass;
  inputSchema: string;
  outputSchema: string;
  fuel: number;
  memoryPages: number;
  maxInputBytes: number;
  maxRunMs: number;
  vectors: VerifierVectorCommitment[];
  nonce: string;
  timestamp: number;
}): Uint8Array {
  const preimage: number[] = [];
  for (const byte of textEncoder.encode(VERIFIER_DOMAIN)) preimage.push(byte);
  appendLengthPrefixed(preimage, "submit");
  appendLengthPrefixed(preimage, fields.gameId);
  appendUint32LE(preimage, fields.chainId);
  appendUint32LE(preimage, fields.version);
  appendHex32(preimage, fields.moduleHash, "the module hash");
  appendUint32LE(preimage, fields.abiVersion);
  appendLengthPrefixed(preimage, fields.verifierClass);
  appendLengthPrefixed(preimage, fields.inputSchema);
  appendLengthPrefixed(preimage, fields.outputSchema);
  appendUint64LE(preimage, fields.fuel);
  appendUint32LE(preimage, fields.memoryPages);
  appendUint32LE(preimage, fields.maxInputBytes);
  appendUint64LE(preimage, fields.maxRunMs);
  appendHex32(preimage, bytesToHexOf(buildVerifierVectorsDigest(fields.vectors)), "the vector commitment");
  appendLengthPrefixed(preimage, fields.nonce);
  appendUint64LE(preimage, fields.timestamp);
  return sha3_256(new Uint8Array(preimage));
}

function bytesToHexOf(bytes: Uint8Array): string {
  let out = "";
  for (const byte of bytes) out += byte.toString(16).padStart(2, "0");
  return out;
}

/** A nonce is 16 random bytes in hex. Sixteen characters is the shortest the service accepts, not a target. */
export function freshNonce(): string {
  const bytes = new Uint8Array(16);
  if (typeof crypto === "undefined" || typeof crypto.getRandomValues !== "function") {
    throw new Error("This browser cannot generate the nonce a signed request needs.");
  }
  crypto.getRandomValues(bytes);
  return bytesToHexOf(bytes);
}

/** Server time is the referee, but a timestamp that is obviously stale must not reach the wire. */
export function gamesTimestamp(now = Date.now()): number {
  return Math.floor(now / 1000);
}

// --- the rules a value must satisfy before it is signed -------------------------------------------

export type FieldProblem = string | null;

export function nonceProblem(nonce: string): FieldProblem {
  return NONCE_PATTERN.test(nonce) ? null : "A nonce is 16 to 64 lowercase hex characters.";
}

export function chainIdProblem(chainId: number): FieldProblem {
  if (!Number.isInteger(chainId) || chainId < 1 || chainId > 0xffff_ffff) {
    return "Choose the AppChain the game belongs to; chain 0 is not a chain.";
  }
  return null;
}

export function gameIdProblem(gameId: string): FieldProblem {
  return GAME_ID_PATTERN.test(gameId) ? null : "A game id is 32 lowercase hex characters.";
}

/** Names and descriptions are labels: trimmed, bounded, free of control characters. Never unique. */
export function nameProblem(name: string): FieldProblem {
  const trimmed = name.trim();
  if (!trimmed) return "A game needs a name: a listing is identified by it.";
  if (trimmed.length > NAME_MAX_CHARS) return `A name may be at most ${NAME_MAX_CHARS} characters.`;
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) return "A name may not contain control characters.";
  return null;
}

export function descriptionProblem(description: string): FieldProblem {
  if (description.length > DESCRIPTION_MAX_CHARS) {
    return `A description may be at most ${DESCRIPTION_MAX_CHARS} characters.`;
  }
  if (/[\u0000-\u001f\u007f]/.test(description)) return "A description may not contain control characters.";
  return null;
}

const INTERNAL_SUFFIXES = [".local", ".internal", ".localdomain", ".home.arpa", ".intranet"];

/**
 * The service's endpoint rules, mirrored so a mistake is shown next to the field instead of as a 400 after a
 * signature. The service still decides: this function never widens what it accepts, and every failure it
 * reports is one the service reports too.
 */
export function endpointProblem(raw: string): FieldProblem {
  const value = raw.trim();
  if (!value) return "An owner-hosted game needs an https endpoint: it is where players are sent.";
  if (value.length > ENDPOINT_MAX_CHARS) return `The endpoint may be at most ${ENDPOINT_MAX_CHARS} characters.`;
  if (/\s/.test(value)) return "The endpoint may not contain spaces.";
  const rest = value.startsWith("https://") ? value.slice("https://".length) : null;
  if (rest === null) return "The endpoint must start with https://.";
  if (rest.includes("@")) return "The endpoint may not carry credentials.";
  if (rest.includes("?") || rest.includes("#")) return "The endpoint may not carry a query or fragment.";
  const authority = rest.split("/")[0] ?? "";
  const [rawHost, rawPort] = authority.includes(":")
    ? ([authority.slice(0, authority.lastIndexOf(":")), authority.slice(authority.lastIndexOf(":") + 1)] as const)
    : ([authority, undefined] as const);
  if (rawPort !== undefined) {
    const port = Number(rawPort);
    if (!/^\d{1,5}$/.test(rawPort) || !Number.isInteger(port) || port < 1 || port > 65535) {
      return "The endpoint port is not a number between 1 and 65535.";
    }
  }
  const host = rawHost.toLowerCase();
  if (!host || host.length > 253) return "The endpoint has no usable host.";
  if (!host.includes(".") || host.startsWith(".") || host.endsWith(".")) {
    return "The endpoint host must be a fully qualified domain name, not a bare hostname.";
  }
  if (host.startsWith("[") || (/^[0-9.]+$/.test(host) && host.includes("."))) {
    return "The endpoint host must be a domain name, not an IP address.";
  }
  const labelsWellFormed = host
    .split(".")
    .every((label) => label.length > 0 && label.length <= 63 && !label.startsWith("-") && !label.endsWith("-") && /^[a-z0-9-]+$/.test(label));
  if (!labelsWellFormed) return "The endpoint host is not a valid domain name.";
  if (INTERNAL_SUFFIXES.some((suffix) => host.endsWith(suffix)) || host === "localhost") {
    return "The endpoint may not name a private host.";
  }
  return null;
}

export function schemaProblem(value: string, what: string): FieldProblem {
  const trimmed = value.trim();
  if (!trimmed) return `${what} is required, for example result/v1.`;
  if (trimmed.length > MAX_SCHEMA_CHARS) return `${what} may be at most ${MAX_SCHEMA_CHARS} characters.`;
  if (!/^[a-z0-9._/-]+$/.test(trimmed)) return `${what} may use lowercase letters, digits, '.', '-', '_' and '/'.`;
  return null;
}

export function verifierClassProblem(value: string): FieldProblem {
  return (VERIFIER_CLASSES as readonly string[]).includes(value) ? null : "Choose one of the three verifier classes.";
}

export function hashProblem(value: string, what: string): FieldProblem {
  const trimmed = value.trim();
  if (!HEX_32.test(trimmed)) return `${what} must be 32 bytes of lowercase hex.`;
  return null;
}

export function hostingProblem(value: string): FieldProblem {
  return (HOSTING_MODELS as readonly string[]).includes(value)
    ? null
    : "Choose UltraNet-hosted or owner-hosted.";
}

export function tokenModelProblem(value: string): FieldProblem {
  return (TOKEN_MODELS as readonly string[]).includes(value)
    ? null
    : "Choose none, entry, reward or entry_and_reward.";
}

export function categoryProblem(value: string): FieldProblem {
  return (GAME_CATEGORIES as readonly string[]).includes(value) ? null : "Choose one of the closed genre set.";
}

/** The first non-null problem, for handlers that want one message. */
export function firstProblem(...problems: FieldProblem[]): FieldProblem {
  return problems.find((problem) => problem !== null) ?? null;
}

/**
 * Whether a submission would exceed the body the service accepts, measured on the JSON it will actually send.
 * Serialised here rather than estimated: a hex body is exactly twice the bytes it encodes plus punctuation,
 * and guessing at that is how a client discovers the limit at the wrong end of a signature.
 */
export function verifierBodyBytes(body: unknown): number {
  return textEncoder.encode(JSON.stringify(body)).length;
}

// --- test vectors, as a developer types them ------------------------------------------------------

/** A vector as it is entered: the bytes, not the hashes. The hashes are computed, never typed. */
export interface VectorDraft {
  name: string;
  input: string;
  expectedOutput: string;
}

/** Strict hex: even length, hex digits only. A partial or odd-length string is not bytes. */
export function strictHexBytes(value: string): Uint8Array | null {
  const trimmed = value.trim();
  if (!trimmed || trimmed.length % 2 !== 0 || !/^[0-9a-fA-F]+$/.test(trimmed)) return null;
  const bytes = new Uint8Array(trimmed.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(trimmed.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

function hex(bytes: Uint8Array): string {
  let out = "";
  for (const byte of bytes) out += byte.toString(16).padStart(2, "0");
  return out;
}

export function sha3Hex(bytes: Uint8Array): string {
  return hex(sha3_256(bytes));
}

/**
 * The two hashes a vector publishes, computed from the bytes the developer entered.
 *
 * The service refuses a vector whose bytes do not hash to the hash it carries, so computing them here is the
 * only version of this that can succeed — and it means nobody can hand-write a hash that never matches.
 */
export function hashesForVector(draft: VectorDraft): { inputHash: string; expectedOutputHash: string } | null {
  const input = strictHexBytes(draft.input);
  const expected = strictHexBytes(draft.expectedOutput);
  if (!input || !expected) return null;
  return { inputHash: sha3Hex(input), expectedOutputHash: sha3Hex(expected) };
}

/**
 * Everything wrong with one vector, in the order the service would say it.
 *
 * `expected_output` must be exactly 38 bytes: that is the adapter ABI's output, and a vector of another length
 * could never be produced by any module, so accepting it would be accepting an approval that cannot pass.
 */
export function vectorDraftProblem(draft: VectorDraft, maxInputBytes: number): FieldProblem {
  if (!/^[a-z0-9._/-]{1,64}$/.test(draft.name.trim())) {
    return `Vector "${draft.name}": the name must be 1 to 64 characters of lowercase letters, digits, '.', '-', '_' or '/'.`;
  }
  const input = strictHexBytes(draft.input);
  if (!input) return `Vector "${draft.name}": the input must be hex with an even number of digits.`;
  if (input.length > maxInputBytes) {
    return `Vector "${draft.name}": the input is ${input.length} bytes, more than the ${maxInputBytes} this submission approves.`;
  }
  const expected = strictHexBytes(draft.expectedOutput);
  if (!expected) return `Vector "${draft.name}": the expected output must be hex with an even number of digits.`;
  if (expected.length !== VERIFIER_OUTPUT_BYTES) {
    return `Vector "${draft.name}": the expected output is ${expected.length} bytes; the adapter ABI's output is exactly ${VERIFIER_OUTPUT_BYTES}.`;
  }
  return null;
}

/**
 * The problems with a whole set: each vector, the count, the names, and the total byte budget.
 *
 * Order is checked after sorting, so a set entered alphabetically in any order is accepted — the commitment is
 * taken over the sorted set by `buildVerifierSubmitDigest`, and the service requires the two to agree.
 */
export function vectorSetProblems(
  drafts: VectorDraft[],
  limits: { maxInputBytes: number },
): string[] {
  const problems: string[] = [];
  if (drafts.length === 0) problems.push("A submission carries at least one test vector: an approval without vectors is an opinion.");
  if (drafts.length > MAX_TEST_VECTORS) problems.push(`At most ${MAX_TEST_VECTORS} test vectors may be published.`);
  const seen = new Set<string>();
  let bytes = 0;
  for (const draft of drafts) {
    const problem = vectorDraftProblem(draft, limits.maxInputBytes);
    if (problem) problems.push(problem);
    const name = draft.name.trim();
    if (seen.has(name)) problems.push(`Two vectors share the name "${name}".`);
    seen.add(name);
    const input = strictHexBytes(draft.input);
    const expected = strictHexBytes(draft.expectedOutput);
    if (input) bytes += input.length;
    if (expected) bytes += expected.length;
  }
  if (bytes > MAX_VECTOR_BYTES) {
    problems.push(`The vectors publish ${bytes} bytes; the budget is ${MAX_VECTOR_BYTES}.`);
  }
  return problems;
}

/** A template to paste and edit, so the shape of a vector is never guessed at. */
export const VECTOR_TEMPLATE = JSON.stringify(
  [
    { name: "alpha", input: "<hex>", expected_output: "<38 bytes of hex>" },
  ],
  null,
  2,
);

/** The result of reading the vector editor's JSON: the drafts, or why they could not be read. */
export type ParsedVectorDrafts = { ok: true; drafts: VectorDraft[] } | { ok: false; problem: string };

/** Reads the JSON a developer pasted into the vector editor. */
export function parseVectorDrafts(text: string): ParsedVectorDrafts {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return { ok: false, problem: "The vectors are not valid JSON." };
  }
  if (!Array.isArray(parsed)) return { ok: false, problem: "The vectors must be a JSON array." };
  const drafts: VectorDraft[] = [];
  for (const [index, entry] of parsed.entries()) {
    if (typeof entry !== "object" || entry === null || Array.isArray(entry)) {
      return { ok: false, problem: `Vector ${index + 1} is not an object.` };
    }
    const record = entry as Record<string, unknown>;
    const name = typeof record.name === "string" ? record.name : "";
    const input = typeof record.input === "string" ? record.input : "";
    const expectedOutput =
      typeof record.expected_output === "string" ? record.expected_output : "";
    if (!name) return { ok: false, problem: `Vector ${index + 1} has no name.` };
    drafts.push({ name, input, expectedOutput });
  }
  return { ok: true, drafts };
}

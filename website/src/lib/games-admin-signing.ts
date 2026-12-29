import { signDilithium5 } from "@/lib/dilithium-wasm";
import { sha3_256 } from "@noble/hashes/sha3.js";
import {
  buildAdminDigest,
  buildConfigDigest,
  buildVerifierSubmitDigest,
  buildVerifierVectorsDigest,
  freshNonce,
  gamesTimestamp,
  MAX_REWARD_UNITS,
  MAX_REWARDED_PER_GAME_PER_DAY,
  MAX_REWARDED_PER_PLAYER_PER_DAY,
  POLICY_OUTCOMES,
  PROOF_WINDOW_SECONDS,
  type FieldProblem,
  type PolicyOutcome,
  type VerifierClass,
  type VerifierVectorCommitment,
} from "@/lib/games-admin";
import { bytesToHex, type LocalWalletKeyMaterial } from "@/lib/wallet-crypto";
import {
  isGameAdminSignature,
  ULTRA_WALLET_SIGN_GAME_ADMIN,
  type UltraWalletProvider,
} from "@/lib/ultra-wallet";

/**
 * The one place a game administration request is signed.
 *
 * The key never leaves the browser: the digest is built here, signed by the unlocked Dilithium-5 key in the
 * page, and only the public key and the signature are put into the body. There is no server-side signer to fall
 * back to, and no request in this file has a field that could carry a secret key.
 *
 * Every action follows the same three steps — build the preimage, sign the 32 bytes, attach the proof — so a
 * caller cannot assemble a body that half-matches a signature. The bodies below are the exact key sets the
 * service's `deny_unknown_fields` structs declare: an extra key is a 400, a missing one is a 400.
 */

export interface GameAdminProof {
  nonce: string;
  timestamp: number;
  public_key: string;
  signature: string;
}

/**
 * What a signer hands back: a public key and a signature, in the camel-case this side of the wire uses. The
 * provider's own shape (`public_key`) is converted once, in `providerSigner`.
 */
export interface AdminSignature {
  publicKey: string;
  signature: string;
}

/** A digest goes in, a signature comes out. Tests substitute this; the browser uses the wallet. */
export type GameAdminSigner = (digest: Uint8Array) => Promise<AdminSignature>;

/**
 * Signs with the browser-held key material.
 *
 * `signDilithium5` is called directly rather than through `signWithLocalWallet`, because that helper wipes the
 * key pair after a single use — correct for a one-shot transfer, wrong for a portal where the same unlocked
 * wallet signs several steps.
 */
export function createLocalGameAdminProvider(
  getMaterial: () => LocalWalletKeyMaterial | null,
): UltraWalletProvider {
  return {
    async request(request) {
      if (request.method !== ULTRA_WALLET_SIGN_GAME_ADMIN) {
        throw new Error("This local wallet only signs game-administration digests.");
      }

      const material = getMaterial();
      if (!material) throw new Error("The local wallet is locked. Unlock it before signing.");

      const digest = new Uint8Array(request.params.digest);
      if (digest.length !== 32) throw new Error("A game-administration proof signs a 32-byte digest.");

      const secretKey = new Uint8Array(material.secretKey);
      try {
        const signature = await signDilithium5(digest, secretKey);
        return {
          public_key: bytesToHex(new Uint8Array(material.publicKey)),
          signature: bytesToHex(signature),
        };
      } finally {
        digest.fill(0);
        secretKey.fill(0);
      }
    },
  };
}

export function providerSigner(provider: UltraWalletProvider): GameAdminSigner {
  return async (digest) => {
    const signed = await provider.request({
      method: ULTRA_WALLET_SIGN_GAME_ADMIN,
      params: { digest: Array.from(digest) },
    });
    if (!isGameAdminSignature(signed)) {
      throw new Error("The wallet returned a proof this client cannot read.");
    }
    return { publicKey: signed.public_key, signature: signed.signature };
  };
}

/**
 * A proof is only worth making inside the window the service accepts. Checked before signing, so a laptop with
 * a wrong clock is told so instead of being refused as an invalid proof.
 */
export function proofTimestampProblem(timestamp: number, now = gamesTimestamp()): FieldProblem {
  if (!Number.isInteger(timestamp) || timestamp < 0) return "The request did not carry a usable timestamp.";
  if (Math.abs(timestamp - now) > PROOF_WINDOW_SECONDS) {
    return "This device's clock is more than five minutes away from the service's, so the signature would be refused. Correct the clock and try again.";
  }
  return null;
}

async function seal(
  signer: GameAdminSigner,
  digest: Uint8Array,
  nonce: string,
  timestamp: number,
): Promise<GameAdminProof> {
  try {
    const signed = await signer(digest);
    return { nonce, timestamp, public_key: signed.publicKey, signature: signed.signature };
  } finally {
    digest.fill(0);
  }
}

// --- catalog --------------------------------------------------------------------------------------

export interface RegisterGameBody extends GameAdminProof {
  chain_id: number;
  name: string;
  description: string;
}

/** `POST /api/games/catalog`. The service derives the game id and returns it; the digest signs `""` for it. */
export async function buildRegisterGameBody(
  signer: GameAdminSigner,
  input: { chainId: number; name: string; description: string; nonce?: string; timestamp?: number },
): Promise<RegisterGameBody> {
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const digest = buildAdminDigest({
    action: "register",
    chainId: input.chainId,
    gameId: "",
    name: input.name.trim(),
    description: input.description.trim(),
    status: "",
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return {
    chain_id: input.chainId,
    name: input.name.trim(),
    description: input.description.trim(),
    ...proof,
  };
}

export interface UpdateGameBody extends GameAdminProof {
  name: string;
  description: string;
}

/** `POST /api/games/catalog/{id}/update`. The chain is the one the record already carries, signed as such. */
export async function buildUpdateGameBody(
  signer: GameAdminSigner,
  input: {
    chainId: number;
    gameId: string;
    name: string;
    description: string;
    nonce?: string;
    timestamp?: number;
  },
): Promise<UpdateGameBody> {
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const digest = buildAdminDigest({
    action: "update",
    chainId: input.chainId,
    gameId: input.gameId,
    name: input.name.trim(),
    description: input.description.trim(),
    status: "",
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return { name: input.name.trim(), description: input.description.trim(), ...proof };
}

export interface ConfigureDeploymentBody extends GameAdminProof {
  hosting_model: string;
  endpoint: string | null;
  category: string;
  token_model: string;
}

/**
 * `POST /api/games/catalog/{id}/deployment`. The configuration is whole-state: the service replaces hosting,
 * endpoint, genre and token model together, so a caller changing only the token model must still send the
 * hosting and genre it wants to keep. Steps 4 and 7 of the portal both call this, which is why they share this
 * builder rather than each having one.
 */
export async function buildConfigureDeploymentBody(
  signer: GameAdminSigner,
  input: {
    chainId: number;
    gameId: string;
    hostingModel: string;
    endpoint: string | null;
    category: string;
    tokenModel: string;
    nonce?: string;
    timestamp?: number;
  },
): Promise<ConfigureDeploymentBody> {
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const endpoint = input.hostingModel === "owner_hosted" ? (input.endpoint ?? "").trim() : "";
  const digest = buildConfigDigest({
    action: "configure",
    chainId: input.chainId,
    gameId: input.gameId,
    hostingModel: input.hostingModel,
    endpoint,
    category: input.category,
    tokenModel: input.tokenModel,
    published: "",
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return {
    hosting_model: input.hostingModel,
    endpoint: endpoint || null,
    category: input.category,
    token_model: input.tokenModel,
    ...proof,
  };
}

export interface PublishGameBody extends GameAdminProof {
  published: boolean;
}

/**
 * `POST /api/games/catalog/{id}/publish`. The deployment fields are signed as empty strings: the service reads
 * them from the record it already holds, so a publication cannot smuggle a new endpoint past the configure
 * check.
 */
export async function buildPublishGameBody(
  signer: GameAdminSigner,
  input: { chainId: number; gameId: string; published: boolean; nonce?: string; timestamp?: number },
): Promise<PublishGameBody> {
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const digest = buildConfigDigest({
    action: "publish",
    chainId: input.chainId,
    gameId: input.gameId,
    published: input.published ? "true" : "false",
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return { published: input.published, ...proof };
}

// --- pools ----------------------------------------------------------------------------------------

export interface PoolFundingBody extends GameAdminProof {
  tx_hash: string;
}

/**
 * `POST /api/games/pools/{game_id}/funding`.
 *
 * The transaction hash is signed as the v1 `name` field, because that is the field `pool_fund` hands to
 * `authorize_admin`; description and status are hashed empty, exactly as the service hashes them. This builder
 * sends no transaction and turns on no payout: it prepares the proof that an already-unlocked wallet signs, and
 * the claim is only accepted once the ledger shows that confirmed transfer from the owner to the payout address.
 */
export async function buildPoolFundingBody(
  signer: GameAdminSigner,
  input: {
    chainId: number;
    gameId: string;
    txHash: string;
    nonce?: string;
    timestamp?: number;
  },
): Promise<PoolFundingBody> {
  const txHash = input.txHash.trim();
  if (!/^[0-9a-f]{64}$/.test(txHash)) {
    throw new Error("Transaction hash must be 64 lowercase hexadecimal characters.");
  }
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const digest = buildAdminDigest({
    action: "pool-fund",
    chainId: input.chainId,
    gameId: input.gameId,
    name: txHash,
    description: "",
    status: "",
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return { tx_hash: txHash, ...proof };
}

// --- reward policies ------------------------------------------------------------------------------

/**
 * The exact `name` string `policy_propose` formats in `src/games/pools.rs`:
 *
 * ```rust
 * let summary = format!("{}|{}|{}|{}|{}", terms.reward_units, terms.eligible_outcomes,
 *                       terms.per_player_per_day, terms.per_game_per_day, terms.effective_from);
 * ```
 *
 * Plain decimal, no grouping, no spaces. This string is signed byte for byte and lives in the v1 `name` slot — the
 * one `pool-fund` fills with a transaction hash. A thousands separator or a trailing space produces a digest the
 * service answers `proof_invalid` to, which is the same code it gives for a wrong key: the operator would chase a
 * key problem that does not exist, so the format is pinned by a test rather than trusted.
 */
export interface PolicyTermsInput {
  rewardUnits: number;
  eligibleOutcomes: PolicyOutcome;
  perPlayerPerDay: number;
  perGamePerDay: number;
  /** Unix seconds, or 0 for "from the approval onwards". The service makes a policy active at the later of the two. */
  effectiveFrom?: number;
}

export function policySummary(terms: PolicyTermsInput): string {
  return [
    terms.rewardUnits,
    terms.eligibleOutcomes,
    terms.perPlayerPerDay,
    terms.perGamePerDay,
    terms.effectiveFrom ?? 0,
  ].join("|");
}

/**
 * Why these terms cannot be proposed, or `null` when they can — the checks `pools.rs::check_platform_limits`
 * makes, run before the wallet is asked for anything so the developer is told which limit they crossed instead of
 * receiving the service's `invalid_request` for a body they cannot see.
 */
export function policyTermsProblem(terms: PolicyTermsInput): FieldProblem {
  const numbers: [string, number][] = [
    ["reward", terms.rewardUnits],
    ["rewards per player per day", terms.perPlayerPerDay],
    ["rewards per game per day", terms.perGamePerDay],
    ["the effective time", terms.effectiveFrom ?? 0],
  ];
  for (const [what, value] of numbers) {
    if (!Number.isSafeInteger(value) || value < 0) return `The ${what} must be a whole number that is not negative.`;
  }
  if (terms.rewardUnits < 1 || terms.rewardUnits > MAX_REWARD_UNITS) {
    return `The reward must be 1 to ${MAX_REWARD_UNITS} base units.`;
  }
  if (terms.perPlayerPerDay < 1 || terms.perPlayerPerDay > MAX_REWARDED_PER_PLAYER_PER_DAY) {
    return `Rewards per player per day must be 1 to ${MAX_REWARDED_PER_PLAYER_PER_DAY}.`;
  }
  if (terms.perGamePerDay < 1 || terms.perGamePerDay > MAX_REWARDED_PER_GAME_PER_DAY) {
    return `Rewards per game per day must be 1 to ${MAX_REWARDED_PER_GAME_PER_DAY}.`;
  }
  if (!POLICY_OUTCOMES.includes(terms.eligibleOutcomes)) {
    return "Eligible outcomes must be win, tie or win,tie.";
  }
  return null;
}

export interface PoolPolicyBody extends GameAdminProof {
  reward_units: number;
  eligible_outcomes: string;
  per_player_per_day: number;
  per_game_per_day: number;
  effective_from: number;
}

/**
 * `POST /api/games/pools/{game_id}/policy`.
 *
 * The nine fields `PoolPolicyBody` declares in `src/games/api.rs` — five terms plus the four proof fields — because
 * the struct is `deny_unknown_fields`: an extra key is a 400 and a missing one is a 400, and both read as
 * "invalid_request".
 *
 * A proposal pays nothing. The row is stored as `proposed`, and `promised_reward` answers only while an **operator**
 * has approved it — an authority this page does not have and cannot obtain, so nothing here can turn a policy on.
 */
export async function buildPoolPolicyBody(
  signer: GameAdminSigner,
  input: { chainId: number; gameId: string; terms: PolicyTermsInput; nonce?: string; timestamp?: number },
): Promise<PoolPolicyBody> {
  const gameId = input.gameId.trim();
  if (!/^[0-9a-f]{32}$/.test(gameId)) {
    throw new Error("The pool's game id must be 32 lowercase hexadecimal characters.");
  }
  const problem = policyTermsProblem(input.terms);
  if (problem) throw new Error(problem);

  const effectiveFrom = input.terms.effectiveFrom ?? 0;
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const digest = buildAdminDigest({
    action: "policy-propose",
    chainId: input.chainId,
    gameId,
    // The terms summary is the v1 `name`; description and status are hashed empty, exactly as `policy_propose`
    // passes them to `authorize_admin`.
    name: policySummary({ ...input.terms, effectiveFrom }),
    description: "",
    status: "",
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return {
    reward_units: input.terms.rewardUnits,
    eligible_outcomes: input.terms.eligibleOutcomes,
    per_player_per_day: input.terms.perPlayerPerDay,
    per_game_per_day: input.terms.perGamePerDay,
    effective_from: effectiveFrom,
    ...proof,
  };
}

// --- verifiers ------------------------------------------------------------------------------------

export interface VerifierVectorBody {
  name: string;
  input_hash: string;
  expected_output_hash: string;
  input: string;
  expected_output: string;
}

export interface VerifierSubmitBody extends GameAdminProof {
  game_id: string;
  chain_id: number;
  version: number;
  module_hash: string;
  abi_version: number;
  verifier_class: string;
  input_schema: string;
  output_schema: string;
  fuel: number;
  memory_pages: number;
  max_input_bytes: number;
  max_run_ms: number;
  test_vectors: VerifierVectorBody[];
}

export interface VerifierLimits {
  fuel: number;
  memoryPages: number;
  maxInputBytes: number;
  maxRunMs: number;
}

/**
 * `POST /api/games/verifiers`. The service never receives module bytes here — it receives the hash the module
 * will be approved against, plus the vectors an approval will execute. The module itself goes to the operator
 * at approval, which is why a submission can be made by an owner and still cannot approve itself.
 */
export async function buildVerifierSubmitBody(
  signer: GameAdminSigner,
  input: {
    gameId: string;
    chainId: number;
    version: number;
    moduleHash: string;
    abiVersion: number;
    verifierClass: VerifierClass;
    inputSchema: string;
    outputSchema: string;
    limits: VerifierLimits;
    vectors: VerifierVectorBody[];
    nonce?: string;
    timestamp?: number;
  },
): Promise<VerifierSubmitBody> {
  const nonce = input.nonce ?? freshNonce();
  const timestamp = input.timestamp ?? gamesTimestamp();
  const ordered = [...input.vectors].sort((left, right) => (left.name < right.name ? -1 : left.name > right.name ? 1 : 0));
  const commitment: VerifierVectorCommitment[] = ordered.map((vector) => ({
    name: vector.name,
    inputHash: vector.input_hash,
    expectedOutputHash: vector.expected_output_hash,
  }));
  const digest = buildVerifierSubmitDigest({
    gameId: input.gameId,
    chainId: input.chainId,
    version: input.version,
    moduleHash: input.moduleHash,
    abiVersion: input.abiVersion,
    verifierClass: input.verifierClass,
    inputSchema: input.inputSchema,
    outputSchema: input.outputSchema,
    fuel: input.limits.fuel,
    memoryPages: input.limits.memoryPages,
    maxInputBytes: input.limits.maxInputBytes,
    maxRunMs: input.limits.maxRunMs,
    vectors: commitment,
    nonce,
    timestamp,
  });
  const proof = await seal(signer, digest, nonce, timestamp);
  return {
    game_id: input.gameId,
    chain_id: input.chainId,
    version: input.version,
    module_hash: input.moduleHash.trim(),
    abi_version: input.abiVersion,
    verifier_class: input.verifierClass,
    input_schema: input.inputSchema.trim(),
    output_schema: input.outputSchema.trim(),
    fuel: input.limits.fuel,
    memory_pages: input.limits.memoryPages,
    max_input_bytes: input.limits.maxInputBytes,
    max_run_ms: input.limits.maxRunMs,
    test_vectors: ordered,
    ...proof,
  };
}

/** The commitment alone, for showing what a submission will sign before the wallet is asked to sign it. */
export function verifierCommitmentHex(vectors: VerifierVectorCommitment[]): string {
  return bytesToHex(buildVerifierVectorsDigest(vectors));
}
const CHESS_LISTING_ID = "3ad5f0381149fa50cf608fa87c4e5b48";
const CHESS_RUNTIME_ID = "530bc94d06453de7d659cf0c5ca53487";

function appendU32LE(out: number[], value: number) {
  out.push(value & 255, (value >>> 8) & 255, (value >>> 16) & 255, (value >>> 24) & 255);
}

function appendU64LE(out: number[], value: number) {
  let n = BigInt(value);
  for (let i = 0; i < 8; i++) {
    out.push(Number(n & 255n));
    n >>= 8n;
  }
}

function appendLP(out: number[], value: string) {
  const bytes = new TextEncoder().encode(value);
  appendU32LE(out, bytes.length);
  out.push(...bytes);
}

/**
 * A string written raw, with no length prefix.
 *
 * The domain separator is the one field `identity_digest` hashes this way: `hasher.update(IDENTITY_DOMAIN
 * .as_bytes())`, before the length-prefixed listing, runtime and nonce. Prefixing it here as well would sign a
 * digest the service never computes, and every proof would be refused as invalid.
 */
function appendRaw(out: number[], value: string) {
  out.push(...new TextEncoder().encode(value));
}

export async function buildChessIdentityBody(signer: GameAdminSigner) {
  const nonce = freshNonce();
  const timestamp = gamesTimestamp();
  const preimage: number[] = [];

  appendRaw(preimage, "UltraNet/game-identity/v1");
  appendLP(preimage, CHESS_LISTING_ID);
  appendLP(preimage, CHESS_RUNTIME_ID);
  appendLP(preimage, nonce);
  appendU32LE(preimage, 3);
  appendU64LE(preimage, timestamp);

  const digest = sha3_256(new Uint8Array(preimage));

  const proof = await seal(signer, digest, nonce, timestamp);

  return {
    listing_id: CHESS_LISTING_ID,
    runtime_id: CHESS_RUNTIME_ID,
    chain_id: 3,
    ...proof,
  };
}

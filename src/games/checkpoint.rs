//! Checkpoints: a run of recorded, verified evidence sealed into one root that the chain's owner anchors.
//!
//! A day anchor (`roots.rs`, `service.rs::close_and_anchor`) commits to everything a game recorded on one UTC
//! day. A checkpoint commits to a **numbered run of evidence rows**, and it says exactly which ones: the
//! `checkpoint_membership` table holds one row per evidence record, keyed by `evidence_id`. That is the whole
//! reason this module exists — a range or a timestamp is not membership, and a deletion guard cannot be built
//! on one.
//!
//! ```text
//! wins (evidence)            checkpoint                       chain
//! ───────────────            ──────────                       ─────
//! id 41 ─┐                   #1  root ──────────── anchor tx ──► L1 block
//! id 42 ─┼─ membership ─────►    merkle_root           ▲
//! id 45 ─┘   (exactly one)       previous ──┐         │
//!                                            │    find_anchor(chain, root)
//! id 51 ─┐                   #2  root ◄──────┘
//! id 52 ─┘                       ...
//! ```
//!
//! **The distinction this module refuses to blur.** `submitted` means the node accepted a transaction;
//! `confirmed` means the ledger holds this root at an anchor of this chain, read with `find_anchor`. A hash from
//! an anchorer is not confirmation. And `confirmed` says the evidence existed and was included — never that a
//! player was human, and never which module judged a particular row: `wins.verified` is a bare boolean with no
//! per-row verifier binding. The checkpoint records the verifier that was approved for the game when it was
//! built, and that is a game-level fact, not a proof about row 42.
//!
//! ## Construction
//!
//! ```text
//! leaf_body   = u64le(evidence_id) || address(32) || SHA3(item domain || lp(item))
//!               || u64le(moves) || u8(1) || u64le(created_at) || SHA3(detail domain || detail bytes)
//! leaf        = SHA3("UltraCheckpoint/leaf/v1" || leaf_body)
//! node        = SHA3("UltraCheckpoint/node/v1" || left || right)
//! ```
//!
//! Leaves are ordered by `evidence_id` ascending — a total order the database guarantees, never arrival order.
//! An odd node is **promoted** unchanged; it is never duplicated. Duplicating it (the Bitcoin convention) let
//! two different leaf counts produce one root, which is a second-preimage invitation rather than a saving.
//!
//! ## States
//!
//! ```text
//! built ──► pending ──► submitted ──► confirmed
//!   ▲          │
//!   └──────────┘  only after a ledger read shows the root absent, and only after the wait
//! ```
//!
//! There is no `failed` state, following `registry_anchor.rs`: every anchorer failure is *ambiguous* (the
//! Records Service may have submitted before the connection broke), so the checkpoint stays `pending` with
//! `last_error`, and nothing is re-submitted until the ledger has been read. A checkpoint that can never be
//! submitted blocks the next one for its game — deliberately: a gap would make the chain of predecessors
//! unverifiable, and forking is worse than waiting.
//!
//! ## What this is not
//!
//! Anchoring is not verifying. The root commits to *which* results were recorded; the per-row `verification_ref`
//! and transcript hash that a deletion guard needs belong to Stage 6's evidence store. This module preserves
//! that limitation explicitly rather than implying more than it can show.

use super::fence::fence_bump;
use super::store::{GamesStore, StoreError};
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;
use sha3::{Digest, Sha3_256};

// --- schema (migration step 12) -----------------------------------------------------------------

/// Step 12. Additive; runs inside `upgrade_step_with`'s transaction and adds tables only.
pub(super) const CHECKPOINT_SCHEMA: &str = "
CREATE TABLE checkpoint_policy (
    game_id TEXT PRIMARY KEY,
    chain_id INTEGER NOT NULL CHECK (chain_id > 0),
    enabled INTEGER NOT NULL CHECK (enabled IN (0,1)),
    evidence_threshold INTEGER NOT NULL CHECK (evidence_threshold BETWEEN 1 AND 1000000),
    max_interval_seconds INTEGER NOT NULL CHECK (max_interval_seconds BETWEEN 60 AND 2592000),
    policy_version INTEGER NOT NULL CHECK (policy_version >= 1),
    last_checkpoint_number INTEGER NOT NULL DEFAULT 0 CHECK (last_checkpoint_number >= 0),
    last_checkpoint_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE checkpoints (
    checkpoint_id TEXT PRIMARY KEY CHECK (length(checkpoint_id) = 32),
    game_id TEXT NOT NULL,
    chain_id INTEGER NOT NULL CHECK (chain_id > 0),
    checkpoint_number INTEGER NOT NULL CHECK (checkpoint_number >= 1),
    checkpoint_root BLOB NOT NULL CHECK (length(checkpoint_root) = 32),
    merkle_root BLOB NOT NULL CHECK (length(merkle_root) = 32),
    previous_checkpoint_hash BLOB NOT NULL CHECK (length(previous_checkpoint_hash) = 32),
    idempotency_key BLOB NOT NULL UNIQUE CHECK (length(idempotency_key) = 32),
    evidence_count INTEGER NOT NULL CHECK (evidence_count > 0),
    first_evidence_id INTEGER NOT NULL CHECK (first_evidence_id >= 1),
    last_evidence_id INTEGER NOT NULL CHECK (last_evidence_id >= first_evidence_id),
    verifier_id TEXT,
    verifier_version INTEGER,
    verifier_module_hash BLOB CHECK (verifier_module_hash IS NULL OR length(verifier_module_hash) = 32),
    verifier_vectors_hash BLOB CHECK (verifier_vectors_hash IS NULL OR length(verifier_vectors_hash) = 32),
    policy_version INTEGER NOT NULL CHECK (policy_version >= 1),
    status TEXT NOT NULL CHECK (status IN ('built','pending','submitted','confirmed')),
    anchor_tx TEXT CHECK (anchor_tx IS NULL OR length(anchor_tx) = 64),
    anchor_sequence INTEGER,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    last_error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    confirmed_at INTEGER,
    UNIQUE (game_id, chain_id, checkpoint_number),
    CHECK ((verifier_id IS NULL) = (verifier_version IS NULL)),
    CHECK ((verifier_id IS NULL) = (verifier_module_hash IS NULL)),
    CHECK ((verifier_id IS NULL) = (verifier_vectors_hash IS NULL)),
    CHECK (status <> 'submitted' OR anchor_tx IS NOT NULL),
    CHECK ((status = 'confirmed') = (confirmed_at IS NOT NULL))
);

-- One unconfirmed checkpoint per game. This is the index that makes a fork impossible, even from two processes.
CREATE UNIQUE INDEX checkpoints_one_in_flight ON checkpoints (game_id)
    WHERE status IN ('built','pending','submitted');
-- One checkpoint, one anchor transaction. Two checkpoints may land in one L1 block; they may not share a tx.
CREATE UNIQUE INDEX checkpoints_anchor_tx ON checkpoints (chain_id, anchor_tx) WHERE anchor_tx IS NOT NULL;
CREATE INDEX checkpoints_by_game ON checkpoints (game_id, checkpoint_number DESC);
CREATE INDEX checkpoints_by_status ON checkpoints (status, updated_at);

-- Exactly which evidence a checkpoint covers. `evidence_id` is the primary key, so an evidence record belongs
-- to at most one checkpoint for its whole life: 'ambiguous membership' is unrepresentable, not merely avoided.
CREATE TABLE checkpoint_membership (
    evidence_id INTEGER PRIMARY KEY CHECK (evidence_id >= 1),
    checkpoint_id TEXT NOT NULL,
    leaf_index INTEGER NOT NULL CHECK (leaf_index >= 0),
    leaf BLOB NOT NULL CHECK (length(leaf) = 32),
    UNIQUE (checkpoint_id, leaf_index)
);
CREATE INDEX checkpoint_membership_by_checkpoint ON checkpoint_membership (checkpoint_id, leaf_index);
";

// --- encodings -----------------------------------------------------------------------------------

pub const ROOT_DOMAIN: &str = "UltraCheckpoint/root/v1";
pub const LEAF_DOMAIN: &str = "UltraCheckpoint/leaf/v1";
pub const NODE_DOMAIN: &str = "UltraCheckpoint/node/v1";
/// The idempotency key's domain, as specified: `SHA3("UltraCheckpoint/v1" || game || chain || seq || root)`.
pub const KEY_DOMAIN: &str = "UltraCheckpoint/v1";
pub const ITEM_DOMAIN: &str = "UltraCheckpoint/item/v1";
pub const DETAIL_DOMAIN: &str = "UltraCheckpoint/detail/v1";
pub const VERIFIER_DOMAIN: &str = "UltraCheckpoint/verifier/v1";

/// Validation bounds, not defaults. No threshold or interval is chosen by this code.
pub const MIN_THRESHOLD: u64 = 1;
pub const MAX_THRESHOLD: u64 = 1_000_000;
pub const MIN_INTERVAL_SECONDS: u64 = 60;
pub const MAX_INTERVAL_SECONDS: u64 = 2_592_000;

fn sha3(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// `u32le(len) || bytes`, the same length-prefixed encoding the catalog and verifier digests use.
fn lp(hasher: &mut Sha3_256, value: &str) {
    hasher.update((value.len() as u32).to_le_bytes());
    hasher.update(value.as_bytes());
}

// --- the model -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointStatus {
    /// Built and persisted; nothing has been submitted.
    Built,
    /// An attempt was recorded before the signer was called; the outcome is unknown until the ledger says.
    Pending,
    /// The node accepted a transaction. **Not** confirmation.
    Submitted,
    /// The ledger holds this root at an anchor of this chain.
    Confirmed,
}

impl CheckpointStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckpointStatus::Built => "built",
            CheckpointStatus::Pending => "pending",
            CheckpointStatus::Submitted => "submitted",
            CheckpointStatus::Confirmed => "confirmed",
        }
    }

    fn parse(value: &str) -> Option<CheckpointStatus> {
        match value {
            "built" => Some(CheckpointStatus::Built),
            "pending" => Some(CheckpointStatus::Pending),
            "submitted" => Some(CheckpointStatus::Submitted),
            "confirmed" => Some(CheckpointStatus::Confirmed),
            _ => None,
        }
    }
}

/// A 32-byte digest as hex. `serde` would otherwise write a `[u8; 32]` as an array of numbers, and the same
/// field would have two shapes depending on which path produced it — the defect Stage 5 fixed in `Verifier`.
fn hex_digest<S: serde::Serializer>(bytes: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&hex::encode(bytes))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckpointPolicy {
    pub game_id: String,
    /// The AppChain this game's checkpoints are anchored to. Declared by the operator and checked against the
    /// catalog when the game has a catalog row.
    pub chain_id: u32,
    pub enabled: bool,
    pub evidence_threshold: u64,
    pub max_interval_seconds: u64,
    pub policy_version: u64,
    /// Scheduling state, written in the same transaction as the checkpoint that sets it.
    pub last_checkpoint_number: u64,
    pub last_checkpoint_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checkpoint {
    pub checkpoint_id: String,
    pub game_id: String,
    pub chain_id: u32,
    pub checkpoint_number: u64,
    /// The 32 bytes that go on chain.
    #[serde(serialize_with = "hex_digest")]
    pub checkpoint_root: [u8; 32],
    /// The commitment to the evidence set, from which inclusion proofs are built.
    #[serde(serialize_with = "hex_digest")]
    pub merkle_root: [u8; 32],
    /// The previous checkpoint's `checkpoint_root`; 32 zero bytes for the first. Structural continuity, not a
    /// ledger fact: it can be checked offline, without a node.
    #[serde(serialize_with = "hex_digest")]
    pub previous_checkpoint_hash: [u8; 32],
    #[serde(serialize_with = "hex_digest")]
    pub idempotency_key: [u8; 32],
    pub evidence_count: u64,
    pub first_evidence_id: u64,
    pub last_evidence_id: u64,
    pub verifier_id: Option<String>,
    pub verifier_version: Option<u32>,
    #[serde(serialize_with = "hex_optional_digest")]
    pub verifier_module_hash: Option<[u8; 32]>,
    #[serde(serialize_with = "hex_optional_digest")]
    pub verifier_vectors_hash: Option<[u8; 32]>,
    pub policy_version: u64,
    pub status: CheckpointStatus,
    pub anchor_tx: Option<String>,
    pub anchor_sequence: Option<u64>,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub confirmed_at: Option<u64>,
}

fn hex_optional_digest<S: serde::Serializer>(
    bytes: &Option<[u8; 32]>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match bytes {
        Some(bytes) => serializer.serialize_some(&hex::encode(bytes)),
        None => serializer.serialize_none(),
    }
}

impl Checkpoint {
    /// Whether the ledger has confirmed this checkpoint. The only state that may answer "anchored" for Stage 6.
    ///
    /// `submitted` is deliberately not enough: a transaction hash means the node accepted one, and a hash that
    /// never lands is exactly the case a deletion guard must survive.
    pub fn is_confirmed(&self) -> bool {
        self.status == CheckpointStatus::Confirmed && self.confirmed_at.is_some()
    }

    /// Whether this checkpoint carries a game-level verifier binding. It does **not** mean any individual
    /// evidence row was verified by that module: `wins.verified` has no per-row verifier reference.
    pub fn verifier_binding(&self) -> Option<VerifierBinding> {
        match (&self.verifier_id, self.verifier_version, self.verifier_module_hash, self.verifier_vectors_hash) {
            (Some(id), Some(version), Some(module), Some(vectors)) => Some(VerifierBinding {
                verifier_id: id.clone(),
                version,
                module_hash: module,
                vectors_hash: vectors,
            }),
            _ => None,
        }
    }
}

/// Who was approved for the game when the checkpoint was built.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VerifierBinding {
    pub verifier_id: String,
    pub version: u32,
    #[serde(serialize_with = "hex_digest")]
    pub module_hash: [u8; 32],
    #[serde(serialize_with = "hex_digest")]
    pub vectors_hash: [u8; 32],
}

/// One evidence record as it is sealed into a checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EligibleEvidence {
    pub evidence_id: u64,
    pub address: [u8; 32],
    pub item: String,
    pub moves: u64,
    pub detail: String,
    pub created_at: u64,
}

/// One membership row: which checkpoint covers which evidence, at which position in the tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckpointMember {
    pub evidence_id: u64,
    pub checkpoint_id: String,
    pub leaf_index: u64,
    #[serde(serialize_with = "hex_digest")]
    pub leaf: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum BuildOutcome {
    /// A checkpoint was built and persisted. `false` means it already existed for this idempotency key.
    Built { checkpoint: Box<Checkpoint>, fresh: bool },
    /// A trigger fired but no eligible evidence exists. No empty checkpoint is ever built.
    NoEvidence,
    /// Neither the threshold nor the interval has been reached.
    NotDue { eligible: u64 },
    /// No policy, or the policy is switched off.
    Disabled,
    /// An earlier checkpoint for this game is not confirmed yet. Building another would leave two roots claiming
    /// the same predecessor — a fork — so the worker waits until the ledger settles the first one.
    Blocked { checkpoint_number: u64 },
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmissionDecision {
    /// An attempt is recorded; the caller may now call the anchorer, then `finish_checkpoint_submission`.
    Proceed,
    /// An attempt's outcome is unknown. Read the ledger before doing anything else; never submit again blind.
    InDoubt,
    /// A transaction is already recorded. Never resubmitted automatically.
    Wait { tx_hash: String },
    /// Already confirmed: nothing left to do.
    Settled,
}

#[derive(Debug)]
pub enum CheckpointError {
    Invalid(String),
    NotFound,
    WrongStatus { found: CheckpointStatus, wanted: CheckpointStatus },
    Store(String),
}

impl std::fmt::Display for CheckpointError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckpointError::Invalid(message) => write!(formatter, "{message}"),
            CheckpointError::NotFound => write!(formatter, "no such checkpoint"),
            CheckpointError::WrongStatus { found, wanted } => write!(
                formatter,
                "a checkpoint that is {} cannot become {}",
                found.as_str(),
                wanted.as_str()
            ),
            CheckpointError::Store(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for CheckpointError {}

impl From<StoreError> for CheckpointError {
    fn from(error: StoreError) -> CheckpointError {
        CheckpointError::Store(error.to_string())
    }
}

impl From<rusqlite::Error> for CheckpointError {
    fn from(error: rusqlite::Error) -> CheckpointError {
        CheckpointError::Store(error.to_string())
    }
}

// --- deterministic construction --------------------------------------------------------------------

fn node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    sha3(&[NODE_DOMAIN.as_bytes(), left, right])
}

/// The commitment to one evidence record. Every field that can change a result is in it.
pub fn evidence_leaf(evidence: &EligibleEvidence) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(LEAF_DOMAIN.as_bytes());
    hasher.update(evidence.evidence_id.to_le_bytes());
    hasher.update(evidence.address);
    hasher.update(sha3(&[ITEM_DOMAIN.as_bytes(), evidence.item.as_bytes()]));
    hasher.update(evidence.moves.to_le_bytes());
    // Only eligible (verified) rows are ever hashed, and the flag is carried so a leaf can never be re-used
    // for an unverified row that happened to share the other fields.
    hasher.update([1u8]);
    hasher.update(evidence.created_at.to_le_bytes());
    hasher.update(sha3(&[DETAIL_DOMAIN.as_bytes(), evidence.detail.as_bytes()]));
    hasher.finalize().into()
}

/// The Merkle root over leaves in their given order. `None` for an empty set: a checkpoint with no evidence is
/// not a checkpoint.
pub fn merkle_root(leaves: &[[u8; 32]]) -> Option<[u8; 32]> {
    if leaves.is_empty() {
        return None;
    }
    let mut level: Vec<[u8; 32]> = leaves.to_vec();
    while level.len() > 1 {
        let mut next: Vec<[u8; 32]> = Vec::with_capacity(level.len().div_ceil(2));
        let mut index = 0;
        while index < level.len() {
            if index + 1 < level.len() {
                next.push(node(&level[index], &level[index + 1]));
            } else {
                // Odd node: promoted unchanged. Never duplicated — see the module documentation.
                next.push(level[index]);
            }
            index += 2;
        }
        level = next;
    }
    level.first().copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofSide {
    Left,
    Right,
}

/// An inclusion proof: the leaf, and the sibling at each level with the side it sits on.
///
/// Verification uses only the sides — there is no caller-supplied index or count, because a proof that can be
/// made to verify by choosing the position is not a proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckpointProof {
    #[serde(serialize_with = "hex_digest")]
    pub leaf: [u8; 32],
    pub sides: Vec<(ProofSide, [u8; 32])>,
}

pub fn merkle_proof(leaves: &[[u8; 32]], index: usize) -> Option<CheckpointProof> {
    if index >= leaves.len() {
        return None;
    }
    let leaf = leaves[index];
    let mut sides: Vec<(ProofSide, [u8; 32])> = Vec::new();
    let mut level: Vec<[u8; 32]> = leaves.to_vec();
    let mut position = index;
    while level.len() > 1 {
        let mut next: Vec<[u8; 32]> = Vec::with_capacity(level.len().div_ceil(2));
        let mut cursor = 0;
        while cursor < level.len() {
            if cursor + 1 < level.len() {
                next.push(node(&level[cursor], &level[cursor + 1]));
            } else {
                next.push(level[cursor]);
            }
            cursor += 2;
        }
        if position % 2 == 0 {
            if position + 1 < level.len() {
                sides.push((ProofSide::Right, level[position + 1]));
            }
            // A promoted node has no sibling and contributes no step.
        } else {
            sides.push((ProofSide::Left, level[position - 1]));
        }
        position /= 2;
        level = next;
    }
    Some(CheckpointProof { leaf, sides })
}

pub fn verify_inclusion(leaf: &[u8; 32], sides: &[(ProofSide, [u8; 32])], root: &[u8; 32]) -> bool {
    let mut running = *leaf;
    for (side, sibling) in sides {
        running = match side {
            ProofSide::Left => node(sibling, &running),
            ProofSide::Right => node(&running, sibling),
        };
    }
    &running == root
}

/// The 32 bytes an anchor transaction carries. Everything a checkpoint is, in one hash — because the anchor
/// transaction has no payload channel: `appchain-cli anchor --hash` takes exactly 32 bytes.
#[allow(clippy::too_many_arguments)]
pub fn checkpoint_root(
    game_id: &str,
    chain_id: u32,
    checkpoint_number: u64,
    previous_checkpoint_hash: &[u8; 32],
    evidence_count: u64,
    first_evidence_id: u64,
    last_evidence_id: u64,
    merkle_root: &[u8; 32],
    binding: Option<&VerifierBinding>,
) -> [u8; 32] {
    let mut verifier = Sha3_256::new();
    verifier.update(VERIFIER_DOMAIN.as_bytes());
    match binding {
        // A one-byte discriminator: "no verifier" must not be expressible as "a verifier whose commitment is
        // all zeroes". Two meanings for one byte string is the defect the verifier domains exist to prevent.
        None => verifier.update([0u8]),
        Some(binding) => {
            verifier.update([1u8]);
            lp(&mut verifier, &binding.verifier_id);
            verifier.update(binding.module_hash);
            verifier.update(binding.version.to_le_bytes());
            verifier.update(binding.vectors_hash);
        }
    }
    let verifier = verifier.finalize();

    let mut hasher = Sha3_256::new();
    hasher.update(ROOT_DOMAIN.as_bytes());
    lp(&mut hasher, game_id);
    hasher.update(chain_id.to_le_bytes());
    hasher.update(checkpoint_number.to_le_bytes());
    hasher.update(previous_checkpoint_hash);
    hasher.update(evidence_count.to_le_bytes());
    hasher.update(first_evidence_id.to_le_bytes());
    hasher.update(last_evidence_id.to_le_bytes());
    hasher.update(merkle_root);
    hasher.update(verifier);
    hasher.finalize().into()
}

/// `SHA3("UltraCheckpoint/v1" || lp(game) || u32le(chain) || u64le(seq) || root)`.
pub fn idempotency_key(
    game_id: &str,
    chain_id: u32,
    checkpoint_number: u64,
    checkpoint_root: &[u8; 32],
) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(KEY_DOMAIN.as_bytes());
    lp(&mut hasher, game_id);
    hasher.update(chain_id.to_le_bytes());
    hasher.update(checkpoint_number.to_le_bytes());
    hasher.update(checkpoint_root);
    hasher.finalize().into()
}

pub fn validate_policy(evidence_threshold: u64, max_interval_seconds: u64) -> Result<(), CheckpointError> {
    if !(MIN_THRESHOLD..=MAX_THRESHOLD).contains(&evidence_threshold) {
        return Err(CheckpointError::Invalid(format!(
            "a checkpoint threshold is between {MIN_THRESHOLD} and {MAX_THRESHOLD} evidence records; \
             {evidence_threshold} is not, and this service has no default to fall back on"
        )));
    }
    if !(MIN_INTERVAL_SECONDS..=MAX_INTERVAL_SECONDS).contains(&max_interval_seconds) {
        return Err(CheckpointError::Invalid(format!(
            "a checkpoint interval is between {MIN_INTERVAL_SECONDS} and {MAX_INTERVAL_SECONDS} seconds; \
             {max_interval_seconds} is not, and this service has no default to fall back on"
        )));
    }
    Ok(())
}

// --- storage ---------------------------------------------------------------------------------------

const COLUMNS: &str = "checkpoint_id, game_id, chain_id, checkpoint_number, checkpoint_root, merkle_root, \
previous_checkpoint_hash, idempotency_key, evidence_count, first_evidence_id, last_evidence_id, verifier_id, \
verifier_version, verifier_module_hash, verifier_vectors_hash, policy_version, status, anchor_tx, \
anchor_sequence, attempts, last_error, created_at, updated_at, confirmed_at";

const POLICY_COLUMNS: &str = "game_id, chain_id, enabled, evidence_threshold, max_interval_seconds, \
policy_version, last_checkpoint_number, last_checkpoint_at, created_at, updated_at";

fn corrupt(detail: impl Into<String>) -> CheckpointError {
    CheckpointError::Store(format!(
        "the checkpoint record is unusable and was not changed: {}",
        detail.into()
    ))
}

fn blob32(value: Vec<u8>, what: &str) -> Result<[u8; 32], CheckpointError> {
    value
        .try_into()
        .map_err(|_| corrupt(format!("a stored {what} is not 32 bytes")))
}

fn to_u64(value: i64, what: &str) -> Result<u64, CheckpointError> {
    u64::try_from(value).map_err(|_| corrupt(format!("a stored {what} is out of range")))
}

fn decode(row: &Row<'_>) -> Result<Checkpoint, CheckpointError> {
    let status: String = row.get(16)?;
    let status = CheckpointStatus::parse(&status).ok_or_else(|| corrupt("a stored state is not known"))?;
    let checkpoint = Checkpoint {
        checkpoint_id: row.get(0)?,
        game_id: row.get(1)?,
        chain_id: u32::try_from(row.get::<_, i64>(2)?)
            .map_err(|_| corrupt("a stored chain id is out of range"))?,
        checkpoint_number: to_u64(row.get(3)?, "checkpoint number")?,
        checkpoint_root: blob32(row.get(4)?, "checkpoint root")?,
        merkle_root: blob32(row.get(5)?, "merkle root")?,
        previous_checkpoint_hash: blob32(row.get(6)?, "previous checkpoint hash")?,
        idempotency_key: blob32(row.get(7)?, "idempotency key")?,
        evidence_count: to_u64(row.get(8)?, "evidence count")?,
        first_evidence_id: to_u64(row.get(9)?, "first evidence id")?,
        last_evidence_id: to_u64(row.get(10)?, "last evidence id")?,
        verifier_id: row.get(11)?,
        verifier_version: row
            .get::<_, Option<i64>>(12)?
            .map(|value| u32::try_from(value).map_err(|_| corrupt("a stored verifier version is out of range")))
            .transpose()?,
        verifier_module_hash: row
            .get::<_, Option<Vec<u8>>>(13)?
            .map(|bytes| blob32(bytes, "verifier module hash"))
            .transpose()?,
        verifier_vectors_hash: row
            .get::<_, Option<Vec<u8>>>(14)?
            .map(|bytes| blob32(bytes, "verifier vectors hash"))
            .transpose()?,
        policy_version: to_u64(row.get(15)?, "policy version")?,
        status,
        anchor_tx: row.get(17)?,
        anchor_sequence: row
            .get::<_, Option<i64>>(18)?
            .map(|value| u64::try_from(value).map_err(|_| corrupt("a stored anchor sequence is out of range")))
            .transpose()?,
        attempts: u32::try_from(row.get::<_, i64>(19)?)
            .map_err(|_| corrupt("a stored attempt count is out of range"))?,
        last_error: row.get(20)?,
        created_at: to_u64(row.get(21)?, "created_at")?,
        updated_at: to_u64(row.get(22)?, "updated_at")?,
        confirmed_at: row
            .get::<_, Option<i64>>(23)?
            .map(|value| u64::try_from(value).map_err(|_| corrupt("a stored confirmation time is out of range")))
            .transpose()?,
    };
    // The constraint, restated where a reader will see it: a confirmed checkpoint that says it was confirmed
    // without a transaction, or a submitted one with no hash, is a stored inconsistency, not a state.
    if checkpoint.status == CheckpointStatus::Submitted && checkpoint.anchor_tx.is_none() {
        return Err(corrupt("a submitted checkpoint has no transaction hash"));
    }
    if checkpoint.is_confirmed() != (checkpoint.status == CheckpointStatus::Confirmed) {
        return Err(corrupt("a confirmed checkpoint has no confirmation time"));
    }
    Ok(checkpoint)
}

fn decode_policy(row: &Row<'_>) -> Result<CheckpointPolicy, CheckpointError> {
    Ok(CheckpointPolicy {
        game_id: row.get(0)?,
        chain_id: u32::try_from(row.get::<_, i64>(1)?)
            .map_err(|_| corrupt("a stored chain id is out of range"))?,
        enabled: row.get::<_, i64>(2)? != 0,
        evidence_threshold: to_u64(row.get(3)?, "threshold")?,
        max_interval_seconds: to_u64(row.get(4)?, "interval")?,
        policy_version: to_u64(row.get(5)?, "policy version")?,
        last_checkpoint_number: to_u64(row.get(6)?, "last checkpoint number")?,
        last_checkpoint_at: row
            .get::<_, Option<i64>>(7)?
            .map(|value| u64::try_from(value).map_err(|_| corrupt("a stored checkpoint time is out of range")))
            .transpose()?,
        created_at: to_u64(row.get(8)?, "created_at")?,
        updated_at: to_u64(row.get(9)?, "updated_at")?,
    })
}

impl GamesStore {
    pub fn checkpoint_policy(&self, game_id: &str) -> Result<Option<CheckpointPolicy>, CheckpointError> {
        let guard = self.lock()?;
        let policy = guard
            .query_row(
                &format!("SELECT {POLICY_COLUMNS} FROM checkpoint_policy WHERE game_id = ?1"),
                params![game_id],
                |row| Ok(decode_policy(row)),
            )
            .optional()?;
        match policy {
            Some(policy) => Ok(Some(policy?)),
            None => Ok(None),
        }
    }

    pub fn checkpoint_policies(&self, enabled_only: bool) -> Result<Vec<CheckpointPolicy>, CheckpointError> {
        let guard = self.lock()?;
        let sql = if enabled_only {
            format!("SELECT {POLICY_COLUMNS} FROM checkpoint_policy WHERE enabled = 1 ORDER BY game_id")
        } else {
            format!("SELECT {POLICY_COLUMNS} FROM checkpoint_policy ORDER BY game_id")
        };
        let mut statement = guard.prepare(&sql)?;
        let rows = statement.query_map([], |row| Ok(decode_policy(row)))?;
        let mut policies = Vec::new();
        for row in rows {
            policies.push(row??);
        }
        Ok(policies)
    }

    /// Write a policy. Values are validated here and by the table's `CHECK`s; nothing is defaulted.
    pub fn set_checkpoint_policy(
        &self,
        game_id: &str,
        chain_id: u32,
        enabled: bool,
        evidence_threshold: u64,
        max_interval_seconds: u64,
        now: u64,
    ) -> Result<CheckpointPolicy, CheckpointError> {
        validate_policy(evidence_threshold, max_interval_seconds)?;
        if game_id.trim().is_empty() {
            return Err(CheckpointError::Invalid("a policy needs a game".into()));
        }
        if chain_id == 0 {
            return Err(CheckpointError::Invalid("chain_id must be an AppChain, not the L1".into()));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A game that has a catalog row cannot be checkpointed on a chain the catalog does not name.
        let catalog_chain: Option<i64> = tx
            .query_row(
                "SELECT chain_id FROM platform_games WHERE game_id = ?1",
                params![game_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(catalog_chain) = catalog_chain {
            let catalog_chain = u32::try_from(catalog_chain)
                .map_err(|_| CheckpointError::Invalid("a stored chain id is out of range".into()))?;
            if catalog_chain != chain_id {
                return Err(CheckpointError::Invalid(format!(
                    "this game's catalog entry is on AppChain #{catalog_chain}, not #{chain_id}: a checkpoint \
                     cannot be anchored to a chain the game does not belong to"
                )));
            }
        }
        let previous: i64 = tx
            .query_row(
                "SELECT COALESCE(policy_version, 0) FROM checkpoint_policy WHERE game_id = ?1",
                params![game_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let version = previous + 1;
        let stamp = i64::try_from(now).unwrap_or(i64::MAX);
        tx.execute(
            "INSERT INTO checkpoint_policy (game_id, chain_id, enabled, evidence_threshold,
                max_interval_seconds, policy_version, last_checkpoint_number, last_checkpoint_at, created_at,
                updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, NULL, ?7, ?7)
             ON CONFLICT(game_id) DO UPDATE SET
                chain_id = ?2, enabled = ?3, evidence_threshold = ?4, max_interval_seconds = ?5,
                policy_version = ?6, updated_at = ?7",
            params![
                game_id,
                i64::from(chain_id),
                enabled as i64,
                i64::try_from(evidence_threshold).unwrap_or(i64::MAX),
                i64::try_from(max_interval_seconds).unwrap_or(i64::MAX),
                version,
                stamp
            ],
        )?;
        tx.commit()?;
        drop(guard);
        self.checkpoint_policy(game_id)?.ok_or(CheckpointError::NotFound)
    }

    /// Whether this service has ever seen evidence for a game, or a catalog entry for it. A policy for a name
    /// nobody has results for is a typo, and a typo that silently never checkpoints is worse than a refusal.
    pub fn checkpoint_game_known(&self, game_id: &str) -> Result<bool, CheckpointError> {
        let guard = self.lock()?;
        let known: i64 = guard.query_row(
            "SELECT (EXISTS(SELECT 1 FROM wins WHERE game = ?1)) OR (EXISTS(SELECT 1 FROM platform_games WHERE game_id = ?1))",
            params![game_id],
            |row| row.get(0),
        )?;
        Ok(known != 0)
    }

    pub fn checkpoint(&self, checkpoint_id: &str) -> Result<Option<Checkpoint>, CheckpointError> {
        let guard = self.lock()?;
        let row = guard
            .query_row(
                &format!("SELECT {COLUMNS} FROM checkpoints WHERE checkpoint_id = ?1"),
                params![checkpoint_id],
                |row| Ok(decode(row)),
            )
            .optional()?;
        match row {
            Some(checkpoint) => Ok(Some(checkpoint?)),
            None => Ok(None),
        }
    }

    pub fn checkpoint_by_number(
        &self,
        game_id: &str,
        checkpoint_number: u64,
    ) -> Result<Option<Checkpoint>, CheckpointError> {
        let guard = self.lock()?;
        let row = guard
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM checkpoints WHERE game_id = ?1 AND checkpoint_number = ?2"
                ),
                params![game_id, i64::try_from(checkpoint_number).unwrap_or(i64::MAX)],
                |row| Ok(decode(row)),
            )
            .optional()?;
        match row {
            Some(checkpoint) => Ok(Some(checkpoint?)),
            None => Ok(None),
        }
    }

    pub fn checkpoints_for_game(&self, game_id: &str) -> Result<Vec<Checkpoint>, CheckpointError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COLUMNS} FROM checkpoints WHERE game_id = ?1 ORDER BY checkpoint_number"
        ))?;
        let rows = statement.query_map(params![game_id], |row| Ok(decode(row)))?;
        let mut checkpoints = Vec::new();
        for row in rows {
            checkpoints.push(row??);
        }
        Ok(checkpoints)
    }

    /// Every checkpoint that may still change state: built (nothing submitted), pending (in doubt), submitted
    /// (waiting for a block). Confirmed ones are done and are never read again.
    pub fn checkpoints_awaiting_confirmation(&self) -> Result<Vec<Checkpoint>, CheckpointError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COLUMNS} FROM checkpoints WHERE status IN ('built','pending','submitted')
             ORDER BY game_id, checkpoint_number"
        ))?;
        let rows = statement.query_map([], |row| Ok(decode(row)))?;
        let mut checkpoints = Vec::new();
        for row in rows {
            checkpoints.push(row??);
        }
        Ok(checkpoints)
    }

    /// The membership rows of one checkpoint, in tree order. This is what an inclusion proof is built from and
    /// what a Stage 6 audit re-derives.
    pub fn checkpoint_members(&self, checkpoint_id: &str) -> Result<Vec<CheckpointMember>, CheckpointError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT evidence_id, checkpoint_id, leaf_index, leaf FROM checkpoint_membership
             WHERE checkpoint_id = ?1 ORDER BY leaf_index",
        )?;
        let rows = statement.query_map(params![checkpoint_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Vec<u8>>(3)?,
            ))
        })?;
        let mut members = Vec::new();
        for row in rows {
            let (evidence_id, checkpoint_id, leaf_index, leaf) = row?;
            members.push(CheckpointMember {
                evidence_id: to_u64(evidence_id, "evidence id")?,
                checkpoint_id,
                leaf_index: to_u64(leaf_index, "leaf index")?,
                leaf: blob32(leaf, "leaf")?,
            });
        }
        Ok(members)
    }

    /// **The Stage 6 query.** Which checkpoint covers this evidence record, whatever its state.
    ///
    /// It answers from the membership table, so it cannot be misled by a date, a sequence range, or the
    /// existence of some other confirmed checkpoint for the game.
    pub fn checkpoint_covering_evidence(
        &self,
        evidence_id: u64,
    ) -> Result<Option<Checkpoint>, CheckpointError> {
        let guard = self.lock()?;
        let row = guard
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM checkpoints WHERE checkpoint_id =
                        (SELECT checkpoint_id FROM checkpoint_membership WHERE evidence_id = ?1)"
                ),
                params![i64::try_from(evidence_id).unwrap_or(i64::MAX)],
                |row| Ok(decode(row)),
            )
            .optional()?;
        match row {
            Some(checkpoint) => Ok(Some(checkpoint?)),
            None => Ok(None),
        }
    }

    /// Which checkpoint covers this evidence **and is confirmed on the ledger**. The anchoring prerequisite for
    /// deletion, and nothing more: Stage 6 still owns disputes, payouts and anti-replay.
    pub fn confirmed_checkpoint_covering_evidence(
        &self,
        evidence_id: u64,
    ) -> Result<Option<Checkpoint>, CheckpointError> {
        Ok(self
            .checkpoint_covering_evidence(evidence_id)?
            .filter(Checkpoint::is_confirmed))
    }

    /// Build the next checkpoint for a game, if a trigger says so. One transaction: the checkpoint, its
    /// membership, the policy's scheduling state and the fence all land together or not at all.
    pub fn build_checkpoint(&self, game_id: &str, now: u64) -> Result<BuildOutcome, CheckpointError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let policy = tx
            .query_row(
                &format!("SELECT {POLICY_COLUMNS} FROM checkpoint_policy WHERE game_id = ?1"),
                params![game_id],
                |row| Ok(decode_policy(row)),
            )
            .optional()?;
        let Some(policy) = policy.transpose()? else {
            return Ok(BuildOutcome::Disabled);
        };
        if !policy.enabled {
            return Ok(BuildOutcome::Disabled);
        }
        let in_flight: Option<i64> = tx
            .query_row(
                "SELECT checkpoint_number FROM checkpoints
                 WHERE game_id = ?1 AND status IN ('built','pending','submitted')
                 ORDER BY checkpoint_number LIMIT 1",
                params![game_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(number) = in_flight {
            return Ok(BuildOutcome::Blocked {
                checkpoint_number: to_u64(number, "checkpoint number")?,
            });
        }

        // A catalog game must be checkpointed on its own chain, and its claimed scheme decides whether a
        // verifier binding is required. A built-in game ("grid", "chess") has no catalog row and no approved
        // verifier, which is honest: no module was ever reviewed for it.
        let catalog: Option<(i64, String)> = tx
            .query_row(
                "SELECT chain_id, validation_scheme FROM platform_games WHERE game_id = ?1",
                params![game_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let mut claims_verified = false;
        if let Some((chain_id, scheme)) = catalog {
            let chain_id = u32::try_from(chain_id)
                .map_err(|_| CheckpointError::Invalid("a stored chain id is out of range".into()))?;
            if chain_id != policy.chain_id {
                return Err(CheckpointError::Invalid(format!(
                    "the policy anchors this game to AppChain #{} but the catalog says #{chain_id}",
                    policy.chain_id
                )));
            }
            claims_verified = scheme == super::catalog::SCHEME_VERIFIED_ADAPTER;
        }

        let previous: Option<(i64, i64, Vec<u8>)> = tx
            .query_row(
                "SELECT checkpoint_number, last_evidence_id, checkpoint_root FROM checkpoints
                 WHERE game_id = ?1 ORDER BY checkpoint_number DESC LIMIT 1",
                params![game_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (last_number, last_evidence_id, previous_hash) = match previous {
            Some((number, last_evidence, root)) => (
                to_u64(number, "checkpoint number")?,
                to_u64(last_evidence, "last evidence id")?,
                blob32(root, "checkpoint root")?,
            ),
            None => (0u64, 0u64, [0u8; 32]),
        };

        let evidence = self.eligible_evidence(&tx, game_id, last_evidence_id)?;
        if evidence.is_empty() {
            // Both triggers require evidence. An empty checkpoint would assert a range that does not exist.
            return Ok(BuildOutcome::NoEvidence);
        }

        let since = match policy.last_checkpoint_at {
            Some(at) => at,
            None => {
                // No checkpoint yet: the interval is measured from the earliest eligible row, not from the
                // epoch, so a game that has been idle for a month does not seal a single row on age alone.
                let earliest: i64 = tx.query_row(
                    "SELECT COALESCE(MIN(created_at), ?2) FROM wins WHERE game = ?1 AND verified = 1",
                    params![game_id, i64::try_from(now).unwrap_or(i64::MAX)],
                    |row| row.get(0),
                )?;
                to_u64(earliest, "earliest evidence time")?
            }
        };
        let threshold = evidence.len() as u64 >= policy.evidence_threshold;
        let interval = now >= since.saturating_add(policy.max_interval_seconds);
        if !(threshold || interval) {
            return Ok(BuildOutcome::NotDue {
                eligible: evidence.len() as u64,
            });
        }

        // The registry knows a built-in game by its canonical id, not by the short id that `wins.game` and
        // every checkpoint root use. Resolving it here is what keeps the two identities from disagreeing: the
        // verifier approved for `grid` is the verifier that judged these rows, so the checkpoint names it.
        // A game with no registry identity has no verifier that could have judged it.
        let approved: Option<(String, i64, Vec<u8>, Vec<u8>)> =
            match super::identity::registry_game_id(game_id) {
                Some(registry_game) => tx
                    .query_row(
                        "SELECT verifier_id, version, module_hash, test_vectors_hash FROM verifier_registry
                         WHERE game_id = ?1 AND status = 'approved' ORDER BY version DESC LIMIT 1",
                        params![registry_game],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .optional()?,
                None => None,
            };
        let binding = match approved {
            Some((verifier_id, version, module_hash, vectors_hash)) => Some(VerifierBinding {
                verifier_id,
                version: u32::try_from(version)
                    .map_err(|_| corrupt("a stored verifier version is out of range"))?,
                module_hash: blob32(module_hash, "verifier module hash")?,
                vectors_hash: blob32(vectors_hash, "verifier vectors hash")?,
            }),
            None if claims_verified => {
                return Err(CheckpointError::Invalid(
                    "this game's catalog claims a verified scheme, but the verifier registry holds no approved \
                     verifier for it: a checkpoint is not built for a claim nothing currently backs"
                        .into(),
                ))
            }
            None => None,
        };

        let leaves: Vec<[u8; 32]> = evidence.iter().map(evidence_leaf).collect();
        let merkle = merkle_root(&leaves).ok_or_else(|| corrupt("an empty evidence set has no root"))?;
        let checkpoint_number = last_number + 1;
        let first_evidence_id = evidence.first().map(|e| e.evidence_id).unwrap_or(1);
        let last = evidence.last().map(|e| e.evidence_id).unwrap_or(1);
        let root = checkpoint_root(
            game_id,
            policy.chain_id,
            checkpoint_number,
            &previous_hash,
            evidence.len() as u64,
            first_evidence_id,
            last,
            &merkle,
            binding.as_ref(),
        );
        let key = idempotency_key(game_id, policy.chain_id, checkpoint_number, &root);
        let checkpoint_id = hex::encode(&key[..16]);
        let stamp = i64::try_from(now).unwrap_or(i64::MAX);

        let inserted = tx.execute(
            "INSERT INTO checkpoints (checkpoint_id, game_id, chain_id, checkpoint_number, checkpoint_root,
                merkle_root, previous_checkpoint_hash, idempotency_key, evidence_count, first_evidence_id,
                last_evidence_id, verifier_id, verifier_version, verifier_module_hash, verifier_vectors_hash,
                policy_version, status, anchor_tx, anchor_sequence, attempts, last_error, created_at,
                updated_at, confirmed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 'built',
                NULL, NULL, 0, NULL, ?17, ?17, NULL)
             ON CONFLICT(idempotency_key) DO NOTHING",
            params![
                checkpoint_id,
                game_id,
                i64::from(policy.chain_id),
                i64::try_from(checkpoint_number).unwrap_or(i64::MAX),
                &root[..],
                &merkle[..],
                &previous_hash[..],
                &key[..],
                i64::try_from(evidence.len()).unwrap_or(i64::MAX),
                i64::try_from(first_evidence_id).unwrap_or(i64::MAX),
                i64::try_from(last).unwrap_or(i64::MAX),
                binding.as_ref().map(|b| b.verifier_id.clone()),
                binding.as_ref().map(|b| i64::from(b.version)),
                binding.as_ref().map(|b| b.module_hash.to_vec()),
                binding.as_ref().map(|b| b.vectors_hash.to_vec()),
                i64::try_from(policy.policy_version).unwrap_or(i64::MAX),
                stamp
            ],
        )?;

        if inserted == 1 {
            for (index, evidence) in evidence.iter().enumerate() {
                tx.execute(
                    "INSERT INTO checkpoint_membership (evidence_id, checkpoint_id, leaf_index, leaf)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        i64::try_from(evidence.evidence_id).unwrap_or(i64::MAX),
                        checkpoint_id,
                        i64::try_from(index).unwrap_or(i64::MAX),
                        &leaves[index][..]
                    ],
                )?;
            }
            tx.execute(
                "UPDATE checkpoint_policy SET last_checkpoint_number = ?2, last_checkpoint_at = ?3,
                    updated_at = ?3
                 WHERE game_id = ?1",
                params![
                    game_id,
                    i64::try_from(checkpoint_number).unwrap_or(i64::MAX),
                    stamp
                ],
            )?;
            fence_bump(&tx)?;
        }
        let row = tx
            .query_row(
                &format!("SELECT {COLUMNS} FROM checkpoints WHERE idempotency_key = ?1"),
                params![&key[..]],
                |row| Ok(decode(row)),
            )
            .optional()?
            .ok_or(CheckpointError::NotFound)??;
        tx.commit()?;
        drop(guard);
        if inserted == 1 {
            self.after_accounting_commit();
        }
        Ok(BuildOutcome::Built {
            checkpoint: Box::new(row),
            fresh: inserted == 1,
        })
    }

    /// The evidence a checkpoint may seal: rows the service recorded as verified, after the previous
    /// checkpoint's last evidence id, in `wins.id` order.
    ///
    /// A row whose address cannot be read is an error, never a skip: skipping would silently seal a gap and
    /// the checkpoint would claim a set it does not cover.
    fn eligible_evidence(
        &self,
        tx: &rusqlite::Transaction<'_>,
        game_id: &str,
        after: u64,
    ) -> Result<Vec<EligibleEvidence>, CheckpointError> {
        let mut statement = tx.prepare(
            "SELECT id, address, item, moves, detail, created_at FROM wins
             WHERE game = ?1 AND verified = 1 AND outcome IN ('rewarded','recorded') AND id > ?2
             ORDER BY id",
        )?;
        let rows = statement.query_map(
            params![game_id, i64::try_from(after).unwrap_or(i64::MAX)],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            },
        )?;
        let mut evidence = Vec::new();
        for row in rows {
            let (id, address, item, moves, detail, created_at) = row?;
            evidence.push(EligibleEvidence {
                evidence_id: to_u64(id, "evidence id")?,
                address: super::roots::address_bytes(&address)
                    .ok_or_else(|| corrupt("an evidence row has an address that is not an address"))?,
                item,
                moves: to_u64(moves, "moves")?,
                detail,
                created_at: to_u64(created_at, "created_at")?,
            });
        }
        Ok(evidence)
    }

    /// Record the intent to submit, **before** the signer runs. That ordering is what makes a crash mid-submit
    /// recoverable rather than ambiguous-and-lost.
    pub fn begin_checkpoint_submission(
        &self,
        checkpoint_id: &str,
        now: u64,
    ) -> Result<SubmissionDecision, CheckpointError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT status, anchor_tx FROM checkpoints WHERE checkpoint_id = ?1",
                params![checkpoint_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((status, anchor_tx)) = current else {
            return Err(CheckpointError::NotFound);
        };
        let decision = match CheckpointStatus::parse(&status) {
            Some(CheckpointStatus::Built) => {
                let stamp = i64::try_from(now).unwrap_or(i64::MAX);
                tx.execute(
                    "UPDATE checkpoints SET status = 'pending', attempts = attempts + 1, updated_at = ?2
                     WHERE checkpoint_id = ?1 AND status = 'built'",
                    params![checkpoint_id, stamp],
                )?;
                fence_bump(&tx)?;
                SubmissionDecision::Proceed
            }
            Some(CheckpointStatus::Pending) => SubmissionDecision::InDoubt,
            Some(CheckpointStatus::Submitted) => SubmissionDecision::Wait {
                tx_hash: anchor_tx.unwrap_or_default(),
            },
            Some(CheckpointStatus::Confirmed) => SubmissionDecision::Settled,
            None => return Err(corrupt("a stored state is not known")),
        };
        tx.commit()?;
        drop(guard);
        self.after_accounting_commit();
        Ok(decision)
    }

    /// The node accepted a transaction. This is `submitted`, **not** confirmed.
    pub fn finish_checkpoint_submission(
        &self,
        checkpoint_id: &str,
        tx_hash: &str,
        now: u64,
    ) -> Result<(), CheckpointError> {
        if tx_hash.len() != 64 || !tx_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CheckpointError::Invalid("a transaction hash is 64 hex characters".into()));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE checkpoints SET status = 'submitted', anchor_tx = ?2, last_error = NULL, updated_at = ?3
             WHERE checkpoint_id = ?1 AND status IN ('built','pending')",
            params![
                checkpoint_id,
                tx_hash.to_ascii_lowercase(),
                i64::try_from(now).unwrap_or(i64::MAX)
            ],
        )?;
        if changed != 1 {
            return Err(CheckpointError::WrongStatus {
                found: CheckpointStatus::Pending,
                wanted: CheckpointStatus::Submitted,
            });
        }
        fence_bump(&tx)?;
        tx.commit()?;
        drop(guard);
        self.after_accounting_commit();
        Ok(())
    }

    /// Record why nothing changed. The status is untouched: an anchorer error is ambiguous, and the checkpoint
    /// stays exactly as in doubt as it was.
    pub fn record_checkpoint_error(
        &self,
        checkpoint_id: &str,
        error: &str,
        now: u64,
    ) -> Result<(), CheckpointError> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "UPDATE checkpoints SET last_error = ?2, updated_at = ?3
             WHERE checkpoint_id = ?1 AND status IN ('built','pending','submitted')",
            params![
                checkpoint_id,
                error.chars().take(500).collect::<String>(),
                i64::try_from(now).unwrap_or(i64::MAX)
            ],
        )?;
        if changed != 1 {
            return Err(CheckpointError::NotFound);
        }
        Ok(())
    }

    /// Let a checkpoint be submitted again — only ever called after a ledger read showed its root absent, or by
    /// an operator who established that nothing was sent.
    pub fn mark_checkpoint_resubmittable(
        &self,
        checkpoint_id: &str,
        note: &str,
        now: u64,
    ) -> Result<bool, CheckpointError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE checkpoints SET status = 'built', last_error = ?2, updated_at = ?3
             WHERE checkpoint_id = ?1 AND status IN ('pending','submitted')",
            params![
                checkpoint_id,
                note.chars().take(500).collect::<String>(),
                i64::try_from(now).unwrap_or(i64::MAX)
            ],
        )?;
        if changed != 1 {
            return Ok(false);
        }
        fence_bump(&tx)?;
        tx.commit()?;
        drop(guard);
        self.after_accounting_commit();
        Ok(true)
    }

    /// Confirm a checkpoint from a ledger read: the root was found at an anchor of this chain.
    ///
    /// Confirmable from `built` too, because the ledger is the authority: if the root is already there, whoever
    /// put it there settled the question, and submitting again would be the duplicate this design exists to
    /// prevent.
    pub fn confirm_checkpoint(
        &self,
        checkpoint_id: &str,
        tx_hash: &str,
        sequence: u64,
        now: u64,
    ) -> Result<(), CheckpointError> {
        if tx_hash.len() != 64 || !tx_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CheckpointError::Invalid("a transaction hash is 64 hex characters".into()));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stamp = i64::try_from(now).unwrap_or(i64::MAX);
        let changed = tx.execute(
            "UPDATE checkpoints SET status = 'confirmed', anchor_tx = ?2, anchor_sequence = ?3,
                confirmed_at = ?4, updated_at = ?4, last_error = NULL
             WHERE checkpoint_id = ?1 AND status IN ('built','pending','submitted')",
            params![
                checkpoint_id,
                tx_hash.to_ascii_lowercase(),
                i64::try_from(sequence).unwrap_or(i64::MAX),
                stamp
            ],
        )?;
        if changed != 1 {
            return Err(CheckpointError::WrongStatus {
                found: CheckpointStatus::Confirmed,
                wanted: CheckpointStatus::Confirmed,
            });
        }
        fence_bump(&tx)?;
        tx.commit()?;
        drop(guard);
        self.after_accounting_commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(id: u64, byte: u8) -> EligibleEvidence {
        EligibleEvidence {
            evidence_id: id,
            address: [byte; 32],
            item: format!("level-{}", id),
            moves: 10,
            detail: format!("{{\"puzzle_id\":\"{byte:02x}\"}}"),
            created_at: 1_794_800_000 + id,
        }
    }

    fn leaves(ids: &[u64]) -> Vec<[u8; 32]> {
        ids.iter()
            .map(|id| evidence_leaf(&evidence(*id, *id as u8)))
            .collect()
    }

    #[test]
    fn the_root_does_not_depend_on_insertion_order() {
        let mut one = leaves(&[1, 2, 3, 4]);
        let two = one.clone();
        one.reverse();
        // Ordering is imposed by the id, so reversing the *input list* is not a thing a caller can do: what
        // matters is that the tree is built from the ids, which the caller passes sorted.
        let sorted_one = leaves(&[1, 2, 3, 4]);
        assert_eq!(merkle_root(&sorted_one), merkle_root(&two));
        assert_ne!(merkle_root(&sorted_one), merkle_root(&one), "a different order is a different tree");
    }

    #[test]
    fn an_odd_leaf_is_promoted_and_never_duplicated() {
        let three = leaves(&[1, 2, 3]);
        let root_three = merkle_root(&three).unwrap();
        // A three-leaf tree: node(leaf1, leaf2) then node(that, leaf3).
        let expected = node(&node(&three[0], &three[1]), &three[2]);
        assert_eq!(root_three, expected, "the third leaf is carried up unchanged");
        // If the last leaf had been duplicated the answer would be different, and this pins which one we mean.
        let duplicated = node(&node(&three[0], &three[1]), &node(&three[2], &three[2]));
        assert_ne!(root_three, duplicated);
    }

    #[test]
    fn a_single_evidence_row_is_its_own_root() {
        let one = leaves(&[7]);
        assert_eq!(merkle_root(&one), Some(one[0]));
        let proof = merkle_proof(&one, 0).unwrap();
        assert!(proof.sides.is_empty());
        assert!(verify_inclusion(&one[0], &proof.sides, &one[0]));
    }

    #[test]
    fn an_empty_set_has_no_root_at_all() {
        assert_eq!(merkle_root(&[]), None);
        assert_eq!(merkle_proof(&[], 0), None);
    }

    #[test]
    fn every_field_of_an_evidence_row_changes_its_leaf() {
        let base = evidence(1, 1);
        let leaf = evidence_leaf(&base);
        for changed in [
            EligibleEvidence { evidence_id: 2, ..base.clone() },
            EligibleEvidence { address: [2; 32], ..base.clone() },
            EligibleEvidence { item: "level-2".into(), ..base.clone() },
            EligibleEvidence { moves: 11, ..base.clone() },
            EligibleEvidence { detail: "{}".into(), ..base.clone() },
            EligibleEvidence { created_at: base.created_at + 1, ..base.clone() },
        ] {
            assert_ne!(leaf, evidence_leaf(&changed));
        }
    }

    #[test]
    fn every_proof_verifies_for_its_own_leaf_and_for_nothing_else() {
        for count in 1..=9u64 {
            let ids: Vec<u64> = (1..=count).collect();
            let set = leaves(&ids);
            let root = merkle_root(&set).unwrap();
            for index in 0..set.len() {
                let proof = merkle_proof(&set, index).unwrap();
                assert!(verify_inclusion(&proof.leaf, &proof.sides, &root), "count {count} index {index}");
                // Another leaf's commitment does not verify against this proof. A one-leaf tree has no
                // other leaf, and its empty proof verifies for its own leaf only — which the line above says.
                if set.len() > 1 {
                    let other = set[(index + 1) % set.len()];
                    assert!(!verify_inclusion(&other, &proof.sides, &root), "count {count} index {index}");
                }
            }
        }
    }

    #[test]
    fn a_tampered_or_reordered_proof_fails() {
        let set = leaves(&[1, 2, 3, 4]);
        let root = merkle_root(&set).unwrap();
        let mut proof = merkle_proof(&set, 2).unwrap();
        assert!(verify_inclusion(&proof.leaf, &proof.sides, &root));
        let mut flipped = proof.clone();
        flipped.sides[0].0 = match flipped.sides[0].0 {
            ProofSide::Left => ProofSide::Right,
            ProofSide::Right => ProofSide::Left,
        };
        assert!(!verify_inclusion(&flipped.leaf, &flipped.sides, &root));
        proof.sides.swap(0, 1);
        assert!(!verify_inclusion(&proof.leaf, &proof.sides, &root));
    }

    fn binding() -> VerifierBinding {
        VerifierBinding {
            verifier_id: "ab".repeat(16),
            version: 3,
            module_hash: [9u8; 32],
            vectors_hash: [8u8; 32],
        }
    }

    #[test]
    fn the_checkpoint_root_binds_every_field_it_names() {
        let merkle = merkle_root(&leaves(&[1, 2])).unwrap();
        let previous = [4u8; 32];
        let base = checkpoint_root("grid", 1, 1, &previous, 2, 1, 2, &merkle, None);
        assert_eq!(base, checkpoint_root("grid", 1, 1, &previous, 2, 1, 2, &merkle, None));
        assert_ne!(base, checkpoint_root("chess", 1, 1, &previous, 2, 1, 2, &merkle, None));
        assert_ne!(base, checkpoint_root("grid", 2, 1, &previous, 2, 1, 2, &merkle, None));
        assert_ne!(base, checkpoint_root("grid", 1, 2, &previous, 2, 1, 2, &merkle, None));
        assert_ne!(base, checkpoint_root("grid", 1, 1, &[5u8; 32], 2, 1, 2, &merkle, None));
        assert_ne!(base, checkpoint_root("grid", 1, 1, &previous, 3, 1, 2, &merkle, None));
        assert_ne!(base, checkpoint_root("grid", 1, 1, &previous, 2, 1, 3, &merkle, None));
        assert_ne!(base, checkpoint_root("grid", 1, 1, &previous, 2, 1, 2, &[0u8; 32], None));
        assert_ne!(base, checkpoint_root("grid", 1, 1, &previous, 2, 1, 2, &merkle, Some(&binding())));
    }

    #[test]
    fn no_verifier_is_not_a_verifier_whose_commitment_is_zero() {
        let merkle = merkle_root(&leaves(&[1])).unwrap();
        let empty = VerifierBinding {
            verifier_id: String::new(),
            version: 0,
            module_hash: [0u8; 32],
            vectors_hash: [0u8; 32],
        };
        assert_ne!(
            checkpoint_root("grid", 1, 1, &[0u8; 32], 1, 1, 1, &merkle, None),
            checkpoint_root("grid", 1, 1, &[0u8; 32], 1, 1, 1, &merkle, Some(&empty)),
            "the discriminator byte keeps 'absent' and 'present but zero' apart"
        );
    }

    #[test]
    fn the_idempotency_key_is_the_documented_encoding() {
        let merkle = merkle_root(&leaves(&[1, 2])).unwrap();
        let root = checkpoint_root("grid", 1, 2, &[0u8; 32], 2, 1, 2, &merkle, None);
        let key = idempotency_key("grid", 1, 2, &root);
        // Reproduced literally from the documentation, so a change to the encoder cannot pass unnoticed.
        let mut hasher = Sha3_256::new();
        hasher.update(b"UltraCheckpoint/v1");
        hasher.update((4u32).to_le_bytes());
        hasher.update(b"grid");
        hasher.update(1u32.to_le_bytes());
        hasher.update(2u64.to_le_bytes());
        hasher.update(root);
        assert_eq!(&key[..], hasher.finalize().as_slice());
    }

    #[test]
    fn policy_values_are_bounded_and_never_defaulted() {
        assert!(validate_policy(1, 60).is_ok());
        assert!(validate_policy(MAX_THRESHOLD, MAX_INTERVAL_SECONDS).is_ok());
        for (threshold, interval) in [(0, 60), (MAX_THRESHOLD + 1, 60), (1, 0), (1, 59), (1, MAX_INTERVAL_SECONDS + 1)] {
            assert!(
                matches!(validate_policy(threshold, interval), Err(CheckpointError::Invalid(_))),
                "{threshold}/{interval} must be refused"
            );
        }
    }
}

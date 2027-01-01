//! The verifier registry: which module may judge which game's results, and who is allowed to say so.
//!
//! `adapter.rs` runs a WebAssembly module and trusts nothing the module says about itself. What it cannot
//! answer is *whose* module it should run. That is this file, and it exists because the answer decides
//! whether a result can earn money:
//!
//! * **Submission is not approval.** Any owner may submit a module for their own game — that is how a
//!   developer brings a verifier. Only the operator path (`verifier_approve`, reachable from the admin
//!   token route and the operator CLI) may move a row to `approved`, and `approved_by` is recorded so the
//!   question "who approved this?" always has an answer.
//! * **Nobody approves their own module.** The store refuses an approval whose `approved_by` equals the
//!   submission's `submitted_by`, and the table carries the same rule as a constraint, so a future caller
//!   cannot quietly bypass it with a different code path.
//! * **The approved bytes are the executable bytes.** Approval takes the module's actual bytes and
//!   recomputes SHA3-256 over them; a submission whose declared hash does not match cannot be approved.
//!   A registry that records a hash it has never seen would be a promise, not a control.
//! * **A version is a version.** `(game_id, version)` is unique, so "upgrading" a verifier means a new
//!   version, never an edit under an existing one. A result judged by a different version or a different
//!   module hash is *not* authorised by this registry, even if the game is the same.
//! * **Revocation is forward-looking.** Revoking stops new results from being authorised. It does not
//!   erase the row, the approval or its history: rewards already confirmed were confirmed under a valid
//!   approval and must stay auditable.
//!
//! What this is not: it does not decide whether a module is *correct*, only whether it is the module an
//! operator approved for that game at that version. Correctness of the module is what its test vectors and
//! its determinism checks are for, and neither is a proof. A verifier that behaves badly while matching its
//! hash is a bad verifier, not a registry bug — which is why class and limits are recorded per version so a
//! bad one can be revoked without touching the good ones.

use super::adapter::OUTPUT_BYTES;
use super::identity;
use super::store::{GamesStore, StoreError};
// Only the submission-proof helper below uses the key type, and that helper is a test. The live gate verifies through
// `catalog::verify_admin_signature`, which owns its own import of it.
#[cfg(test)]
use crate::QuantumKeyPair;
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;
use sha3::{Digest, Sha3_256};

/// Schema 10 to 11: the registry and its published test vectors. Additive; a database from before this
/// build simply has no verifier, and a game that needs one stays unpublishable for money, which is the
/// truthful state.
pub(super) const VERIFIER_SCHEMA: &str = "
CREATE TABLE verifier_registry (
    verifier_id TEXT PRIMARY KEY CHECK (length(verifier_id) = 32),
    game_id TEXT NOT NULL CHECK (length(game_id) = 32),
    chain_id INTEGER NOT NULL CHECK (chain_id > 0),
    version INTEGER NOT NULL CHECK (version > 0),
    module_hash BLOB NOT NULL CHECK (length(module_hash) = 32),
    abi_version INTEGER NOT NULL CHECK (abi_version > 0),
    verifier_class TEXT NOT NULL CHECK (verifier_class IN ('replay','event_state','independent_execution')),
    input_schema TEXT NOT NULL CHECK (length(input_schema) BETWEEN 1 AND 64),
    output_schema TEXT NOT NULL CHECK (length(output_schema) BETWEEN 1 AND 64),
    fuel INTEGER NOT NULL CHECK (fuel > 0),
    memory_pages INTEGER NOT NULL CHECK (memory_pages > 0),
    max_input_bytes INTEGER NOT NULL CHECK (max_input_bytes > 0),
    max_run_ms INTEGER NOT NULL CHECK (max_run_ms > 0),
    status TEXT NOT NULL CHECK (status IN ('submitted','approved','revoked')),
    submitted_by TEXT NOT NULL CHECK (length(submitted_by) = 64),
    approved_by TEXT,
    approved_at INTEGER,
    revoked_at INTEGER,
    revoked_reason TEXT,
    test_vectors_hash BLOB NOT NULL CHECK (length(test_vectors_hash) = 32),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (game_id, version),
    CHECK (approved_by IS NULL OR approved_by <> submitted_by),
    CHECK (status <> 'approved' OR approved_by IS NOT NULL)
);
CREATE INDEX verifier_registry_by_game ON verifier_registry (game_id, version);
CREATE TABLE verifier_test_vectors (
    verifier_id TEXT NOT NULL,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    input_hash BLOB NOT NULL CHECK (length(input_hash) = 32),
    expected_output_hash BLOB NOT NULL CHECK (length(expected_output_hash) = 32),
    PRIMARY KEY (verifier_id, name)
);
";

/// Schema 12 to 13: the bytes each published vector names.
///
/// Both columns are nullable because the rows written before this step genuinely have no bytes. An approval
/// refuses such a row rather than guessing (see `runner::RunnerError::VectorNotExecutable`), which is the
/// truthful outcome: the vector was published as a hash, and a hash is not something a runtime can execute.
pub(super) const VECTOR_BYTES_SCHEMA: &str = "
ALTER TABLE verifier_test_vectors ADD COLUMN input BLOB;
ALTER TABLE verifier_test_vectors ADD COLUMN expected_output BLOB;
";

pub const CLASS_REPLAY: &str = "replay";
pub const CLASS_EVENT_STATE: &str = "event_state";
pub const CLASS_INDEPENDENT_EXECUTION: &str = "independent_execution";

/// The longest schema identifier accepted. A schema is a *name* — `result/v1`, `event-batch/v2` — not a
/// document: the document lives with the verifier's own source, and a name that can grow without bound is a
/// name nobody can compare.
pub const MAX_SCHEMA_CHARS: usize = 64;
/// The most vectors one submission may publish. Bounded so approval cannot be made slow by volume.
pub const MAX_TEST_VECTORS: usize = 64;

/// The most vector bytes — every input plus every expected output — one submission may publish.
///
/// Without this the largest "valid" submission has no maximum: [`Limits`] allows a megabyte per input and
/// [`MAX_TEST_VECTORS`] allows sixty-four of them, so a submission could legitimately declare sixty-four
/// megabytes of input, which is over a hundred megabytes of hex. A budget turns the request-body limit into a
/// number that can be calculated and proved (`api::MAX_VERIFIER_SUBMIT_BODY_BYTES`) instead of a guess about
/// what clients happen to send. One MiB is sixteen times what the Grid payload needs.
pub const MAX_VECTOR_BYTES: usize = 1024 * 1024;

/// The longest submission nonce accepted. A nonce is 16 random bytes — 32 hex characters — in every client
/// this repository ships; the bound exists so the body limit has a finite maximum to be computed from, and is
/// generous enough that no honest client meets it.
pub const MAX_SUBMISSION_NONCE_CHARS: usize = 128;

/// Which *kind* of evidence a verifier consumes. Recorded, not inferred: two verifiers with the same class
/// and different schemas are still different contracts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifierClass {
    /// Class A — replay an initial state and ordered actions; derive the result.
    Replay,
    /// Class B — check structured events and state transitions against the game's approved rules.
    EventState,
    /// Class C — compare against an independent execution of the same logic.
    IndependentExecution,
}

impl VerifierClass {
    pub fn parse(value: &str) -> Result<VerifierClass, VerifierError> {
        match value.trim() {
            CLASS_REPLAY => Ok(VerifierClass::Replay),
            CLASS_EVENT_STATE => Ok(VerifierClass::EventState),
            CLASS_INDEPENDENT_EXECUTION => Ok(VerifierClass::IndependentExecution),
            other => Err(VerifierError::Invalid(format!(
                "verifier class must be one of {CLASS_REPLAY}, {CLASS_EVENT_STATE} or \
                 {CLASS_INDEPENDENT_EXECUTION}, not {other:?}"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            VerifierClass::Replay => CLASS_REPLAY,
            VerifierClass::EventState => CLASS_EVENT_STATE,
            VerifierClass::IndependentExecution => CLASS_INDEPENDENT_EXECUTION,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifierStatus {
    Submitted,
    Approved,
    Revoked,
}

impl VerifierStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            VerifierStatus::Submitted => "submitted",
            VerifierStatus::Approved => "approved",
            VerifierStatus::Revoked => "revoked",
        }
    }

    fn parse(value: &str) -> Result<VerifierStatus, VerifierError> {
        match value {
            "submitted" => Ok(VerifierStatus::Submitted),
            "approved" => Ok(VerifierStatus::Approved),
            "revoked" => Ok(VerifierStatus::Revoked),
            other => Err(VerifierError::Invalid(format!("a stored verifier status is not known: {other:?}"))),
        }
    }
}

/// What one run may consume. The runtime enforces fuel and memory; these values are what an operator
/// approved, so a verifier cannot be swapped for a hungrier one under the same approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Limits {
    pub fuel: u64,
    pub memory_pages: u32,
    pub max_input_bytes: u32,
    pub max_run_ms: u64,
}

impl Limits {
    /// Bounds chosen so a single run cannot be unbounded in any dimension. They are ceilings on what an
    /// operator may approve, not defaults: a verifier that needs more than this is a verifier whose cost
    /// has not been thought about yet.
    pub fn validate(&self) -> Result<(), VerifierError> {
        let check = |ok: bool, message: &str| {
            if ok {
                Ok(())
            } else {
                Err(VerifierError::Invalid(message.to_string()))
            }
        };
        check((1..=100_000_000).contains(&self.fuel), "fuel must be between 1 and 100000000")?;
        check(
            (1..=1024).contains(&self.memory_pages),
            "memory_pages must be between 1 and 1024 (64 MiB)",
        )?;
        check(
            (1..=1_048_576).contains(&self.max_input_bytes),
            "max_input_bytes must be between 1 and 1048576 (1 MiB)",
        )?;
        check(
            (1..=10_000).contains(&self.max_run_ms),
            "max_run_ms must be between 1 and 10000",
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestVector {
    pub name: String,
    pub input_hash: [u8; 32],
    pub expected_output_hash: [u8; 32],
    /// The bytes the host writes into the module: `u8 abi_version || 32-byte player || u32le payload_len ||
    /// payload`. `None` only for a row written before schema 13, which published a hash and no bytes.
    ///
    /// The bytes are not part of [`vectors_hash`] or of the signed digest on purpose: the digest commits to
    /// the hashes, and the hashes commit to the bytes. Adding them to the digest would have meant changing the
    /// encoding every existing client signs; re-deriving the hashes at submission and again at approval binds
    /// the bytes to the signature without touching it.
    pub input: Option<Vec<u8>>,
    /// The exact 38 output bytes the module produced for this input.
    pub expected_output: Option<Vec<u8>>,
}

/// Everything a submission carries. Validation lives in `validate_submission`, before anything is written.
#[derive(Clone, Debug)]
pub struct Submission {
    pub game_id: String,
    pub chain_id: u32,
    pub version: u32,
    pub module_hash: [u8; 32],
    pub abi_version: u32,
    pub class: VerifierClass,
    pub input_schema: String,
    pub output_schema: String,
    pub limits: Limits,
    pub submitted_by: String,
    pub vectors: Vec<TestVector>,
}

/// A 32-byte digest as hex. Without this, `serde` writes a `[u8; 32]` as an array of numbers, and the same
/// field would have one shape in a POST response and another in the listing — a difference a client would
/// have to know about and no client should.
fn hex_digest<S: serde::Serializer>(bytes: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&hex::encode(bytes))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Verifier {
    pub verifier_id: String,
    pub game_id: String,
    pub chain_id: u32,
    pub version: u32,
    #[serde(serialize_with = "hex_digest")]
    pub module_hash: [u8; 32],
    pub abi_version: u32,
    pub class: VerifierClass,
    pub input_schema: String,
    pub output_schema: String,
    pub limits: Limits,
    pub status: VerifierStatus,
    pub submitted_by: String,
    pub approved_by: Option<String>,
    pub approved_at: Option<u64>,
    pub revoked_at: Option<u64>,
    pub revoked_reason: Option<String>,
    #[serde(serialize_with = "hex_digest")]
    pub test_vectors_hash: [u8; 32],
}

impl Verifier {
    /// Whether this verifier may authorise a *new* result for this exact module and version.
    ///
    /// Deliberately not a method that says "approved": a result is authorised by an approval **and** the
    /// identity of the module that judged it. Both are checked here so a caller cannot check only one.
    pub fn authorises(&self, game_id: &str, module_hash: &[u8; 32], version: u32) -> bool {
        self.status == VerifierStatus::Approved
            && self.game_id == game_id
            && self.version == version
            && &self.module_hash == module_hash
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifierError {
    Invalid(String),
    NotFound,
    AlreadyExists,
    /// Approval was asked for a module whose bytes are not the bytes that were submitted.
    ModuleMismatch,
    /// Approval was asked for before any test vector was published.
    NoTestVectors,
    /// Approval was asked for a row whose stored vectors no longer hash to the commitment the submission signed.
    VectorsMismatch,
    /// The published vectors could not be executed, or a run did not produce the output published for it.
    /// The message is a closed-set sentence from `runner`, never a runtime's own error text.
    NotExecutable(String),
    /// The approver is the submitter.
    SelfApproval,
    /// The row is not in a state where the requested transition is meaningful.
    WrongStatus { found: VerifierStatus, wanted: VerifierStatus },
    /// The submission's signature did not verify over the fields it names, or its timestamp is outside the
    /// window. One answer for every cause: the caller learns that the proof did not hold, nothing more.
    BadProof,
    Store(String),
}

impl std::fmt::Display for VerifierError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VerifierError::Invalid(message) => write!(formatter, "{message}"),
            VerifierError::NotFound => write!(formatter, "no such verifier"),
            VerifierError::AlreadyExists => {
                write!(formatter, "that game already has a verifier at that version")
            }
            VerifierError::ModuleMismatch => write!(
                formatter,
                "the module's bytes do not match the submitted hash, so this approval would name a module the service cannot run"
            ),
            VerifierError::NoTestVectors => {
                write!(formatter, "a verifier is not approved before it publishes at least one test vector")
            }
            VerifierError::VectorsMismatch => write!(
                formatter,
                "the stored test vectors do not match the commitment the submission signed, so this approval \
                 would bless a vector set nobody signed"
            ),
            VerifierError::NotExecutable(message) => write!(
                formatter,
                "the published vectors do not pass, so this module has not been shown to judge anything: \
                 {message}"
            ),
            VerifierError::SelfApproval => {
                write!(formatter, "a verifier's submitter cannot approve it")
            }
            VerifierError::WrongStatus { found, wanted } => write!(
                formatter,
                "a verifier that is {} cannot become {}",
                found.as_str(),
                wanted.as_str()
            ),
            VerifierError::BadProof => write!(
                formatter,
                "the submission's proof did not verify: it is not signed by the address it names, or it is \
                 stale, or a field changed after it was signed"
            ),
            VerifierError::Store(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for VerifierError {}

impl From<StoreError> for VerifierError {
    fn from(error: StoreError) -> VerifierError {
        VerifierError::Store(error.to_string())
    }
}

impl From<rusqlite::Error> for VerifierError {
    fn from(error: rusqlite::Error) -> VerifierError {
        VerifierError::Store(error.to_string())
    }
}

pub fn sha3(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

/// A deterministic id from the game, version and module hash. Deterministic so the same submission twice is
/// a conflict rather than two rows, and so an id in a log can be recomputed from what it names.
pub fn verifier_id(game_id: &str, version: u32, module_hash: &[u8; 32]) -> String {
    let mut hasher = Sha3_256::new();
    hasher.update(b"UltraNet/verifier-id/v1");
    hasher.update((game_id.len() as u32).to_le_bytes());
    hasher.update(game_id.as_bytes());
    hasher.update(version.to_le_bytes());
    hasher.update(module_hash);
    let digest = hasher.finalize();
    hex::encode(&digest[..16])
}

/// The commitment to the published vectors, so an approval names the vectors it was approved with.
pub fn vectors_hash(vectors: &[TestVector]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(b"UltraNet/verifier-vectors/v1");
    for vector in vectors {
        hasher.update((vector.name.len() as u32).to_le_bytes());
        hasher.update(vector.name.as_bytes());
        hasher.update(vector.input_hash);
        hasher.update(vector.expected_output_hash);
    }
    hasher.finalize().into()
}

// --- the signed submission ---------------------------------------------------------------------
//
// A separate domain from `UltraNet/game-admin/v1` and `v2`: a verifier submission is a different act with a
// different shape, and folding it into the catalog's action set would mean one canonical string serving two
// meanings. It covers **every** field that decides what an approval would mean — not only the game, chain,
// version and hash — because a signature that covered only those would let a captured proof be re-used with a
// wider fuel budget, a different class or a different test-vector set.
//
// Encoding, exactly, with no alternatives:
//
// ```text
// "UltraNet/verifier-admin/v1"
//   || u32le(len) || action            (ASCII: "submit")
//   || u32le(len) || game_id           (32 hex characters)
//   || u32le(chain_id)
//   || u32le(version)
//   || module_hash                     (32 raw bytes)
//   || u32le(abi_version)
//   || u32le(len) || verifier_class    (ASCII: "replay" | "event_state" | "independent_execution")
//   || u32le(len) || input_schema
//   || u32le(len) || output_schema
//   || u64le(fuel)
//   || u32le(memory_pages)
//   || u32le(max_input_bytes)
//   || u64le(max_run_ms)
//   || test_vectors_hash               (32 raw bytes)
//   || u32le(len) || nonce             (hex characters)
//   || u64le(timestamp)
// ```
//
// Every variable-length field carries its own length, every integer has one fixed width, and the order is
// the literal order above — so two different field assignments cannot produce the same byte string. There is
// no JSON, no map and no optional field: a canonical form that admits "absent" or "present but empty" would
// let two different submissions share a digest.
//
// Approval and revocation are deliberately **not** in this domain. They are operator actions authenticated by
// the node's admin token, never by an owner's wallet key, so there is no digest for them to sign.

/// The domain separator. Changing it invalidates every proof a client has been taught to build.
pub const PROOF_DOMAIN: &str = "UltraNet/verifier-admin/v1";

/// The only action this domain covers. Approval and revocation are operator-only and are not owner-signed.
pub const ACTION_SUBMIT: &str = "submit";

/// A proof older or newer than this, against the server's clock, is refused.
pub const PROOF_WINDOW_SECONDS: u64 = 300;

/// The fields a submission signature covers, in the canonical order documented above.
#[derive(Clone, Debug)]
pub struct SignedSubmission<'a> {
    pub action: &'a str,
    pub game_id: &'a str,
    pub chain_id: u32,
    pub version: u32,
    pub module_hash: &'a [u8; 32],
    pub abi_version: u32,
    pub class: VerifierClass,
    pub input_schema: &'a str,
    pub output_schema: &'a str,
    pub limits: Limits,
    pub test_vectors_hash: &'a [u8; 32],
    pub nonce: &'a str,
    pub timestamp: u64,
}

/// The digest a wallet signs. Deterministic: the same fields always produce the same 32 bytes.
pub fn submit_digest(fields: &SignedSubmission<'_>) -> [u8; 32] {
    // The single place the order lives: the documented sequence, literally, so a caller cannot reorder it
    // and a reader can check the code against the comment above line by line.
    let mut hasher = Sha3_256::new();
    hasher.update(PROOF_DOMAIN.as_bytes());
    let text = |hasher: &mut Sha3_256, value: &str| {
        hasher.update((value.len() as u32).to_le_bytes());
        hasher.update(value.as_bytes());
    };
    text(&mut hasher, fields.action);
    text(&mut hasher, fields.game_id);
    hasher.update(fields.chain_id.to_le_bytes());
    hasher.update(fields.version.to_le_bytes());
    hasher.update(fields.module_hash);
    hasher.update(fields.abi_version.to_le_bytes());
    text(&mut hasher, fields.class.as_str());
    text(&mut hasher, fields.input_schema);
    text(&mut hasher, fields.output_schema);
    hasher.update(fields.limits.fuel.to_le_bytes());
    hasher.update(fields.limits.memory_pages.to_le_bytes());
    hasher.update(fields.limits.max_input_bytes.to_le_bytes());
    hasher.update(fields.limits.max_run_ms.to_le_bytes());
    hasher.update(fields.test_vectors_hash);
    text(&mut hasher, fields.nonce);
    hasher.update(fields.timestamp.to_le_bytes());
    hasher.finalize().into()
}

/// The canonical fields of a submission, with the vector commitment computed from the vectors themselves.
pub fn signed_fields<'a>(
    submission: &'a Submission,
    commitment: &'a [u8; 32],
    nonce: &'a str,
    timestamp: u64,
) -> SignedSubmission<'a> {
    SignedSubmission {
        action: ACTION_SUBMIT,
        game_id: &submission.game_id,
        chain_id: submission.chain_id,
        version: submission.version,
        module_hash: &submission.module_hash,
        abi_version: submission.abi_version,
        class: submission.class,
        input_schema: &submission.input_schema,
        output_schema: &submission.output_schema,
        limits: submission.limits,
        test_vectors_hash: commitment,
        nonce,
        timestamp,
    }
}

/// Check that this submission was signed by the wallet it names, over exactly these fields.
///
/// Returns the signing address. Any failure is the same `BadProof`: the caller learns that the proof did not
/// hold, not which field was wrong — a checker that answers "the fuel was different" is an oracle for
/// reconstructing a captured proof field by field.
///
/// **This is a test helper, not the gate.** A submission that arrives over HTTP is authorised by
/// `GamesService::authorize_digest`, which checks the same three things in the order a request needs them
/// (`catalog::check_timestamp`, `catalog::check_nonce`, `catalog::verify_admin_signature`) and then asks the ledger
/// whether the signing address owns the chain. This function was public and looked like the authority while no
/// handler called it, which is how a second, un-consulted gate starts life: someone reads it, assumes it runs, and
/// the check that actually holds is the one nobody documented. The tests below use it because it answers one
/// question without a service; nothing that serves a request may.
#[cfg(test)]
pub fn verify_submission_proof(
    fields: &SignedSubmission<'_>,
    public_key_hex: &str,
    signature_hex: &str,
    now: u64,
) -> Result<String, VerifierError> {
    if fields.timestamp.abs_diff(now) > PROOF_WINDOW_SECONDS {
        return Err(VerifierError::BadProof);
    }
    if public_key_hex.is_empty() || public_key_hex.len() > 16_384 {
        return Err(VerifierError::BadProof);
    }
    if signature_hex.is_empty() || signature_hex.len() > 16_384 {
        return Err(VerifierError::BadProof);
    }
    let public_key = hex::decode(public_key_hex).map_err(|_| VerifierError::BadProof)?;
    let signature = hex::decode(signature_hex).map_err(|_| VerifierError::BadProof)?;
    let digest = submit_digest(fields);
    if !QuantumKeyPair::verify(&public_key, &digest, &signature) {
        return Err(VerifierError::BadProof);
    }
    Ok(QuantumKeyPair::address_from_public_key(&public_key))
}

fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_SCHEMA_CHARS
        && value.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '.' | '-' | '_' | '/')
        })
}

/// Everything that can be refused without touching the database. Called before the insert, so an invalid
/// submission never becomes a row that a later approval has to reason about.
pub fn validate_submission(submission: &Submission) -> Result<(), VerifierError> {
    if submission.game_id.len() != 32 || !submission.game_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(VerifierError::Invalid("game_id must be 32 hex characters".into()));
    }
    if submission.chain_id == 0 {
        return Err(VerifierError::Invalid("chain_id must be greater than zero".into()));
    }
    if submission.version == 0 {
        return Err(VerifierError::Invalid("a verifier version starts at 1".into()));
    }
    if submission.abi_version == 0 {
        return Err(VerifierError::Invalid("abi_version must be greater than zero".into()));
    }
    if !valid_name(&submission.input_schema) {
        return Err(VerifierError::Invalid(format!(
            "input_schema must be 1 to {MAX_SCHEMA_CHARS} characters of lowercase letters, digits, '.', '-', '_' or '/'"
        )));
    }
    if !valid_name(&submission.output_schema) {
        return Err(VerifierError::Invalid(format!(
            "output_schema must be 1 to {MAX_SCHEMA_CHARS} characters of lowercase letters, digits, '.', '-', '_' or '/'"
        )));
    }
    submission.limits.validate()?;
    if submission.submitted_by.len() != 64 || !submission.submitted_by.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(VerifierError::Invalid("submitted_by must be a 64-character owner address".into()));
    }
    if submission.vectors.is_empty() {
        return Err(VerifierError::Invalid(
            "a submission carries at least one test vector: an approval without vectors is an opinion".into(),
        ));
    }
    if submission.vectors.len() > MAX_TEST_VECTORS {
        return Err(VerifierError::Invalid(format!(
            "at most {MAX_TEST_VECTORS} test vectors may be published"
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut vector_bytes = 0usize;
    for vector in &submission.vectors {
        if !valid_name(&vector.name) {
            return Err(VerifierError::Invalid(
                "a test vector name must be lowercase letters, digits, '.', '-', '_' or '/'".into(),
            ));
        }
        if !seen.insert(vector.name.clone()) {
            return Err(VerifierError::Invalid(format!(
                "two test vectors share the name {:?}",
                vector.name
            )));
        }
        // A vector either carries the bytes it names or it is not evidence. Refused here, before the row
        // exists, so an owner cannot sign for a vector no approval could ever execute and an operator cannot
        // be handed a module with nothing to run it against.
        let input = vector.input.as_deref().ok_or_else(|| {
            VerifierError::Invalid(format!(
                "the test vector {:?} carries no `input` bytes: a hash cannot be executed, so an approval \
                 could not run it",
                vector.name
            ))
        })?;
        if input.len() > usize::try_from(submission.limits.max_input_bytes).unwrap_or(usize::MAX) {
            return Err(VerifierError::Invalid(format!(
                "the test vector {:?} has {} input bytes, more than the {} this submission approves",
                vector.name,
                input.len(),
                submission.limits.max_input_bytes
            )));
        }
        if sha3(input) != vector.input_hash {
            return Err(VerifierError::Invalid(format!(
                "the test vector {:?} does not hash to the `input_hash` it publishes",
                vector.name
            )));
        }
        if let Err(why) = super::runner::split_input(input) {
            return Err(VerifierError::Invalid(format!(
                "the test vector {:?} is not an adapter input: {why}",
                vector.name
            )));
        }
        let expected = vector.expected_output.as_deref().ok_or_else(|| {
            VerifierError::Invalid(format!(
                "the test vector {:?} carries no `expected_output`: there would be nothing to compare a run \
                 against",
                vector.name
            ))
        })?;
        if sha3(expected) != vector.expected_output_hash {
            return Err(VerifierError::Invalid(format!(
                "the test vector {:?} does not hash to the `expected_output_hash` it publishes",
                vector.name
            )));
        }
        if expected.len() != OUTPUT_BYTES {
            return Err(VerifierError::Invalid(format!(
                "the test vector {:?} publishes an expected output of {} bytes; the adapter ABI's output is \
                 exactly {OUTPUT_BYTES}",
                vector.name,
                expected.len()
            )));
        }
        // The total is bounded, so the request body that carries it can be bounded too. Checked after both
        // byte fields so the message can say which limit was exceeded rather than which vector tipped it.
        vector_bytes += input.len() + expected.len();
        if vector_bytes > MAX_VECTOR_BYTES {
            return Err(VerifierError::Invalid(format!(
                "the submission publishes more than {MAX_VECTOR_BYTES} bytes of vector input and expected \
                 output across its vectors"
            )));
        }
    }
    // The commitment the owner signs is a hash over the vectors *in the order given*, while the stored rows
    // read back in name order. Requiring the submitted order to be the name order is what keeps the two
    // comparable, so an approval can prove the stored set is the set that was signed. Without this a
    // legitimately ordered submission could never be re-derived, and an approval could not check anything.
    if submission
        .vectors
        .windows(2)
        .any(|pair| pair[0].name >= pair[1].name)
    {
        return Err(VerifierError::Invalid(
            "test vectors must be listed in ascending name order: the commitment is computed over the order \
             given, and an approval can only re-derive it from a canonical order"
                .into(),
        ));
    }
    Ok(())
}

const COLUMNS: &str = "verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class, \
input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status, submitted_by, \
approved_by, approved_at, revoked_at, revoked_reason, test_vectors_hash";

fn blob32(value: Vec<u8>, what: &str) -> Result<[u8; 32], VerifierError> {
    value
        .try_into()
        .map_err(|_| VerifierError::Invalid(format!("a stored {what} is not 32 bytes")))
}

fn decode(row: &Row<'_>) -> Result<Verifier, VerifierError> {
    let module_hash: Vec<u8> = row.get(4)?;
    let vectors: Vec<u8> = row.get(19)?;
    let fuel: i64 = row.get(9)?;
    let memory_pages: i64 = row.get(10)?;
    let max_input_bytes: i64 = row.get(11)?;
    let max_run_ms: i64 = row.get(12)?;
    let version: i64 = row.get(3)?;
    let chain_id: i64 = row.get(2)?;
    Ok(Verifier {
        verifier_id: row.get(0)?,
        game_id: row.get(1)?,
        chain_id: u32::try_from(chain_id)
            .map_err(|_| VerifierError::Invalid("a stored chain id is out of range".into()))?,
        version: u32::try_from(version)
            .map_err(|_| VerifierError::Invalid("a stored version is out of range".into()))?,
        module_hash: blob32(module_hash, "module hash")?,
        abi_version: u32::try_from(row.get::<_, i64>(5)?)
            .map_err(|_| VerifierError::Invalid("a stored abi version is out of range".into()))?,
        class: VerifierClass::parse(&row.get::<_, String>(6)?)?,
        input_schema: row.get(7)?,
        output_schema: row.get(8)?,
        limits: Limits {
            fuel: u64::try_from(fuel).map_err(|_| VerifierError::Invalid("a stored fuel is out of range".into()))?,
            memory_pages: u32::try_from(memory_pages)
                .map_err(|_| VerifierError::Invalid("a stored page limit is out of range".into()))?,
            max_input_bytes: u32::try_from(max_input_bytes)
                .map_err(|_| VerifierError::Invalid("a stored input limit is out of range".into()))?,
            max_run_ms: u64::try_from(max_run_ms)
                .map_err(|_| VerifierError::Invalid("a stored time limit is out of range".into()))?,
        },
        status: VerifierStatus::parse(&row.get::<_, String>(13)?)?,
        submitted_by: row.get(14)?,
        approved_by: row.get(15)?,
        approved_at: row.get::<_, Option<i64>>(16)?.map(|value| value as u64),
        revoked_at: row.get::<_, Option<i64>>(17)?.map(|value| value as u64),
        revoked_reason: row.get(18)?,
        test_vectors_hash: blob32(vectors, "vector commitment")?,
    })
}

/// Read one row through whatever connection is in hand: the pooled guard, or the transaction that has already
/// taken the write lock. The approval path uses the second, so every fact it decides on is read inside the
/// transaction that records the decision.
fn read_verifier(connection: &Connection, verifier_id: &str) -> Result<Option<Verifier>, VerifierError> {
    let row = connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM verifier_registry WHERE verifier_id = ?1"),
            params![verifier_id],
            |row| Ok(decode(row)),
        )
        .optional()?;
    match row {
        Some(decoded) => Ok(Some(decoded?)),
        None => Ok(None),
    }
}

/// The published vectors, in name order, with the bytes each one names when the row was written after schema
/// 13. A `None` here is not a defect of this function: it is the honest state of a vector published as a hash.
fn read_vectors(connection: &Connection, verifier_id: &str) -> Result<Vec<TestVector>, VerifierError> {
    let mut statement = connection.prepare(
        "SELECT name, input_hash, expected_output_hash, input, expected_output
         FROM verifier_test_vectors WHERE verifier_id = ?1 ORDER BY name",
    )?;
    let rows = statement.query_map(params![verifier_id], |row| {
        let name: String = row.get(0)?;
        let input_hash: Vec<u8> = row.get(1)?;
        let output_hash: Vec<u8> = row.get(2)?;
        let input: Option<Vec<u8>> = row.get(3)?;
        let expected: Option<Vec<u8>> = row.get(4)?;
        Ok((name, input_hash, output_hash, input, expected))
    })?;
    let mut vectors = Vec::new();
    for row in rows {
        let (name, input_hash, output_hash, input, expected) = row?;
        vectors.push(TestVector {
            name,
            input_hash: blob32(input_hash, "vector input hash")?,
            expected_output_hash: blob32(output_hash, "vector output hash")?,
            input,
            expected_output: expected,
        });
    }
    Ok(vectors)
}

impl GamesStore {
    /// Record a submission. Never approves it: the status is `submitted` and nothing else.
    ///
    /// A built-in game may be named by its internal id (`"grid"`); the row is written against that game's
    /// canonical registry id (`identity::GRID_REGISTRY_ID`), because the registry requires 32 hex characters
    /// and storing the short id would create a second, invalid identity for the same game. A game with no
    /// registry identity is refused here rather than stored under a name nothing can resolve. The caller's
    /// signature was verified against what the caller sent, before this normalisation: this changes what is
    /// stored, never what was proved.
    pub fn verifier_submit(&self, submission: &Submission, now: u64) -> Result<Verifier, VerifierError> {
        let mut submission = submission.clone();
        submission.game_id = match identity::registry_game_id(&submission.game_id) {
            Some(game_id) => game_id.to_owned(),
            None => {
                return Err(VerifierError::Invalid(
                    "this game has no verifier-registry identity, so no verifier can be submitted for it"
                        .into(),
                ))
            }
        };
        validate_submission(&submission)?;
        let id = verifier_id(&submission.game_id, submission.version, &submission.module_hash);
        let commitment = vectors_hash(&submission.vectors);
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO verifier_registry (verifier_id, game_id, chain_id, version, module_hash, abi_version,
                verifier_class, input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms,
                status, submitted_by, approved_by, approved_at, revoked_at, revoked_reason, test_vectors_hash,
                created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'submitted', ?14, NULL, NULL,
                NULL, NULL, ?15, ?16, ?16)",
            params![
                id,
                submission.game_id,
                i64::from(submission.chain_id),
                i64::from(submission.version),
                &submission.module_hash[..],
                i64::from(submission.abi_version),
                submission.class.as_str(),
                submission.input_schema,
                submission.output_schema,
                i64::try_from(submission.limits.fuel).unwrap_or(i64::MAX),
                i64::from(submission.limits.memory_pages),
                i64::from(submission.limits.max_input_bytes),
                i64::try_from(submission.limits.max_run_ms).unwrap_or(i64::MAX),
                submission.submitted_by,
                &commitment[..],
                i64::try_from(now).unwrap_or(i64::MAX),
            ],
        )
        .map_err(|error| match error {
            rusqlite::Error::SqliteFailure(failure, _)
                if failure.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                VerifierError::AlreadyExists
            }
            other => VerifierError::Store(other.to_string()),
        })?;
        for vector in &submission.vectors {
            tx.execute(
                "INSERT INTO verifier_test_vectors (verifier_id, name, input_hash, expected_output_hash,
                    input, expected_output)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    vector.name,
                    &vector.input_hash[..],
                    &vector.expected_output_hash[..],
                    vector.input.as_deref(),
                    vector.expected_output.as_deref(),
                ],
            )?;
        }
        tx.commit()?;
        drop(guard);
        self.verifier(&id)?.ok_or(VerifierError::NotFound)
    }

    pub fn verifier(&self, verifier_id: &str) -> Result<Option<Verifier>, VerifierError> {
        let guard = self.lock()?;
        read_verifier(&guard, verifier_id)
    }

    /// Every verifier, newest version last within each game. For the operator's own listing: it exposes no
    /// secret — a hash, a class, a status and who submitted it — and an operator who cannot see what is
    /// pending cannot review it.
    pub fn verifiers_all(&self) -> Result<Vec<Verifier>, VerifierError> {
        let guard = self.lock()?;
        let mut statement =
            guard.prepare(&format!("SELECT {COLUMNS} FROM verifier_registry ORDER BY game_id, version"))?;
        let rows = statement.query_map([], |row| Ok(decode(row)))?;
        let mut verifiers = Vec::new();
        for row in rows {
            verifiers.push(row??);
        }
        Ok(verifiers)
    }

    /// The group a game's names belong to, with the store's own error translated once.
    ///
    /// Every lookup below goes through this, so "the listing the owner registered" and "the runtime the referee
    /// names" are one answer everywhere instead of two special cases per caller.
    fn game_group(&self, game: &str) -> Result<identity::IdentityGroup, VerifierError> {
        self.identity_group(game)
            .map_err(|error| VerifierError::Invalid(error.to_string()))
    }

    /// Every version submitted for one game, oldest first.
    ///
    /// The argument may be the game's internal id (`"grid"`) or its canonical registry id: it is resolved
    /// through `identity::registry_game_id`, like every other registry lookup, so an operator reviewing a
    /// built-in game by the name it is played under sees the rows stored under the canonical id. A game with
    /// no registry identity has no versions, and an unrecognised id is never queried verbatim.
    pub fn verifier_versions(&self, game: &str) -> Result<Vec<Verifier>, VerifierError> {
        if identity::registry_game_id(game).is_none() {
            return Ok(Vec::new());
        }
        // A submission filed under the owner's listing and one filed under the built-in runtime are the same
        // game, and this is the one place that says so.
        let group = self.game_group(game)?;
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COLUMNS} FROM verifier_registry
             WHERE game_id IN (?1, COALESCE(?2, ?1)) ORDER BY version"
        ))?;
        let rows = statement.query_map(params![group.runtime, group.listing], |row| Ok(decode(row)))?;
        let mut verifiers = Vec::new();
        for row in rows {
            verifiers.push(row??);
        }
        Ok(verifiers)
    }

    pub fn verifier_vectors(&self, verifier_id: &str) -> Result<Vec<TestVector>, VerifierError> {
        let guard = self.lock()?;
        read_vectors(&guard, verifier_id)
    }

    /// The verifier that may judge this game's results right now: the highest approved version, or none.
    ///
    /// "Highest approved" rather than "latest submitted": a newer submission awaiting review must not
    /// silently displace the version that is actually approved.
    ///
    /// The argument may be the game's internal id (`"grid"`, `"chess"`) or its canonical registry id; both
    /// resolve to the same row, so an approval made against the registry id is found by the name ingestion
    /// uses. A game with no registry identity answers none rather than querying for a row that cannot exist.
    ///
    /// Chess answers none for a different reason today: it has an identity, and nothing has been approved for
    /// it, so it judges nothing and stays `record_only`.
    pub fn approved_verifier_for(&self, game: &str) -> Result<Option<Verifier>, VerifierError> {
        if identity::registry_game_id(game).is_none() {
            return Ok(None);
        }
        // Resolved through the link table: a verifier the owner filed under their listing judges the built-in
        // runtime too, because it is the same game. Without the explicit link nothing resolves, which is why an
        // unlinked pair answers none rather than guessing.
        let group = self.game_group(game)?;
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COLUMNS} FROM verifier_registry
             WHERE game_id IN (?1, COALESCE(?2, ?1)) AND status = 'approved'
             ORDER BY version DESC LIMIT 2"
        ))?;
        let mut found: Vec<Verifier> = Vec::new();
        for row in statement.query_map(params![group.runtime, group.listing], |row| Ok(decode(row)))? {
            let decoded = row.map_err(|error| VerifierError::Invalid(error.to_string()))?;
            found.push(decoded?);
        }
        match found.as_slice() {
            [] => Ok(None),
            // Two versions may compete, and the newer one wins. Two rows claiming *one* version cannot be
            // ordered at all: the group would answer with whichever the database happened to return first, so
            // it refuses instead.
            [first, second] if first.version == second.version => {
                Err(VerifierError::Invalid(format!(
                    "two approved verifiers claim version {} for this game ({} and {}); refusing to pick one",
                    first.version, first.verifier_id, second.verifier_id
                )))
            }
            [first, ..] => Ok(Some(first.clone())),
        }
    }

    /// Approve a version, given the module's actual bytes, and promote its game in the same transaction.
    ///
    /// The bytes are required, not optional: this is the only place that can establish that the hash in the
    /// registry names a module the service can run, and an approval without that is a claim. Since schema 13
    /// it establishes more than that — every published vector is *executed* against those bytes, under the
    /// approved fuel and memory, and the run must produce the published output byte for byte. A module that
    /// merely hashes correctly is no longer approvable.
    ///
    /// Promotion is part of the approval, not a second step a caller may forget: a game whose scheme says
    /// `verified_adapter` while the registry holds no approved version would be exactly the inconsistency
    /// that makes a publication gate meaningless. Both writes share one transaction, so a failure leaves
    /// neither.
    ///
    /// Every fact the decision rests on is read **inside** that transaction. Reading the row and its vectors
    /// first and writing afterwards would leave a window in which the vector set could change between "they
    /// pass" and "this is approved" — the substitution this registry exists to prevent. Executing a module
    /// while holding the write lock costs concurrency, and buys the guarantee.
    pub fn verifier_approve(
        &self,
        verifier_id: &str,
        module: &[u8],
        approved_by: &str,
        now: u64,
    ) -> Result<Verifier, VerifierError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = read_verifier(&tx, verifier_id)?.ok_or(VerifierError::NotFound)?;
        if existing.status != VerifierStatus::Submitted {
            return Err(VerifierError::WrongStatus {
                found: existing.status,
                wanted: VerifierStatus::Approved,
            });
        }
        if sha3(module) != existing.module_hash {
            return Err(VerifierError::ModuleMismatch);
        }
        if approved_by == existing.submitted_by {
            return Err(VerifierError::SelfApproval);
        }
        // A native game has no module for anyone to approve. Its judge is the engine in this binary, and the
        // catalog row carries that engine's own identity so a reservation can compare it against the result the
        // engine judged. `link_game` writes `adapter_ref` from the module hash, so approving one here would
        // replace that identity — and every completion the engine judges would stop matching the row, which is a
        // reward refused as `NotVerified` for a game that pays from its pool. Refused before any vector runs, and
        // the row is read inside this transaction: a game with no catalog row yet keeps the documented ordering,
        // where an approval may precede registration.
        //
        // Both rows this game answers to — the built-in runtime and, when the owner registered it separately,
        // their listing — are resolved here so the guard and the write below read one map.
        let links = super::store::identity_links_in(&tx)
            .map_err(|error| VerifierError::Invalid(error.to_string()))?;
        let group = identity::group_of(&existing.game_id, &links);
        let native_judge: Option<String> = tx
            .query_row(
                "SELECT verification_kind FROM platform_games
                  WHERE game_id IN (?1, COALESCE(?2, ?1)) AND verification_kind = ?3 LIMIT 1",
                params![
                    group.runtime,
                    group.listing,
                    super::catalog::VERIFICATION_NATIVE
                ],
                |row| row.get(0),
            )
            .optional()?;
        if native_judge.is_some() {
            return Err(VerifierError::Invalid(
                "this game is judged by the engine in this service, and its catalog row carries that engine's \
                 identity. Approving a module here would replace the identity every result the engine judges \
                 presents, so each one would be recorded and never reserved."
                    .into(),
            ));
        }
        let vectors = read_vectors(&tx, verifier_id)?;
        if vectors.is_empty() {
            return Err(VerifierError::NoTestVectors);
        }
        // The signature covered `test_vectors_hash`. If the stored rows no longer hash to it, the set in the
        // database is not the set that was signed — an out-of-band change, or a bug — so the approval is
        // refused rather than made to bless it.
        if vectors_hash(&vectors) != existing.test_vectors_hash {
            return Err(VerifierError::VectorsMismatch);
        }
        // And the set has to work. This is the step that turns "the operator approved these hashes" into
        // "this module produced these answers on these inputs", which is the only version of the claim worth
        // recording. Any refusal here leaves the row `submitted`: the transaction is dropped and rolled back.
        super::runner::run_vectors(module, &existing, &vectors)
            .map_err(|error| VerifierError::NotExecutable(error.to_string()))?;
        let stamp = i64::try_from(now).unwrap_or(i64::MAX);
        let changed = tx.execute(
            "UPDATE verifier_registry SET status = 'approved', approved_by = ?2, approved_at = ?3, updated_at = ?3
             WHERE verifier_id = ?1 AND status = 'submitted'",
            params![verifier_id, approved_by, stamp],
        )?;
        if changed != 1 {
            return Err(VerifierError::WrongStatus {
                found: VerifierStatus::Submitted,
                wanted: VerifierStatus::Approved,
            });
        }
        // The group resolved above, from the same read as the guard: the write below cannot see a half-changed map.
        link_game(&tx, &group, &existing.module_hash, existing.version, stamp)?;
        tx.commit()?;
        drop(guard);
        self.verifier(verifier_id)?.ok_or(VerifierError::NotFound)
    }

    /// Stop a version authorising new results. The row, its approval and its history stay.
    pub fn verifier_revoke(
        &self,
        verifier_id: &str,
        reason: &str,
        now: u64,
    ) -> Result<Verifier, VerifierError> {
        if reason.trim().is_empty() {
            return Err(VerifierError::Invalid("a revocation needs a reason".into()));
        }
        let existing = self.verifier(verifier_id)?.ok_or(VerifierError::NotFound)?;
        if existing.status != VerifierStatus::Approved {
            return Err(VerifierError::WrongStatus {
                found: existing.status,
                wanted: VerifierStatus::Revoked,
            });
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stamp = i64::try_from(now).unwrap_or(i64::MAX);
        let changed = tx.execute(
            "UPDATE verifier_registry SET status = 'revoked', revoked_at = ?2, revoked_reason = ?3,
                updated_at = ?2
             WHERE verifier_id = ?1 AND status = 'approved'",
            params![verifier_id, stamp, reason.trim()],
        )?;
        if changed != 1 {
            return Err(VerifierError::WrongStatus {
                found: VerifierStatus::Approved,
                wanted: VerifierStatus::Revoked,
            });
        }
        // Re-evaluate the game rather than assuming the worst: revoking an older version must not unpublish a
        // game that a newer approved version still judges. The highest remaining approved version takes over;
        // only when none remains does the game go back to `record_only`.
        let links = super::store::identity_links_in(&tx)
            .map_err(|error| VerifierError::Invalid(error.to_string()))?;
        let group = identity::group_of(&existing.game_id, &links);
        let replacement: Option<(i64, Vec<u8>)> = tx
            .query_row(
                "SELECT version, module_hash FROM verifier_registry
                 WHERE game_id = ?1 AND status = 'approved' ORDER BY version DESC LIMIT 1",
                params![existing.game_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match replacement {
            Some((version, module_hash)) => {
                let version = u32::try_from(version)
                    .map_err(|_| VerifierError::Invalid("a stored version is out of range".into()))?;
                let module_hash: [u8; 32] = module_hash
                    .try_into()
                    .map_err(|_| VerifierError::Invalid("a stored module hash is not 32 bytes".into()))?;
                link_game(&tx, &group, &module_hash, version, stamp)?;
            }
            None => unlink_game(&tx, &group, stamp)?,
        }
        tx.commit()?;
        drop(guard);
        self.verifier(verifier_id)?.ok_or(VerifierError::NotFound)
    }
}

/// Point the catalog at the module one approved verifier names. A no-op when the catalog holds no such game:
/// a verifier can be approved before its game's record exists, and that is not an inconsistency, it is an
/// ordering.
///
/// `adapter_ref` holds the **judge's identity** — `hex(module_hash)` — because that is the exact string
/// `pools::reserve_in` compares against `hex(validated.module_hash)` before it promises money. The verifier's
/// own id belongs to `verifier_registry`; writing it here instead would leave every reservation for this game
/// answering `NotVerified`, however correct the approval was.
fn link_game(
    tx: &rusqlite::Transaction<'_>,
    group: &identity::IdentityGroup,
    module_hash: &[u8; 32],
    version: u32,
    now: i64,
) -> Result<(), VerifierError> {
    // One statement, both rows. An approval that wrote the runtime and then failed to write the listing (or
    // the other way round) would leave the catalog claiming two different things about one game; here either
    // both are written or — because the whole approval is one transaction — neither is.
    let changed = tx.execute(
        "UPDATE platform_games SET validation_scheme = ?3, adapter_ref = ?4, adapter_version = ?5,
            updated_at = ?6
         WHERE game_id IN (?1, COALESCE(?2, ?1))",
        params![
            group.runtime,
            group.listing,
            super::catalog::SCHEME_VERIFIED_ADAPTER,
            hex::encode(module_hash),
            i64::from(version),
            now
        ],
    )?;
    // `IN` touches whatever it finds, so a linked game's two rows have to be counted, not assumed: one of two
    // would leave the catalog promoted in one place and record-only in the other while reporting success. The
    // error rolls the whole approval back.
    //
    // An unlinked game keeps the documented no-op: a verifier may be approved before its catalog record exists,
    // so zero rows there is an ordering, not an inconsistency.
    if group.listing.is_some() && changed != 2 {
        return Err(VerifierError::Invalid(format!(
            "the catalog holds {changed} of the 2 rows this game is named by; the approval is rolled back"
        )));
    }
    Ok(())
}

/// Take the catalog back to a game nobody has judged. The registry row is untouched: what happened stays
/// on record, which is what makes a revoked verifier auditable rather than erased.
fn unlink_game(
    tx: &rusqlite::Transaction<'_>,
    group: &identity::IdentityGroup,
    now: i64,
) -> Result<(), VerifierError> {
    // Revocation puts every name of the game back, so no row keeps a claim the registry no longer backs.
    let changed = tx.execute(
        "UPDATE platform_games SET validation_scheme = ?3, adapter_ref = NULL, adapter_version = 0,
            updated_at = ?4
         WHERE game_id IN (?1, COALESCE(?2, ?1))",
        params![
            group.runtime,
            group.listing,
            super::catalog::SCHEME_RECORD_ONLY,
            now
        ],
    )?;
    if group.listing.is_some() && changed != 2 {
        return Err(VerifierError::Invalid(format!(
            "the catalog holds {changed} of the 2 rows this game is named by; the revocation is rolled back"
        )));
    }
    Ok(())
}

// --- the operator token ------------------------------------------------------------------------
//
// Approval and revocation are operator actions and are authenticated by a shared secret presented in
// `X-Games-Operator-Token`, not by `Authorization` (the reverse proxy strips that on the games routes).
// Three things follow, and each is a rule rather than a habit:
//
// * **No token configured means no operator routes at all** — the handlers answer `404`, so a deployment
//   that has not opted into review cannot be probed for one.
// * **The comparison is constant-time.** A byte-by-byte compare that stops at the first difference tells an
//   attacker how much of a guess was right, one character at a time.
// * **The token is never logged or echoed.** Not in an error, not in a status page, not in a journal line
//   that records the refusal.

/// The shortest operator token accepted. A shared secret with no rotation story must at least be long
/// enough that guessing it is not the cheapest attack; 32 characters matches the node's own token floor.
pub const MIN_OPERATOR_TOKEN_CHARS: usize = 32;

/// Constant-time comparison of the configured token with the one presented.
///
/// `None` for either side is a refusal: an unconfigured service has no operator routes, and a request with
/// no header has proved nothing. Length is compared first because the lengths are not secret — the token's
/// own length is a property of the deployment, not of the guess — and the loop then touches every byte
/// without an early exit, so the time taken does not depend on where the first difference is.
pub fn operator_token_matches(configured: Option<&str>, presented: Option<&str>) -> bool {
    let (Some(configured), Some(presented)) = (configured, presented) else {
        return false;
    };
    let (configured, presented) = (configured.as_bytes(), presented.as_bytes());
    // An empty token is not a secret and must never match: without this, two empty strings would compare
    // equal and an unset header would authenticate against an unset configuration — the fail-open this
    // whole check exists to prevent.
    if configured.is_empty() || presented.is_empty() {
        return false;
    }
    if configured.len() != presented.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in configured.iter().zip(presented.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

/// Refuse a token that is too short to be worth calling a secret. Checked at startup, so a weak one is a
/// configuration error rather than a quiet weakening.
pub fn validate_operator_token(token: &str) -> Result<(), VerifierError> {
    if token.chars().count() < MIN_OPERATOR_TOKEN_CHARS {
        return Err(VerifierError::Invalid(format!(
            "GAMES_OPERATOR_TOKEN must be at least {MIN_OPERATOR_TOKEN_CHARS} characters; it is a shared \
             secret, so a short one is a guess away"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::identity::GRID_REGISTRY_ID;
    use crate::games::rules::{GAME_CHESS, GAME_GRID};
    use std::path::Path;

    const GAME: &str = "0123456789abcdef0123456789abcdef";
    const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OPERATOR: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    /// The bytes every positive test approves. Real, runnable adapter bytes: approval executes the published
    /// vectors now, so a module that only looked like a module would be refused — which is the point.
    fn module() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(crate::games::testkit::judge_module)
    }

    fn store() -> GamesStore {
        GamesStore::open(Path::new(":memory:")).unwrap()
    }

    fn submission(version: u32, module: &[u8]) -> Submission {
        Submission {
            game_id: GAME.to_string(),
            chain_id: 1,
            version,
            module_hash: sha3(module),
            abi_version: 1,
            class: VerifierClass::Replay,
            input_schema: "result/v1".into(),
            output_schema: "judgement/v1".into(),
            // Within what this host enforces: approval refuses limits it could not honour, so a fixture that
            // claimed more fuel or pages than the runtime applies would be refused for the right reason.
            limits: Limits { fuel: 5_000_000, memory_pages: 16, max_input_bytes: 4096, max_run_ms: 2_000 },
            submitted_by: OWNER.to_string(),
            // Real vectors for the real module above: approval now runs them, so a placeholder hash would
            // make every positive test a refusal test.
            vectors: crate::games::testkit::one_vector(),
        }
    }

    /// The mapping that makes a built-in game representable at all: a caller may name `grid`, the registry
    /// stores the canonical id, and the approval lookup answers to both names without a second identity.
    #[test]
    fn a_built_in_game_is_submitted_and_found_under_its_registry_identity() {
        let store = store();
        let mut grid = submission(1, module());
        grid.game_id = GAME_GRID.to_string();

        let submitted = store.verifier_submit(&grid, 1_764_000_000).unwrap();
        assert_eq!(
            submitted.game_id, GRID_REGISTRY_ID,
            "the short id must not reach the registry"
        );
        assert_eq!(submitted.game_id.len(), 32);
        // Nothing is approved yet, so nothing authorises a result under either name.
        assert!(store.approved_verifier_for(GAME_GRID).unwrap().is_none());

        store
            .verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_200)
            .unwrap();

        // Found by the id ingestion uses and by the canonical id: one row, two ways of asking.
        let by_internal = store.approved_verifier_for(GAME_GRID).unwrap().unwrap();
        assert_eq!(by_internal.verifier_id, submitted.verifier_id);
        assert_eq!(
            store
                .approved_verifier_for(GRID_REGISTRY_ID)
                .unwrap()
                .unwrap(),
            by_internal
        );

        // A short id that is not a built-in game has no registry identity, so it is refused rather than stored
        // under a name nothing can resolve. This is the fail-closed half of the mapping, and it still holds
        // now that both built-in games have identities.
        let mut stranger = submission(1, module());
        stranger.game_id = "gridtwo".to_string();
        assert!(matches!(
            store.verifier_submit(&stranger, 1_764_000_000),
            Err(VerifierError::Invalid(_))
        ));
    }

    /// Two vectors out of name order cannot be submitted: the commitment is order-sensitive and the rows read
    /// back sorted, so an approval could never re-derive one from the other.
    #[test]
    fn test_vectors_must_be_submitted_in_name_order() {
        let store = store();
        let mut out_of_order = submission(1, module());
        out_of_order.game_id = GAME_GRID.to_string();
        out_of_order.vectors = vec![
            crate::games::testkit::vector("b-second", &[1]),
            crate::games::testkit::vector("a-first", &[]),
        ];
        match store.verifier_submit(&out_of_order, 1_764_000_000) {
            Err(VerifierError::Invalid(message)) => {
                assert!(message.contains("ascending name order"), "{message}")
            }
            other => panic!("an out-of-order vector set must be refused, got {other:?}"),
        }
    }

    /// The case a commitment cannot catch: the module's bytes hash to what was submitted, the vectors hash to
    /// what was signed, and the module still does not produce the published answers. Only executing them can
    /// tell, which is what this gate adds.
    #[test]
    fn approval_refuses_a_module_that_does_not_answer_the_published_vectors() {
        let store = store();
        // The fixture vectors were measured from a judge that writes 7; this module writes 9.
        let other = crate::games::testkit::other_score_module();
        let submitted = store
            .verifier_submit(&submission(1, &other), 1_764_000_000)
            .unwrap();
        match store.verifier_approve(&submitted.verifier_id, &other, OPERATOR, 1_764_000_200) {
            Err(VerifierError::NotExecutable(message)) => {
                assert!(message.contains("did not produce the output published"), "{message}")
            }
            other => panic!("a module that answers differently must not be approved, got {other:?}"),
        }
        assert_eq!(
            store
                .verifier(&submitted.verifier_id)
                .unwrap()
                .unwrap()
                .status,
            VerifierStatus::Submitted
        );
    }

    /// A row published before schema 13 carries hashes and no bytes. It cannot be executed, so it cannot be
    /// approved — and the refusal says which vector and why, rather than pretending an empty run passed.
    #[test]
    fn a_vector_published_before_its_bytes_existed_cannot_be_approved() {
        let store = store();
        let submitted = store
            .verifier_submit(&submission(1, module()), 1_764_000_000)
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE verifier_test_vectors SET input = NULL, expected_output = NULL WHERE verifier_id = ?1",
                params![submitted.verifier_id],
            )
            .unwrap();
        // The hashes are untouched, so the commitment still matches the signature: the only thing missing is
        // the bytes that would make the vector runnable.
        assert_eq!(
            vectors_hash(&store.verifier_vectors(&submitted.verifier_id).unwrap()),
            submitted.test_vectors_hash
        );
        match store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_200) {
            Err(VerifierError::NotExecutable(message)) => {
                assert!(message.contains("without its input bytes"), "{message}")
            }
            other => panic!("a vector with no bytes must not be approved, got {other:?}"),
        }
    }

    /// A refusal is not a half-approval: the row keeps its status and approver, and the game stays unpromoted.
    /// The checks and the write share one transaction, so there is no state in between to be left behind.
    #[test]
    fn a_refused_approval_leaves_the_row_and_the_catalog_exactly_as_they_were() {
        let store = store();
        catalog_row(&store);
        let other = crate::games::testkit::other_score_module();
        let submitted = store
            .verifier_submit(&submission(1, &other), 1_764_000_000)
            .unwrap();

        let refusals: [(&str, Box<dyn Fn() -> VerifierError>); 3] = [
            // The bytes are not the submitted bytes.
            (
                "module mismatch",
                Box::new(|| {
                    store
                        .verifier_approve(&submitted.verifier_id, b"not the module", OPERATOR, 1_764_000_100)
                        .unwrap_err()
                }),
            ),
            // The approver is the submitter.
            (
                "self approval",
                Box::new(|| {
                    store
                        .verifier_approve(&submitted.verifier_id, &other, OWNER, 1_764_000_100)
                        .unwrap_err()
                }),
            ),
            // The right bytes, the right approver, and the module does not answer the vectors.
            (
                "not executable",
                Box::new(|| {
                    store
                        .verifier_approve(&submitted.verifier_id, &other, OPERATOR, 1_764_000_100)
                        .unwrap_err()
                }),
            ),
        ];
        for (label, refuse) in refusals {
            let error = refuse();
            assert!(
                matches!(
                    error,
                    VerifierError::ModuleMismatch
                        | VerifierError::SelfApproval
                        | VerifierError::NotExecutable(_)
                ),
                "{label}: {error:?}"
            );
            let row = store.verifier(&submitted.verifier_id).unwrap().unwrap();
            assert_eq!(row.status, VerifierStatus::Submitted, "{label} moved the status");
            assert_eq!(row.approved_by, None, "{label} recorded an approver");
            assert_eq!(row.approved_at, None, "{label} recorded an approval time");
            assert_eq!(
                scheme(&store),
                ("record_only".to_string(), None),
                "{label} promoted the game"
            );
        }
        // And the entry point is not wedged by the refusals: an honest version of the same game approves.
        let honest = store
            .verifier_submit(&submission(2, module()), 1_764_000_200)
            .unwrap();
        store
            .verifier_approve(&honest.verifier_id, module(), OPERATOR, 1_764_000_300)
            .expect("the judge's own module, against its own vectors");
        assert_eq!(scheme(&store).0, "verified_adapter");
    }

    /// A submission cannot publish a vector it cannot justify: no bytes, bytes that do not hash to what it
    /// declares, or an expectation that is not the ABI's 38 bytes.
    #[test]
    fn a_submission_refuses_a_vector_that_is_not_what_it_declares() {
        let store = store();
        let cases: Vec<(&str, Box<dyn Fn(&mut Submission)>)> = vec![
            (
                "no input",
                Box::new(|s: &mut Submission| s.vectors[0].input = None),
            ),
            (
                "no expected output",
                Box::new(|s: &mut Submission| s.vectors[0].expected_output = None),
            ),
            (
                "input does not match its hash",
                Box::new(|s: &mut Submission| s.vectors[0].input.as_mut().unwrap()[37] ^= 1),
            ),
            (
                "expected output does not match its hash",
                Box::new(|s: &mut Submission| {
                    s.vectors[0].expected_output.as_mut().unwrap()[1] ^= 1
                }),
            ),
            (
                "expected output of the wrong length",
                Box::new(|s: &mut Submission| {
                    let short = vec![0u8; 37];
                    s.vectors[0].expected_output_hash = sha3(&short);
                    s.vectors[0].expected_output = Some(short);
                }),
            ),
            (
                "input that is not an adapter input",
                Box::new(|s: &mut Submission| {
                    let nonsense = vec![9u8; 40];
                    s.vectors[0].input_hash = sha3(&nonsense);
                    s.vectors[0].input = Some(nonsense);
                }),
            ),
        ];
        for (label, mutate) in cases {
            let mut bad = submission(1, module());
            mutate(&mut bad);
            let error = store
                .verifier_submit(&bad, 1_764_000_000)
                .expect_err(label);
            assert!(matches!(error, VerifierError::Invalid(_)), "{label}: {error:?}");
            assert!(
                store.verifier_versions(GAME).unwrap().is_empty(),
                "{label} left a row behind"
            );
        }
    }

    /// An approval re-derives the vector commitment, so a set changed after submission — which nobody signed —
    /// blocks it instead of being blessed into the registry.
    #[test]
    fn an_altered_vector_set_blocks_approval() {
        let store = store();
        let mut grid = submission(1, module());
        grid.game_id = GAME_GRID.to_string();
        let submitted = store.verifier_submit(&grid, 1_764_000_000).unwrap();

        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE verifier_test_vectors SET expected_output_hash = ?2
                 WHERE verifier_id = ?1 AND name = 'a-win'",
                rusqlite::params![submitted.verifier_id, &sha3(b"a different expectation")[..]],
            )
            .unwrap();

        assert!(matches!(
            store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_200),
            Err(VerifierError::VectorsMismatch)
        ));
        // A refused approval leaves the row exactly where it was.
        assert_eq!(
            store
                .verifier(&submitted.verifier_id)
                .unwrap()
                .unwrap()
                .status,
            VerifierStatus::Submitted
        );
        assert!(store.approved_verifier_for(GAME_GRID).unwrap().is_none());
    }

    /// The listing resolves identity the same way submission and approval do, so an operator reviewing grid
    /// by the name it is played under sees what was stored under the canonical id.
    #[test]
    fn listing_a_built_in_game_resolves_to_its_registry_identity() {
        let store = store();
        let mut grid = submission(1, module());
        grid.game_id = GAME_GRID.to_string();
        let submitted = store.verifier_submit(&grid, 1_764_000_000).unwrap();

        let listed = store.verifier_versions(GAME_GRID).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].verifier_id, submitted.verifier_id);
        assert_eq!(listed[0].game_id, GRID_REGISTRY_ID);
    }

    #[test]
    fn listing_by_the_internal_and_canonical_ids_returns_the_same_rows() {
        let store = store();
        for version in [1u32, 2] {
            let mut grid = submission(version, module());
            grid.game_id = GAME_GRID.to_string();
            store.verifier_submit(&grid, 1_764_000_000).unwrap();
        }

        let by_internal = store.verifier_versions(GAME_GRID).unwrap();
        let by_canonical = store.verifier_versions(GRID_REGISTRY_ID).unwrap();
        assert_eq!(by_internal.len(), 2);
        assert_eq!(by_internal, by_canonical);
    }

    /// A row can only be stored under a 32-character id (`CHECK (length(game_id) = 32)`), but not every such
    /// id is a registry identity. The listing must refuse to ask for one rather than pass it to the database:
    /// the row below exists, and a verbatim query would return it.
    #[test]
    fn an_id_with_no_registry_identity_is_never_queried_verbatim() {
        let store = store();
        let stranger = "z".repeat(32);
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO verifier_registry (verifier_id, game_id, chain_id, version, module_hash,
                    abi_version, verifier_class, input_schema, output_schema, fuel, memory_pages,
                    max_input_bytes, max_run_ms, status, submitted_by, approved_by, approved_at, revoked_at,
                    revoked_reason, test_vectors_hash, created_at, updated_at)
                 VALUES ('ffffffffffffffffffffffffffffffff', ?1, 1, 1, ?2, 1, 'replay', 'result/v1',
                    'judgement/v1', 1000000, 64, 4096, 2000, 'submitted', ?3, NULL, NULL, NULL, NULL, ?4, 1,
                    1)",
                params![stranger, vec![0u8; 32], OWNER, vec![0u8; 32]],
            )
            .unwrap();

        // The row is really in the table, and the unfiltered listing shows it...
        assert_eq!(store.verifiers_all().unwrap().len(), 1);
        // ...but the per-game listing refuses to fetch it, because the id is not an identity.
        assert!(store.verifier_versions(&stranger).unwrap().is_empty());
    }

    /// Chess is eligible for the same registry as every other game: it has a canonical identity, so a referee
    /// can be submitted for it and listed by either name. The row here is in memory and is never approved —
    /// eligibility is not authorisation, and chess stays `record_only` until an operator approves a referee.
    #[test]
    fn chess_is_eligible_for_the_registry_listing() {
        use crate::games::identity::CHESS_REGISTRY_ID;

        let store = store();
        // No rows yet: the listing answers empty, which is the truth rather than a refusal.
        assert!(store.verifier_versions(GAME_CHESS).unwrap().is_empty());

        let mut draft = submission(1, module());
        draft.game_id = GAME_CHESS.to_string();
        draft.chain_id = 3;
        let submitted = store.verifier_submit(&draft, 1_764_000_000).unwrap();
        assert_eq!(submitted.game_id, CHESS_REGISTRY_ID, "stored under the canonical id");
        assert_eq!(submitted.chain_id, 3, "chess is AppChain 3");

        let listed = store.verifier_versions(GAME_CHESS).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].verifier_id, submitted.verifier_id);
        assert_eq!(
            store.verifier_versions(CHESS_REGISTRY_ID).unwrap(),
            listed,
            "the short id and the canonical id are one identity, two ways of asking"
        );
        // And it authorises nothing: a submitted row is not an approval, so chess is still record-only.
        assert!(store.approved_verifier_for(GAME_CHESS).unwrap().is_none());
        assert_eq!(submitted.status, VerifierStatus::Submitted);
    }

    fn catalog_rows(store: &GamesStore) -> i64 {
        store
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM platform_games", [], |row| row.get(0))
            .unwrap()
    }

    /// The full operational flow for the module the platform actually ships: submit it as `grid`, approve it
    /// with the real bytes, then look it up and list it — with no `platform_games` row anywhere. Approval does
    /// try to link the catalog, but linking a row that does not exist updates nothing and is not an error, so a
    /// built-in game never needs a catalog row to be submitted, approved, found or listed.
    #[test]
    fn the_shipped_grid_module_is_submitted_approved_and_listed_without_a_catalog_row() {
        use crate::games::adapters::GRID_VERIFIER;

        let store = store();
        assert_eq!(
            catalog_rows(&store),
            0,
            "the fixture must start with no catalog game"
        );

        let mut grid = submission(1, GRID_VERIFIER);
        grid.game_id = GAME_GRID.to_string();
        // Vectors measured from the shipped judge itself: approval runs them, and this test is about the row
        // being storable, approvable and findable — not about what Grid decides. An empty payload is the one
        // input whose shape this test does not have to know, and the judge answers it with a refusal.
        grid.vectors = crate::games::testkit::vectors_from_module(GRID_VERIFIER, &[("a-empty", &[])]);
        let submitted = store.verifier_submit(&grid, 1_764_000_000).unwrap();
        assert_eq!(
            submitted.game_id, GRID_REGISTRY_ID,
            "the row is stored under the canonical id"
        );
        assert_eq!(submitted.module_hash, sha3(GRID_VERIFIER));

        let approved = store
            .verifier_approve(
                &submitted.verifier_id,
                GRID_VERIFIER,
                OPERATOR,
                1_764_000_200,
            )
            .unwrap();
        assert_eq!(approved.status, VerifierStatus::Approved);
        assert_eq!(approved.version, 1);
        assert_eq!(approved.module_hash, sha3(GRID_VERIFIER));
        // The same digest the shipped-module test pins, recomputed here from the repository's bytes.
        assert_eq!(
            hex::encode(approved.module_hash),
            "049712d00a2db8d5a4c33888f7fae8aa74dbe9fa821d665c051bf5726c3dabe8"
        );
        // Approval linked the catalog and changed nothing: there was no row to promote, and none was invented.
        assert_eq!(
            catalog_rows(&store),
            0,
            "approval must not invent a catalog row"
        );

        for name in [GAME_GRID, GRID_REGISTRY_ID] {
            let judging = store.approved_verifier_for(name).unwrap().unwrap();
            assert_eq!(judging.verifier_id, submitted.verifier_id);
            assert_eq!(judging.version, 1);
            assert_eq!(judging.module_hash, sha3(GRID_VERIFIER));
        }

        let by_internal = store.verifier_versions(GAME_GRID).unwrap();
        assert_eq!(by_internal.len(), 1);
        assert_eq!(by_internal[0].verifier_id, submitted.verifier_id);
        assert_eq!(
            store.verifier_versions(GRID_REGISTRY_ID).unwrap(),
            by_internal
        );
        assert_eq!(store.verifiers_all().unwrap().len(), 1);
    }

    /// A game the engine judges cannot be given a module, because approving one would move the identity its
    /// results are compared against.
    ///
    /// UltraGrid's catalog row is `verification_kind = native` and carries `native_engine_ref(...)`, and every
    /// completion it records presents that same identity, which `pools::reserve_in` compares with the row before
    /// it promises anything. `link_game` writes `adapter_ref` from the module hash, so an approval here would
    /// leave the engine's results matching nothing: recorded, never reserved, on a game that pays from its pool.
    /// The test is the smallest proof of that: the refusal names the judge, and the row is byte-identical after.
    #[test]
    fn a_verifier_is_not_approved_for_a_game_the_engine_judges() {
        use crate::games::adapters::{
            native_engine_ref, GRID_ENGINE_DOMAIN, GRID_ENGINE_REVISION, GRID_VERIFIER,
        };
        use crate::games::catalog::VERIFICATION_NATIVE;

        let store = store();
        // Exactly what the service writes when it opens: the built-in row, native, with the engine's identity.
        let reference = native_engine_ref(GRID_ENGINE_DOMAIN, GRID_ENGINE_REVISION);
        store
            .ensure_builtin_game(
                GRID_REGISTRY_ID,
                1,
                "UltraGrid",
                VERIFICATION_NATIVE,
                &reference,
                1_764_000_000,
            )
            .unwrap();
        let before = store
            .catalog_game(GRID_REGISTRY_ID)
            .unwrap()
            .expect("the built-in row exists");

        // The shipped module with vectors measured from it, so the guard is the only reason left to refuse:
        // the hash matches and the approver is not the submitter.
        let mut grid = submission(1, GRID_VERIFIER);
        grid.game_id = GRID_REGISTRY_ID.to_string();
        grid.vectors =
            crate::games::testkit::vectors_from_module(GRID_VERIFIER, &[("a-empty", &[])]);
        let submitted = store.verifier_submit(&grid, 1_764_000_000).unwrap();
        assert_eq!(submitted.module_hash, sha3(GRID_VERIFIER));

        let refusal = store.verifier_approve(
            &submitted.verifier_id,
            GRID_VERIFIER,
            OPERATOR,
            1_764_000_200,
        );
        match refusal {
            Err(VerifierError::Invalid(message)) => {
                assert!(
                    message.contains("engine"),
                    "the refusal has to name the judge that owns the identity: {message}"
                );
            }
            other => panic!("a native game's verifier must not be approved: {other:?}"),
        }

        // Nothing moved: not the identity the pool compares, not the version, not the row's status.
        let after = store
            .catalog_game(GRID_REGISTRY_ID)
            .unwrap()
            .expect("the row is still there");
        assert_eq!(
            after.adapter_ref, before.adapter_ref,
            "the judge's identity is the engine's and must not be replaced by a module hash"
        );
        assert_eq!(after.adapter_version, before.adapter_version);
        assert_eq!(after.validation_scheme, before.validation_scheme);
        assert_eq!(
            store
                .verifier(&submitted.verifier_id)
                .unwrap()
                .expect("the submitted row")
                .status,
            VerifierStatus::Submitted,
            "a refused approval leaves the row submitted rather than half-approved"
        );
        assert!(
            store
                .approved_verifier_for(GRID_REGISTRY_ID)
                .unwrap()
                .is_none(),
            "and nothing is authorised to judge it"
        );
    }

    /// The contrast that proves the guard is narrow: the same module, the same operator, and a game that is
    /// judged by a module still approves — only the native kind is refused.
    #[test]
    fn the_same_module_still_approves_for_a_game_a_module_judges() {
        use crate::games::catalog::VERIFICATION_ADAPTER;

        let store = store();
        let judged = [0x11u8; 32];
        store
            .ensure_builtin_game(
                GRID_REGISTRY_ID,
                1,
                "UltraGrid",
                VERIFICATION_ADAPTER,
                &judged,
                1_764_000_000,
            )
            .unwrap();

        // Filed under the same id as the row, or the promotion below would land on no row at all.
        let mut sub = submission(1, module());
        sub.game_id = GRID_REGISTRY_ID.to_string();
        let submitted = store.verifier_submit(&sub, 1_764_000_000).unwrap();
        let approved = store
            .verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_200)
            .unwrap();
        assert_eq!(approved.status, VerifierStatus::Approved);
        // And the promotion landed, because that is what approval is for on an adapter game.
        let row = store
            .catalog_game(GRID_REGISTRY_ID)
            .unwrap()
            .expect("the row");
        assert_eq!(
            row.adapter_ref.as_deref(),
            Some(hex::encode(sha3(module())).as_str())
        );
    }

    /// Both names are one identity. Submitting the same module and version under the canonical id after
    /// submitting it under `grid` names the same row, so it is refused as existing rather than stored twice
    /// under two ids.
    #[test]
    fn submitting_under_both_names_is_one_identity_not_two() {
        let store = store();
        let mut by_internal = submission(1, module());
        by_internal.game_id = GAME_GRID.to_string();
        let first = store.verifier_submit(&by_internal, 1_764_000_000).unwrap();

        let mut by_canonical = submission(1, module());
        by_canonical.game_id = GRID_REGISTRY_ID.to_string();
        let error = store
            .verifier_submit(&by_canonical, 1_764_000_001)
            .unwrap_err();
        assert!(matches!(error, VerifierError::AlreadyExists), "{error:?}");

        assert_eq!(store.verifier_versions(GAME_GRID).unwrap().len(), 1);
        assert_eq!(store.verifier_versions(GRID_REGISTRY_ID).unwrap().len(), 1);
        let all = store.verifiers_all().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].verifier_id, first.verifier_id);
    }

    #[test]
    fn a_submission_is_validated_before_anything_is_stored() {
        let store = store();
        let cases: Vec<(&str, Box<dyn Fn(&mut Submission)>)> = vec![
            ("game_id", Box::new(|s: &mut Submission| s.game_id = "not-a-game".into())),
            ("chain_id", Box::new(|s: &mut Submission| s.chain_id = 0)),
            ("version", Box::new(|s: &mut Submission| s.version = 0)),
            ("input_schema", Box::new(|s: &mut Submission| s.input_schema = "Result V1!".into())),
            ("output_schema", Box::new(|s: &mut Submission| s.output_schema = String::new())),
            ("fuel", Box::new(|s: &mut Submission| s.limits.fuel = 0)),
            ("memory_pages", Box::new(|s: &mut Submission| s.limits.memory_pages = 4096)),
            ("max_input_bytes", Box::new(|s: &mut Submission| s.limits.max_input_bytes = 0)),
            ("max_run_ms", Box::new(|s: &mut Submission| s.limits.max_run_ms = 60_000)),
            ("submitted_by", Box::new(|s: &mut Submission| s.submitted_by = "short".into())),
        ];
        for (field, mutate) in cases {
            let mut bad = submission(1, module());
            mutate(&mut bad);
            let error = store.verifier_submit(&bad, 1_764_000_000).expect_err(field);
            assert!(matches!(error, VerifierError::Invalid(_)), "{field}: {error:?}");
        }

        // A submission with no vectors is refused at validation, and one with duplicates by name too.
        let mut no_vectors = submission(2, module());
        no_vectors.vectors.clear();
        assert!(store.verifier_submit(&no_vectors, 1_764_000_000).is_err());

        let mut duplicates = submission(3, module());
        duplicates.vectors.push(duplicates.vectors[0].clone());
        assert!(store.verifier_submit(&duplicates, 1_764_000_000).is_err());

        // Nothing above left a row behind.
        assert!(store.verifier_versions(GAME).unwrap().is_empty());
    }

    #[test]
    fn submission_is_not_approval_and_the_submitter_cannot_approve() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        assert_eq!(submitted.status, VerifierStatus::Submitted);
        assert_eq!(submitted.approved_by, None);
        // Not approved, so it authorises nothing yet.
        assert!(store.approved_verifier_for(GAME).unwrap().is_none());

        let error = store
            .verifier_approve(&submitted.verifier_id, module(), OWNER, 1_764_000_100)
            .expect_err("a submitter must not approve their own verifier");
        assert_eq!(error, VerifierError::SelfApproval);

        let approved = store
            .verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_200)
            .unwrap();
        assert_eq!(approved.status, VerifierStatus::Approved);
        assert_eq!(approved.approved_by.as_deref(), Some(OPERATOR));
        assert_eq!(approved.approved_at, Some(1_764_000_200));
    }

    #[test]
    fn only_the_bytes_that_were_submitted_can_be_approved() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        let error = store
            .verifier_approve(&submitted.verifier_id, b"\0asm a different module", OPERATOR, 1_764_000_100)
            .expect_err("the approval must name a module the service can actually run");
        assert_eq!(error, VerifierError::ModuleMismatch);
        // And the row is still awaiting review, not half-approved.
        let after = store.verifier(&submitted.verifier_id).unwrap().unwrap();
        assert_eq!(after.status, VerifierStatus::Submitted);
    }

    #[test]
    fn approval_needs_published_test_vectors() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        // Simulate a row whose vectors were never written: approval must refuse rather than trust the
        // submission's own claim that it published some.
        {
            let guard = store.lock().unwrap();
            guard.execute("DELETE FROM verifier_test_vectors WHERE verifier_id = ?1", params![submitted.verifier_id]).unwrap();
        }
        let error = store
            .verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_100)
            .expect_err("no vectors, no approval");
        assert_eq!(error, VerifierError::NoTestVectors);
    }

    #[test]
    fn a_version_is_unique_and_a_new_one_is_a_new_row() {
        let store = store();
        let first = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        assert_eq!(
            store.verifier_submit(&submission(1, module()), 1_764_000_001).unwrap_err(),
            VerifierError::AlreadyExists
        );
        let second = store.verifier_submit(&submission(2, module()), 1_764_000_002).unwrap();
        assert_ne!(first.verifier_id, second.verifier_id);
        assert_eq!(store.verifier_versions(GAME).unwrap().len(), 2);
    }

    #[test]
    fn the_highest_approved_version_is_the_one_that_judges() {
        let store = store();
        let one = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        let two = store.verifier_submit(&submission(2, module()), 1_764_000_001).unwrap();
        store.verifier_approve(&one.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();
        // A newer submission awaiting review must not displace the approved one.
        let judging = store.approved_verifier_for(GAME).unwrap().unwrap();
        assert_eq!(judging.version, 1);

        store.verifier_approve(&two.verifier_id, module(), OPERATOR, 1_764_000_200).unwrap();
        assert_eq!(store.approved_verifier_for(GAME).unwrap().unwrap().version, 2);
    }

    #[test]
    fn a_revoked_verifier_stops_authorising_and_stays_on_record() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();
        let hash = submission(1, module()).module_hash;
        assert!(store.approved_verifier_for(GAME).unwrap().unwrap().authorises(GAME, &hash, 1));

        let revoked = store
            .verifier_revoke(&submitted.verifier_id, "the module mis-scores draws", 1_764_000_300)
            .unwrap();
        assert_eq!(revoked.status, VerifierStatus::Revoked);
        assert_eq!(revoked.revoked_reason.as_deref(), Some("the module mis-scores draws"));
        // The approval is still on the row: who approved it, and when.
        assert_eq!(revoked.approved_by.as_deref(), Some(OPERATOR));

        // New results are no longer authorised...
        assert!(store.approved_verifier_for(GAME).unwrap().is_none());
        assert!(!revoked.authorises(GAME, &hash, 1));
        // ...and a revoked row cannot be re-approved by a quiet call; a new version is the way forward.
        assert!(matches!(
            store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_400),
            Err(VerifierError::WrongStatus { .. })
        ));
    }

    #[test]
    fn a_different_module_or_version_never_authorises() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        let approved = store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();
        let right = sha3(module());
        let wrong = sha3(b"some other module");
        assert!(approved.authorises(GAME, &right, 1));
        assert!(!approved.authorises(GAME, &wrong, 1), "a different module hash must not authorise");
        assert!(!approved.authorises(GAME, &right, 2), "a different version must not authorise");
        assert!(!approved.authorises("fedcba9876543210fedcba9876543210", &right, 1), "another game must not authorise");
    }

    #[test]
    fn the_vector_commitment_names_what_was_published() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        let stored = store.verifier_vectors(&submitted.verifier_id).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].name, "a-win");
        assert_eq!(submitted.test_vectors_hash, vectors_hash(&stored));
        // Changing the published vectors changes the commitment, so approval cannot be moved to a different
        // set of vectors after the fact.
        let mut other = stored.clone();
        other[0].expected_output_hash = sha3(b"a different outcome");
        assert_ne!(submitted.test_vectors_hash, vectors_hash(&other));
    }

    // --- the operator token ---------------------------------------------------------------------

    #[test]
    fn the_token_comparison_refuses_everything_that_is_not_the_configured_token() {
        let configured = "a-token-that-is-long-enough-to-be-a-secret";
        assert!(operator_token_matches(Some(configured), Some(configured)));
        // Unconfigured means no operator surface, and no header means nothing was proved.
        assert!(!operator_token_matches(None, Some(configured)));
        assert!(!operator_token_matches(Some(configured), None));
        assert!(!operator_token_matches(None, None));
        assert!(!operator_token_matches(Some(""), Some("")));
        // Wrong in the first byte, the middle and the last: all refused, none short-circuited into a pass.
        assert!(!operator_token_matches(Some(configured), Some("b-token-that-is-long-enough-to-be-a-secret")));
        assert!(!operator_token_matches(Some(configured), Some("a-token-that-is-long-enough-to-be-a-secreT")));
        // A prefix is not the token, and the byte-wise loop must not accept a truncated guess.
        let prefix = &configured[..configured.len() - 1];
        assert!(!operator_token_matches(Some(configured), Some(prefix)));
        // One extra byte is refused by the length check.
        assert!(!operator_token_matches(Some(configured), Some(&format!("{configured}x"))));
    }

    #[test]
    fn a_short_token_is_a_configuration_error() {
        assert!(validate_operator_token("short").is_err());
        assert!(validate_operator_token(&"x".repeat(MIN_OPERATOR_TOKEN_CHARS - 1)).is_err());
        assert!(validate_operator_token(&"x".repeat(MIN_OPERATOR_TOKEN_CHARS)).is_ok());
        assert!(validate_operator_token("a-token-that-is-long-enough-to-be-a-secret").is_ok());
    }

    // --- registry and catalog stay consistent ---------------------------------------------------

    /// A catalog row as registration leaves it: `record_only`, nothing linked.
    fn catalog_row(store: &GamesStore) {
        let guard = store.lock().unwrap();
        guard
            .execute(
                "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme,
                    status, created_by, created_at, updated_at)
                 VALUES (?1, 1, 'A Game', '', 'record_only', 'active', ?2, 1, 1)",
                params![GAME, OWNER],
            )
            .unwrap();
    }

    fn scheme(store: &GamesStore) -> (String, Option<String>) {
        let game = store.catalog_game(GAME).unwrap().expect("the game row exists");
        (game.validation_scheme.clone(), game.adapter_ref.clone())
    }

    #[test]
    fn approval_promotes_the_game_and_revocation_puts_it_back() {
        let store = store();
        catalog_row(&store);
        assert_eq!(scheme(&store), ("record_only".to_string(), None));

        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        // Submission alone changes nothing about the game: proposing a judge is not appointing one.
        assert_eq!(scheme(&store), ("record_only".to_string(), None));

        store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();
        assert_eq!(
            scheme(&store),
            ("verified_adapter".to_string(), Some(hex::encode(sha3(module())))),
            "approval promotes the game and files the module's identity, which is the value `reserve_in` compares"
        );

        store.verifier_revoke(&submitted.verifier_id, "the module mis-scores ties", 1_764_000_200).unwrap();
        assert_eq!(
            scheme(&store),
            ("record_only".to_string(), None),
            "with nothing approved left, the game goes back to record-only"
        );
    }

    /// The column `pools::reserve_in` reads is the **judge's** identity, not the registry row's id.
    ///
    /// `reserve_in` refuses a reservation unless `adapter_ref == hex(validated.module_hash)`. Filing the
    /// verifier's id here instead — which this code once did — leaves an approved, promoted game answering
    /// `NotVerified` for every result it will ever judge, so the approval would look done and pay nothing.
    #[test]
    fn approval_files_the_modules_identity_that_a_reservation_presents() {
        let store = store();
        catalog_row(&store);
        let submitted = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        store.verifier_approve(&submitted.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();

        let (scheme, adapter_ref) = scheme(&store);
        assert_eq!(scheme, "verified_adapter");
        assert_eq!(
            adapter_ref.as_deref(),
            Some(hex::encode(sha3(module())).as_str()),
            "the stored identity is the one a reservation compares against"
        );
        assert_ne!(
            adapter_ref.as_deref(),
            Some(submitted.verifier_id.as_str()),
            "the verifier's id is the registry's row, not the judge's identity"
        );
    }

    /// A second catalog row, as the owner's own registration would create it.
    fn catalog_row_named(store: &GamesStore, game_id: &str, chain_id: u32, name: &str) {
        let guard = store.lock().unwrap();
        guard
            .execute(
                "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme,
                    status, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '', 'record_only', 'active', ?4, 1, 1)",
                params![game_id, i64::from(chain_id), name, OWNER],
            )
            .unwrap();
    }

    const LISTING: &str = "3ad5f0381149fa50cf608fa87c4e5b48";
    const RUNTIME: &str = "530bc94d06453de7d659cf0c5ca53487";

    /// A linked listing and runtime are one game for every lookup, and an approval writes both rows at once.
    ///
    /// The submission is filed under the **listing**, exactly as the portal filed the real one. Nothing rewrites
    /// it: the link is what lets the runtime find it, and what makes revocation put both rows back.
    #[test]
    fn a_linked_listing_and_runtime_are_one_game_for_every_lookup() {
        let store = store();
        catalog_row_named(&store, LISTING, 3, "UltraChess");
        catalog_row_named(&store, RUNTIME, 3, "Ultra Chess");

        let mut filed = submission(1, module());
        filed.game_id = LISTING.to_string();
        let filed = store.verifier_submit(&filed, 1_764_000_000).unwrap();

        // Before the link exists nothing resolves: no name is matched, nothing is guessed.
        assert!(store.approved_verifier_for(RUNTIME).unwrap().is_none());
        assert!(store.verifier_versions(RUNTIME).unwrap().is_empty());

        store
            .link_identity(LISTING, RUNTIME, 3, OWNER, 1_764_000_050, Some("the owner's listing"))
            .unwrap();
        assert_eq!(store.identity_group(RUNTIME).unwrap().runtime, RUNTIME);
        assert_eq!(store.identity_group(LISTING).unwrap().runtime, RUNTIME);
        assert_eq!(store.verifier_versions(RUNTIME).unwrap().len(), 1);
        assert_eq!(store.verifier_versions(LISTING).unwrap().len(), 1);

        store.verifier_approve(&filed.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();
        assert!(
            store.approved_verifier_for(RUNTIME).unwrap().is_some(),
            "the runtime finds the submission through the link"
        );

        // Both rows, one identity: the judge's hash, never the verifier's id.
        let identity = hex::encode(sha3(module()));
        for id in [RUNTIME, LISTING] {
            let row = store.catalog_game(id).unwrap().expect("the row exists");
            assert_eq!(row.validation_scheme, "verified_adapter", "{id}");
            assert_eq!(row.adapter_ref.as_deref(), Some(identity.as_str()), "{id}");
        }

        // Revoking the last approved version returns both rows, and the submission stays on record.
        store.verifier_revoke(&filed.verifier_id, "superseded", 1_764_000_200).unwrap();
        for id in [RUNTIME, LISTING] {
            let row = store.catalog_game(id).unwrap().expect("the row exists");
            assert_eq!(row.validation_scheme, "record_only", "{id}");
            assert_eq!(row.adapter_ref, None, "{id}");
        }
        assert_eq!(
            store.verifier(&filed.verifier_id).unwrap().unwrap().status,
            VerifierStatus::Revoked,
            "the row is history, not erased"
        );
    }

    /// One of two rows is a half-promoted game: the approval is refused and rolled back whole.
    #[test]
    fn an_approval_rolls_back_when_only_one_of_the_two_rows_is_there() {
        let store = store();
        catalog_row_named(&store, LISTING, 3, "UltraChess");
        catalog_row_named(&store, RUNTIME, 3, "Ultra Chess");
        let mut filed = submission(1, module());
        filed.game_id = LISTING.to_string();
        let filed = store.verifier_submit(&filed, 1_764_000_000).unwrap();
        store.link_identity(LISTING, RUNTIME, 3, OWNER, 1_764_000_050, None).unwrap();

        // The listing's row disappears after the link was made — a restore, or an out-of-band delete.
        {
            let guard = store.lock().unwrap();
            guard
                .execute("DELETE FROM platform_games WHERE game_id = ?1", params![LISTING])
                .unwrap();
        }

        assert!(
            store.verifier_approve(&filed.verifier_id, module(), OPERATOR, 1_764_000_100).is_err(),
            "a promotion that reached one of two rows must not report success"
        );
        let runtime = store.catalog_game(RUNTIME).unwrap().expect("the row exists");
        assert_eq!(runtime.validation_scheme, "record_only", "the survivor is untouched");
        assert_eq!(
            store.verifier(&filed.verifier_id).unwrap().unwrap().status,
            VerifierStatus::Submitted,
            "and the approval was rolled back, not half applied"
        );
    }

    /// Two approved rows claiming one version cannot be ordered, so the group refuses instead of picking.
    #[test]
    fn two_approved_verifiers_claiming_one_version_refuse_rather_than_pick() {
        let store = store();
        catalog_row_named(&store, LISTING, 3, "UltraChess");
        catalog_row_named(&store, RUNTIME, 3, "Ultra Chess");
        store.link_identity(LISTING, RUNTIME, 3, OWNER, 1_764_000_050, None).unwrap();

        let mut filed = submission(1, module());
        filed.game_id = LISTING.to_string();
        let filed = store.verifier_submit(&filed, 1_764_000_000).unwrap();
        store.verifier_approve(&filed.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();

        let mut second = submission(2, module());
        second.game_id = RUNTIME.to_string();
        let second = store.verifier_submit(&second, 1_764_000_001).unwrap();
        store.verifier_approve(&second.verifier_id, module(), OPERATOR, 1_764_000_101).unwrap();
        // Manufactured out of band: the service cannot itself approve two rows at one version.
        {
            let guard = store.lock().unwrap();
            guard
                .execute(
                    "UPDATE verifier_registry SET version = 1 WHERE verifier_id = ?1",
                    params![second.verifier_id],
                )
                .unwrap();
        }

        assert!(
            store.approved_verifier_for(RUNTIME).is_err(),
            "two rows at one version is an answer nobody can order"
        );
    }

    /// The store, not only the route above it, refuses every pair but Ultra Chess's.
    #[test]
    fn the_store_refuses_any_identity_link_but_the_chess_one() {
        let store = store();
        catalog_row_named(&store, LISTING, 3, "UltraChess");
        catalog_row_named(&store, RUNTIME, 3, "Ultra Chess");
        // A different pair, with both rows present and on the right chain, is still not a link this build makes.
        catalog_row_named(&store, "5".repeat(32).as_str(), 3, "Another Game");
        assert!(store.link_identity("5".repeat(32).as_str(), RUNTIME, 3, OWNER, 1, None).is_err());
        assert!(store.link_identity(LISTING, "5".repeat(32).as_str(), 3, OWNER, 1, None).is_err());
        assert!(store.link_identity(LISTING, RUNTIME, 1, OWNER, 1, None).is_err());
        assert!(store.identity_links().unwrap().is_empty(), "a refusal writes nothing");

        // And the chess pair itself is the one it accepts.
        match store.link_identity(LISTING, RUNTIME, 3, OWNER, 1, None) {
            Ok(true) => {}
            other => panic!("the chess pair must be accepted and written: {other:?}"),
        }
    }

    /// A link that cannot be true is refused before anything is written, and the table is left as it was.
    #[test]
    fn a_link_that_cannot_be_true_is_refused_and_writes_nothing() {
        let store = store();
        catalog_row_named(&store, LISTING, 3, "UltraChess");
        catalog_row_named(&store, RUNTIME, 3, "Ultra Chess");
        store.link_identity(LISTING, RUNTIME, 3, OWNER, 1_764_000_050, None).unwrap();
        let expected = vec![(LISTING.to_string(), RUNTIME.to_string())];
        assert_eq!(store.identity_links().unwrap(), expected);

        // A second listing for the same runtime is refused; the identical link repeated is answered, not written.
        assert!(store.link_identity("1".repeat(32).as_str(), RUNTIME, 3, OWNER, 1, None).is_err());
        match store.link_identity(LISTING, RUNTIME, 3, OWNER, 1, None) {
            Ok(false) => {}
            other => panic!("a replayed link must answer Ok(false), not a second row: {other:?}"),
        }
        // The wrong chain, a row that does not exist, and an id that is not an identity at all.
        assert!(store.link_identity(LISTING, RUNTIME, 1, OWNER, 1, None).is_err());
        assert!(store.link_identity("2".repeat(32).as_str(), RUNTIME, 3, OWNER, 1, None).is_err());
        assert!(store.link_identity("listing", RUNTIME, 3, OWNER, 1, None).is_err());

        assert_eq!(store.identity_links().unwrap(), expected, "a refusal writes nothing");
    }

    #[test]
    fn revoking_an_older_version_leaves_a_newer_approved_one_in_charge() {
        let store = store();
        catalog_row(&store);
        let one = store.verifier_submit(&submission(1, module()), 1_764_000_000).unwrap();
        let two = store.verifier_submit(&submission(2, module()), 1_764_000_001).unwrap();
        store.verifier_approve(&one.verifier_id, module(), OPERATOR, 1_764_000_100).unwrap();
        store.verifier_approve(&two.verifier_id, module(), OPERATOR, 1_764_000_110).unwrap();
        assert_eq!(
            scheme(&store).1,
            Some(hex::encode(sha3(module()))),
            "the newer approved version is in charge, and the column holds the module's identity"
        );

        // Revoking the older one must not unpublish a game the newer one still judges.
        store.verifier_revoke(&one.verifier_id, "superseded", 1_764_000_200).unwrap();
        assert_eq!(scheme(&store).1, Some(hex::encode(sha3(module()))));
        assert_eq!(scheme(&store).0, "verified_adapter");

        // And revoking the last one does return the game to record-only.
        store.verifier_revoke(&two.verifier_id, "no replacement", 1_764_000_300).unwrap();
        assert_eq!(scheme(&store).0, "record_only");
    }

    // --- the signed submission ------------------------------------------------------------------

    /// Owned copies of the canonical fields, so a test can change exactly one of them.
    #[derive(Clone)]
    struct Base {
        game: String,
        chain: u32,
        version: u32,
        module: [u8; 32],
        abi: u32,
        class: VerifierClass,
        input: String,
        output: String,
        limits: Limits,
        vectors: [u8; 32],
        nonce: String,
        timestamp: u64,
    }

    impl Base {
        fn new() -> Base {
            Base {
                game: GAME.to_string(),
                chain: 1,
                version: 1,
                module: sha3(module()),
                abi: 1,
                class: VerifierClass::Replay,
                input: "result/v1".into(),
                output: "judgement/v1".into(),
                limits: Limits { fuel: 10_000_000, memory_pages: 64, max_input_bytes: 4096, max_run_ms: 2_000 },
                vectors: sha3(b"the published vectors"),
                nonce: "00000000000000000000000000000001".into(),
                timestamp: 1_764_000_000,
            }
        }

        fn fields(&self) -> SignedSubmission<'_> {
            SignedSubmission {
                action: ACTION_SUBMIT,
                game_id: &self.game,
                chain_id: self.chain,
                version: self.version,
                module_hash: &self.module,
                abi_version: self.abi,
                class: self.class,
                input_schema: &self.input,
                output_schema: &self.output,
                limits: self.limits,
                test_vectors_hash: &self.vectors,
                nonce: &self.nonce,
                timestamp: self.timestamp,
            }
        }
    }

    #[test]
    fn the_digest_is_deterministic_and_domain_separated() {
        let base = Base::new();
        assert_eq!(submit_digest(&base.fields()), submit_digest(&base.fields()), "the same fields, the same digest");
        // A proof for one action is not a proof for another, even with every field identical.
        let mut other = base.fields();
        other.action = "approve";
        assert_ne!(submit_digest(&base.fields()), submit_digest(&other));
        // And it is not the catalog's domain: a digest of the same fields under another separator differs.
        assert_ne!(submit_digest(&base.fields()), sha3(PROOF_DOMAIN.as_bytes()));
    }

    /// A known-answer test for the digest an owner is asked to sign.
    ///
    /// The values were produced by a separate implementation written from the documented layout above (domain
    /// separator, `u32le` lengths, `u32le`/`u64le` integers, the field order literally as written), not by
    /// calling this function. Two implementations agreeing on the same fields is the only way to know that
    /// what an owner signs is what the service recomputes — the one mistake here would be silent and would
    /// look exactly like a bad key.
    ///
    /// The fields are the prepared Grid verifier payload. Two timestamps are pinned because the digest is a
    /// function of the timestamp and a proof is only valid for [`PROOF_WINDOW_SECONDS`]: the value an owner
    /// signs must be recomputed at the moment they sign it, and this shows that it changes when they do.
    #[test]
    fn the_prepared_grid_payload_digest_agrees_with_an_independent_implementation() {
        let module_hash: [u8; 32] = hex::decode(
            "049712d00a2db8d5a4c33888f7fae8aa74dbe9fa821d665c051bf5726c3dabe8",
        )
        .unwrap()
        .try_into()
        .unwrap();
        // The commitment to the four published vectors, recomputed by `tools/ultragrid_reference.py
        // --vectors` after the module moved to payload v2. The vectors themselves are v2 payloads, so
        // this commitment could not stay where it was.
        let vectors_hash: [u8; 32] = hex::decode(
            "b3a9fd2557e4ce51a1c532b2bae8e7470bcb4804652d6849954572c2a9eb4c5b",
        )
        .unwrap()
        .try_into()
        .unwrap();
        let fields = |timestamp: u64| SignedSubmission {
            action: ACTION_SUBMIT,
            game_id: "7a358592d71c98b2d4682f4fda79ebbe",
            chain_id: 1,
            version: 1,
            module_hash: &module_hash,
            abi_version: 1,
            class: VerifierClass::Replay,
            input_schema: "result/v1",
            output_schema: "judgement/v1",
            limits: Limits { fuel: 5_000_000, memory_pages: 16, max_input_bytes: 4_096, max_run_ms: 100 },
            test_vectors_hash: &vectors_hash,
            nonce: "46252d982e3c45ba88f7b8ec51c72b00",
            timestamp,
        };
        assert_eq!(
            hex::encode(submit_digest(&fields(1_795_962_336))),
            "59247dc85671746facd0ecda7a7c2c7e4bac52e02802317eb05ad26d67b35280",
            "the digest for the payload's original timestamp"
        );
        assert_eq!(
            hex::encode(submit_digest(&fields(1_795_966_633))),
            "42bc58228ce2b0a2c1732fc3b31dfa5812d3da0b3d4469ab081c730749df71d7",
            "the digest for the refreshed timestamp"
        );
        assert_ne!(
            submit_digest(&fields(1_795_962_336)),
            submit_digest(&fields(1_795_966_633)),
            "the timestamp is signed, so refreshing it must change what is signed"
        );
    }

    #[test]
    fn changing_any_signed_field_invalidates_the_signature() {
        let keypair = QuantumKeyPair::generate();
        let base = Base::new();
        let signature = hex::encode(keypair.sign(&submit_digest(&base.fields())));
        let public_key = hex::encode(&keypair.public_key);

        // The control: the untouched submission verifies, and resolves to the signer's address.
        let signer = verify_submission_proof(&base.fields(), &public_key, &signature, base.timestamp).unwrap();
        assert_eq!(signer, keypair.address());

        // Every field the approval would depend on, changed one at a time. A signature that covered only the
        // game, chain, version and hash would pass several of these — which is exactly why they are all in.
        type Mutation = (&'static str, Box<dyn Fn(&mut Base)>);
        let mutations: Vec<Mutation> = vec![
            ("game_id", Box::new(|b: &mut Base| b.game = "fedcba9876543210fedcba9876543210".into())),
            ("chain_id", Box::new(|b: &mut Base| b.chain = 2)),
            ("version", Box::new(|b: &mut Base| b.version = 2)),
            ("module_hash", Box::new(|b: &mut Base| b.module = sha3(b"a different module"))),
            ("abi_version", Box::new(|b: &mut Base| b.abi = 2)),
            ("verifier_class", Box::new(|b: &mut Base| b.class = VerifierClass::EventState)),
            ("input_schema", Box::new(|b: &mut Base| b.input = "result/v2".into())),
            ("output_schema", Box::new(|b: &mut Base| b.output = "judgement/v2".into())),
            ("fuel", Box::new(|b: &mut Base| b.limits.fuel += 1)),
            ("memory_pages", Box::new(|b: &mut Base| b.limits.memory_pages += 1)),
            ("max_input_bytes", Box::new(|b: &mut Base| b.limits.max_input_bytes += 1)),
            ("max_run_ms", Box::new(|b: &mut Base| b.limits.max_run_ms += 1)),
            ("test_vectors_hash", Box::new(|b: &mut Base| b.vectors = sha3(b"a different vector set"))),
            ("nonce", Box::new(|b: &mut Base| b.nonce = "00000000000000000000000000000002".into())),
            ("timestamp", Box::new(|b: &mut Base| b.timestamp += 1)),
        ];
        for (field, mutate) in mutations {
            let mut changed = base.clone();
            mutate(&mut changed);
            assert_ne!(
                submit_digest(&changed.fields()),
                submit_digest(&base.fields()),
                "{field} must change the digest"
            );
            assert!(
                verify_submission_proof(&changed.fields(), &public_key, &signature, changed.timestamp).is_err(),
                "{field}: the original signature must not verify once {field} is changed"
            );
        }
    }

    #[test]
    fn a_proof_outside_the_window_or_from_another_key_is_refused() {
        let keypair = QuantumKeyPair::generate();
        let other = QuantumKeyPair::generate();
        let base = Base::new();
        let signature = hex::encode(keypair.sign(&submit_digest(&base.fields())));

        // Stale and future proofs are both refused.
        for now in [base.timestamp + PROOF_WINDOW_SECONDS + 1, base.timestamp - PROOF_WINDOW_SECONDS - 1] {
            assert_eq!(
                verify_submission_proof(&base.fields(), &hex::encode(&keypair.public_key), &signature, now),
                Err(VerifierError::BadProof)
            );
        }
        // A signature by someone else proves nothing about the address the request names.
        assert_eq!(
            verify_submission_proof(&base.fields(), &hex::encode(&other.public_key), &signature, base.timestamp),
            Err(VerifierError::BadProof)
        );
        // And a signature that is not hex, or is empty, is the same answer.
        for bad in ["", "not-hex"] {
            assert_eq!(
                verify_submission_proof(&base.fields(), &hex::encode(&keypair.public_key), bad, base.timestamp),
                Err(VerifierError::BadProof)
            );
        }
    }

    #[test]
    fn the_encoding_cannot_be_rearranged_into_the_same_bytes() {
        // Without length prefixes, "ab"+"c" and "a"+"bc" would hash identically. The canonical form prefixes
        // every variable-length field, so a signature over one submission can never be read as another.
        let mut one = Base::new();
        one.input = "result/v1".into();
        one.output = "judgement/v1".into();
        let mut two = Base::new();
        two.input = "result/v1judgement/v1".into();
        two.output = String::new();
        assert_ne!(submit_digest(&one.fields()), submit_digest(&two.fields()));

        // The same argument for the class and nonce, which sit in the same stream.
        let mut three = Base::new();
        three.input = String::new();
        three.output = "result/v1".into();
        assert_ne!(submit_digest(&one.fields()), submit_digest(&three.fields()));
    }
}

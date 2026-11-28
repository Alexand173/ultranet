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

use super::store::{GamesStore, StoreError};
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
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

pub const CLASS_REPLAY: &str = "replay";
pub const CLASS_EVENT_STATE: &str = "event_state";
pub const CLASS_INDEPENDENT_EXECUTION: &str = "independent_execution";

/// The longest schema identifier accepted. A schema is a *name* — `result/v1`, `event-batch/v2` — not a
/// document: the document lives with the verifier's own source, and a name that can grow without bound is a
/// name nobody can compare.
pub const MAX_SCHEMA_CHARS: usize = 64;
/// The most vectors one submission may publish. Bounded so approval cannot be made slow by volume.
pub const MAX_TEST_VECTORS: usize = 64;

/// Which *kind* of evidence a verifier consumes. Recorded, not inferred: two verifiers with the same class
/// and different schemas are still different contracts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verifier {
    pub verifier_id: String,
    pub game_id: String,
    pub chain_id: u32,
    pub version: u32,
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
    /// The approver is the submitter.
    SelfApproval,
    /// The row is not in a state where the requested transition is meaningful.
    WrongStatus { found: VerifierStatus, wanted: VerifierStatus },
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
            VerifierError::SelfApproval => {
                write!(formatter, "a verifier's submitter cannot approve it")
            }
            VerifierError::WrongStatus { found, wanted } => write!(
                formatter,
                "a verifier that is {} cannot become {}",
                found.as_str(),
                wanted.as_str()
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

impl GamesStore {
    /// Record a submission. Never approves it: the status is `submitted` and nothing else.
    pub fn verifier_submit(&self, submission: &Submission, now: u64) -> Result<Verifier, VerifierError> {
        validate_submission(submission)?;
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
                "INSERT INTO verifier_test_vectors (verifier_id, name, input_hash, expected_output_hash)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, vector.name, &vector.input_hash[..], &vector.expected_output_hash[..]],
            )?;
        }
        tx.commit()?;
        drop(guard);
        self.verifier(&id)?.ok_or(VerifierError::NotFound)
    }

    pub fn verifier(&self, verifier_id: &str) -> Result<Option<Verifier>, VerifierError> {
        let guard = self.lock()?;
        let row = guard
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

    pub fn verifier_versions(&self, game_id: &str) -> Result<Vec<Verifier>, VerifierError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COLUMNS} FROM verifier_registry WHERE game_id = ?1 ORDER BY version"
        ))?;
        let rows = statement.query_map(params![game_id], |row| Ok(decode(row)))?;
        let mut verifiers = Vec::new();
        for row in rows {
            verifiers.push(row??);
        }
        Ok(verifiers)
    }

    pub fn verifier_vectors(&self, verifier_id: &str) -> Result<Vec<TestVector>, VerifierError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT name, input_hash, expected_output_hash FROM verifier_test_vectors
             WHERE verifier_id = ?1 ORDER BY name",
        )?;
        let rows = statement.query_map(params![verifier_id], |row| {
            let name: String = row.get(0)?;
            let input: Vec<u8> = row.get(1)?;
            let output: Vec<u8> = row.get(2)?;
            Ok((name, input, output))
        })?;
        let mut vectors = Vec::new();
        for row in rows {
            let (name, input, output) = row?;
            vectors.push(TestVector {
                name,
                input_hash: blob32(input, "vector input hash")?,
                expected_output_hash: blob32(output, "vector output hash")?,
            });
        }
        Ok(vectors)
    }

    /// The verifier that may judge this game's results right now: the highest approved version, or none.
    ///
    /// "Highest approved" rather than "latest submitted": a newer submission awaiting review must not
    /// silently displace the version that is actually approved.
    pub fn approved_verifier_for(&self, game_id: &str) -> Result<Option<Verifier>, VerifierError> {
        let guard = self.lock()?;
        let row = guard
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM verifier_registry
                     WHERE game_id = ?1 AND status = 'approved'
                     ORDER BY version DESC LIMIT 1"
                ),
                params![game_id],
                |row| Ok(decode(row)),
            )
            .optional()?;
        match row {
            Some(decoded) => Ok(Some(decoded?)),
            None => Ok(None),
        }
    }

    /// Approve a version, given the module's actual bytes.
    ///
    /// The bytes are required, not optional: this is the only place that can establish that the hash in the
    /// registry names a module the service can run, and an approval without that is a claim.
    pub fn verifier_approve(
        &self,
        verifier_id: &str,
        module: &[u8],
        approved_by: &str,
        now: u64,
    ) -> Result<Verifier, VerifierError> {
        let existing = self.verifier(verifier_id)?.ok_or(VerifierError::NotFound)?;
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
        if self.verifier_vectors(verifier_id)?.is_empty() {
            return Err(VerifierError::NoTestVectors);
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE verifier_registry SET status = 'approved', approved_by = ?2, approved_at = ?3, updated_at = ?3
             WHERE verifier_id = ?1 AND status = 'submitted'",
            params![verifier_id, approved_by, i64::try_from(now).unwrap_or(i64::MAX)],
        )?;
        if changed != 1 {
            return Err(VerifierError::WrongStatus {
                found: VerifierStatus::Submitted,
                wanted: VerifierStatus::Approved,
            });
        }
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
        tx.execute(
            "UPDATE verifier_registry SET status = 'revoked', revoked_at = ?2, revoked_reason = ?3,
                updated_at = ?2
             WHERE verifier_id = ?1 AND status = 'approved'",
            params![verifier_id, i64::try_from(now).unwrap_or(i64::MAX), reason.trim()],
        )?;
        tx.commit()?;
        drop(guard);
        self.verifier(verifier_id)?.ok_or(VerifierError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const GAME: &str = "0123456789abcdef0123456789abcdef";
    const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OPERATOR: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const MODULE: &[u8] = b"\x00asm\x01\x00\x00\x00 the only module the registry may approve";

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
            limits: Limits { fuel: 10_000_000, memory_pages: 64, max_input_bytes: 4096, max_run_ms: 2_000 },
            submitted_by: OWNER.to_string(),
            vectors: vec![TestVector {
                name: "a-win".into(),
                input_hash: sha3(b"input"),
                expected_output_hash: sha3(b"output"),
            }],
        }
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
            let mut bad = submission(1, MODULE);
            mutate(&mut bad);
            let error = store.verifier_submit(&bad, 1_764_000_000).expect_err(field);
            assert!(matches!(error, VerifierError::Invalid(_)), "{field}: {error:?}");
        }

        // A submission with no vectors is refused at validation, and one with duplicates by name too.
        let mut no_vectors = submission(2, MODULE);
        no_vectors.vectors.clear();
        assert!(store.verifier_submit(&no_vectors, 1_764_000_000).is_err());

        let mut duplicates = submission(3, MODULE);
        duplicates.vectors.push(duplicates.vectors[0].clone());
        assert!(store.verifier_submit(&duplicates, 1_764_000_000).is_err());

        // Nothing above left a row behind.
        assert!(store.verifier_versions(GAME).unwrap().is_empty());
    }

    #[test]
    fn submission_is_not_approval_and_the_submitter_cannot_approve() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
        assert_eq!(submitted.status, VerifierStatus::Submitted);
        assert_eq!(submitted.approved_by, None);
        // Not approved, so it authorises nothing yet.
        assert!(store.approved_verifier_for(GAME).unwrap().is_none());

        let error = store
            .verifier_approve(&submitted.verifier_id, MODULE, OWNER, 1_764_000_100)
            .expect_err("a submitter must not approve their own verifier");
        assert_eq!(error, VerifierError::SelfApproval);

        let approved = store
            .verifier_approve(&submitted.verifier_id, MODULE, OPERATOR, 1_764_000_200)
            .unwrap();
        assert_eq!(approved.status, VerifierStatus::Approved);
        assert_eq!(approved.approved_by.as_deref(), Some(OPERATOR));
        assert_eq!(approved.approved_at, Some(1_764_000_200));
    }

    #[test]
    fn only_the_bytes_that_were_submitted_can_be_approved() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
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
        let submitted = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
        // Simulate a row whose vectors were never written: approval must refuse rather than trust the
        // submission's own claim that it published some.
        {
            let guard = store.lock().unwrap();
            guard.execute("DELETE FROM verifier_test_vectors WHERE verifier_id = ?1", params![submitted.verifier_id]).unwrap();
        }
        let error = store
            .verifier_approve(&submitted.verifier_id, MODULE, OPERATOR, 1_764_000_100)
            .expect_err("no vectors, no approval");
        assert_eq!(error, VerifierError::NoTestVectors);
    }

    #[test]
    fn a_version_is_unique_and_a_new_one_is_a_new_row() {
        let store = store();
        let first = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
        assert_eq!(
            store.verifier_submit(&submission(1, MODULE), 1_764_000_001).unwrap_err(),
            VerifierError::AlreadyExists
        );
        let second = store.verifier_submit(&submission(2, MODULE), 1_764_000_002).unwrap();
        assert_ne!(first.verifier_id, second.verifier_id);
        assert_eq!(store.verifier_versions(GAME).unwrap().len(), 2);
    }

    #[test]
    fn the_highest_approved_version_is_the_one_that_judges() {
        let store = store();
        let one = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
        let two = store.verifier_submit(&submission(2, MODULE), 1_764_000_001).unwrap();
        store.verifier_approve(&one.verifier_id, MODULE, OPERATOR, 1_764_000_100).unwrap();
        // A newer submission awaiting review must not displace the approved one.
        let judging = store.approved_verifier_for(GAME).unwrap().unwrap();
        assert_eq!(judging.version, 1);

        store.verifier_approve(&two.verifier_id, MODULE, OPERATOR, 1_764_000_200).unwrap();
        assert_eq!(store.approved_verifier_for(GAME).unwrap().unwrap().version, 2);
    }

    #[test]
    fn a_revoked_verifier_stops_authorising_and_stays_on_record() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
        store.verifier_approve(&submitted.verifier_id, MODULE, OPERATOR, 1_764_000_100).unwrap();
        let hash = submission(1, MODULE).module_hash;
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
            store.verifier_approve(&submitted.verifier_id, MODULE, OPERATOR, 1_764_000_400),
            Err(VerifierError::WrongStatus { .. })
        ));
    }

    #[test]
    fn a_different_module_or_version_never_authorises() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
        let approved = store.verifier_approve(&submitted.verifier_id, MODULE, OPERATOR, 1_764_000_100).unwrap();
        let right = sha3(MODULE);
        let wrong = sha3(b"some other module");
        assert!(approved.authorises(GAME, &right, 1));
        assert!(!approved.authorises(GAME, &wrong, 1), "a different module hash must not authorise");
        assert!(!approved.authorises(GAME, &right, 2), "a different version must not authorise");
        assert!(!approved.authorises("fedcba9876543210fedcba9876543210", &right, 1), "another game must not authorise");
    }

    #[test]
    fn the_vector_commitment_names_what_was_published() {
        let store = store();
        let submitted = store.verifier_submit(&submission(1, MODULE), 1_764_000_000).unwrap();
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
}

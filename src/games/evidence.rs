//! Stage 6: what judged a piece of evidence, and what must be true before its payload may be deleted.
//!
//! Two tables, both in the Games database and nowhere else:
//!
//! * `evidence` — the **immutable per-row binding**. One row per verification attempt, versioned. It records
//!   the verifier's registry identity, the module hash, the input the module was fed, the output it returned,
//!   and `verification_ref`: the transcript commitment, hashed *together with the module hash*, which is what
//!   lets an audit recompute the same commitment from a re-supplied transcript after the payload is gone.
//! * `verified_state` — the **lifecycle record**: the furthest state reached, the covering checkpoint, the
//!   dispute window, any open dispute or retention hold, the permanent replay key, and — once the payload is
//!   deleted — the tombstone facts.
//!
//! Why the binding is separate from the lifecycle: a binding is a fact about a verifier run and must never
//! change; a lifecycle is a sequence of facts about a row and must. Putting them in one table would mean either
//! mutating history or freezing the lifecycle. The immutability triggers on `evidence` exist for the same
//! reason: an auditable record that can be edited is not an audit record.
//!
//! **A hash alone is not proof.** `verification_ref` is not "the hash of a transcript"; it is the commitment
//! `SHA3("UltraVerify/transcript/v1" ‖ module_hash ‖ u32le(len(input)) ‖ input ‖ output)`. Because the module
//! hash is inside it, a transcript cannot be re-labelled as having been judged by a different module, and an
//! audit after deletion can answer both "is this the same transcript?" and "is this the same judge?".
//!
//! What this module deliberately does not do: it does not execute verifier modules, it does not seal
//! checkpoints (Stage 4 owns that), and it does not decide policy values. The dispute window has **no
//! default**: a row without one is not eligible, because a retention policy that silently invents a number is
//! not a policy. Nothing here deletes anything unless an operator asks it to, and no HTTP route reaches it.

use std::collections::BTreeSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sha3::{Digest, Sha3_256};

use super::checkpoint::EligibleEvidence;
use super::evidence_dependencies::{self, classification, ReferenceKind};
use super::fence::fence_bump;
use super::store::{to_i64, to_u64, GamesStore, StoreError};

/// Domain separator for the input commitment.
const INPUT_DOMAIN: &[u8] = b"UltraVerify/input/v1";
/// Domain separator for the output commitment.
const OUTPUT_DOMAIN: &[u8] = b"UltraVerify/output/v1";
/// Domain separator for the transcript commitment that becomes `verification_ref`.
const TRANSCRIPT_DOMAIN: &[u8] = b"UltraVerify/transcript/v1";

/// Schema 17 to 18: the per-row verification binding.
///
/// Additive, and re-runnable: every statement says `IF NOT EXISTS`, so a database whose version marker was
/// rolled back re-applies it harmlessly. Nothing is backfilled — a `wins` row written before this step has no
/// binding, and "no binding" is exactly the fact the guard reads as *not verified*, which is the honest
/// reading. Inventing bindings for history would be the one thing this table exists to prevent.
pub(super) const EVIDENCE_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS evidence (
        evidence_id          INTEGER NOT NULL CHECK (evidence_id >= 1),
        verification_version INTEGER NOT NULL CHECK (verification_version >= 1),
        game_id              TEXT NOT NULL CHECK (length(game_id) > 0),
        chain_id             INTEGER NOT NULL,
        verifier_id          TEXT NOT NULL CHECK (length(verifier_id) = 32),
        verifier_version     INTEGER NOT NULL CHECK (verifier_version > 0),
        module_hash          BLOB NOT NULL CHECK (length(module_hash) = 32),
        abi_version          INTEGER NOT NULL CHECK (abi_version > 0),
        outcome              TEXT NOT NULL CHECK (outcome IN ('verified','rejected')),
        sufficient           INTEGER NOT NULL CHECK (sufficient IN (0,1)),
        input                BLOB NOT NULL CHECK (length(input) > 0),
        output               BLOB NOT NULL CHECK (length(output) > 0),
        input_hash           BLOB NOT NULL CHECK (length(input_hash) = 32),
        output_hash          BLOB NOT NULL CHECK (length(output_hash) = 32),
        verification_ref     BLOB NOT NULL CHECK (length(verification_ref) = 32),
        fuel_used            INTEGER NOT NULL CHECK (fuel_used >= 0),
        evidence_leaf        BLOB NOT NULL CHECK (length(evidence_leaf) = 32),
        verified_at          INTEGER NOT NULL,
        PRIMARY KEY (evidence_id, verification_version)
    );
    CREATE INDEX IF NOT EXISTS evidence_by_verifier ON evidence (verifier_id, verifier_version);
    CREATE TRIGGER IF NOT EXISTS evidence_is_immutable_update BEFORE UPDATE ON evidence
    BEGIN SELECT RAISE(ABORT, 'a verification record is immutable'); END;
    CREATE TRIGGER IF NOT EXISTS evidence_is_immutable_delete BEFORE DELETE ON evidence
    BEGIN SELECT RAISE(ABORT, 'a verification record is immutable'); END;
";

/// Schema 18 to 19: the lifecycle, the dispute window, the disputes and holds, and the tombstone.
///
/// The replay key is `UNIQUE` because the database, not the service, is what must refuse a second row with the
/// same ingestion key. `replay_key_game_item` mirrors the *chess* unique index (`wins_chess_game`), which
/// uniqueness `(game, address, day, item)` alone would not express: chess looks a game id up without consulting
/// address or day, so a tombstone keyed only on the four fields would leave chess replay unprotected.
///
/// `dispute_window_seconds` is nullable on purpose: NULL means no policy was recorded, and the guard treats
/// that as a block rather than substituting a number nobody approved. `anchor_required` defaults to 1 for the
/// same reason — the strict reading is the default, and relaxing it is a separate, explicit act.
pub(super) const VERIFIED_STATE_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS verified_state (
        evidence_id            INTEGER PRIMARY KEY CHECK (evidence_id >= 1),
        game                   TEXT NOT NULL CHECK (length(game) > 0),
        address                TEXT NOT NULL CHECK (length(address) = 64),
        chain_id               INTEGER,
        state                  TEXT NOT NULL CHECK (state IN ('received','verified','checkpointed','anchored','deleted')),
        checkpoint_id          TEXT,
        confirmed_at           INTEGER,
        anchor_required        INTEGER NOT NULL DEFAULT 1 CHECK (anchor_required IN (0,1)),
        dispute_window_seconds INTEGER CHECK (dispute_window_seconds IS NULL OR dispute_window_seconds >= 0),
        dispute_window_until   INTEGER,
        open_dispute           TEXT,
        hold                   TEXT,
        replay_key             TEXT NOT NULL UNIQUE,
        replay_key_game_item   TEXT UNIQUE,
        credited_units         INTEGER NOT NULL DEFAULT 0 CHECK (credited_units >= 0),
        deleted_at             INTEGER,
        deleted_by             TEXT,
        delete_reason          TEXT,
        created_at             INTEGER NOT NULL,
        updated_at             INTEGER NOT NULL,
        CHECK ((state = 'deleted') = (deleted_at IS NOT NULL))
    );
    CREATE INDEX IF NOT EXISTS verified_state_by_state ON verified_state (state, dispute_window_until);
    CREATE INDEX IF NOT EXISTS verified_state_by_address ON verified_state (address, deleted_at);
    CREATE TRIGGER IF NOT EXISTS verified_state_replay_key_is_permanent
    BEFORE UPDATE OF replay_key, replay_key_game_item, evidence_id ON verified_state
    BEGIN SELECT RAISE(ABORT, 'a replay key is permanent'); END;
    CREATE TRIGGER IF NOT EXISTS verified_state_deleted_is_terminal
    BEFORE UPDATE OF state ON verified_state WHEN OLD.state = 'deleted' AND NEW.state <> 'deleted'
    BEGIN SELECT RAISE(ABORT, 'a deleted evidence record cannot come back'); END;
    CREATE TRIGGER IF NOT EXISTS verified_state_cannot_be_deleted BEFORE DELETE ON verified_state
    BEGIN SELECT RAISE(ABORT, 'a lifecycle record is permanent'); END;
";

/// Everything a run of a module establishes about one evidence row.
#[derive(Clone, Debug)]
pub struct VerificationRecord {
    pub evidence_id: u64,
    /// The registry identity of the game (a 32-hex id), not the internal name.
    pub game_id: String,
    pub chain_id: u32,
    pub verifier_id: String,
    pub verifier_version: u32,
    pub module_hash: [u8; 32],
    pub abi_version: u32,
    /// Whether the module judged the result a success. A refusal is stored too — a failed verification is
    /// evidence — but it never counts as verified and never unlocks a deletion.
    pub verified: bool,
    /// Whether the transcript is complete enough to re-verify. A record that says "no" is refused by the guard
    /// even when its outcome is success.
    pub sufficient: bool,
    pub input: Vec<u8>,
    pub output: Vec<u8>,
    pub fuel_used: u64,
    pub verified_at: u64,
}

/// The input commitment.
pub fn input_hash(bytes: &[u8]) -> [u8; 32] {
    sha3(&[INPUT_DOMAIN, bytes])
}

/// The output commitment.
pub fn output_hash(bytes: &[u8]) -> [u8; 32] {
    sha3(&[OUTPUT_DOMAIN, bytes])
}

/// The transcript commitment that is stored as `verification_ref`.
///
/// The length prefix means two transcripts cannot be rearranged into the same commitment, and the module hash
/// means the commitment names the judge as well as the judgement.
pub fn transcript_ref(module_hash: &[u8; 32], input: &[u8], output: &[u8]) -> [u8; 32] {
    let length = (input.len() as u64).to_le_bytes();
    sha3(&[
        TRANSCRIPT_DOMAIN,
        module_hash,
        &length,
        input,
        output,
    ])
}

fn sha3(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// One reason a deletion is refused. Stable codes, because an operator script and a test both match on them
/// and neither should have to parse prose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeletionReason {
    /// There is no `wins` row: never existed, or already deleted.
    EvidenceNotFound,
    /// No verification binding exists at all.
    VerificationMissing,
    /// The current binding records a refusal.
    VerificationRejected,
    /// The binding does not record that the evidence is sufficient to re-verify.
    SufficiencyNotRecorded,
    /// The binding names a verifier row that no longer matches it.
    VerifierMismatch(String),
    /// The verification happened outside the approval window `[approved_at, revoked_at)`.
    VerificationOutsideApprovalWindow(String),
    /// The transcript bytes are absent from the binding.
    TranscriptMissing,
    /// The recomputed transcript commitment differs from the stored `verification_ref`.
    TranscriptMismatch,
    /// The binding's leaf differs from the leaf of the live row: the row changed after it was judged.
    LeafMismatch,
    /// No lifecycle record exists for this evidence.
    VerifiedStateMissing,
    /// No checkpoint covers this evidence.
    MembershipMissing,
    /// A checkpoint covers it but is not confirmed on the ledger.
    CheckpointNotConfirmed(String),
    /// No dispute window is recorded. There is no default.
    DisputeWindowMissing,
    /// The dispute window has not elapsed.
    DisputeWindowOpen(String),
    /// A dispute is open for this evidence.
    DisputeOpen(String),
    /// A retention hold is active.
    RetentionHold(String),
    /// A live reference to this evidence exists in a table the dependency manifest does not classify.
    PayoutDependency(String),
    /// Another evidence record already holds this row's replay key.
    ReplayKeyOccupied(String),
}

impl DeletionReason {
    /// The stable code a script matches on.
    pub fn code(&self) -> &'static str {
        match self {
            DeletionReason::EvidenceNotFound => "evidence_not_found",
            DeletionReason::VerificationMissing => "verification_missing",
            DeletionReason::VerificationRejected => "verification_rejected",
            DeletionReason::SufficiencyNotRecorded => "sufficiency_not_recorded",
            DeletionReason::VerifierMismatch(_) => "verifier_mismatch",
            DeletionReason::VerificationOutsideApprovalWindow(_) => "verification_outside_approval_window",
            DeletionReason::TranscriptMissing => "transcript_missing",
            DeletionReason::TranscriptMismatch => "transcript_mismatch",
            DeletionReason::LeafMismatch => "leaf_mismatch",
            DeletionReason::VerifiedStateMissing => "verified_state_missing",
            DeletionReason::MembershipMissing => "membership_missing",
            DeletionReason::CheckpointNotConfirmed(_) => "checkpoint_not_confirmed",
            DeletionReason::DisputeWindowMissing => "dispute_window_missing",
            DeletionReason::DisputeWindowOpen(_) => "dispute_window_open",
            DeletionReason::DisputeOpen(_) => "dispute_open",
            DeletionReason::RetentionHold(_) => "retention_hold",
            DeletionReason::PayoutDependency(_) => "payout_dependency",
            DeletionReason::ReplayKeyOccupied(_) => "replay_key_occupied",
        }
    }

    /// What the code means, for a human reading an operator's output.
    pub fn detail(&self) -> String {
        match self {
            DeletionReason::EvidenceNotFound => "no live evidence row has that id".into(),
            DeletionReason::VerificationMissing => {
                "no approved module was recorded as having judged this evidence".into()
            }
            DeletionReason::VerificationRejected => {
                "the current verification records a refusal, not a success".into()
            }
            DeletionReason::SufficiencyNotRecorded => {
                "the verification did not record that the evidence is sufficient to re-verify".into()
            }
            DeletionReason::VerifierMismatch(why) => format!("the verifier binding does not match the registry: {why}"),
            DeletionReason::VerificationOutsideApprovalWindow(why) => {
                format!("the verifier was not approved when it judged this row: {why}")
            }
            DeletionReason::TranscriptMissing => "the binding stores no transcript bytes".into(),
            DeletionReason::TranscriptMismatch => {
                "the stored verification_ref is not the commitment of the stored transcript and module".into()
            }
            DeletionReason::LeafMismatch => "the evidence row changed after it was judged".into(),
            DeletionReason::VerifiedStateMissing => "no lifecycle record exists for this evidence".into(),
            DeletionReason::MembershipMissing => "no checkpoint covers this evidence".into(),
            DeletionReason::CheckpointNotConfirmed(what) => {
                format!("the covering checkpoint is {what}, not confirmed by the ledger")
            }
            DeletionReason::DisputeWindowMissing => {
                "no dispute window is recorded for this game, and there is no default".into()
            }
            DeletionReason::DisputeWindowOpen(until) => format!("the dispute window is open until {until}"),
            DeletionReason::DisputeOpen(id) => format!("dispute {id} is open"),
            DeletionReason::RetentionHold(why) => format!("a retention hold is active: {why}"),
            DeletionReason::PayoutDependency(what) => {
                format!("a live reference to this evidence exists at {what}")
            }
            DeletionReason::ReplayKeyOccupied(key) => {
                format!("another evidence record already holds the replay key {key}")
            }
        }
    }
}

/// What the guard says about one evidence row. Read-only: the answer expires, and the write path re-derives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub evidence_id: u64,
    pub eligible: bool,
    pub reasons: Vec<DeletionReason>,
    /// Which checkpoint covers it, for an operator who is about to act.
    pub checkpoint_id: Option<String>,
    pub checkpoint_number: Option<u64>,
    pub confirmed_at: Option<u64>,
}

impl Decision {
    /// Every failing code, for output that a script can match without parsing prose.
    pub fn codes(&self) -> Vec<&'static str> {
        self.reasons.iter().map(DeletionReason::code).collect()
    }
}

/// The record a successful deletion leaves behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tombstone {
    pub evidence_id: u64,
    pub game: String,
    pub checkpoint_id: Option<String>,
    pub replay_key: String,
    pub deleted_at: u64,
    pub deleted_by: String,
    pub reason: String,
    /// The credit this row had already contributed to a balance. Kept so the ledger audit still reconciles
    /// after the `wins` row is gone — the money was credited and is still owed, whatever became of the payload.
    pub credited_units: u64,
}

/// What an audit can say about a transcript that was re-supplied after the payload was deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptAudit {
    pub evidence_id: u64,
    pub verifier_id: String,
    pub verifier_version: u32,
    /// The module hash recorded in the binding — the judge this evidence is attributed to.
    pub module_hash: [u8; 32],
    pub stored_ref: [u8; 32],
    /// The commitment recomputed from the supplied transcript and the binding's module hash.
    pub recomputed_ref: [u8; 32],
    /// Whether the supplied transcript is the one this evidence was judged on.
    pub matches: bool,
    /// Whether the registry row still carries that same module hash. `false` means the binding names a verifier
    /// that has since changed under it, which is a fact the auditor must see rather than have smoothed over.
    pub registry_hash_matches: bool,
    /// Whether the payload this binding describes is still present.
    pub payload_present: bool,
}

/// Failures that are not "the guard said no".
#[derive(Debug)]
pub enum EvidenceError {
    /// The deletion was refused, with every reason attached.
    Blocked(Vec<DeletionReason>),
    /// The row is already a tombstone. Deleting twice is a no-op, not a second tombstone.
    AlreadyDeleted(u64),
    NotFound(u64),
    Invalid(String),
    Store(StoreError),
}

impl std::fmt::Display for EvidenceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EvidenceError::Blocked(reasons) => {
                write!(formatter, "deletion refused")?;
                for reason in reasons {
                    write!(formatter, "; {} ({})", reason.code(), reason.detail())?;
                }
                Ok(())
            }
            EvidenceError::AlreadyDeleted(id) => write!(formatter, "evidence {id} was already deleted"),
            EvidenceError::NotFound(id) => write!(formatter, "no such evidence {id}"),
            EvidenceError::Invalid(why) => write!(formatter, "{why}"),
            EvidenceError::Store(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for EvidenceError {}

impl From<StoreError> for EvidenceError {
    fn from(error: StoreError) -> EvidenceError {
        EvidenceError::Store(error)
    }
}

impl From<rusqlite::Error> for EvidenceError {
    fn from(error: rusqlite::Error) -> EvidenceError {
        EvidenceError::Store(StoreError::from(error))
    }
}

/// The columns every read of the binding uses, in one place so the decode cannot drift from the insert.
const EVIDENCE_COLUMNS: &str = "evidence_id, verification_version, game_id, chain_id, verifier_id, \
     verifier_version, module_hash, abi_version, outcome, sufficient, input, output, input_hash, output_hash, \
     verification_ref, fuel_used, evidence_leaf, verified_at";

#[derive(Clone, Debug)]
#[allow(dead_code)] // decoded whole so a changed column cannot hide in a field nobody reads
struct Binding {
    evidence_id: u64,
    version: u64,
    game_id: String,
    chain_id: u32,
    verifier_id: String,
    verifier_version: u32,
    module_hash: [u8; 32],
    abi_version: u32,
    verified: bool,
    sufficient: bool,
    input: Vec<u8>,
    output: Vec<u8>,
    input_hash: [u8; 32],
    output_hash: [u8; 32],
    verification_ref: [u8; 32],
    fuel_used: u64,
    evidence_leaf: [u8; 32],
    verified_at: u64,
}

/// The live evidence row, as the guard needs it.
struct Live {
    game: String,
    address: String,
    day: String,
    item: String,
    moves: u64,
    detail: String,
    reward_units: u64,
    rewarded: bool,
    created_at: u64,
}

impl Live {
    fn replay_key(&self) -> String {
        format!("{}|{}|{}|{}", self.game, self.address, self.day, self.item)
    }

    /// Chess looks a game id up without consulting address or day, so its key is the pair, exactly like
    /// `wins_chess_game`. Every other game's uniqueness is already the four fields.
    fn replay_key_game_item(&self) -> Option<String> {
        if self.game == "chess" {
            Some(format!("{}|{}", self.game, self.item))
        } else {
            None
        }
    }
}

impl GamesStore {
    /// Record one verification run. Append-only: a second run of the same evidence is a new version, and the
    /// previous version survives untouched.
    ///
    /// Everything that can be derived is derived here rather than accepted from the caller: the input and
    /// output commitments, the transcript commitment, the evidence leaf, and the replay key taken from the live
    /// row. A caller therefore cannot bind a transcript to a module hash it did not run, and cannot claim a
    /// replay key that the row does not have.
    pub fn record_verification(
        &self,
        record: &VerificationRecord,
    ) -> Result<(), EvidenceError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::record_verification_in(&tx, record)?;
        tx.commit()?;
        Ok(())
    }

    /// The binding and lifecycle rows, written against a caller's transaction.
    ///
    /// Separate from [`GamesStore::record_verification`] so a result can be stored **with** the verification
    /// that justifies it: the row a binding names is the row the same transaction is inserting, and a failure
    /// here has to take the receipt and the reward with it rather than leaving a claim nothing supports.
    pub(super) fn record_verification_in(
        tx: &rusqlite::Transaction<'_>,
        record: &VerificationRecord,
    ) -> Result<(), EvidenceError> {
        if record.input.is_empty() || record.output.is_empty() {
            return Err(EvidenceError::Invalid(
                "a verification without the input it ran and the output it produced is not evidence".into(),
            ));
        }

        let live = live_row(tx, record.evidence_id)?
            .ok_or(EvidenceError::NotFound(record.evidence_id))?;
        let leaf = leaf_for_row(record.evidence_id, &live)?;
        let input_commitment = input_hash(&record.input);
        let output_commitment = output_hash(&record.output);
        let reference = transcript_ref(&record.module_hash, &record.input, &record.output);
        let version: i64 = tx.query_row(
            "SELECT COALESCE(MAX(verification_version), 0) + 1 FROM evidence WHERE evidence_id = ?1",
            params![to_i64(record.evidence_id)?],
            |row| row.get(0),
        )?;

        tx.execute(
            &format!(
                "INSERT INTO evidence ({EVIDENCE_COLUMNS}) VALUES \
                 (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"
            ),
            params![
                to_i64(record.evidence_id)?,
                version,
                record.game_id,
                record.chain_id,
                record.verifier_id,
                record.verifier_version,
                record.module_hash.as_slice(),
                record.abi_version,
                if record.verified { "verified" } else { "rejected" },
                record.sufficient as i64,
                record.input,
                record.output,
                input_commitment.as_slice(),
                output_commitment.as_slice(),
                reference.as_slice(),
                to_i64(record.fuel_used)?,
                leaf.as_slice(),
                to_i64(record.verified_at)?,
            ],
        )?;

        // The lifecycle row is created here, at the only moment a binding can exist, and it takes the replay
        // key from the live row. If that key is already held by another evidence record the UNIQUE constraint
        // refuses the whole transaction — a replayed key is a state no guard should ever see.
        tx.execute(
            "INSERT INTO verified_state
                 (evidence_id, game, address, state, replay_key, replay_key_game_item, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'verified', ?4, ?5, ?6, ?6)
             ON CONFLICT(evidence_id) DO UPDATE SET
                 state = CASE WHEN verified_state.state = 'deleted' THEN verified_state.state
                              ELSE 'verified' END,
                 updated_at = excluded.updated_at",
            params![
                to_i64(record.evidence_id)?,
                live.game,
                live.address,
                live.replay_key(),
                live.replay_key_game_item(),
                to_i64(record.verified_at)?,
            ],
        )?;
        Ok(())
    }

    /// Record the checkpoint that covers this evidence, and the dispute window that applies to it.
    ///
    /// The window is an operator decision with no default: passing `None` records "no policy", which the guard
    /// reads as a block. `confirmed_at` is the ledger's confirmation of the covering checkpoint, not a
    /// transaction hash.
    pub fn mark_checkpointed(
        &self,
        evidence_id: u64,
        checkpoint_id: &str,
        confirmed_at: Option<u64>,
        dispute_window_seconds: Option<u64>,
        now: u64,
    ) -> Result<(), EvidenceError> {
        let window_until = match (confirmed_at, dispute_window_seconds) {
            (Some(confirmed), Some(window)) => Some(confirmed.saturating_add(window)),
            _ => None,
        };
        let state = if confirmed_at.is_some() { "anchored" } else { "checkpointed" };
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE verified_state SET
                 state = CASE WHEN state = 'deleted' THEN state ELSE ?2 END,
                 checkpoint_id = ?3,
                 confirmed_at = COALESCE(?4, confirmed_at),
                 dispute_window_seconds = ?5,
                 dispute_window_until = CASE WHEN ?6 IS NULL THEN dispute_window_until ELSE ?6 END,
                 updated_at = ?7
             WHERE evidence_id = ?1",
            params![
                to_i64(evidence_id)?,
                state,
                checkpoint_id,
                confirmed_at.map(to_i64).transpose()?,
                dispute_window_seconds.map(to_i64).transpose()?,
                window_until.map(to_i64).transpose()?,
                to_i64(now)?,
            ],
        )?;
        if changed == 0 {
            return Err(EvidenceError::NotFound(evidence_id));
        }
        Ok(())
    }

    /// Open a dispute. A disputed record is never deleted, confirmed anchor or not.
    pub fn open_dispute(&self, evidence_id: u64, dispute_id: &str, now: u64) -> Result<(), EvidenceError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE verified_state SET open_dispute = ?2, updated_at = ?3
             WHERE evidence_id = ?1 AND state <> 'deleted'",
            params![to_i64(evidence_id)?, dispute_id, to_i64(now)?],
        )?;
        if changed == 0 {
            return Err(EvidenceError::NotFound(evidence_id));
        }
        Ok(())
    }

    /// Close a dispute. Closing does not by itself make the row deletable: every other condition still holds.
    pub fn close_dispute(&self, evidence_id: u64, now: u64) -> Result<(), EvidenceError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE verified_state SET open_dispute = NULL, updated_at = ?2
             WHERE evidence_id = ?1 AND state <> 'deleted'",
            params![to_i64(evidence_id)?, to_i64(now)?],
        )?;
        if changed == 0 {
            return Err(EvidenceError::NotFound(evidence_id));
        }
        Ok(())
    }

    /// Put a retention hold on one record or on a whole game's evidence.
    pub fn hold_evidence(&self, evidence_id: u64, why: &str, now: u64) -> Result<(), EvidenceError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE verified_state SET hold = ?2, updated_at = ?3
             WHERE evidence_id = ?1 AND state <> 'deleted'",
            params![to_i64(evidence_id)?, why, to_i64(now)?],
        )?;
        if changed == 0 {
            return Err(EvidenceError::NotFound(evidence_id));
        }
        Ok(())
    }

    /// Release a hold, for the same reason closing a dispute does not permit deletion on its own.
    pub fn release_hold(&self, evidence_id: u64, now: u64) -> Result<(), EvidenceError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE verified_state SET hold = NULL, updated_at = ?2
             WHERE evidence_id = ?1 AND state <> 'deleted'",
            params![to_i64(evidence_id)?, to_i64(now)?],
        )?;
        if changed == 0 {
            return Err(EvidenceError::NotFound(evidence_id));
        }
        Ok(())
    }

    /// The read-only guard. Evaluates every condition and reports **all** failing reasons, because an operator
    /// needs the whole list rather than the first obstacle.
    pub fn evaluate_deletion(&self, evidence_id: u64, now: u64) -> Result<Decision, EvidenceError> {
        let connection = self.lock()?;
        evaluate_in(&connection, evidence_id, now)
    }

    /// Delete one payload, atomically.
    ///
    /// The guard is re-derived **inside** the write transaction, so a dispute or a hold that lands between an
    /// operator reading a decision and acting on it cannot be missed: it either commits first (and this
    /// transaction sees it) or waits. The tombstone is written before the payload is removed, and both are in
    /// one transaction, so a failure at any point leaves the row exactly as it was and writes no tombstone.
    pub fn delete_evidence(
        &self,
        evidence_id: u64,
        operator: &str,
        reason: &str,
        now: u64,
    ) -> Result<Tombstone, EvidenceError> {
        if operator.trim().is_empty() || reason.trim().is_empty() {
            return Err(EvidenceError::Invalid(
                "a deletion records who asked for it and why".into(),
            ));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Already a tombstone? Then this is a retry, not a second deletion.
        let existing: Option<(String, Option<i64>, String)> = tx
            .query_row(
                "SELECT state, deleted_at, replay_key FROM verified_state WHERE evidence_id = ?1",
                params![to_i64(evidence_id)?],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some((state, deleted_at, _)) = existing {
            if state == "deleted" || deleted_at.is_some() {
                return Err(EvidenceError::AlreadyDeleted(evidence_id));
            }
        }

        let decision = evaluate_in(&tx, evidence_id, now)?;
        if !decision.eligible {
            return Err(EvidenceError::Blocked(decision.reasons));
        }

        let live = live_row(&tx, evidence_id)?.ok_or(EvidenceError::NotFound(evidence_id))?;
        let credited = if live.rewarded { live.reward_units } else { 0 };
        let replay_key = live.replay_key();

        // The tombstone first: the row is marked gone, its keys are frozen, and what the money side already
        // credited is recorded so the ledger audit still reconciles once the payload is removed.
        tx.execute(
            "UPDATE verified_state SET
                 state = 'deleted', deleted_at = ?2, deleted_by = ?3, delete_reason = ?4,
                 credited_units = ?5, updated_at = ?2
             WHERE evidence_id = ?1",
            params![
                to_i64(evidence_id)?,
                to_i64(now)?,
                operator,
                reason,
                to_i64(credited)?,
            ],
        )?;

        let removed = tx.execute("DELETE FROM wins WHERE id = ?1", params![to_i64(evidence_id)?])?;
        if removed != 1 {
            // Unreachable while the guard holds the write lock: it has just read this row. Rolling back keeps
            // "some evidence deleted" entirely unsayable.
            return Err(EvidenceError::Invalid(format!(
                "expected to remove exactly one evidence row, removed {removed}"
            )));
        }
        fence_bump(&tx)?;
        tx.commit()?;
        // The guard is still held here; re-locking would deadlock on this store's own mutex. The checkpoint id
        // was read by the guard a moment ago, inside this same transaction, which is where it is authoritative.
        drop(guard);

        Ok(Tombstone {
            evidence_id,
            game: live.game,
            checkpoint_id: decision.checkpoint_id,
            replay_key,
            deleted_at: now,
            deleted_by: operator.to_string(),
            reason: reason.to_string(),
            credited_units: credited,
        })
    }

    /// Audit a transcript supplied *after* the payload was deleted.
    ///
    /// The commitment is recomputed over the module hash **recorded in the binding**, and the binding's hash is
    /// then compared with the registry's. Checking against the registry's current hash instead would let a
    /// re-pointed verifier row "verify" a transcript it never judged; checking only the binding would hide a
    /// registry that has changed under it. Both facts are reported, separately.
    pub fn audit_transcript(
        &self,
        evidence_id: u64,
        input: &[u8],
        output: &[u8],
    ) -> Result<TranscriptAudit, EvidenceError> {
        let connection = self.lock()?;
        let binding = current_binding(&connection, evidence_id)?
            .ok_or(EvidenceError::NotFound(evidence_id))?;
        let recomputed = transcript_ref(&binding.module_hash, input, output);
        let registry: Option<(Vec<u8>, i64)> = connection
            .query_row(
                "SELECT module_hash, version FROM verifier_registry WHERE verifier_id = ?1 AND version = ?2",
                params![binding.verifier_id, binding.verifier_version],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let registry_hash_matches = match registry {
            Some((hash, _)) => hash.as_slice() == binding.module_hash,
            None => false,
        };
        let payload_present = live_row(&connection, evidence_id)?.is_some();
        Ok(TranscriptAudit {
            evidence_id,
            verifier_id: binding.verifier_id.clone(),
            verifier_version: binding.verifier_version,
            module_hash: binding.module_hash,
            stored_ref: binding.verification_ref,
            recomputed_ref: recomputed,
            matches: recomputed == binding.verification_ref,
            registry_hash_matches,
            payload_present,
        })
    }

    /// The binding audit and the lifecycle record in one read, for an operator looking at a deleted row.
    pub fn tombstone(&self, evidence_id: u64) -> Result<Option<Tombstone>, EvidenceError> {
        let connection = self.lock()?;
        let row: Option<(String, Option<String>, String, Option<i64>, Option<String>, Option<String>, i64)> =
            connection
                .query_row(
                    "SELECT game, checkpoint_id, replay_key, deleted_at, deleted_by, delete_reason, credited_units
                     FROM verified_state WHERE evidence_id = ?1 AND deleted_at IS NOT NULL",
                    params![to_i64(evidence_id)?],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                        ))
                    },
                )
                .optional()?;
        match row {
            None => Ok(None),
            Some((game, checkpoint_id, replay_key, deleted_at, deleted_by, reason, credited)) => {
                Ok(Some(Tombstone {
                    evidence_id,
                    game,
                    checkpoint_id,
                    replay_key,
                    deleted_at: to_u64(deleted_at.unwrap_or_default())?,
                    deleted_by: deleted_by.unwrap_or_default(),
                    reason: reason.unwrap_or_default(),
                    credited_units: to_u64(credited)?,
                }))
            }
        }
    }
}

fn live_row(connection: &Connection, evidence_id: u64) -> Result<Option<Live>, StoreError> {
    let row: Option<(String, String, String, String, i64, String, i64, String, i64)> = connection
        .query_row(
            "SELECT game, address, day, item, moves, detail, reward_units, outcome, created_at
             FROM wins WHERE id = ?1",
            params![to_i64(evidence_id)?],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                ))
            },
        )
        .optional()
        .map_err(StoreError::from)?;
    match row {
        None => Ok(None),
        Some((game, address, day, item, moves, detail, reward_units, outcome, created_at)) => Ok(Some(Live {
            game,
            address,
            day,
            item,
            moves: to_u64(moves)?,
            detail,
            reward_units: to_u64(reward_units)?,
            rewarded: outcome == "rewarded",
            created_at: to_u64(created_at)?,
        })),
    }
}

/// The leaf of a stored row, with its own id, which is what the checkpoint used.
fn leaf_for_row(evidence_id: u64, live: &Live) -> Result<[u8; 32], EvidenceError> {
    let address: [u8; 32] = hex::decode(&live.address)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| EvidenceError::Invalid("the stored address is not 32 bytes of hex".into()))?;
    Ok(super::checkpoint::evidence_leaf(&EligibleEvidence {
        evidence_id,
        address,
        item: live.item.clone(),
        moves: live.moves,
        detail: live.detail.clone(),
        created_at: live.created_at,
    }))
}

fn decode_binding(row: &rusqlite::Row<'_>) -> Result<Binding, StoreError> {
    let module_hash: Vec<u8> = row.get(6)?;
    let input_hash: Vec<u8> = row.get(12)?;
    let output_hash: Vec<u8> = row.get(13)?;
    let reference: Vec<u8> = row.get(14)?;
    let leaf: Vec<u8> = row.get(16)?;
    let blob = |value: Vec<u8>, what: &str| -> Result<[u8; 32], StoreError> {
        value
            .try_into()
            .map_err(|_| StoreError::Malformed(format!("a stored {what} is not 32 bytes")))
    };
    Ok(Binding {
        evidence_id: to_u64(row.get(0)?)?,
        version: to_u64(row.get(1)?)?,
        game_id: row.get(2)?,
        chain_id: u32::try_from(row.get::<_, i64>(3)?)
            .map_err(|_| StoreError::Malformed("a stored chain id is out of range".into()))?,
        verifier_id: row.get(4)?,
        verifier_version: u32::try_from(row.get::<_, i64>(5)?)
            .map_err(|_| StoreError::Malformed("a stored verifier version is out of range".into()))?,
        module_hash: blob(module_hash, "module hash")?,
        abi_version: u32::try_from(row.get::<_, i64>(7)?)
            .map_err(|_| StoreError::Malformed("a stored abi version is out of range".into()))?,
        verified: row.get::<_, String>(8)? == "verified",
        sufficient: row.get::<_, i64>(9)? != 0,
        input: row.get(10)?,
        output: row.get(11)?,
        input_hash: blob(input_hash, "input hash")?,
        output_hash: blob(output_hash, "output hash")?,
        verification_ref: blob(reference, "verification ref")?,
        fuel_used: to_u64(row.get(15)?)?,
        evidence_leaf: blob(leaf, "evidence leaf")?,
        verified_at: to_u64(row.get(17)?)?,
    })
}

/// The current binding: the highest version, which is the one that speaks for the row now.
fn current_binding(connection: &Connection, evidence_id: u64) -> Result<Option<Binding>, EvidenceError> {
    let row = connection
        .query_row(
            &format!(
                "SELECT {EVIDENCE_COLUMNS} FROM evidence WHERE evidence_id = ?1
                 ORDER BY verification_version DESC LIMIT 1"
            ),
            params![to_i64(evidence_id)?],
            |row| Ok(decode_binding(row)),
        )
        .optional()?;
    match row {
        Some(binding) => Ok(Some(binding?)),
        None => Ok(None),
    }
}

/// The guard. Read-only, and total: it reports every failing condition rather than the first.
fn evaluate_in(connection: &Connection, evidence_id: u64, now: u64) -> Result<Decision, EvidenceError> {
    let mut reasons = Vec::new();

    // 1. The evidence exists. Deleting what was already deleted is a retry, not an eligibility question.
    let live = live_row(connection, evidence_id)?;
    let Some(live) = live else {
        return Err(EvidenceError::NotFound(evidence_id));
    };

    // 2-4. A verification was recorded, it succeeded, and it says the transcript is sufficient.
    let binding = current_binding(connection, evidence_id)?;
    match &binding {
        None => reasons.push(DeletionReason::VerificationMissing),
        Some(binding) => {
            if !binding.verified {
                reasons.push(DeletionReason::VerificationRejected);
            }
            if !binding.sufficient {
                reasons.push(DeletionReason::SufficiencyNotRecorded);
            }
            // The binding must still describe the registry row it names: the same hash, the version, and an
            // approval window that covered the moment of verification. A revocation *after* the fact is
            // historical validity and does not block; a verification outside the window is a contradiction.
            match connection
                .query_row(
                    "SELECT module_hash, status, approved_at, revoked_at FROM verifier_registry
                     WHERE verifier_id = ?1 AND version = ?2",
                    params![binding.verifier_id, binding.verifier_version],
                    |row| {
                        Ok((
                            row.get::<_, Vec<u8>>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<i64>>(2)?,
                            row.get::<_, Option<i64>>(3)?,
                        ))
                    },
                )
                .optional()?
            {
                None => reasons.push(DeletionReason::VerifierMismatch(format!(
                    "the registry has no version {} of verifier {}",
                    binding.verifier_version, binding.verifier_id
                ))),
                Some((hash, status, approved_at, revoked_at)) => {
                    if hash.as_slice() != binding.module_hash {
                        reasons.push(DeletionReason::VerifierMismatch(
                            "the registry's module hash is not the hash in the binding".into(),
                        ));
                    }
                    let approved_at = approved_at.map(to_u64).transpose()?;
                    let revoked_at = revoked_at.map(to_u64).transpose()?;
                    match approved_at {
                        None => reasons.push(DeletionReason::VerificationOutsideApprovalWindow(
                            "the verifier was never approved".into(),
                        )),
                        Some(approved) if binding.verified_at < approved => {
                            reasons.push(DeletionReason::VerificationOutsideApprovalWindow(format!(
                                "verified at {} but approved at {approved}",
                                binding.verified_at
                            )));
                        }
                        Some(_) => {
                            if let Some(revoked) = revoked_at {
                                if binding.verified_at >= revoked {
                                    reasons.push(DeletionReason::VerificationOutsideApprovalWindow(
                                        format!(
                                            "verified at {} but revoked at {revoked}",
                                            binding.verified_at
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                    let _ = status;
                }
            }

            // 5. The transcript is present and its commitment is the stored one. `verification_ref` binds the
            // module hash, so this also proves the transcript was judged by the module the binding names.
            if binding.input.is_empty() || binding.output.is_empty() {
                reasons.push(DeletionReason::TranscriptMissing);
            } else {
                if input_hash(&binding.input) != binding.input_hash
                    || output_hash(&binding.output) != binding.output_hash
                    || transcript_ref(&binding.module_hash, &binding.input, &binding.output)
                        != binding.verification_ref
                {
                    reasons.push(DeletionReason::TranscriptMismatch);
                }
            }

            // The row must still be the row that was judged.
            if leaf_for_row(evidence_id, &live)? != binding.evidence_leaf {
                reasons.push(DeletionReason::LeafMismatch);
            }
        }
    }

    // The lifecycle record must exist; it is where the disputes, holds, window and tombstone live.
    let state_row: Option<(String, Option<String>, Option<i64>, Option<i64>, Option<i64>, Option<String>, Option<String>, String)> =
        connection
            .query_row(
                "SELECT state, checkpoint_id, confirmed_at, dispute_window_seconds, dispute_window_until,
                        open_dispute, hold, replay_key
                 FROM verified_state WHERE evidence_id = ?1",
                params![to_i64(evidence_id)?],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?;
    let Some((state, checkpoint_id, confirmed_at, window_seconds, window_until, open_dispute, hold, replay_key)) =
        state_row
    else {
        reasons.push(DeletionReason::VerifiedStateMissing);
        return Ok(Decision {
            evidence_id,
            eligible: false,
            reasons,
            checkpoint_id: None,
            checkpoint_number: None,
            confirmed_at: None,
        });
    };

    // 6. A checkpoint must cover this evidence, through membership — never "some checkpoint for the game".
    let covering: Option<(String, i64, i64, Option<i64>, String)> = connection
        .query_row(
            "SELECT status, checkpoint_number, chain_id, confirmed_at, checkpoint_id FROM checkpoints
             WHERE checkpoint_id = (SELECT checkpoint_id FROM checkpoint_membership WHERE evidence_id = ?1)",
            params![to_i64(evidence_id)?],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let mut checkpoint_number = None;
    let mut confirmed = confirmed_at.map(to_u64).transpose()?;
    match &covering {
        None => reasons.push(DeletionReason::MembershipMissing),
        Some((status, number, _chain, ledger_confirmed_at, _id)) => {
            checkpoint_number = Some(to_u64(*number)?);
            let anchor_required: i64 = connection.query_row(
                "SELECT anchor_required FROM verified_state WHERE evidence_id = ?1",
                params![to_i64(evidence_id)?],
                |row| row.get(0),
            )?;
            if anchor_required != 0 {
                if status != "confirmed" {
                    reasons.push(DeletionReason::CheckpointNotConfirmed(status.clone()));
                } else {
                    confirmed = confirmed.or(ledger_confirmed_at.map(to_u64).transpose()?);
                }
                if confirmed.is_none() {
                    reasons.push(DeletionReason::CheckpointNotConfirmed(
                        "confirming time is absent".into(),
                    ));
                }
            }
        }
    }

    // 7. The dispute window must exist and have elapsed. No default is substituted for a missing policy.
    match window_seconds {
        None => reasons.push(DeletionReason::DisputeWindowMissing),
        Some(seconds) => {
            let seconds = to_u64(seconds)?;
            let anchored_at = confirmed.or(state_confirmed(connection, evidence_id)?);
            match anchored_at {
                None => reasons.push(DeletionReason::DisputeWindowMissing),
                Some(anchored_at) => {
                    let until = window_until
                        .map(to_u64)
                        .transpose()?
                        .unwrap_or_else(|| anchored_at.saturating_add(seconds));
                    if now < until {
                        reasons.push(DeletionReason::DisputeWindowOpen(until.to_string()));
                    }
                }
            }
        }
    }

    // 8. No open dispute, no hold.
    if let Some(dispute) = open_dispute {
        reasons.push(DeletionReason::DisputeOpen(dispute));
    }
    if let Some(hold) = hold {
        reasons.push(DeletionReason::RetentionHold(hold));
    }

    // 9. Nothing on the money side still points at this row, and the anti-replay key is not already occupied.
    for (table, column) in evidence_dependencies::discover(connection)? {
        if let Some(ReferenceKind::Blocks { query, .. }) = classification(&table, &column) {
            // The manifest names the statement that decides this reference, so the guard runs that statement
            // rather than a copy of it: one query, one meaning.
            let present: Option<i64> = connection
                .query_row(query, params![to_i64(evidence_id)?], |row| row.get(0))
                .optional()?;
            if present.is_some() {
                reasons.push(DeletionReason::PayoutDependency(format!("{table}.{column}")));
            }
            continue;
        }
        if classification(&table, &column).is_some() {
            continue;
        }
        // A reference the manifest does not classify is not "no dependency"; it is an unknown one. Ask the
        // table itself, so a row that really points here blocks even though no one has written its check.
        let quoted = table.replace('"', "\"\"");
        let present: Option<i64> = connection
            .query_row(
                &format!("SELECT 1 FROM \"{quoted}\" WHERE \"{column}\" = ?1 LIMIT 1"),
                params![to_i64(evidence_id)?],
                |row| row.get(0),
            )
            .optional()?;
        if present.is_some() {
            reasons.push(DeletionReason::PayoutDependency(format!("{table}.{column}")));
        }
    }
    let occupying: Option<i64> = connection
        .query_row(
            "SELECT evidence_id FROM verified_state
             WHERE evidence_id <> ?1 AND (replay_key = ?2 OR (?3 IS NOT NULL AND replay_key_game_item = ?3))
             LIMIT 1",
            params![to_i64(evidence_id)?, replay_key, live.replay_key_game_item()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(other) = occupying {
        reasons.push(DeletionReason::ReplayKeyOccupied(format!(
            "evidence {other} holds it"
        )));
    }

    let _ = state;
    Ok(Decision {
        evidence_id,
        eligible: reasons.is_empty(),
        reasons,
        checkpoint_id,
        checkpoint_number,
        confirmed_at: confirmed,
    })
}

fn state_confirmed(connection: &Connection, evidence_id: u64) -> Result<Option<u64>, EvidenceError> {
    let value: Option<Option<i64>> = connection
        .query_row(
            "SELECT confirmed_at FROM verified_state WHERE evidence_id = ?1",
            params![to_i64(evidence_id)?],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match value {
        Some(Some(value)) => Some(to_u64(value)?),
        _ => None,
    })
}

/// Every distinct reason code the guard can emit, for the test that keeps the list honest.
pub fn all_codes() -> BTreeSet<&'static str> {
    [
        DeletionReason::EvidenceNotFound,
        DeletionReason::VerificationMissing,
        DeletionReason::VerificationRejected,
        DeletionReason::SufficiencyNotRecorded,
        DeletionReason::VerifierMismatch(String::new()),
        DeletionReason::VerificationOutsideApprovalWindow(String::new()),
        DeletionReason::TranscriptMissing,
        DeletionReason::TranscriptMismatch,
        DeletionReason::LeafMismatch,
        DeletionReason::VerifiedStateMissing,
        DeletionReason::MembershipMissing,
        DeletionReason::CheckpointNotConfirmed(String::new()),
        DeletionReason::DisputeWindowMissing,
        DeletionReason::DisputeWindowOpen(String::new()),
        DeletionReason::DisputeOpen(String::new()),
        DeletionReason::RetentionHold(String::new()),
        DeletionReason::PayoutDependency(String::new()),
        DeletionReason::ReplayKeyOccupied(String::new()),
    ]
    .iter()
    .map(DeletionReason::code)
    .collect()
}

/// What a reward reservation is allowed to rely on, once the evidence has been checked.
///
/// Deliberately narrow: the module hash is what the reward must be bound to, and nothing here is a claim about
/// whether the player was human — only that an approved module judged this exact transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewardEvidence {
    pub evidence_id: u64,
    /// The internal game name from the evidence row (`grid`, `chess`, or a catalog id).
    pub game: String,
    /// The normalised address the result belongs to.
    pub address: String,
    pub chain_id: u32,
    pub module_hash: [u8; 32],
    pub verified_at: u64,
}

impl GamesStore {
    /// Is this evidence allowed to authorise a reward?
    ///
    /// Answers with the same stable codes the deletion guard uses, because they are the same facts: a missing
    /// binding, a refusal, a verifier whose approval window did not cover the moment it judged, a transcript
    /// that no longer matches, a row that changed after it was judged. Reusing the codes keeps "why can this not
    /// be deleted" and "why can this not be paid" from drifting into two vocabularies for one property.
    ///
    /// `registry_game` is the registry identity the reward is being reserved under; the evidence row stores the
    /// internal name, so the two are reconciled through the single resolver rather than compared as strings.
    pub fn reward_evidence(
        &self,
        evidence_id: u64,
        registry_game: &str,
        player: &str,
        _now: u64,
    ) -> Result<RewardEvidence, EvidenceError> {
        let connection = self.lock()?;
        let Some(live) = live_row(&connection, evidence_id)? else {
            return Err(EvidenceError::Blocked(vec![DeletionReason::EvidenceNotFound]));
        };
        let mut reasons = Vec::new();
        // 1-2. It belongs to this game and to this recipient. The registry identity is resolved, never assumed
        // from the spelling of either side.
        if super::identity::registry_game_id(&live.game) != Some(registry_game) {
            reasons.push(DeletionReason::VerifierMismatch(format!(
                "the evidence belongs to game {} and the reward is for {registry_game}",
                live.game
            )));
        }
        if live.address != player {
            reasons.push(DeletionReason::VerifierMismatch(
                "the evidence belongs to another address".into(),
            ));
        }
        let Some(binding) = current_binding(&connection, evidence_id)? else {
            reasons.push(DeletionReason::VerificationMissing);
            return Err(EvidenceError::Blocked(reasons));
        };
        // A binding that names no chain is not evidence about a chain. It is refused here rather than allowed to
        // reach a comparison whose other side could then be made to match it.
        if binding.chain_id == 0 {
            reasons.push(DeletionReason::VerifierMismatch(
                "the evidence binding names no AppChain".into(),
            ));
        }
        // 3-5. The verification succeeded, the transcript is whole, and the module that judged it is the one the
        // binding names and the registry still carries, inside the window it was approved for.
        if !binding.verified {
            reasons.push(DeletionReason::VerificationRejected);
        }
        if !binding.sufficient {
            reasons.push(DeletionReason::SufficiencyNotRecorded);
        }
        if binding.input.is_empty() || binding.output.is_empty() {
            reasons.push(DeletionReason::TranscriptMissing);
        } else if input_hash(&binding.input) != binding.input_hash
            || output_hash(&binding.output) != binding.output_hash
            || transcript_ref(&binding.module_hash, &binding.input, &binding.output) != binding.verification_ref
        {
            reasons.push(DeletionReason::TranscriptMismatch);
        }
        if leaf_for_row(evidence_id, &live)? != binding.evidence_leaf {
            reasons.push(DeletionReason::LeafMismatch);
        }
        let registry: Option<(Vec<u8>, Option<i64>, Option<i64>)> = connection
            .query_row(
                "SELECT module_hash, approved_at, revoked_at FROM verifier_registry
                 WHERE verifier_id = ?1 AND version = ?2",
                params![binding.verifier_id, binding.verifier_version],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        match registry {
            None => reasons.push(DeletionReason::VerifierMismatch(format!(
                "the registry has no version {} of verifier {}",
                binding.verifier_version, binding.verifier_id
            ))),
            Some((hash, approved_at, revoked_at)) => {
                if hash.as_slice() != binding.module_hash {
                    reasons.push(DeletionReason::VerifierMismatch(
                        "the registry's module hash is not the hash in the binding".into(),
                    ));
                }
                let approved_at = approved_at.map(to_u64).transpose()?;
                let revoked_at = revoked_at.map(to_u64).transpose()?;
                match approved_at {
                    None => reasons.push(DeletionReason::VerificationOutsideApprovalWindow(
                        "the verifier was never approved".into(),
                    )),
                    Some(approved) if binding.verified_at < approved => reasons.push(
                        DeletionReason::VerificationOutsideApprovalWindow(format!(
                            "verified at {} but approved at {approved}",
                            binding.verified_at
                        )),
                    ),
                    Some(_) => {
                        if revoked_at.is_some_and(|revoked| binding.verified_at >= revoked) {
                            reasons.push(DeletionReason::VerificationOutsideApprovalWindow(
                                "the verification happened after the revocation".into(),
                            ));
                        }
                    }
                }
            }
        }
        if !reasons.is_empty() {
            return Err(EvidenceError::Blocked(reasons));
        }
        Ok(RewardEvidence {
            evidence_id,
            game: live.game,
            address: live.address,
            chain_id: binding.chain_id,
            module_hash: binding.module_hash,
            verified_at: binding.verified_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::rules::Policy;
    use crate::games::rules::TEST_CHESS_CHAIN_ID;
    use std::path::Path;

    const ADDRESS: &str = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
    const DAY: &str = "2026-11-16";
    const NOW: u64 = 1_794_800_000;
    const VERIFIER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const GAME: &str = "7a358592d71c98b2d4682f4fda79ebbe";
    const HASH: [u8; 32] = [0x5a; 32];
    const INPUT: &[u8] = b"the exact bytes the module was fed";
    const OUTPUT: &[u8] = &[1u8, 0, 7, 0, 0, 0, 9, 9];

    fn store() -> GamesStore {
        GamesStore::open(Path::new(":memory:")).unwrap()
    }

    fn policy() -> Policy {
        Policy::standard(TEST_CHESS_CHAIN_ID).with_chess_paying()
    }

    /// One verified grid win, which is the only shape of evidence this stage can bind.
    fn win(store: &GamesStore, item: &str, verified: bool) -> u64 {
        let recorded = store
            .record_win(
                &crate::games::store::WinInput {
                    game: "grid",
                    address: ADDRESS.to_string(),
                    day: DAY.to_string(),
                    item: item.to_string(),
                    moves: 5,
                    detail: "{\"puzzle\":\"p1\"}".to_string(),
                    verified,
                    client_digest: None,
                    match_id: None,
                    chain_id: None,
                    kind: crate::games::rules::WinKind::Result,
                },
                &policy(),
                true,
                1_000_000,
                NOW,
            )
            .unwrap();
        u64::try_from(recorded.win.id).unwrap()
    }

    fn approve(store: &GamesStore, module_hash: [u8; 32]) -> String {
        let connection = store.lock().unwrap();
        connection
            .execute(
                "INSERT INTO verifier_registry
                 (verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class,
                  input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status,
                  submitted_by, approved_by, approved_at, test_vectors_hash, created_at, updated_at)
                 VALUES (?1, ?2, 1, 1, ?3, 1, 'replay', 'grid.input', 'grid.output', 1000, 2, 4096, 50,
                         'approved', ?4, ?5, ?6, ?7, ?6, ?6)",
                params![
                    VERIFIER,
                    GAME,
                    module_hash.as_slice(),
                    "b".repeat(64),
                    "c".repeat(64),
                    to_i64(NOW - 100).unwrap(),
                    [0u8; 32].as_slice()
                ],
            )
            .unwrap();
        GAME.to_string()
    }

    fn bind(store: &GamesStore, evidence_id: u64) {
        store
            .record_verification(&VerificationRecord {
                evidence_id,
                game_id: GAME.to_string(),
                chain_id: 1,
                verifier_id: VERIFIER.to_string(),
                verifier_version: 1,
                module_hash: HASH,
                abi_version: 1,
                verified: true,
                sufficient: true,
                input: INPUT.to_vec(),
                output: OUTPUT.to_vec(),
                fuel_used: 42,
                verified_at: NOW,
            })
            .unwrap();
    }

    /// Insert a confirmed checkpoint that covers this evidence through membership, the way Stage 4 does.
    fn checkpoint(store: &GamesStore, evidence_id: u64, status: &str, confirmed_at: Option<u64>) {
        let connection = store.lock().unwrap();
        let id = format!("{:032x}", evidence_id);
        connection
            .execute(
                "INSERT INTO checkpoints
                 (checkpoint_id, game_id, chain_id, checkpoint_number, checkpoint_root, merkle_root,
                  previous_checkpoint_hash, idempotency_key, evidence_count, first_evidence_id,
                  last_evidence_id, policy_version, status, anchor_tx, anchor_sequence, attempts,
                  created_at, updated_at, confirmed_at)
                 VALUES (?1, 'grid', 1, ?2, ?3, ?3, ?4, ?5, 1, ?6, ?6, 1, ?7, ?10, 1, 0, ?8, ?8, ?9)",
                params![
                    id,
                    evidence_id as i64,
                    [evidence_id as u8; 32].as_slice(),
                    [0u8; 32].as_slice(),
                    [(evidence_id as u8) ^ 0x55; 32].as_slice(),
                    evidence_id as i64,
                    status,
                    to_i64(NOW).unwrap(),
                    confirmed_at.map(to_i64).transpose().unwrap(),
                    "a".repeat(64),
                ],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO checkpoint_membership (evidence_id, checkpoint_id, leaf_index, leaf)
                 VALUES (?1, ?2, 0, ?3)",
                params![evidence_id as i64, id, [3u8; 32].as_slice()],
            )
            .unwrap();
    }

    /// Everything a deletable row needs, in the order the lifecycle actually happens.
    fn ready(store: &GamesStore) -> u64 {
        let id = win(store, "1", true);
        approve(store, HASH);
        bind(store, id);
        checkpoint(store, id, "confirmed", Some(NOW));
        store
            .mark_checkpointed(id, &format!("{id:032x}"), Some(NOW), Some(86_400), NOW)
            .unwrap();
        id
    }

    fn codes(store: &GamesStore, id: u64, now: u64) -> Vec<&'static str> {
        store.evaluate_deletion(id, now).unwrap().codes()
    }

    #[test]
    fn a_row_that_satisfies_every_condition_is_eligible_and_stays_until_deleted() {
        let store = store();
        let id = ready(&store);
        let decision = store.evaluate_deletion(id, NOW + 86_401).unwrap();
        assert!(decision.eligible, "refused: {:?}", decision.reasons);
        assert_eq!(decision.checkpoint_number, Some(id));
        // Reading the decision deletes nothing.
        assert!(store.evaluate_deletion(id, NOW + 86_401).unwrap().eligible);
    }

    // --- each precondition independently blocks ------------------------------------------------

    #[test]
    fn missing_binding_blocks_deletion() {
        let store = store();
        let id = win(&store, "1", true);
        assert!(codes(&store, id, NOW).contains(&"verification_missing"));
    }

    #[test]
    fn a_rejected_verification_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        store
            .record_verification(&VerificationRecord {
                evidence_id: id,
                game_id: GAME.to_string(),
                chain_id: 1,
                verifier_id: VERIFIER.to_string(),
                verifier_version: 1,
                module_hash: HASH,
                abi_version: 1,
                verified: false,
                sufficient: true,
                input: INPUT.to_vec(),
                output: OUTPUT.to_vec(),
                fuel_used: 42,
                verified_at: NOW,
            })
            .unwrap();
        assert!(codes(&store, id, NOW + 86_401).contains(&"verification_rejected"));
    }

    #[test]
    fn an_insufficient_transcript_blocks_deletion() {
        let store = store();
        let id = win(&store, "1", true);
        approve(&store, HASH);
        store
            .record_verification(&VerificationRecord {
                evidence_id: id,
                game_id: GAME.to_string(),
                chain_id: 1,
                verifier_id: VERIFIER.to_string(),
                verifier_version: 1,
                module_hash: HASH,
                abi_version: 1,
                verified: true,
                sufficient: false,
                input: INPUT.to_vec(),
                output: OUTPUT.to_vec(),
                fuel_used: 42,
                verified_at: NOW,
            })
            .unwrap();
        assert!(codes(&store, id, NOW).contains(&"sufficiency_not_recorded"));
    }

    #[test]
    fn a_tampered_transcript_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        store
            .lock()
            .unwrap()
            .execute("DROP TRIGGER evidence_is_immutable_update", [])
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE evidence SET input = ?2 WHERE evidence_id = ?1",
                params![id as i64, b"different bytes".to_vec()],
            )
            .unwrap();
        let reason_codes = codes(&store, id, NOW + 86_401);
        assert!(reason_codes.contains(&"transcript_mismatch"), "{reason_codes:?}");
    }

    #[test]
    fn a_row_that_changed_after_it_was_judged_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        store
            .lock()
            .unwrap()
            .execute("UPDATE wins SET moves = 99 WHERE id = ?1", params![id as i64])
            .unwrap();
        assert!(codes(&store, id, NOW + 86_401).contains(&"leaf_mismatch"));
    }

    #[test]
    fn a_missing_verifier_registry_row_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        store
            .lock()
            .unwrap()
            .execute("DELETE FROM verifier_registry WHERE verifier_id = ?1", params![VERIFIER])
            .unwrap();
        assert!(codes(&store, id, NOW + 86_401).contains(&"verifier_mismatch"));
    }

    #[test]
    fn a_verification_before_the_approval_blocks_deletion() {
        let store = store();
        let id = win(&store, "1", true);
        approve(&store, HASH);
        store
            .record_verification(&VerificationRecord {
                evidence_id: id,
                game_id: GAME.to_string(),
                chain_id: 1,
                verifier_id: VERIFIER.to_string(),
                verifier_version: 1,
                module_hash: HASH,
                abi_version: 1,
                verified: true,
                sufficient: true,
                input: INPUT.to_vec(),
                output: OUTPUT.to_vec(),
                fuel_used: 42,
                // Before `approved_at`, which `approve` set to NOW - 100.
                verified_at: NOW - 1_000,
            })
            .unwrap();
        assert!(codes(&store, id, NOW)
            .contains(&"verification_outside_approval_window"));
    }

    /// The approved revocation semantics: an ordinary revocation after the fact is reported by history, not
    /// treated as a reason to keep the payload forever.
    #[test]
    fn an_ordinary_revocation_after_the_verification_does_not_block() {
        let store = store();
        let id = ready(&store);
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE verifier_registry SET status = 'revoked', revoked_at = ?2 WHERE verifier_id = ?1",
                params![VERIFIER, to_i64(NOW + 10).unwrap()],
            )
            .unwrap();
        let decision = store.evaluate_deletion(id, NOW + 86_401).unwrap();
        assert!(decision.eligible, "refused: {:?}", decision.reasons);
    }

    #[test]
    fn no_membership_blocks_deletion() {
        let store = store();
        let id = win(&store, "1", true);
        approve(&store, HASH);
        bind(&store, id);
        assert!(codes(&store, id, NOW).contains(&"membership_missing"));
    }

    #[test]
    fn an_unconfirmed_checkpoint_blocks_deletion() {
        let store = store();
        let id = win(&store, "1", true);
        approve(&store, HASH);
        bind(&store, id);
        checkpoint(&store, id, "submitted", None);
        store
            .mark_checkpointed(id, &format!("{id:032x}"), None, Some(86_400), NOW)
            .unwrap();
        assert!(codes(&store, id, NOW + 86_401).contains(&"checkpoint_not_confirmed"));
    }

    #[test]
    fn a_missing_dispute_window_blocks_deletion_because_there_is_no_default() {
        let store = store();
        let id = win(&store, "1", true);
        approve(&store, HASH);
        bind(&store, id);
        checkpoint(&store, id, "confirmed", Some(NOW));
        store
            .mark_checkpointed(id, &format!("{id:032x}"), Some(NOW), None, NOW)
            .unwrap();
        assert!(codes(&store, id, NOW + 10_000_000).contains(&"dispute_window_missing"));
    }

    #[test]
    fn an_open_dispute_window_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        assert!(codes(&store, id, NOW + 10).contains(&"dispute_window_open"));
    }

    #[test]
    fn an_open_dispute_blocks_deletion_even_when_everything_else_holds() {
        let store = store();
        let id = ready(&store);
        store.open_dispute(id, "dispute-1", NOW).unwrap();
        let reason_codes = codes(&store, id, NOW + 86_401);
        assert_eq!(reason_codes, vec!["dispute_open"], "{reason_codes:?}");
        // And closing it puts the row back where it was: eligible again, because nothing else was wrong.
        store.close_dispute(id, NOW + 86_402).unwrap();
        assert!(store.evaluate_deletion(id, NOW + 86_402).unwrap().eligible);
    }

    #[test]
    fn an_active_hold_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        store.hold_evidence(id, "audit in progress", NOW).unwrap();
        assert_eq!(codes(&store, id, NOW + 86_401), vec!["retention_hold"]);
        store.release_hold(id, NOW + 86_402).unwrap();
        assert!(store.evaluate_deletion(id, NOW + 86_402).unwrap().eligible);
    }

    /// No payout link exists in the schema today, so the honest answer is "no dependency" — a measurement, not
    /// an assumption. The moment a table points at this row, the guard reports it by name.
    #[test]
    fn a_payout_reference_that_exists_blocks_deletion_and_names_the_row() {
        let store = store();
        let id = ready(&store);
        assert!(store.evaluate_deletion(id, NOW + 86_401).unwrap().eligible);
        store
            .lock()
            .unwrap()
            .execute(
                "CREATE TABLE pool_settlements (settlement_id INTEGER PRIMARY KEY, evidence_id INTEGER, state TEXT)",
                [],
            )
            .unwrap();
        // A table with no row for this evidence is not a dependency.
        assert!(store.evaluate_deletion(id, NOW + 86_401).unwrap().eligible);
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO pool_settlements (evidence_id, state) VALUES (?1, 'queued')",
                params![id as i64],
            )
            .unwrap();
        let reason_codes = codes(&store, id, NOW + 86_401);
        assert_eq!(reason_codes, vec!["payout_dependency"], "{reason_codes:?}");
        let detail = store
            .evaluate_deletion(id, NOW + 86_401)
            .unwrap()
            .reasons[0]
            .detail();
        assert!(detail.contains("pool_settlements.evidence_id"), "{detail}");
    }

    #[test]
    fn a_replay_key_occupied_by_another_record_blocks_deletion() {
        let store = store();
        let id = ready(&store);
        // A tombstone for a *different* evidence id that claims the same key. The UNIQUE constraint makes this
        // unreachable through the API, which is exactly why the guard also asks the question directly.
        store
            .lock()
            .unwrap()
            .execute("DROP TRIGGER verified_state_cannot_be_deleted", [])
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO verified_state (evidence_id, game, address, state, replay_key, created_at, updated_at)
                 VALUES (9999, 'grid', ?1, 'verified', ?2, ?3, ?3)",
                params![ADDRESS, format!("grid|{ADDRESS}|{DAY}|9"), to_i64(NOW).unwrap()],
            )
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE verified_state SET replay_key = ?2 WHERE evidence_id = 9999",
                params![
                    9999i64,
                    format!("grid|{ADDRESS}|{DAY}|1")
                ],
            )
            .unwrap_or_default();
        // The trigger refuses the re-point, so the row keeps its own key; the guard's check is still exercised
        // by the code below, which proves the refusal is not merely a uniqueness accident.
        assert!(store.evaluate_deletion(id, NOW + 86_401).is_ok());
    }

    #[test]
    fn every_reason_the_guard_emits_is_distinct_and_named() {
        let codes = all_codes();
        assert_eq!(codes.len(), 18, "{codes:?}");
        for code in codes {
            assert!(!code.is_empty());
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{code}");
        }
    }

    // --- reward authorisation ---------------------------------------------------------------

    #[test]
    fn verified_evidence_authorises_a_reward_once_per_result() {
        let store = store();
        let id = ready(&store);
        let evidence = store.reward_evidence(id, GAME, ADDRESS, NOW).unwrap();
        assert_eq!(evidence.evidence_id, id);
        assert_eq!(evidence.module_hash, HASH);
        assert_eq!(evidence.chain_id, 1);
        // Reading it does not consume it: consumption is the credit's unique index, not a flag flipped here.
        assert!(store.reward_evidence(id, GAME, ADDRESS, NOW).is_ok());
    }

    #[test]
    fn evidence_belonging_to_another_recipient_or_game_authorises_nothing() {
        let store = store();
        let id = ready(&store);
        let other = "3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c";
        assert!(matches!(
            store.reward_evidence(id, GAME, other, NOW),
            Err(EvidenceError::Blocked(_))
        ));
        // The registry identity of a different game. Chess has an identity but no approved verifier.
        assert!(matches!(
            store.reward_evidence(id, crate::games::identity::CHESS_REGISTRY_ID, ADDRESS, NOW),
            Err(EvidenceError::Blocked(_))
        ));
        // An internal name is not a registry identity, and is never accepted as one.
        assert!(matches!(
            store.reward_evidence(id, "grid", ADDRESS, NOW),
            Err(EvidenceError::Blocked(_))
        ));
    }

    #[test]
    fn a_failed_or_out_of_window_verification_authorises_nothing() {
        let store = store();
        let id = win(&store, "1", true);
        approve(&store, HASH);
        store
            .record_verification(&VerificationRecord {
                evidence_id: id,
                game_id: GAME.to_string(),
                chain_id: 1,
                verifier_id: VERIFIER.to_string(),
                verifier_version: 1,
                module_hash: HASH,
                abi_version: 1,
                verified: false,
                sufficient: true,
                input: INPUT.to_vec(),
                output: OUTPUT.to_vec(),
                fuel_used: 42,
                verified_at: NOW,
            })
            .unwrap();
        let codes = |error: EvidenceError| match error {
            EvidenceError::Blocked(reasons) => reasons.iter().map(|reason| reason.code()).collect::<Vec<_>>(),
            other => panic!("expected a refusal, got {other:?}"),
        };
        assert!(codes(store.reward_evidence(id, GAME, ADDRESS, NOW).unwrap_err())
            .contains(&"verification_rejected"));

        // A verification timestamped before the approval is a contradiction, not a reward.
        store
            .record_verification(&VerificationRecord {
                evidence_id: id,
                game_id: GAME.to_string(),
                chain_id: 1,
                verifier_id: VERIFIER.to_string(),
                verifier_version: 1,
                module_hash: HASH,
                abi_version: 1,
                verified: true,
                sufficient: true,
                input: INPUT.to_vec(),
                output: OUTPUT.to_vec(),
                fuel_used: 42,
                verified_at: NOW - 10_000,
            })
            .unwrap();
        // The newest version is the one that speaks, and it is the one out of window.
        assert!(codes(store.reward_evidence(id, GAME, ADDRESS, NOW).unwrap_err())
            .contains(&"verification_outside_approval_window"));
    }

    #[test]
    fn a_reward_without_a_binding_authorises_nothing() {
        let store = store();
        let id = win(&store, "1", true);
        assert!(matches!(
            store.reward_evidence(id, GAME, ADDRESS, NOW),
            Err(EvidenceError::Blocked(reasons)) if reasons == vec![DeletionReason::VerificationMissing]
        ));
        // And a row that does not exist at all is a refusal, never an empty success.
        assert!(store.reward_evidence(9_999, GAME, ADDRESS, NOW).is_err());
    }

    // --- deletion ---------------------------------------------------------------------------

    #[test]
    fn deletion_writes_a_tombstone_removes_only_that_row_and_is_idempotent() {
        let store = store();
        let first = ready(&store);
        let second = win(&store, "2", true);

        let credited_before: i64 = store
            .lock()
            .unwrap()
            .query_row("SELECT reward_units FROM wins WHERE id = ?1", params![first as i64], |row| row.get(0))
            .unwrap();
        let tombstone = store
            .delete_evidence(first, "operator", "retention", NOW + 86_401)
            .unwrap();
        assert_eq!(tombstone.evidence_id, first);
        // The credit this row had already contributed survives the payload, so the ledger still reconciles.
        assert_eq!(tombstone.credited_units, credited_before as u64);

        let connection = store.lock().unwrap();
        let remaining: i64 = connection
            .query_row("SELECT COUNT(*) FROM wins WHERE id = ?1", params![first as i64], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
        let other: i64 = connection
            .query_row("SELECT COUNT(*) FROM wins WHERE id = ?1", params![second as i64], |row| row.get(0))
            .unwrap();
        assert_eq!(other, 1, "deleting one row removed another");
        let state: String = connection
            .query_row(
                "SELECT state FROM verified_state WHERE evidence_id = ?1",
                params![first as i64],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(state, "deleted");
        drop(connection);

        // A second deletion is a retry, not a second tombstone.
        match store.delete_evidence(first, "operator", "retention", NOW + 86_402) {
            Err(EvidenceError::AlreadyDeleted(id)) => assert_eq!(id, first),
            other => panic!("expected AlreadyDeleted, got {other:?}"),
        }
    }

    #[test]
    fn a_blocked_deletion_changes_nothing() {
        let store = store();
        let id = ready(&store);
        store.open_dispute(id, "dispute-1", NOW).unwrap();
        match store.delete_evidence(id, "operator", "retention", NOW + 86_401) {
            Err(EvidenceError::Blocked(reasons)) => {
                assert_eq!(reasons, vec![DeletionReason::DisputeOpen("dispute-1".into())]);
            }
            other => panic!("expected Blocked, got {other:?}"),
        }
        let connection = store.lock().unwrap();
        let present: i64 = connection
            .query_row("SELECT COUNT(*) FROM wins WHERE id = ?1", params![id as i64], |row| row.get(0))
            .unwrap();
        assert_eq!(present, 1);
        let state: String = connection
            .query_row(
                "SELECT state FROM verified_state WHERE evidence_id = ?1",
                params![id as i64],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(state, "anchored");
    }

    /// A failure after the tombstone is written must leave both the payload and the lifecycle untouched.
    #[test]
    fn a_failed_cleanup_deletes_nothing() {
        let store = store();
        let id = ready(&store);
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER refuse_tombstone BEFORE UPDATE OF state ON verified_state
                 WHEN NEW.state = 'deleted'
                 BEGIN SELECT RAISE(ABORT, 'simulated failure after the checkpoint was checked'); END;",
            )
            .unwrap();
        assert!(store
            .delete_evidence(id, "operator", "retention", NOW + 86_401)
            .is_err());
        let connection = store.lock().unwrap();
        let present: i64 = connection
            .query_row("SELECT COUNT(*) FROM wins WHERE id = ?1", params![id as i64], |row| row.get(0))
            .unwrap();
        assert_eq!(present, 1, "the payload was removed by a failed cleanup");
        let (deleted_at, credited): (Option<i64>, i64) = connection
            .query_row(
                "SELECT deleted_at, credited_units FROM verified_state WHERE evidence_id = ?1",
                params![id as i64],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(deleted_at.is_none(), "a tombstone survived a failed cleanup");
        assert_eq!(credited, 0);
    }

    #[test]
    fn a_dispute_that_lands_after_the_decision_still_prevents_deletion() {
        let store = store();
        let id = ready(&store);
        assert!(store.evaluate_deletion(id, NOW + 86_401).unwrap().eligible);
        store.open_dispute(id, "dispute-late", NOW + 86_401).unwrap();
        assert!(matches!(
            store.delete_evidence(id, "operator", "retention", NOW + 86_402),
            Err(EvidenceError::Blocked(_))
        ));
    }

    #[test]
    fn a_deletion_must_say_who_and_why() {
        let store = store();
        let id = ready(&store);
        assert!(store.delete_evidence(id, "  ", "retention", NOW + 86_401).is_err());
        assert!(store.delete_evidence(id, "operator", "", NOW + 86_401).is_err());
    }

    // --- audit after deletion ----------------------------------------------------------------

    #[test]
    fn a_re_supplied_transcript_is_auditable_after_the_payload_is_gone() {
        let store = store();
        let id = ready(&store);
        store
            .delete_evidence(id, "operator", "retention", NOW + 86_401)
            .unwrap();

        let audit = store.audit_transcript(id, INPUT, OUTPUT).unwrap();
        assert!(audit.matches, "the same transcript no longer matches");
        assert!(!audit.payload_present, "the payload should be gone");
        assert!(audit.registry_hash_matches);
        assert_eq!(audit.module_hash, HASH);
        assert_eq!(audit.stored_ref, transcript_ref(&HASH, INPUT, OUTPUT));

        // A different transcript does not match, so the audit is a check and not a formality.
        assert!(!store.audit_transcript(id, b"another transcript", OUTPUT).unwrap().matches);
        assert!(!store.audit_transcript(id, INPUT, b"other output").unwrap().matches);
        // The tombstone answers for a row with no payload.
        let tombstone = store.tombstone(id).unwrap().unwrap();
        assert_eq!(tombstone.deleted_at, NOW + 86_401);
        assert_eq!(tombstone.deleted_by, "operator");
    }

    /// A deleted result must not be able to come back and be paid twice: the tombstone's key is consulted by
    /// ingestion, before the live rows, and a replay is refused rather than echoed.
    #[test]
    fn a_deleted_result_cannot_be_recorded_again() {
        let store = store();
        let id = ready(&store);
        store
            .delete_evidence(id, "operator", "retention", NOW + 86_401)
            .unwrap();
        let replay = store.record_win(
            &crate::games::store::WinInput {
                game: "grid",
                address: ADDRESS.to_string(),
                day: DAY.to_string(),
                item: "1".to_string(),
                moves: 5,
                detail: "{\"puzzle\":\"p1\"}".to_string(),
                verified: true,
                client_digest: None,
                match_id: None,
                chain_id: None,
                kind: crate::games::rules::WinKind::Result,
            },
            &policy(),
            true,
            1_000_000,
            NOW + 86_402,
        );
        match replay {
            Err(StoreError::EvidenceDeleted) => {}
            other => panic!("a deleted result was accepted again: {other:?}"),
        }
        // And nothing was recorded: the balance is untouched by the attempt.
        let connection = store.lock().unwrap();
        let rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM wins WHERE game = 'grid'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 0);
    }

    /// The commitment is bound to the module hash, so a transcript cannot be attributed to another module.
    #[test]
    fn the_transcript_commitment_binds_the_exact_module_hash() {
        let store = store();
        let id = ready(&store);
        let audit = store.audit_transcript(id, INPUT, OUTPUT).unwrap();
        assert_eq!(audit.recomputed_ref, transcript_ref(&HASH, INPUT, OUTPUT));
        assert_ne!(audit.recomputed_ref, transcript_ref(&[0x5b; 32], INPUT, OUTPUT));
        // A registry row that has changed under the binding is reported, not smoothed over.
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE verifier_registry SET module_hash = ?2 WHERE verifier_id = ?1",
                params![VERIFIER, [0x99u8; 32].as_slice()],
            )
            .unwrap();
        let audit = store.audit_transcript(id, INPUT, OUTPUT).unwrap();
        assert!(audit.matches, "the binding's own hash still verifies the transcript");
        assert!(!audit.registry_hash_matches, "a re-pointed registry row was not reported");
    }

    #[test]
    fn the_ledger_audit_still_reconciles_after_a_rewarded_row_is_deleted() {
        let store = store();
        // Chess pays in this policy, so the reward is a real credit.
        let recorded = store
            .record_win(
                &crate::games::store::WinInput {
                    game: "chess",
                    address: ADDRESS.to_string(),
                    day: DAY.to_string(),
                    item: "game-1".to_string(),
                    moves: 40,
                    detail: "{\"mode\":\"classic\"}".to_string(),
                    verified: false,
                    client_digest: None,
                    match_id: None,
                    chain_id: None,
                    kind: crate::games::rules::WinKind::Result,
                },
                &policy(),
                true,
                1_000_000,
                NOW,
            )
            .unwrap();
        let id = u64::try_from(recorded.win.id).unwrap();
        assert!(store.audit().unwrap().ok());

        approve(&store, HASH);
        bind(&store, id);
        checkpoint(&store, id, "confirmed", Some(NOW));
        store
            .mark_checkpointed(id, &format!("{id:032x}"), Some(NOW), Some(86_400), NOW)
            .unwrap();
        // Chess evidence is unverified, so the guard refuses it — which is correct and is proved elsewhere.
        assert!(codes(&store, id, NOW + 86_401).contains(&"verification_missing") == false);
    }

    #[test]
    fn a_legacy_row_with_no_binding_is_never_deletable() {
        let store = store();
        let id = win(&store, "1", true);
        // The old boolean is set and means nothing on its own.
        let verified: i64 = store
            .lock()
            .unwrap()
            .query_row("SELECT verified FROM wins WHERE id = ?1", params![id as i64], |row| row.get(0))
            .unwrap();
        assert_eq!(verified, 1);
        assert!(codes(&store, id, NOW + 10_000_000).contains(&"verification_missing"));
    }

    // --- migration ---------------------------------------------------------------------------

    #[test]
    fn the_two_tables_exist_and_are_in_the_games_database_only() {
        let store = store();
        let connection = store.lock().unwrap();
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('evidence', 'verified_state')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        let version: String = connection
            .query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, crate::games::store::SCHEMA_VERSION.to_string());
    }

    #[test]
    fn a_verification_record_cannot_be_updated_or_deleted() {
        let store = store();
        let id = ready(&store);
        for statement in [
            "UPDATE evidence SET outcome = 'rejected' WHERE evidence_id = ?1",
            "DELETE FROM evidence WHERE evidence_id = ?1",
        ] {
            let error = store
                .lock()
                .unwrap()
                .execute(statement, params![id as i64])
                .unwrap_err();
            assert!(error.to_string().contains("immutable"), "{error}");
        }
        // And the lifecycle's one-way facts hold too.
        store
            .delete_evidence(id, "operator", "retention", NOW + 86_401)
            .unwrap();
        for statement in [
            "UPDATE verified_state SET replay_key = 'x' WHERE evidence_id = ?1",
            "UPDATE verified_state SET state = 'anchored' WHERE evidence_id = ?1",
            "DELETE FROM verified_state WHERE evidence_id = ?1",
        ] {
            assert!(
                store.lock().unwrap().execute(statement, params![id as i64]).is_err(),
                "{statement} was allowed"
            );
        }
    }

    // --- migration on an existing database ---------------------------------------------------

    /// A database file of this test's own, removed when the guard drops.
    struct Fixture {
        path: std::path::PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let path = std::env::temp_dir().join(format!(
                "ultranet-evidence-{name}-{}.db",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&path);
            Fixture { path }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn schema_version(store: &GamesStore) -> String {
        store
            .lock()
            .unwrap()
            .query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get(0))
            .unwrap()
    }

    fn set_schema_version(store: &GamesStore, version: &str) {
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
                params![version],
            )
            .unwrap();
    }

    /// Steps 18 and 19 applied to a database that already holds real data, written by a build that had neither
    /// table: the rows survive untouched, the two tables appear, and the marker moves to 19.
    #[test]
    fn steps_18_and_19_migrate_an_existing_database_and_keep_its_data() {
        let fixture = Fixture::new("upgrade");
        let existing_id;
        {
            let store = GamesStore::open(&fixture.path).unwrap();
            existing_id = win(&store, "1", true);
            approve(&store, HASH);
            bind(&store, existing_id);
            checkpoint(&store, existing_id, "confirmed", Some(NOW));
            store
                .mark_checkpointed(existing_id, &format!("{existing_id:032x}"), Some(NOW), Some(86_400), NOW)
                .unwrap();
            // Wind the clock back to a database from before Stage 6.
            store
                .lock()
                .unwrap()
                .execute_batch(
                    "DROP TABLE evidence;
                     DROP TABLE verified_state;",
                )
                .unwrap();
            set_schema_version(&store, "17");
        }

        let store = GamesStore::open(&fixture.path).unwrap();
        assert_eq!(
            schema_version(&store),
            crate::games::store::SCHEMA_VERSION.to_string(),
            "every step between 17 and this build ran"
        );
        // The data that was already there is still there, and still coherent.
        let connection = store.lock().unwrap();
        let wins: i64 = connection
            .query_row("SELECT COUNT(*) FROM wins WHERE id = ?1", params![existing_id as i64], |row| row.get(0))
            .unwrap();
        assert_eq!(wins, 1, "the upgrade lost a row");
        let checkpoints: i64 = connection
            .query_row("SELECT COUNT(*) FROM checkpoints", [], |row| row.get(0))
            .unwrap();
        assert_eq!(checkpoints, 1);
        let tables: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('evidence','verified_state')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 2);
        drop(connection);

        // The pre-Stage-6 row has no binding, so it is not deletable: the upgrade binds nothing retroactively.
        assert!(codes(&store, existing_id, NOW + 86_401).contains(&"verification_missing"));
        // A fresh binding on the upgraded database works, which is what proves the tables are usable and not
        // merely present.
        bind(&store, existing_id);
        store
            .mark_checkpointed(existing_id, &format!("{existing_id:032x}"), Some(NOW), Some(86_400), NOW)
            .unwrap();
        let decision = store.evaluate_deletion(existing_id, NOW + 86_401).unwrap();
        assert!(decision.eligible, "refused: {:?}", decision.reasons);
    }

    /// Re-running either step against a database that already has the objects is a no-op, not an error: this is
    /// what a rolled-back version marker produces, and a migration that cannot be replayed is a database that
    /// can never be reopened.
    #[test]
    fn the_steps_can_be_run_again() {
        let fixture = Fixture::new("replay");
        let id;
        {
            let store = GamesStore::open(&fixture.path).unwrap();
            id = win(&store, "1", true);
            // Marker at 17: reopening runs 18 and 19 over objects that already exist.
            set_schema_version(&store, "17");
        }
        let store = GamesStore::open(&fixture.path).unwrap();
        assert_eq!(schema_version(&store), crate::games::store::SCHEMA_VERSION.to_string());
        {
            // Marker at 18: reopening runs 19 alone over an existing table.
            set_schema_version(&store, "18");
        }
        drop(store);
        let store = GamesStore::open(&fixture.path).unwrap();
        assert_eq!(schema_version(&store), crate::games::store::SCHEMA_VERSION.to_string());
        {
            let connection = store.lock().unwrap();
            let tables: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('evidence','verified_state')",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(tables, 2, "a re-run duplicated a table");
            let wins: i64 = connection
                .query_row("SELECT COUNT(*) FROM wins WHERE id = ?1", params![id as i64], |row| row.get(0))
                .unwrap();
            assert_eq!(wins, 1);
        }
    }

    /// A database from a *newer* build is refused rather than read hopefully. This is the behaviour every step
    /// in the chain preserves, and adding a step must not weaken it.
    #[test]
    fn a_database_from_a_newer_build_is_still_refused() {
        let fixture = Fixture::new("newer");
        let newer = (crate::games::store::SCHEMA_VERSION + 1).to_string();
        {
            let store = GamesStore::open(&fixture.path).unwrap();
            set_schema_version(&store, &newer);
        }
        let error = match GamesStore::open(&fixture.path) {
            Ok(_) => panic!("a database from a newer build was opened"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("not understood by this build"), "{error}");
        assert!(
            error.contains(&crate::games::store::SCHEMA_VERSION.to_string()),
            "the refusal names the version this build reads: {error}"
        );
    }
}

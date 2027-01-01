//! The games database: wins, balances, payouts and anchored days, in one SQLite file.
//!
//! Every operation that decides or moves money runs inside a single `IMMEDIATE` transaction, so the
//! counters a rule reads and the reward it writes cannot disagree, even when requests overlap. The
//! counters are not separate columns that could drift: they are `COUNT`s over `wins`, the only
//! source of truth. [`GamesStore::audit`] re-derives every balance from `wins` and `payouts` and
//! reports any disagreement, which is what an operator should run before trusting a restored backup.

use super::evidence::VerificationRecord;
use super::rules::{self, Counters, Policy, RecordedReason, Solvency, Verdict, WinKind, GAME_CHESS};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use thiserror::Error;

/// The schema this build writes. 1 was the games and payouts tables; 2 adds the game registry; 3 adds the
/// durable accounting of peer anchors (`peer_usage.rs`); 4 adds the registry's anchor attempts
/// (`registry_anchor.rs`), so the registry day is anchored under the same fail-closed rules; 5 adds wallet
/// sign-in; 6 adds the AppChain-bound game catalog; 7 the reward pools; 8 their payouts; 9 adds hosting
/// model, endpoint, category, ULTRA utility and publication to a catalog game; 10 adds what the platform has
/// observed about an owner-hosted endpoint (see `hosting.rs`); 11 adds the verifier registry and its test
/// vectors; 12 adds checkpoints and their exact evidence membership; 13 adds the bytes each test vector
/// names, so an approval can execute it instead of trusting a hash it cannot run; 14 adds the signed
/// game events a resignation or an agreed draw is proved by; 15 adds the match registrations those events
/// are bound to; 16 adds the per-player Grid boards a v2 day is played on, and the version and aggregate
/// columns that let a day say which derivation it was opened under; 17 adds the index the board retention
/// pass deletes by; 18 adds the per-row verification binding; 19 adds the lifecycle record beside it; 20
/// adds the immutable link from a reward obligation to the evidence that justified it; 21 adds entry
/// charges; 22 adds the match a result belongs to — `wins.match_id` and `wins.chain_id`, unique per match
/// while set — and widens the event kinds a match may be settled by to include `result`. No step deletes a
/// row: pruning is the service's job, on the service's clock. 23 adds `platform_games.verification_kind`, so
/// a pool can record whether a game's payments rest on a WASM module or on the engine compiled into the
/// service; the built-in games need that distinction because UltraGrid has no module at all; 24 adds the
/// identity link that binds Ultra Chess's catalog listing to the built-in runtime it is played on; 25 adds
/// the Random start the service issued to a wallet for one UTC day — the position a Random game is played
/// from, so that the client can no longer choose it; 26 adds the PvP stake; 27 the declaration's own nonce and
/// timestamp; 28 `playing` among a match's states; 29 the table a PvP game's plies are kept in; 30 the `mode` a
/// match is played under, which is what makes an Anti-Chess PvP game recordable at all — a match that does not name
/// one is Classic, and every row that exists at the upgrade becomes exactly that.
pub(crate) const SCHEMA_VERSION: i64 = 30;
pub const UTC_DAY_SECONDS: u64 = 86_400;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("games database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("games database lock was poisoned")]
    LockPoisoned,
    #[error("games data encoding error: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("a number is outside SQLite's safe integer range")]
    NumericRange,
    #[error("games record is malformed: {0}")]
    Malformed(String),
    /// A chess game id is already recorded for a different address or day, or an event is already recorded
    /// for this match. Either way the second write names something the first one already settled.
    #[error("that game id belongs to a different result")]
    Conflict,
    /// The result's evidence was deleted under the Stage 6 retention policy, so its replay key is permanently
    /// spent. There is no stored result to hand back — the payload is gone on purpose — so this is a refusal
    /// rather than a duplicate. Treated exactly like a replay it is: one submission, one key, one prize.
    #[error("that result's evidence was deleted and its key cannot be used again")]
    EvidenceDeleted,
    /// A signed event is already recorded for this match, or this exact event was recorded before.
    #[error("this match already has that event recorded")]
    AlreadyRecorded,
    /// A win is already recorded for this match. `(game, chain_id, match_id)` names one result, not a stream.
    #[error("this match already has a recorded result")]
    MatchResultExists,
    /// The verification binding could not be written. The whole result is refused rather than committing a
    /// receipt that claims a verification nothing supports.
    #[error("the verification binding was refused: {0}")]
    Verification(String),
    /// A match with that identity is already registered. Registrations are declarations, not upserts.
    #[error("that match is already registered")]
    MatchExists,
    /// An event names a match nobody registered. The write is refused rather than the event being orphaned.
    #[error("no match is registered under that game and id")]
    MatchMissing,
    /// The match exists but is not open: still waiting for the opponent's signature, or already settled.
    #[error("that match is {0} and cannot take that write")]
    MatchNotOpen(String),
    /// A staked match cannot begin until both sides have staked. The two holds are checked in the same statement
    /// that writes `playing`, so there is no instant in which a match is playing with one stake.
    #[error("both sides must stake before the match can begin")]
    MatchStakesNotHeld,
    /// A ply is already in the transcript. One ply is one move: a second one for the same number would either
    /// replace what a player signed or split the game in two, and the primary key refuses both.
    #[error("ply {0} is already in the transcript")]
    MoveConflict(u32),
    #[error("the balance {available} is below the withdrawal minimum {minimum}")]
    BelowMinimum { available: u64, minimum: u64 },
    #[error("today's withdrawal ceiling has been reached")]
    PayoutDailyCap,
    #[error("payout {0} cannot be settled from its current state")]
    NotSettleable(String),
}

pub(super) fn to_i64(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value).map_err(|_| StoreError::NumericRange)
}

pub(super) fn to_u64(value: i64) -> Result<u64, StoreError> {
    u64::try_from(value).map_err(|_| StoreError::NumericRange)
}

/// The four columns of an issued Random start, read as SQLite gives them.
fn read_chess_start(row: &Row<'_>) -> rusqlite::Result<(String, String, String, i64)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

/// The same row, with the integer narrowed to the type a caller uses. A negative timestamp is a damaged row.
fn chess_start_row(stored: (String, String, String, i64)) -> Result<ChessStartRow, StoreError> {
    let (day, address, fen, created_at) = stored;
    Ok(ChessStartRow { day, address, fen, created_at: to_u64(created_at)? })
}

/// A 32-byte blob out of the database, or a named error when the row is damaged. A seed or a commitment
/// that is not 32 bytes is a corrupt row, never something to round or pad.
fn blob32(value: Vec<u8>, what: &str) -> Result<[u8; 32], StoreError> {
    value
        .try_into()
        .map_err(|_| StoreError::Malformed(format!("a stored {what} is not 32 bytes")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Rewarded,
    Recorded,
}

impl Outcome {
    fn code(self) -> &'static str {
        match self {
            Outcome::Rewarded => "rewarded",
            Outcome::Recorded => "recorded",
        }
    }

    fn parse(value: &str) -> Result<Outcome, StoreError> {
        match value {
            "rewarded" => Ok(Outcome::Rewarded),
            "recorded" => Ok(Outcome::Recorded),
            other => Err(StoreError::Malformed(format!("unknown outcome {other}"))),
        }
    }
}

/// A verified (or, for chess, reported) win about to be recorded.
#[derive(Clone, Debug)]
pub struct WinInput {
    pub game: &'static str,
    pub address: String,
    /// UTC day, `YYYY-MM-DD`.
    pub day: String,
    /// Grid: the level `0..9`. Chess: the game id.
    pub item: String,
    pub moves: u32,
    /// JSON the roots are rebuilt from (Grid: the puzzle id; Chess: mode and plies).
    pub detail: String,
    /// Whether the server replayed and proved this win. Grid yes, chess no, and the record says so.
    pub verified: bool,
    pub client_digest: Option<[u8; 32]>,
    /// The match this result belongs to, for a result that arrived as a signed event. `None` for the
    /// ingestion paths that predate matches, and for Grid, whose wins are a level and not a match.
    ///
    /// The pair is set together or not at all: a match id without its chain would name a match on no
    /// particular AppChain, which is not what the event said.
    pub match_id: Option<String>,
    pub chain_id: Option<u32>,
    /// What this win is, for the reward rule. A Grid level is worth nothing on its own; a Grid completion is
    /// paid from the game's pool; everything else is a result the per-result rule decides.
    pub kind: WinKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinRecord {
    pub id: i64,
    pub game: String,
    pub address: String,
    pub day: String,
    pub item: String,
    pub moves: u32,
    pub detail: String,
    pub verified: bool,
    pub reward_units: u64,
    pub outcome: Outcome,
    pub reason: Option<RecordedReason>,
    pub created_at: u64,
    /// The match this result settles, when it arrived as a signed event. See [`WinInput::match_id`].
    pub match_id: Option<String>,
    pub chain_id: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Recorded {
    pub win: WinRecord,
    /// True when this exact win had already been recorded: the answer is replayed, nothing is added.
    pub duplicate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayoutState {
    Queued,
    Signed,
    Submitted,
    Confirmed,
    Failed,
}

impl PayoutState {
    pub fn code(self) -> &'static str {
        match self {
            PayoutState::Queued => "queued",
            PayoutState::Signed => "signed",
            PayoutState::Submitted => "submitted",
            PayoutState::Confirmed => "confirmed",
            PayoutState::Failed => "failed",
        }
    }

    fn parse(value: &str) -> Result<PayoutState, StoreError> {
        Ok(match value {
            "queued" => PayoutState::Queued,
            "signed" => PayoutState::Signed,
            "submitted" => PayoutState::Submitted,
            "confirmed" => PayoutState::Confirmed,
            "failed" => PayoutState::Failed,
            other => {
                return Err(StoreError::Malformed(format!(
                    "unknown payout state {other}"
                )))
            }
        })
    }

    pub fn is_open(self) -> bool {
        matches!(
            self,
            PayoutState::Queued | PayoutState::Signed | PayoutState::Submitted
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayoutRow {
    pub id: String,
    pub address: String,
    pub amount_units: u64,
    pub fee_units: Option<u64>,
    pub state: PayoutState,
    /// The signed request, persisted before it is ever submitted so a retry is always the same bytes.
    pub envelope: Option<String>,
    pub tx_hash: Option<String>,
    pub nonce: Option<u64>,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    /// When the request was signed. Confirmation timeouts run from here, not from when it was queued,
    /// so a payout held back while payments were paused is not timed out the moment they resume.
    pub signed_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayCount {
    pub game: String,
    pub rewarded: u64,
    pub recorded: u64,
}

#[derive(Clone, Debug)]
pub struct WalletView {
    pub address: String,
    pub credited: u64,
    pub paid: u64,
    pub reserved: u64,
    /// `credited - paid - reserved`: what a withdrawal would pay.
    pub available: u64,
    pub open_payout: Option<PayoutRow>,
    pub today: Vec<DayCount>,
    pub recent: Vec<WinRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceState {
    /// Whether new wins are accepted at all.
    pub accepting: bool,
    /// Whether payouts are signed and submitted.
    pub paying: bool,
    pub reason: Option<String>,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DayRow {
    pub day: String,
    pub game: String,
    pub prev_root: Option<Vec<u8>>,
    pub prev_anchor_sequence: Option<u64>,
    pub seed: Option<Vec<u8>>,
    pub commitment: Option<Vec<u8>>,
    pub results_root: Option<Vec<u8>>,
    pub day_root: Option<Vec<u8>>,
    /// `open`, `closing`, `anchored` (submitted) or `confirmed` (seen on the ledger).
    pub state: String,
    pub anchor_tx: Option<String>,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub updated_at: u64,
    /// Which derivation this day was opened under: 1 is the shared board (`seed`, `commitment`), 2 is one
    /// board per player (`grid_boards`, `aggregate`). A day already anchored is never recomputed, so this
    /// value, not the build, decides how a day closes.
    pub root_version: u8,
    /// The v2 aggregate: every accepted player's board commitment, sorted by raw address. `None` until the
    /// day closes, and `days.commitment` stays `None` for a v2 day because there is no single board.
    pub aggregate: Option<Vec<u8>>,
}

/// One player's board for one day, as it was first derived. Frozen: a player's puzzles must not change
/// while they are playing them, whatever the ledger or a later build would derive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridBoardRow {
    pub day: String,
    pub address: String,
    pub seed: [u8; 32],
    pub commitment: [u8; 32],
}

/// The Random start the service issued to one wallet on one UTC day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChessStartRow {
    pub day: String,
    pub address: String,
    /// The six-field FEN, as it was stored. Served and compared verbatim: a re-spelling of the same position is a
    /// different string, and the report is compared as a string.
    pub fen: String,
    pub created_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditReport {
    pub issues: Vec<String>,
}

impl AuditReport {
    pub fn ok(&self) -> bool {
        self.issues.is_empty()
    }
}

#[derive(Clone)]
pub struct GamesStore {
    connection: Arc<Mutex<Connection>>,
    /// The database file, if it is one (not `:memory:`). The fence file lives beside it (`fence.rs`).
    pub(super) path: Option<std::path::PathBuf>,
}

const WIN_COLUMNS: &str = "id, game, address, day, item, moves, detail, verified, reward_units, outcome, \
     reason, created_at, match_id, chain_id";

fn win_from_row(row: &rusqlite::Row<'_>) -> Result<WinRecord, StoreError> {
    let reason: Option<String> = row.get(10)?;
    Ok(WinRecord {
        id: row.get(0)?,
        game: row.get(1)?,
        address: row.get(2)?,
        day: row.get(3)?,
        item: row.get(4)?,
        moves: u32::try_from(row.get::<_, i64>(5)?).map_err(|_| StoreError::NumericRange)?,
        detail: row.get(6)?,
        verified: row.get::<_, i64>(7)? != 0,
        reward_units: to_u64(row.get(8)?)?,
        outcome: Outcome::parse(&row.get::<_, String>(9)?)?,
        reason: reason.as_deref().and_then(RecordedReason::from_code),
        created_at: to_u64(row.get(11)?)?,
        match_id: row.get(12)?,
        chain_id: row
            .get::<_, Option<i64>>(13)?
            .map(|value| u32::try_from(value).map_err(|_| StoreError::NumericRange))
            .transpose()?,
    })
}

const PAYOUT_COLUMNS: &str =
    "id, address, amount_units, fee_units, state, envelope, tx_hash, nonce, attempts, last_error, created_at, updated_at, signed_at";

fn payout_from_row(row: &rusqlite::Row<'_>) -> Result<PayoutRow, StoreError> {
    Ok(PayoutRow {
        id: row.get(0)?,
        address: row.get(1)?,
        amount_units: to_u64(row.get(2)?)?,
        fee_units: row.get::<_, Option<i64>>(3)?.map(to_u64).transpose()?,
        state: PayoutState::parse(&row.get::<_, String>(4)?)?,
        envelope: row.get(5)?,
        tx_hash: row.get(6)?,
        nonce: row.get::<_, Option<i64>>(7)?.map(to_u64).transpose()?,
        attempts: u32::try_from(row.get::<_, i64>(8)?).map_err(|_| StoreError::NumericRange)?,
        last_error: row.get(9)?,
        created_at: to_u64(row.get(10)?)?,
        updated_at: to_u64(row.get(11)?)?,
        signed_at: row.get::<_, Option<i64>>(12)?.map(to_u64).transpose()?,
    })
}

impl GamesStore {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if path != Path::new(":memory:") {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        StoreError::Malformed(format!(
                            "cannot create {}: {error}",
                            parent.display()
                        ))
                    })?;
                }
            }
        }
        let connection = Connection::open(path)?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        migrate(&connection)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            path: (path != Path::new(":memory:")).then(|| path.to_path_buf()),
        })
    }

    /// Open an **existing** database with no ability to write it, for operator reports (`usage.rs`).
    ///
    /// Unlike [`open`](Self::open) this never creates the file or its parent directory, never runs the
    /// migration, and never sets the journal mode, because all three write. A database at any schema
    /// version other than this build's is refused rather than read, since a report cannot migrate it
    /// into something it can understand.
    ///
    /// If the database cannot be read under those terms — a WAL file whose companions are missing and
    /// may not be created, a directory the process may not write — this returns an error. It must not
    /// fall back to a writable connection: a report that needs write access to read its own figures
    /// could change the figures it is reporting.
    pub fn open_read_only(path: &Path) -> Result<Self, StoreError> {
        if path == Path::new(":memory:") {
            return Err(StoreError::Malformed(
                "an operator report needs a database file; :memory: holds nothing to report".into(),
            ));
        }
        if !path.exists() {
            return Err(StoreError::Malformed(format!(
                "no database at {}; set RECORDS_DB_PATH",
                path.display()
            )));
        }
        let connection = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| {
            StoreError::Malformed(format!(
                "cannot open {} read-only ({error}); a report never falls back to a writable \
                 connection. If the service is stopped, run `ultranet-records backup` and report \
                 against the copy instead",
                path.display()
            ))
        })?;
        // Per-connection settings only: neither writes to the file.
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        // A report never migrates, so a database from another build is refused. The alternative is
        // reading a schema this code does not understand and printing figures that look authoritative.
        // Two different failures, kept apart on purpose: a database that cannot be read here at all,
        // and one that is readable but not this schema. Calling the first "unknown schema" would send
        // the operator looking for the wrong problem.
        let version: Option<String> = connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| {
                StoreError::Malformed(format!(
                    "cannot read the schema version of {} ({error}); this report needs schema \
                     {SCHEMA_VERSION} and will not read a database it cannot verify",
                    path.display()
                ))
            })?;
        let parsed = version
            .as_deref()
            .and_then(|text| text.trim().parse::<i64>().ok());
        if parsed != Some(SCHEMA_VERSION) {
            return Err(StoreError::Malformed(format!(
                "{} is schema {}; this report needs schema {SCHEMA_VERSION}. Run the build that \
                 matches the database, or report against a copy of it",
                path.display(),
                parsed
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "unknown".to_string())
            )));
        }
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            path: Some(path.to_path_buf()),
        })
    }

    pub(super) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.connection.lock().map_err(|_| StoreError::LockPoisoned)
    }

    // --- service state -------------------------------------------------------------------

    pub fn state(&self) -> Result<ServiceState, StoreError> {
        let connection = self.lock()?;
        let (accepting, paying, reason, updated_at) = connection.query_row(
            "SELECT accepting, paying, reason, updated_at FROM service_state WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )?;
        Ok(ServiceState {
            accepting: accepting != 0,
            paying: paying != 0,
            reason,
            updated_at: to_u64(updated_at)?,
        })
    }

    /// Changes only the switches that are `Some`. The reason is kept for the operator who reads it later.
    pub fn set_state(
        &self,
        accepting: Option<bool>,
        paying: Option<bool>,
        reason: Option<&str>,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        if let Some(value) = accepting {
            connection.execute(
                "UPDATE service_state SET accepting = ?1 WHERE id = 1",
                params![value as i64],
            )?;
        }
        if let Some(value) = paying {
            connection.execute(
                "UPDATE service_state SET paying = ?1 WHERE id = 1",
                params![value as i64],
            )?;
        }
        connection.execute(
            "UPDATE service_state SET reason = ?1, updated_at = ?2 WHERE id = 1",
            params![reason, to_i64(now)?],
        )?;
        Ok(())
    }

    // --- wins ----------------------------------------------------------------------------

    /// Record one win and decide its reward, atomically.
    ///
    /// A win already recorded for the same key is returned as it was (`duplicate`), never rewarded
    /// again. Chess game ids are unique across everything: reusing one for a different address or day
    /// is a [`StoreError::Conflict`], not a second prize.
    ///
    /// `pool_units` is the payout wallet's balance as just read from the chain. The reward is granted
    /// only if everything already owed, plus this reward, plus the reserve fits inside it: the service
    /// never credits a balance it could not pay.
    pub fn record_win(
        &self,
        input: &WinInput,
        policy: &Policy,
        on_chain: bool,
        pool_units: u64,
        now: u64,
    ) -> Result<Recorded, StoreError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (recorded, reward) = Self::insert_win_in_transaction(
            &tx,
            input,
            policy,
            on_chain,
            pool_units,
            now,
            input.verified,
            input.verified,
        )?;
        Self::credit_in_transaction(&tx, &input.address, reward)?;
        tx.commit()?;
        Ok(recorded)
    }

    /// The insert half of [`GamesStore::record_win`], written against a caller's transaction.
    ///
    /// It exists so a result that arrives as a signed event can be stored **with** the event that proves it,
    /// and with the binding that proves a verifier judged it, in one transaction: a crash cannot leave a
    /// settled match with no receipt, a receipt for a match nobody settled, or a receipt that says
    /// `verified` with nothing behind it.
    ///
    /// `verified` is the column the row is written with, and the reward is returned rather than credited:
    /// the caller credits it only once everything the receipt claims has been written.
    ///
    /// `judged` is what the *reward rule* is told about verification, and it is a separate argument because the
    /// column can honestly lag one write behind inside one transaction: a signed result is inserted unverified and
    /// made verified a few statements later, once the evidence it claims has been written beside it. The two are
    /// always equal except there, and there they differ only within a transaction that commits both or neither.
    #[allow(clippy::too_many_arguments)]
    fn insert_win_in_transaction(
        tx: &rusqlite::Transaction<'_>,
        input: &WinInput,
        policy: &Policy,
        on_chain: bool,
        pool_units: u64,
        now: u64,
        verified: bool,
        judged: bool,
    ) -> Result<(Recorded, u64), StoreError> {
        let game = policy
            .game(input.game)
            .ok_or_else(|| StoreError::Malformed(format!("unknown game {}", input.game)))?;
        // A match binding is a pair or nothing: half of it would name a match on no chain, and a chain with
        // no match would be a claim about where a level was played rather than which game it settled.
        match (&input.match_id, input.chain_id) {
            (Some(_), Some(0)) => {
                return Err(StoreError::Malformed("a match binding names chain 0".into()))
            }
            (Some(_), Some(_)) | (None, None) => {}
            _ => {
                return Err(StoreError::Malformed(
                    "a win names a match id and a chain id, or neither".into(),
                ))
            }
        }

        // A deleted result must not be able to come back. The tombstone carries the same key the lookups below
        // would use, and it is consulted first: after a deletion there is no row to echo, so "duplicate" cannot
        // be answered with a record. The check is the reason a tombstone is worth writing at all — a key that is
        // preserved but never read protects nothing.
        let tombstoned = if input.game == GAME_CHESS {
            tx.query_row(
                "SELECT 1 FROM verified_state WHERE deleted_at IS NOT NULL AND replay_key_game_item = ?1 LIMIT 1",
                params![format!("{}|{}", input.game, input.item)],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        } else {
            tx.query_row(
                "SELECT 1 FROM verified_state WHERE deleted_at IS NOT NULL AND replay_key = ?1 LIMIT 1",
                params![format!(
                    "{}|{}|{}|{}",
                    input.game, input.address, input.day, input.item
                )],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        };
        if tombstoned.is_some() {
            return Err(StoreError::EvidenceDeleted);
        }

        let existing = if input.game == GAME_CHESS {
            tx.query_row(
                &format!("SELECT {WIN_COLUMNS} FROM wins WHERE game = ?1 AND item = ?2"),
                params![input.game, input.item],
                |row| Ok(win_from_row(row)),
            )
            .optional()?
        } else {
            tx.query_row(
                &format!(
                    "SELECT {WIN_COLUMNS} FROM wins WHERE game = ?1 AND address = ?2 AND day = ?3 AND item = ?4"
                ),
                params![input.game, input.address, input.day, input.item],
                |row| Ok(win_from_row(row)),
            )
            .optional()?
        };
        if let Some(found) = existing {
            let win = found?;
            if win.address != input.address || win.day != input.day {
                return Err(StoreError::Conflict);
            }
            return Ok((
                Recorded {
                    win,
                    duplicate: true,
                },
                0,
            ));
        }

        let counters = Self::counters_in_transaction(tx, input)?;

        let owed: i64 = tx.query_row(
            "SELECT COALESCE(SUM(credited - paid), 0) FROM balances",
            [],
            |row| row.get(0),
        )?;
        let solvency = Solvency {
            pool_units,
            outstanding_units: to_u64(owed)?,
            reserve_units: policy.payout_reserve_units,
        };
        // A PvP win is paid by the loser's stake, so the pool must not pay for it as well: the same game would
        // leave the pool 100 units lighter than the rules intend, and nothing in the pool's own books would look
        // wrong. Asked here, inside the transaction that is about to reserve, so the answer cannot race a stake
        // being written, and asked only for a win that names a match — an ordinary result has no stakes to find.
        let staked = match input.match_id.as_deref() {
            Some(match_id) => tx
                .query_row(
                    "SELECT 1 FROM match_stakes WHERE match_id = ?1 LIMIT 1",
                    params![match_id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .is_some(),
            None => false,
        };
        // The kind is part of the rule, not a detail of the caller: a Grid level is answered before any limit or
        // solvency question is asked, because it is worth nothing whatever the day looks like.
        let verdict = rules::decide_win(policy, game, &counters, on_chain, &solvency, input.kind, judged);
        let (outcome, reward, reason) = match verdict {
            // A staked match was already decided by two wallets and a referee; the money for it is the losing
            // side's transfer, not a reservation. Verified, and worth nothing from the pool.
            _ if staked => (Outcome::Recorded, 0, Some(RecordedReason::MatchWasStaked)),
            Verdict::Rewarded { units } => (Outcome::Rewarded, units, None),
            Verdict::Recorded(reason) => (Outcome::Recorded, 0, Some(reason)),
        };

        let recorded = Self::write_win_in_transaction(tx, input, verified, reward, outcome, reason, now)?;
        Ok((recorded, reward))
    }

    /// The one INSERT into `wins`.
    ///
    /// Everything a receipt carries is already decided when it is called: whether the result was verified, what
    /// it paid and why it did not. Two callers exist because the decision is made in two places — the per-result
    /// rule for an ordinary win, and the pool's reservation for a Grid completion — and one INSERT is what stops
    /// the two receipts from drifting apart.
    fn write_win_in_transaction(
        tx: &rusqlite::Transaction<'_>,
        input: &WinInput,
        verified: bool,
        reward: u64,
        outcome: Outcome,
        reason: Option<RecordedReason>,
        now: u64,
    ) -> Result<Recorded, StoreError> {
        // `wins_by_match` is `UNIQUE (game, chain_id, match_id) WHERE match_id IS NOT NULL`, so a second win
        // for a match is refused by the database rather than by a check the caller could skip. It is a
        // separate answer from a duplicate key: a duplicate is the same result again, this is a different one
        // for a match that already has a result.
        let inserted = tx.execute(
            "INSERT INTO wins (game, address, day, item, moves, detail, verified, reward_units, outcome, reason, \
             client, created_at, match_id, chain_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                input.game,
                input.address,
                input.day,
                input.item,
                input.moves as i64,
                input.detail,
                verified as i64,
                to_i64(reward)?,
                outcome.code(),
                reason.map(|r| r.code()),
                input.client_digest.as_ref().map(|d| d.as_slice()),
                to_i64(now)?,
                input.match_id,
                input.chain_id.map(|chain| i64::from(chain)),
            ],
        );
        if let Err(rusqlite::Error::SqliteFailure(error, _)) = &inserted {
            if error.code == rusqlite::ErrorCode::ConstraintViolation && input.match_id.is_some() {
                return Err(StoreError::MatchResultExists);
            }
        }
        inserted?;
        let id = tx.last_insert_rowid();
        Ok(Recorded {
            win: WinRecord {
                id,
                game: input.game.to_string(),
                address: input.address.clone(),
                day: input.day.clone(),
                item: input.item.clone(),
                moves: input.moves,
                detail: input.detail.clone(),
                verified,
                reward_units: reward,
                outcome,
                reason,
                created_at: now,
                match_id: input.match_id.clone(),
                chain_id: input.chain_id,
            },
            duplicate: false,
        })
    }

    /// What has already been rewarded today, read inside the transaction that is about to write the next win.
    fn counters_in_transaction(tx: &rusqlite::Transaction<'_>, input: &WinInput) -> Result<Counters, StoreError> {
        let count = |sql: &str, args: &[&dyn rusqlite::ToSql]| -> Result<u64, StoreError> {
            let value: i64 = tx.query_row(sql, args, |row| row.get(0))?;
            to_u64(value)
        };
        Ok(Counters {
            address_in_game: count(
                "SELECT COUNT(*) FROM wins WHERE game = ?1 AND address = ?2 AND day = ?3 AND outcome = 'rewarded'",
                &[&input.game, &input.address, &input.day],
            )? as u32,
            game: count(
                "SELECT COUNT(*) FROM wins WHERE game = ?1 AND day = ?2 AND outcome = 'rewarded'",
                &[&input.game, &input.day],
            )?,
            global: count(
                "SELECT COUNT(*) FROM wins WHERE day = ?1 AND outcome = 'rewarded'",
                &[&input.day],
            )?,
            client: match &input.client_digest {
                Some(digest) => count(
                    "SELECT COUNT(*) FROM wins WHERE day = ?1 AND client = ?2 AND outcome = 'rewarded'",
                    &[&input.day, &digest.as_slice()],
                )? as u32,
                None => 0,
            },
        })
    }

    /// Record a finished Grid day and reserve its reward from the game's pool, atomically.
    ///
    /// Four things happen in one transaction, and they have to: the guard that all ten boards are really
    /// recorded, the platform's gates on who may be paid, the reservation inside the pool ledger, and the
    /// receipt that says what the day was worth. A crash can leave none of them, and never a credit the day
    /// did not earn or a receipt for money nobody reserved.
    ///
    /// **Nothing is credited to `balances`.** The money belongs to the game's pool and the payout worker pays it
    /// from there, so the legacy balance and the pool path cannot both pay the same day. A pool with no approved
    /// policy, a short pool, or a frozen one records the completion and pays nothing — it never falls back.
    ///
    /// Returns the receipt and, when money was reserved, the credit. A replay returns the receipt it already
    /// wrote and reserves nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn record_grid_completion(
        &self,
        game_id: &str,
        input: &WinInput,
        policy: &Policy,
        on_chain: bool,
        validated: &super::adapter::ValidatedResult,
        result_id: &str,
        credit_id: &str,
        now: u64,
    ) -> Result<(Recorded, Option<super::pools::Credit>), StoreError> {
        debug_assert!(input.kind == WinKind::Completion, "only a completion is recorded this way");
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The day is decided once. A replay is the same receipt again, and reserving a second time is what the
        // pool's own `UNIQUE (game_id, result_id)` would refuse anyway — this answers it as a duplicate instead.
        let existing = tx
            .query_row(
                &format!("SELECT {WIN_COLUMNS} FROM wins WHERE game = ?1 AND address = ?2 AND day = ?3 AND item = ?4"),
                params![input.game, input.address, input.day, input.item],
                |row| Ok(win_from_row(row)),
            )
            .optional()?;
        if let Some(found) = existing {
            // The query already matched game, address, day and item, so this is this day's own receipt: the same
            // question answered again. The money it reserved stands and nothing is reserved twice.
            let win = found?;
            drop(tx);
            return Ok((Recorded { win, duplicate: true }, None));
        }
        // Ten boards, counted from the receipts this service holds and inside the transaction that is about to
        // pay for them. A completion cannot be reserved for nine, whatever the caller believes.
        let levels: i64 = tx.query_row(
            "SELECT COUNT(*) FROM wins WHERE game = ?1 AND address = ?2 AND day = ?3 AND item GLOB '[0-9]'",
            params![input.game, input.address, input.day],
            |row| row.get(0),
        )?;
        let expected = crate::ultragrid::LEVELS_PER_DAY as i64;
        if levels != expected {
            return Err(StoreError::Malformed(format!(
                "a Grid completion needs all {expected} boards; this day has {levels}"
            )));
        }
        let game = policy
            .game(input.game)
            .ok_or_else(|| StoreError::Malformed(format!("unknown game {}", input.game)))?;
        let counters = Self::counters_in_transaction(&tx, input)?;
        let mut credit = None;
        let (outcome, reward, reason) = match rules::completion_gate(policy, game, &counters, on_chain) {
            Err(blocked) => (Outcome::Recorded, 0, Some(blocked)),
            Ok(()) => match super::pools::reserve_in(
                &tx,
                game_id,
                result_id,
                &input.address,
                credit_id,
                validated,
                None,
                now,
            ) {
                Ok((reserved, _created)) => {
                    let units = reserved.amount_units;
                    credit = Some(reserved);
                    (Outcome::Rewarded, units, None)
                }
                Err(error) => (Outcome::Recorded, 0, Some(completion_reason(&error)?)),
            },
        };
        let recorded = Self::write_win_in_transaction(&tx, input, true, reward, outcome, reason, now)?;
        tx.commit()?;
        Ok((recorded, credit))
    }

    /// Credit a reward that has already been decided, inside the caller's transaction.
    ///
    /// Separate from [`GamesStore::insert_win_in_transaction`] on purpose: a receipt may claim `verified`
    /// only once the binding exists, and a balance may be credited only once the receipt is complete. A
    /// zero reward writes nothing, which is how a result nothing judged leaves no balance row at all.
    fn credit_in_transaction(
        tx: &rusqlite::Transaction<'_>,
        address: &str,
        reward: u64,
    ) -> Result<(), StoreError> {
        if reward == 0 {
            return Ok(());
        }
        tx.execute(
            "INSERT INTO balances (address, credited) VALUES (?1, ?2)
             ON CONFLICT(address) DO UPDATE SET credited = credited + ?2",
            params![address, to_i64(reward)?],
        )?;
        Ok(())
    }

    /// A legacy balance that predates the pools, for tests of the older payout path.
    ///
    /// Nothing a player does today produces one for a pool-paid game — that separation is the point of the
    /// cut-over — so the older path's own tests need a fixture that does not go through a result at all.
    #[cfg(test)]
    pub fn credit_legacy_for_test(&self, address: &str, units: u64, now: u64) -> Result<(), StoreError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The money has to be answerable. The audit reconciles every balance against the rewarded receipts that
        // earned it, so the receipt the caller already recorded becomes the one this balance came from — which is
        // exactly what a chess win did before the rule changed.
        tx.execute(
            "UPDATE wins SET reward_units = ?2, outcome = 'rewarded', reason = NULL
              WHERE id = (SELECT id FROM wins WHERE address = ?1 ORDER BY id DESC LIMIT 1)",
            params![address, to_i64(units)?],
        )?;
        Self::credit_in_transaction(&tx, address, units)?;
        tx.commit()?;
        let _ = now;
        Ok(())
    }

    /// For tests of every rule other than solvency: a pool so large it never limits anything.
    #[cfg(test)]
    pub fn record_win_unlimited(
        &self,
        input: &WinInput,
        policy: &Policy,
        on_chain: bool,
        now: u64,
    ) -> Result<Recorded, StoreError> {
        self.record_win(input, policy, on_chain, u64::MAX / 4, now)
    }

    pub fn wins_for_day(&self, game: &str, day: &str) -> Result<Vec<WinRecord>, StoreError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(&format!(
            "SELECT {WIN_COLUMNS} FROM wins WHERE game = ?1 AND day = ?2 ORDER BY id"
        ))?;
        let rows = statement.query_map(params![game, day], |row| Ok(win_from_row(row)))?;
        rows.map(|row| row?).collect()
    }

    /// Every win one address has for one game on one day, oldest first.
    ///
    /// A Grid win is one level: `item` is the level the answer named (`submit_grid_answer`), and the unique
    /// index on `(game, address, day, item)` is what makes a second submission for that level a no-op. So this
    /// is one player's progress through a day, which `wins_for_day` — every player, for the anchor — is not.
    pub fn wins_for_player_day(
        &self,
        game: &str,
        day: &str,
        address: &str,
    ) -> Result<Vec<WinRecord>, StoreError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(&format!(
            "SELECT {WIN_COLUMNS} FROM wins WHERE game = ?1 AND day = ?2 AND address = ?3 ORDER BY id"
        ))?;
        let rows = statement.query_map(params![game, day, address], |row| Ok(win_from_row(row)))?;
        rows.map(|row| row?).collect()
    }

    // --- wallets -------------------------------------------------------------------------

    pub fn wallet(&self, address: &str, today: &str) -> Result<WalletView, StoreError> {
        let connection = self.lock()?;
        let (credited, paid, reserved) = connection
            .query_row(
                "SELECT credited, paid, reserved FROM balances WHERE address = ?1",
                params![address],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
            .unwrap_or((0, 0, 0));
        let (credited, paid, reserved) = (to_u64(credited)?, to_u64(paid)?, to_u64(reserved)?);
        let open_payout = connection
            .query_row(
                &format!(
                    "SELECT {PAYOUT_COLUMNS} FROM payouts WHERE address = ?1 AND state IN ('queued','signed','submitted')"
                ),
                params![address],
                |row| Ok(payout_from_row(row)),
            )
            .optional()?
            .transpose()?;

        let mut today_counts = Vec::new();
        {
            let mut statement = connection.prepare(
                "SELECT game,
                        SUM(CASE WHEN outcome = 'rewarded' THEN 1 ELSE 0 END),
                        SUM(CASE WHEN outcome = 'recorded' THEN 1 ELSE 0 END)
                 FROM wins WHERE address = ?1 AND day = ?2 GROUP BY game ORDER BY game",
            )?;
            let rows = statement.query_map(params![address, today], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                let (game, rewarded, recorded) = row?;
                today_counts.push(DayCount {
                    game,
                    rewarded: to_u64(rewarded)?,
                    recorded: to_u64(recorded)?,
                });
            }
        }

        let mut recent = Vec::new();
        {
            let mut statement = connection.prepare(&format!(
                "SELECT {WIN_COLUMNS} FROM wins WHERE address = ?1 ORDER BY id DESC LIMIT 20"
            ))?;
            let rows = statement.query_map(params![address], |row| Ok(win_from_row(row)))?;
            for row in rows {
                recent.push(row??);
            }
        }

        Ok(WalletView {
            address: address.to_string(),
            credited,
            paid,
            reserved,
            available: credited.saturating_sub(paid).saturating_sub(reserved),
            open_payout,
            today: today_counts,
            recent,
        })
    }

    // --- payouts -------------------------------------------------------------------------

    /// Queue a withdrawal of the address's whole available balance, or return the one already open.
    /// The amount is reserved at once, so the same credit can never be queued twice.
    pub fn create_payout(
        &self,
        address: &str,
        policy: &Policy,
        id: &str,
        day_start: u64,
        now: u64,
    ) -> Result<(PayoutRow, bool), StoreError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let open = tx
            .query_row(
                &format!(
                    "SELECT {PAYOUT_COLUMNS} FROM payouts WHERE address = ?1 AND state IN ('queued','signed','submitted')"
                ),
                params![address],
                |row| Ok(payout_from_row(row)),
            )
            .optional()?
            .transpose()?;
        if let Some(existing) = open {
            return Ok((existing, false));
        }

        let (credited, paid, reserved) = tx
            .query_row(
                "SELECT credited, paid, reserved FROM balances WHERE address = ?1",
                params![address],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
            .unwrap_or((0, 0, 0));
        let available = to_u64(credited)?
            .saturating_sub(to_u64(paid)?)
            .saturating_sub(to_u64(reserved)?);
        if available < policy.withdraw_min_units {
            return Err(StoreError::BelowMinimum {
                available,
                minimum: policy.withdraw_min_units,
            });
        }

        let queued_today: i64 = tx.query_row(
            "SELECT COALESCE(SUM(amount_units), 0) FROM payouts WHERE created_at >= ?1 AND state != 'failed'",
            params![to_i64(day_start)?],
            |row| row.get(0),
        )?;
        if to_u64(queued_today)?.saturating_add(available) > policy.payout_daily_cap_units {
            return Err(StoreError::PayoutDailyCap);
        }

        tx.execute(
            "INSERT INTO payouts (id, address, amount_units, state, attempts, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'queued', 0, ?4, ?4)",
            params![id, address, to_i64(available)?, to_i64(now)?],
        )?;
        tx.execute(
            "UPDATE balances SET reserved = reserved + ?2 WHERE address = ?1",
            params![address, to_i64(available)?],
        )?;
        let row = tx.query_row(
            &format!("SELECT {PAYOUT_COLUMNS} FROM payouts WHERE id = ?1"),
            params![id],
            |row| Ok(payout_from_row(row)),
        )??;
        tx.commit()?;
        Ok((row, true))
    }

    pub fn payout(&self, id: &str) -> Result<Option<PayoutRow>, StoreError> {
        let connection = self.lock()?;
        connection
            .query_row(
                &format!("SELECT {PAYOUT_COLUMNS} FROM payouts WHERE id = ?1"),
                params![id],
                |row| Ok(payout_from_row(row)),
            )
            .optional()?
            .transpose()
    }

    /// The oldest payout that is not finished. Payouts are handled strictly one at a time, in order,
    /// because they share one wallet and therefore one nonce sequence.
    pub fn next_open_payout(&self) -> Result<Option<PayoutRow>, StoreError> {
        let connection = self.lock()?;
        connection
            .query_row(
                &format!(
                    "SELECT {PAYOUT_COLUMNS} FROM payouts WHERE state IN ('queued','signed','submitted')
                     ORDER BY created_at, id LIMIT 1"
                ),
                [],
                |row| Ok(payout_from_row(row)),
            )
            .optional()?
            .transpose()
    }

    /// Every listing→runtime link, as plain pairs, so the resolver stays a pure function with no database in it.
    pub fn identity_links(&self) -> Result<Vec<(String, String)>, StoreError> {
        let connection = self.lock()?;
        identity_links_in(&connection)
    }

    /// The group `id` belongs to. Fails closed: an id the map does not know comes back unchanged.
    pub fn identity_group(&self, id: &str) -> Result<super::identity::IdentityGroup, StoreError> {
        Ok(super::identity::group_of(id, &self.identity_links()?))
    }

    /// Link an owner's listing to the built-in runtime it belongs to, in one transaction.
    ///
    /// Everything is checked before anything is written, so a refusal leaves the table exactly as it was: both
    /// ids must be registry-shaped and different, both catalog rows must exist on the chain the link names,
    /// and neither id may already be part of another link. The constraints on the table repeat the important
    /// half of that, so a writer that bypasses this function still cannot create two listings for one runtime.
    pub fn link_identity(
        &self,
        listing_id: &str,
        runtime_id: &str,
        chain_id: u32,
        actor: &str,
        now: u64,
        note: Option<&str>,
    ) -> Result<bool, StoreError> {
        use super::identity::is_registry_game_id;
        // The store enforces the pair too, not only the route above it. Ultra Chess is the one game with a
        // listing and a built-in runtime that must answer as one game; another pair would need its own decision,
        // its own audit story and its own tests, and none of that exists. Refusing here means a caller who
        // bypasses the service cannot create one by accident.
        if listing_id != super::identity::CHESS_LISTING_ID
            || runtime_id != super::identity::CHESS_REGISTRY_ID
            || chain_id != 3
        {
            return Err(StoreError::Malformed(
                "the only identity link this service makes is Ultra Chess's listing -> its built-in runtime on \
                 chain 3"
                    .into(),
            ));
        }
        if !is_registry_game_id(listing_id) || !is_registry_game_id(runtime_id) {
            return Err(StoreError::Malformed(
                "an identity link names two 32-character lowercase hex ids".into(),
            ));
        }
        if listing_id == runtime_id {
            return Err(StoreError::Malformed(
                "a listing and its runtime are two different records".into(),
            ));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let chain_of = |id: &str| -> Result<u32, StoreError> {
            let found: Option<i64> = tx
                .query_row(
                    "SELECT chain_id FROM platform_games WHERE game_id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()?;
            match found {
                Some(chain) => u32::try_from(chain).map_err(|_| StoreError::NumericRange),
                None => Err(StoreError::Malformed(format!("the catalog holds no record for {id}"))),
            }
        };
        if chain_of(listing_id)? != chain_id {
            return Err(StoreError::Malformed(format!(
                "the listing {listing_id} is not on chain {chain_id}"
            )));
        }
        if chain_of(runtime_id)? != chain_id {
            return Err(StoreError::Malformed(format!(
                "the runtime {runtime_id} is not on chain {chain_id}"
            )));
        }
        // An identical link is already the answer this request asks for: say so and write nothing, rather than
        // failing a replayed request. A *different* link is refused — the runtime takes one listing, ever.
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT listing_id, runtime_id FROM game_identities
                  WHERE listing_id = ?1 OR runtime_id = ?2",
                params![listing_id, runtime_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((held_listing, held_runtime)) = existing {
            if held_listing == listing_id && held_runtime == runtime_id {
                return Ok(false);
            }
            return Err(StoreError::Malformed(
                "one of these ids is already part of a different identity link".into(),
            ));
        }
        tx.execute(
            "INSERT INTO game_identities (listing_id, runtime_id, chain_id, created_at, created_by, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![listing_id, runtime_id, i64::from(chain_id), to_i64(now)?, actor, note],
        )?;
        // The link and its audit row are one transaction: a link with no author on record is exactly the kind of
        // fact this table exists to avoid.
        let detail = format!("{listing_id} -> {runtime_id} on chain {chain_id}");
        super::catalog::write_audit(
            &tx,
            runtime_id,
            now,
            &super::catalog::AuditRecord {
                actor,
                action: LINK_IDENTITY_ACTION,
                chain_owner: actor,
                detail: &detail,
                digest: super::verifier::sha3(detail.as_bytes()),
            },
        )
        .map_err(|error| StoreError::Malformed(error.to_string()))?;
        tx.commit()?;
        Ok(true)
    }

    pub fn open_payouts(&self) -> Result<Vec<PayoutRow>, StoreError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(&format!(
            "SELECT {PAYOUT_COLUMNS} FROM payouts WHERE state IN ('queued','signed','submitted') ORDER BY created_at, id"
        ))?;
        let rows = statement.query_map([], |row| Ok(payout_from_row(row)))?;
        rows.map(|row| row?).collect()
    }

    /// Persist the signed request. Only a queued payout can be signed, and it is signed exactly once.
    pub fn mark_signed(
        &self,
        id: &str,
        envelope: &str,
        tx_hash: &str,
        nonce: u64,
        fee_units: u64,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE payouts SET state = 'signed', envelope = ?2, tx_hash = ?3, nonce = ?4, fee_units = ?5, updated_at = ?6, signed_at = ?6
             WHERE id = ?1 AND state = 'queued' AND envelope IS NULL",
            params![id, envelope, tx_hash, to_i64(nonce)?, to_i64(fee_units)?, to_i64(now)?],
        )?;
        if changed != 1 {
            return Err(StoreError::NotSettleable(id.to_string()));
        }
        Ok(())
    }

    pub fn mark_submitted(&self, id: &str, now: u64) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE payouts SET state = 'submitted', updated_at = ?2 WHERE id = ?1 AND state IN ('signed','submitted')",
            params![id, to_i64(now)?],
        )?;
        Ok(())
    }

    pub fn record_attempt(
        &self,
        id: &str,
        error: Option<&str>,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE payouts SET attempts = attempts + 1, last_error = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, error, to_i64(now)?],
        )?;
        Ok(())
    }

    /// Settle a payout one way or the other, once.
    ///
    /// `confirmed`: the transfer is on the chain, so the amount becomes `paid`.
    /// `failed`: it never landed, so the reservation is released and the player's balance is whole again.
    /// A payout whose envelope exists must be settled by evidence (the chain), never by guessing: the
    /// service confirms from the node, and an operator resolves the ambiguous ones.
    pub fn settle_payout(
        &self,
        id: &str,
        confirmed: bool,
        error: Option<&str>,
        now: u64,
    ) -> Result<(), StoreError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (address, amount, state): (String, i64, String) = tx
            .query_row(
                "SELECT address, amount_units, state FROM payouts WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotSettleable(id.to_string()))?;
        if !PayoutState::parse(&state)?.is_open() {
            return Err(StoreError::NotSettleable(id.to_string()));
        }
        if confirmed {
            tx.execute(
                "UPDATE payouts SET state = 'confirmed', updated_at = ?2 WHERE id = ?1",
                params![id, to_i64(now)?],
            )?;
            tx.execute(
                "UPDATE balances SET paid = paid + ?2, reserved = reserved - ?2 WHERE address = ?1",
                params![address, amount],
            )?;
        } else {
            tx.execute(
                "UPDATE payouts SET state = 'failed', last_error = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, error, to_i64(now)?],
            )?;
            tx.execute(
                "UPDATE balances SET reserved = reserved - ?2 WHERE address = ?1",
                params![address, amount],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // --- days and anchors ----------------------------------------------------------------

    pub fn day_row(&self, day: &str, game: &str) -> Result<Option<DayRow>, StoreError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT day, game, prev_root, prev_anchor_seq, seed, commitment, results_root, day_root,
                        state, anchor_tx, attempts, last_error, updated_at, root_version, aggregate
                 FROM days WHERE day = ?1 AND game = ?2",
                params![day, game],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<Vec<u8>>>(2)?,
                        row.get::<_, Option<i64>>(3)?,
                        row.get::<_, Option<Vec<u8>>>(4)?,
                        row.get::<_, Option<Vec<u8>>>(5)?,
                        row.get::<_, Option<Vec<u8>>>(6)?,
                        row.get::<_, Option<Vec<u8>>>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, Option<String>>(9)?,
                        row.get::<_, i64>(10)?,
                        row.get::<_, Option<String>>(11)?,
                        row.get::<_, i64>(12)?,
                        row.get::<_, i64>(13)?,
                        row.get::<_, Option<Vec<u8>>>(14)?,
                    ))
                },
            )
            .optional()?
            .map(|r| {
                Ok(DayRow {
                    day: r.0,
                    game: r.1,
                    prev_root: r.2,
                    prev_anchor_sequence: r.3.map(to_u64).transpose()?,
                    seed: r.4,
                    commitment: r.5,
                    results_root: r.6,
                    day_root: r.7,
                    state: r.8,
                    anchor_tx: r.9,
                    attempts: u32::try_from(r.10).map_err(|_| StoreError::NumericRange)?,
                    last_error: r.11,
                    updated_at: to_u64(r.12)?,
                    root_version: u8::try_from(r.13).map_err(|_| StoreError::NumericRange)?,
                    aggregate: r.14,
                })
            })
            .transpose()
    }

    /// Record the seed inputs of a Grid day the first time they are read from the ledger. Never
    /// overwritten: once a day's puzzles are published they must not change, whatever the ledger does.
    pub fn put_grid_day(
        &self,
        day: &str,
        prev_root: &[u8; 32],
        prev_anchor_sequence: Option<u64>,
        seed: &[u8; 32],
        commitment: &[u8; 32],
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "INSERT OR IGNORE INTO days (day, game, prev_root, prev_anchor_seq, seed, commitment, state, attempts, updated_at)
             VALUES (?1, 'grid', ?2, ?3, ?4, ?5, 'open', 0, ?6)",
            params![
                day,
                prev_root.as_slice(),
                prev_anchor_sequence.map(to_i64).transpose()?,
                seed.as_slice(),
                commitment.as_slice(),
                to_i64(now)?
            ],
        )?;
        Ok(())
    }

    /// Open a v2 day. It records the inputs the boards are derived from and nothing about any one board,
    /// because a v2 day has as many boards as it has players. `seed` and `commitment` stay NULL.
    pub fn put_grid_day_v2(
        &self,
        day: &str,
        prev_root: &[u8; 32],
        prev_anchor_sequence: Option<u64>,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "INSERT OR IGNORE INTO days (day, game, prev_root, prev_anchor_seq, root_version, state, attempts, updated_at)
             VALUES (?1, 'grid', ?2, ?3, 2, 'open', 0, ?4)",
            params![
                day,
                prev_root.as_slice(),
                prev_anchor_sequence.map(to_i64).transpose()?,
                to_i64(now)?
            ],
        )?;
        Ok(())
    }

    /// Freeze one player's board for a day. Never overwritten: once a player has been served a board they
    /// must keep it for the rest of the day, whatever a later derivation or a concurrent call would say.
    pub fn put_grid_board(
        &self,
        day: &str,
        address: &str,
        seed: &[u8; 32],
        commitment: &[u8; 32],
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "INSERT OR IGNORE INTO grid_boards (day, address, seed, commitment, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                day,
                address,
                seed.as_slice(),
                commitment.as_slice(),
                to_i64(now)?
            ],
        )?;
        Ok(())
    }

    pub fn grid_board(&self, day: &str, address: &str) -> Result<Option<GridBoardRow>, StoreError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT day, address, seed, commitment FROM grid_boards WHERE day = ?1 AND address = ?2",
                params![day, address],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                    ))
                },
            )
            .optional()?
            .map(|(day, address, seed, commitment)| {
                Ok(GridBoardRow {
                    day,
                    address,
                    seed: blob32(seed, "board seed")?,
                    commitment: blob32(commitment, "board commitment")?,
                })
            })
            .transpose()
    }

    /// Every frozen board for a day, ordered by address so a caller that does not sort still gets a
    /// canonical list. The aggregate sorts by raw bytes itself, so this order is a convenience only.
    pub fn grid_boards_for_day(&self, day: &str) -> Result<Vec<GridBoardRow>, StoreError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT day, address, seed, commitment FROM grid_boards WHERE day = ?1 ORDER BY address",
        )?;
        let rows = statement.query_map(params![day], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, Vec<u8>>(3)?,
            ))
        })?;
        let mut boards = Vec::new();
        for row in rows {
            let (day, address, seed, commitment) = row?;
            boards.push(GridBoardRow {
                day,
                address,
                seed: blob32(seed, "board seed")?,
                commitment: blob32(commitment, "board commitment")?,
            });
        }
        Ok(boards)
    }

    /// The start issued to `address` for `day`, or `None` when none was.
    ///
    /// Read as its own query rather than as part of the board's: a start is a position the service promised a
    /// player, and it is kept for as long as the database lives — nothing prunes it, because a game reported
    /// against it later still has to be checkable against the string that was issued.
    pub fn chess_start(&self, address: &str, day: &str) -> Result<Option<ChessStartRow>, StoreError> {
        let connection = self.lock()?;
        let row = connection
            .query_row(
                "SELECT day, address, fen, created_at FROM chess_starts WHERE address = ?1 AND day = ?2",
                params![address, day],
                read_chess_start,
            )
            .optional()?;
        row.map(chess_start_row).transpose()
    }

    /// File a start for `address` on `day`, or return the one already there.
    ///
    /// `INSERT OR IGNORE` under the primary key is what makes "one a day" true when two requests for the same
    /// wallet arrive together: the loser's row is not added, and the row it reads back is the winner's. The flag
    /// says whether this call was the one that wrote it, so a caller can say "new" or "already issued" truthfully.
    pub fn record_chess_start(
        &self,
        address: &str,
        day: &str,
        fen: &str,
        now: u64,
    ) -> Result<(ChessStartRow, bool), StoreError> {
        let connection = self.lock()?;
        let inserted = connection.execute(
            "INSERT OR IGNORE INTO chess_starts (address, day, fen, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![address, day, fen, to_i64(now)?],
        )? == 1;
        let stored = connection.query_row(
            "SELECT day, address, fen, created_at FROM chess_starts WHERE address = ?1 AND day = ?2",
            params![address, day],
            read_chess_start,
        )?;
        Ok((chess_start_row(stored)?, inserted))
    }

    /// Delete the boards past the retention window and say how many went.
    ///
    /// `now` is a parameter, not a reading: the service hands its own clock and a test hands a fixed one, so
    /// this cannot quietly depend on the wall clock. A row goes when its `created_at` is **strictly** older
    /// than `now - 30 days`; a board created exactly 30 days ago is kept, because the window is a whole 30
    /// days and that boundary is inside it.
    ///
    /// Only `grid_boards` is touched. A pruned board is served again, byte for byte, if someone asks for that
    /// day — its seed is derived rather than remembered, so the row is written back with the same bytes on the
    /// next miss — and a day's aggregate is frozen once, so a re-derived board cannot move an anchor. Nor can
    /// this strand a day that still has to close: a day is only ever closed within `catch_up_days` of ending,
    /// and a board 30 days old belongs to a day already past that.
    pub fn prune_grid_boards(&self, now: u64) -> Result<usize, StoreError> {
        let cutoff = to_i64(now.saturating_sub(GRID_BOARDS_RETENTION_SECONDS))?;
        let connection = self.lock()?;
        let deleted = connection.execute(
            "DELETE FROM grid_boards WHERE created_at < ?1",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    /// The aggregate a v2 day anchors, written once. A second close must not be able to change what a day
    /// commits to, so this is a no-op once a value exists; the caller reads the stored value back and
    /// anchors that.
    pub fn set_day_aggregate(
        &self,
        day: &str,
        aggregate: &[u8; 32],
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE days SET aggregate = ?2, updated_at = ?3
             WHERE day = ?1 AND game = 'grid' AND aggregate IS NULL",
            params![day, aggregate.as_slice(), to_i64(now)?],
        )?;
        Ok(())
    }

    /// Fix a day's roots. The first computation wins: a day closed once is never recomputed, so the
    /// root that gets anchored is the root that was stored.
    pub fn close_day(
        &self,
        day: &str,
        game: &str,
        results_root: &[u8; 32],
        day_root: &[u8; 32],
        now: u64,
    ) -> Result<DayRow, StoreError> {
        {
            let connection = self.lock()?;
            connection.execute(
                "INSERT OR IGNORE INTO days (day, game, state, attempts, updated_at) VALUES (?1, ?2, 'open', 0, ?3)",
                params![day, game, to_i64(now)?],
            )?;
            connection.execute(
                "UPDATE days SET results_root = ?3, day_root = ?4, state = 'closing', updated_at = ?5
                 WHERE day = ?1 AND game = ?2 AND day_root IS NULL",
                params![day, game, results_root.as_slice(), day_root.as_slice(), to_i64(now)?],
            )?;
        }
        self.day_row(day, game)?
            .ok_or_else(|| StoreError::Malformed("day row vanished".into()))
    }

    pub fn set_anchor(
        &self,
        day: &str,
        game: &str,
        tx_hash: Option<&str>,
        state: &str,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE days SET state = ?3, anchor_tx = COALESCE(?4, anchor_tx), updated_at = ?5 WHERE day = ?1 AND game = ?2",
            params![day, game, state, tx_hash, to_i64(now)?],
        )?;
        Ok(())
    }

    pub fn record_anchor_error(
        &self,
        day: &str,
        game: &str,
        error: &str,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE days SET attempts = attempts + 1, last_error = ?3, updated_at = ?4 WHERE day = ?1 AND game = ?2",
            params![day, game, error, to_i64(now)?],
        )?;
        Ok(())
    }

    // --- audit ---------------------------------------------------------------------------

    /// Re-derive every balance from the wins and payouts that are supposed to explain it.
    pub fn audit(&self) -> Result<AuditReport, StoreError> {
        let connection = self.lock()?;
        let mut issues = Vec::new();

        let mut statement = connection.prepare(
            "SELECT b.address, b.credited, b.paid, b.reserved,
                    COALESCE((SELECT SUM(reward_units) FROM wins w WHERE w.address = b.address AND w.outcome = 'rewarded'), 0)
                        -- What a deletion removed still has to reconcile. A credited result whose payload was
                        -- deleted under the Stage 6 retention policy is recorded in its tombstone, and the
                        -- money was credited and is still owed whatever became of the payload: read both, or
                        -- the audit would report a phantom shortfall in every balance that ever had one.
                        + COALESCE((SELECT SUM(credited_units) FROM verified_state v
                                    WHERE v.address = b.address AND v.deleted_at IS NOT NULL), 0),
                    COALESCE((SELECT SUM(amount_units) FROM payouts p WHERE p.address = b.address AND p.state = 'confirmed'), 0),
                    COALESCE((SELECT SUM(amount_units) FROM payouts p WHERE p.address = b.address AND p.state IN ('queued','signed','submitted')), 0)
             FROM balances b",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows {
            let (address, credited, paid, reserved, from_wins, from_confirmed, from_open) = row?;
            if credited != from_wins {
                issues.push(format!(
                    "{address}: credited {credited} but its rewarded wins and deleted evidence sum to {from_wins}"
                ));
            }
            if paid != from_confirmed {
                issues.push(format!(
                    "{address}: paid {paid} but confirmed payouts sum to {from_confirmed}"
                ));
            }
            if reserved != from_open {
                issues.push(format!(
                    "{address}: reserved {reserved} but open payouts sum to {from_open}"
                ));
            }
            if paid + reserved > credited {
                issues.push(format!(
                    "{address}: paid {paid} + reserved {reserved} exceeds credited {credited}"
                ));
            }
        }

        let orphans: i64 = connection.query_row(
            "SELECT COUNT(*) FROM (SELECT address FROM wins WHERE outcome = 'rewarded' GROUP BY address
                                   HAVING address NOT IN (SELECT address FROM balances))",
            [],
            |row| row.get(0),
        )?;
        if orphans > 0 {
            issues.push(format!(
                "{orphans} address(es) have rewarded wins but no balance row"
            ));
        }
        let mismatched: i64 = connection.query_row(
            "SELECT COUNT(*) FROM wins WHERE (outcome = 'rewarded' AND reward_units <= 0) OR (outcome = 'recorded' AND reward_units != 0)",
            [],
            |row| row.get(0),
        )?;
        if mismatched > 0 {
            issues.push(format!(
                "{mismatched} win(s) have a reward that contradicts their outcome"
            ));
        }
        Ok(AuditReport { issues })
    }

    /// A consistent copy of the whole database, safe to take while the service is running (SQLite's
    /// `VACUUM INTO` reads one snapshot). The host has no `sqlite3` command, so this is how a backup is
    /// made. It refuses to overwrite: a backup that silently replaced a good one is worse than none.
    pub fn backup_to(&self, destination: &Path) -> Result<(), StoreError> {
        if destination.exists() {
            return Err(StoreError::Malformed(format!(
                "refusing to overwrite {}; choose a new file name",
                destination.display()
            )));
        }
        let connection = self.lock()?;
        connection.execute("VACUUM INTO ?1", params![destination.to_string_lossy()])?;
        Ok(())
    }

    /// Register one match, as one of its players declared it. A declaration is never an upsert: a second
    /// registration for the same `(game, match_id)` is refused, because the first one is what somebody already
    /// signed.
    pub fn insert_match(&self, input: &MatchInput, now: u64) -> Result<MatchRow, StoreError> {
        let connection = self.lock()?;
        let written = connection.execute(
            "INSERT INTO matches (game, match_id, chain_id, white, black, creator, mode, state, digest, \
             created_at, activated_at, nonce, declared_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                input.game,
                input.match_id,
                i64::from(input.chain_id),
                input.white,
                input.black,
                input.creator,
                input.mode.code(),
                input.state.code(),
                &input.digest[..],
                to_i64(now)?,
                match input.state {
                    super::matches::MatchState::Active => Some(to_i64(now)?),
                    _ => None,
                },
                input.nonce,
                to_i64(input.declared_at)?,
            ],
        );
        match written {
            Ok(_) => Ok(MatchRow {
                game: input.game.clone(),
                match_id: input.match_id.clone(),
                chain_id: input.chain_id,
                white: input.white.clone(),
                black: input.black.clone(),
                creator: input.creator.clone(),
                mode: input.mode,
                state: input.state,
                outcome: None,
                digest: input.digest,
                created_at: now,
                activated_at: (input.state == super::matches::MatchState::Active).then_some(now),
                // A declaration never begins a game: `playing` needs two held stakes, which cannot exist yet.
                started_at: None,
                started_by: None,
                settled_at: None,
                nonce: Some(input.nonce.clone()),
                declared_at: Some(input.declared_at),
            }),
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(StoreError::MatchExists)
            }
            Err(other) => Err(other.into()),
        }
    }

    /// The registration for one match, if the players declared one.
    pub fn match_row(&self, game: &str, match_id: &str) -> Result<Option<MatchRow>, StoreError> {
        let connection = self.lock()?;
        let row = connection
            .query_row(
                "SELECT chain_id, white, black, creator, state, outcome, digest, created_at, \
                 activated_at, started_at, started_by, settled_at, nonce, declared_at, mode \
                 FROM matches WHERE game = ?1 AND match_id = ?2",
                params![game, match_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Vec<u8>>(6)?,
                        row.get::<_, i64>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, Option<String>>(10)?,
                        row.get::<_, Option<i64>>(11)?,
                        row.get::<_, Option<String>>(12)?,
                        row.get::<_, Option<i64>>(13)?,
                        row.get::<_, String>(14)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            chain_id,
            white,
            black,
            creator,
            state,
            outcome,
            digest,
            created_at,
            activated_at,
            started_at,
            started_by,
            settled_at,
            nonce,
            declared_at,
            mode,
        )) = row
        else {
            return Ok(None);
        };
        Ok(Some(MatchRow {
            game: game.to_string(),
            match_id: match_id.to_string(),
            chain_id: u32::try_from(chain_id)
                .map_err(|_| StoreError::Malformed("a match chain id is not a u32".into()))?,
            white,
            black,
            creator,
            mode: super::matches::PvpMode::parse(&mode).ok_or_else(|| {
                StoreError::Malformed(format!("a match is played under an unknown mode: {mode}"))
            })?,
            state: super::matches::MatchState::parse(&state)
                .ok_or_else(|| StoreError::Malformed(format!("a match is in an unknown state: {state}")))?,
            outcome,
            digest: digest
                .try_into()
                .map_err(|_| StoreError::Malformed("a stored match digest is not 32 bytes".into()))?,
            created_at: to_u64(created_at)?,
            activated_at: activated_at.map(to_u64).transpose()?,
            started_at: started_at.map(to_u64).transpose()?,
            started_by,
            settled_at: settled_at.map(to_u64).transpose()?,
            nonce,
            declared_at: declared_at.map(to_u64).transpose()?,
        }))
    }

    /// Hold a stake: the payer's pre-signed transfer, bound to one match, one opponent, 100 base units, one
    /// nonce and one deadline.
    ///
    /// Verification of the binding happens before this (`matches::verify_stake`); what is enforced here is the
    /// key: one stake per payer per match. A second hold is refused rather than replacing the first, because
    /// replacing it would silently leave a transfer the payer signed alive and unreferenced.
    pub fn stake_hold(
        &self,
        binding: &super::matches::StakeBinding<'_>,
        envelope_hex: &str,
        now: u64,
    ) -> Result<(), super::matches::StakeError> {
        use super::matches::{check_stake, StakeError};
        use sha3::{Digest, Sha3_256};
        check_stake(binding, now)?;
        // The bytes the payer signed over, and the bytes we are about to hold, have to be the same bytes. This is
        // checked here rather than by a caller because it is the one place a substitution could be introduced.
        let envelope = hex::decode(envelope_hex.trim())
            .map_err(|_| StakeError::Invalid("the envelope is not hex"))?;
        if envelope.is_empty() {
            return Err(StakeError::Invalid("the stake carries no signed transfer"));
        }
        if Sha3_256::digest(&envelope)[..] != binding.envelope_hash[..] {
            return Err(StakeError::Invalid(
                "the envelope is not the transfer the stake was signed over",
            ));
        }
        let connection = self.lock().map_err(|e| StakeError::Store(e.to_string()))?;
        let inserted = connection.execute(
            "INSERT INTO match_stakes (match_id, payer, payee, amount_units, nonce, expires_at, \
             envelope, envelope_hash, state, held_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'held', ?9)",
            params![
                binding.match_id,
                binding.payer,
                binding.payee,
                to_i64(binding.amount_units)?,
                binding.nonce,
                to_i64(binding.expires_at)?,
                envelope_hex.trim(),
                hex::encode(binding.envelope_hash),
                to_i64(now)?,
            ],
        );
        match inserted {
            Ok(_) => Ok(()),
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(StakeError::AlreadyClaimed)
            }
            Err(other) => Err(StakeError::Store(other.to_string())),
        }
    }

    /// The stake one wallet holds for one match, if it does.
    pub fn stake_of(
        &self,
        match_id: &str,
        payer: &str,
    ) -> Result<Option<StakeRow>, StoreError> {
        let connection = self.lock()?;
        let row = connection
            .query_row(
                "SELECT payee, amount_units, nonce, expires_at, envelope, envelope_hash, state, held_at \
                 FROM match_stakes WHERE match_id = ?1 AND payer = ?2",
                params![match_id, payer],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, i64>(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((payee, amount_units, nonce, expires_at, envelope, envelope_hash, state, held_at)) = row
        else {
            return Ok(None);
        };
        Ok(Some(StakeRow {
            match_id: match_id.to_string(),
            payer: payer.to_string(),
            payee,
            amount_units: to_u64(amount_units)?,
            nonce,
            expires_at: to_u64(expires_at)?,
            envelope,
            envelope_hash,
            state,
            held_at: to_u64(held_at)?,
        }))
    }

    /// Claim the loser's stake for one confirmed finish, once.
    ///
    /// This is the whole guarantee: `match_charges` is keyed by `match_id`, so the second attempt at the same
    /// finish finds the first charge and returns it instead of creating another, and the loser's stake moves
    /// `held` → `charged` in the same transaction. A draw has no winner and no loser, so it has no call that
    /// reaches this function; an abandonment charges nothing because nothing here is reachable without a
    /// referee-confirmed outcome.
    /// Claim the loser's stake for one confirmed finish, once.
    pub fn stake_charge(
        &self,
        match_id: &str,
        winner: &str,
        loser: &str,
        now: u64,
    ) -> Result<MatchChargeRow, super::matches::StakeError> {
        use super::matches::StakeError;
        let mut guard = self.lock().map_err(|e| StakeError::Store(e.to_string()))?;
        let tx = guard
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| StakeError::Store(e.to_string()))?;
        let charge = charge_in_tx(&tx, match_id, winner, loser, now)?
            .ok_or(StakeError::NotFound("the loser holds no stake for this match"))?;
        tx.commit().map_err(|e| StakeError::Store(e.to_string()))?;
        Ok(charge)
    }

    /// The oldest charge that is not settled, for the worker: queued ones first, then the ones in flight.
    pub fn match_charge_next_open(&self, now: u64) -> Result<Option<MatchChargeRow>, StoreError> {
        let connection = self.lock()?;
        let id = connection
            .query_row(
                "SELECT match_id FROM match_charges WHERE state IN ('queued','submitted') \
                 ORDER BY CASE state WHEN 'queued' THEN 0 ELSE 1 END, updated_at LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let _ = now;
        match id {
            None => Ok(None),
            Some(id) => read_charge(&connection, &id),
        }
    }

    pub fn match_charge_mark_submitted(
        &self,
        match_id: &str,
        tx_hash: &str,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE match_charges SET state = 'submitted', tx_hash = ?2, attempts = attempts + 1, \
             last_attempt_at = ?3, updated_at = ?3 WHERE match_id = ?1 AND state IN ('queued','submitted')",
            params![match_id, tx_hash, to_i64(now)?],
        )?;
        Ok(())
    }

    /// The node's answer was lost. The hash is unknown, so the same bytes go again next pass; this only counts
    /// the attempt and says why, which is what an operator reads later.
    pub fn match_charge_record_attempt(
        &self,
        match_id: &str,
        note: &str,
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE match_charges SET attempts = attempts + 1, last_attempt_at = ?2, updated_at = ?2, \
             detail = ?3 WHERE match_id = ?1 AND state IN ('queued','submitted')",
            params![match_id, to_i64(now)?, note],
        )?;
        Ok(())
    }

    pub fn match_charge_settle(&self, match_id: &str, now: u64) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE match_charges SET state = 'settled', updated_at = ?2 WHERE match_id = ?1 AND state = 'submitted'",
            params![match_id, to_i64(now)?],
        )?;
        Ok(())
    }

    pub fn match_charge_fail(&self, match_id: &str, reason: &str, now: u64) -> Result<(), StoreError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE match_charges SET state = 'failed', detail = ?2, updated_at = ?3 \
             WHERE match_id = ?1 AND state IN ('queued','submitted')",
            params![match_id, reason, to_i64(now)?],
        )?;
        Ok(())
    }

    /// Every charge that has not settled, for the operator's audit.
    pub fn match_charges_open(&self) -> Result<Vec<MatchChargeRow>, StoreError> {
        let connection = self.lock()?;
        let ids = {
            let mut statement = connection
                .prepare("SELECT match_id FROM match_charges WHERE state <> 'settled' ORDER BY updated_at")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut charges = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(charge) = read_charge(&connection, &id)? {
                charges.push(charge);
            }
        }
        Ok(charges)
    }

    pub fn match_charge(&self, match_id: &str) -> Result<Option<MatchChargeRow>, StoreError> {
        let connection = self.lock()?;
        read_charge(&connection, match_id)
    }

    /// How many charges are in each state, for the audit's one line. Counts only: the rows that need a person
    /// to read them come from [`GamesStore::match_charges_open`], and a state this build does not know is a
    /// malformed row rather than something to leave out of the total.
    pub fn match_charge_counts(&self) -> Result<MatchChargeCounts, StoreError> {
        let connection = self.lock()?;
        let mut statement =
            connection.prepare("SELECT state, COUNT(*) FROM match_charges GROUP BY state")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = MatchChargeCounts::default();
        for row in rows {
            let (state, count) = row?;
            let count = to_u64(count)?;
            match state.as_str() {
                "queued" => counts.queued = count,
                "submitted" => counts.submitted = count,
                "settled" => counts.settled = count,
                "failed" => counts.failed = count,
                other => {
                    return Err(StoreError::Malformed(format!(
                        "a match charge is in an unknown state: {other}"
                    )))
                }
            }
        }
        Ok(counts)
    }

    /// Stakes whose deadline has passed while they were still held. Nothing may be sent after this, so the row
    /// is released and the payer's transfer dies unmined. Returns how many were released.
    pub fn stakes_release_expired(&self, now: u64) -> Result<usize, StoreError> {
        let connection = self.lock()?;
        let released = connection.execute(
            "UPDATE match_stakes SET state = 'released' WHERE state = 'held' AND expires_at <= ?1",
            params![to_i64(now)?],
        )?;
        Ok(released)
    }

    /// The second participant accepts a pending match. Only `pending` may become `active`, and only once:
    /// a second acceptance has nothing to do and is refused rather than silently ignored.
    pub fn activate_match(
        &self,
        game: &str,
        match_id: &str,
        digest: [u8; 32],
        now: u64,
    ) -> Result<(), StoreError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE matches SET state = 'active', digest = ?3, activated_at = ?4 \
             WHERE game = ?1 AND match_id = ?2 AND state = 'pending'",
            params![game, match_id, &digest[..], to_i64(now)?],
        )?;
        if changed == 1 {
            return Ok(());
        }
        // The guard has to be given up before reading the row back: `match_row` takes the same lock, and a std
        // mutex does not care that it is the same thread. Without this line the refusal path deadlocks the
        // request rather than answering it.
        drop(connection);
        match self.match_row(game, match_id)? {
            None => Err(StoreError::MatchMissing),
            Some(row) => Err(StoreError::MatchNotOpen(row.state.code().into())),
        }
    }

    /// Begin a staked match: `active` becomes `playing`, and only when **both** stakes are held.
    ///
    /// The two holds are counted in the same statement that writes the state, so there is no instant in which a
    /// match is `playing` with one stake — and no second write that could disagree with the first. The payers are
    /// required to be the two players of the match, which is what makes "two rows" mean "both sides" rather than
    /// "somebody staked twice" (the primary key already forbids the latter, and this makes it legible).
    ///
    /// A match that is already `playing` is not an error: each player presses the button on their own phone, so the
    /// second start is an answer, not a repetition to refuse.
    pub fn start_match(&self, game: &str, match_id: &str, by: &str, now: u64) -> Result<(), StoreError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE matches SET state = 'playing', started_at = ?3, started_by = ?4 \
             WHERE game = ?1 AND match_id = ?2 AND state = 'active' \
               AND (SELECT COUNT(*) FROM match_stakes s \
                     WHERE s.match_id = ?2 AND s.state = 'held' \
                       AND s.payer IN (matches.white, matches.black)) = 2",
            params![game, match_id, to_i64(now)?, by],
        )?;
        if changed == 1 {
            return Ok(());
        }
        drop(connection);
        match self.match_row(game, match_id)? {
            None => Err(StoreError::MatchMissing),
            Some(row) if row.state == super::matches::MatchState::Playing => Ok(()),
            Some(row) if row.state != super::matches::MatchState::Active => {
                Err(StoreError::MatchNotOpen(row.state.code().into()))
            }
            // Still active, so the statement's own reason is the answer: the stakes are not both in.
            Some(_) => Err(StoreError::MatchStakesNotHeld),
        }
    }

    /// Append one signed ply to a match's transcript.
    ///
    /// The primary key does the work: a resend of the same ply with the same move is a no-op (a lost answer must not
    /// cost a player the move), and a *different* move for a ply that already has one is refused, because the row
    /// already in the table is one both players are building a game on.
    pub fn move_append(&self, input: &MoveInput<'_>, now: u64) -> Result<(), StoreError> {
        let connection = self.lock()?;
        let written = connection.execute(
            "INSERT INTO match_moves (game, match_id, ply, by_address, move, nonce, timestamp, signature, \
             public_key, received_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                input.game,
                input.match_id,
                i64::from(input.ply),
                input.by_address,
                input.mv,
                input.nonce,
                to_i64(input.timestamp)?,
                input.signature,
                input.public_key,
                to_i64(now)?,
            ],
        );
        match written {
            Ok(_) => Ok(()),
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                let existing: Option<String> = connection
                    .query_row(
                        "SELECT move FROM match_moves WHERE game = ?1 AND match_id = ?2 AND ply = ?3",
                        params![input.game, input.match_id, i64::from(input.ply)],
                        |row| row.get(0),
                    )
                    .optional()?;
                match existing {
                    Some(mv) if mv == input.mv => Ok(()),
                    _ => Err(StoreError::MoveConflict(input.ply)),
                }
            }
            Err(other) => Err(other.into()),
        }
    }

    /// One match's transcript, in ply order.
    pub fn moves_of(&self, game: &str, match_id: &str) -> Result<Vec<MoveRow>, StoreError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT ply, by_address, move, nonce, timestamp, signature, public_key, received_at \
             FROM match_moves WHERE game = ?1 AND match_id = ?2 ORDER BY ply",
        )?;
        let rows = statement.query_map(params![game, match_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })?;
        let mut moves = Vec::new();
        for row in rows {
            let (ply, by_address, mv, nonce, timestamp, signature, public_key, received_at) = row?;
            moves.push(MoveRow {
                ply: u32::try_from(ply)
                    .map_err(|_| StoreError::Malformed("a stored ply is not a u32".into()))?,
                by_address,
                mv,
                nonce,
                timestamp: to_u64(timestamp)?,
                signature,
                public_key,
                received_at: to_u64(received_at)?,
            });
        }
        Ok(moves)
    }

    /// Record one authenticated event. The two unique constraints are the replay lock: see
    /// [`SIGNED_EVENTS_SCHEMA`].
    ///
    /// The match row is settled inside the same transaction, and the write fails when there is no `active`
    /// match to settle. That is what makes the lifecycle a constraint rather than a convention: an event
    /// cannot be stored for a match nobody registered, for one still waiting for its opponent, or for one that
    /// already has a result.
    pub fn record_signed_event(
        &self,
        input: &SignedEventInput,
        now: u64,
    ) -> Result<RecordedSignedEvent, StoreError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let recorded = Self::write_signed_event_in_transaction(&tx, input, now)?;
        tx.commit()?;
        Ok(recorded)
    }

    /// The body of [`GamesStore::record_signed_event`], written against a caller's transaction.
    ///
    /// It exists so a result can be stored **with** the receipt it produced — see
    /// [`GamesStore::record_signed_event_and_win`]. The transaction stays the caller's, so a refusal here
    /// refuses everything the caller was about to write, not only this row.
    fn write_signed_event_in_transaction(
        tx: &rusqlite::Transaction<'_>,
        input: &SignedEventInput,
        now: u64,
    ) -> Result<RecordedSignedEvent, StoreError> {
        // A match has one event, whatever that event is. Asked before the lifecycle so the answer names the
        // reason that is actually true — "this match already has its event" — rather than the state that
        // recording it produced.
        let already = tx
            .query_row(
                "SELECT 1 FROM signed_events WHERE game = ?1 AND match_id = ?2",
                params![input.game, input.match_id],
                |_| Ok(()),
            )
            .optional()?;
        if already.is_some() {
            return Err(StoreError::AlreadyRecorded);
        }
        let written = tx.execute(
            "INSERT INTO signed_events (game, chain_id, match_id, kind, state_commitment, payload, \
             board_outcome, outcome, digest, nonce, timestamp, proofs, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                input.game,
                i64::from(input.chain_id),
                input.match_id,
                input.kind,
                &input.state_commitment[..],
                &input.payload[..],
                i64::from(input.board_outcome),
                input.outcome,
                &input.digest[..],
                input.nonce,
                to_i64(input.timestamp)?,
                input.proofs,
                to_i64(now)?,
            ],
        );
        match written {
            Ok(_) => {
                // The match is settled by the same transaction that stores the evidence for settling it. A
                // match that cannot take an event — unknown, still `pending`, or already `settled` — rolls the
                // insert back, so an event can never exist without a match to belong to.
                //
                // `active` as well as `playing`, on purpose: a match against a machine is active from its
                // declaration and never stakes, so requiring `playing` would make a single-player resignation
                // impossible to record. A `pending` match is refused either way — nobody has agreed to it yet.
                let settled = tx.execute(
                    "UPDATE matches SET state = 'settled', outcome = ?3, settled_at = ?4 \
                     WHERE game = ?1 AND match_id = ?2 AND state IN ('active','playing')",
                    params![input.game, input.match_id, input.outcome, to_i64(now)?],
                )?;
                if settled != 1 {
                    let state = tx
                        .query_row(
                            "SELECT state FROM matches WHERE game = ?1 AND match_id = ?2",
                            params![input.game, input.match_id],
                            |row| row.get::<_, String>(0),
                        )
                        .optional()?;
                    return match state {
                        None => Err(StoreError::MatchMissing),
                        Some(state) => Err(StoreError::MatchNotOpen(state)),
                    };
                }
                // A settled match may have a stake held against it. The loser's transfer is claimed here, in the
                // transaction that settles the match: there is never a settlement whose charge was lost, and
                // never a charge for a settlement that did not happen. A draw has no loser and a friendly match
                // has no stake, and both are `None` rather than an error.
                if let Some((winner, loser)) = stake_claim(tx, &input.game, &input.match_id, &input.outcome)? {
                    match charge_in_tx(tx, &input.match_id, &winner, &loser, now) {
                        Ok(_) => {
                            // The loser's stake is now `charged`, and the **winner's** own stake is still `held`
                            // against a game that is over. It is their own money and there is nothing to collect
                            // from it, so it goes back in the same transaction — otherwise it stays locked until
                            // the expiry worker reaches the row, up to a day later, and every read in between says
                            // this player is still staking a finished match. The update only touches `held` rows,
                            // so it cannot undo the charge written above.
                            let released = stakes_release_match(tx, &input.match_id)?;
                            if released > 0 {
                                tracing::debug!(match_id = %input.match_id, released, "released the winner's own stake");
                            }
                        }
                        // Nothing to collect is not a failure of the result.
                        Err(nothing) => {
                            tracing::debug!(reason = %nothing, match_id = %input.match_id, "no PvP charge for this finish");
                        }
                    }
                } else {
                    // A draw, or a match against a machine: nobody is charged, so both held stakes return. Without
                    // this branch the money stays `held` after the match is over — the loss is silent, and it lasts
                    // until the expiry worker reaches the row.
                    let released = stakes_release_match(tx, &input.match_id)?;
                    if released > 0 {
                        tracing::debug!(match_id = %input.match_id, released, "released stakes for a finish that charges nobody");
                    }
                }
                Ok(RecordedSignedEvent {
                    outcome: input.outcome.clone(),
                    digest: input.digest,
                    created_at: now,
                })
            }
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(StoreError::AlreadyRecorded)
            }
            Err(other) => Err(other.into()),
        }
    }

    /// Record one authenticated result event, the win it produces and — when a verifier judged it — the
    /// binding behind that claim, in one transaction.
    ///
    /// A result is the one event kind that both settles a match and pays for it, so the writes have to be one
    /// write: a crash between them would otherwise leave a settled match with no receipt, a receipt for a
    /// match nobody settled, a receipt that says `verified` with no evidence behind it, or a balance credited
    /// for a verification that never happened. Any failure rolls back all of it, and a client that retries
    /// gets a clean attempt because nothing of the failed one survives.
    ///
    /// The win is the *result*, not the event: it is stored for the address the result was decided for, with
    /// the match it belongs to in the two columns migration 22 added. `wins_by_match` refuses a second one for
    /// the same match, which is the database's answer to a replay the service has not seen yet.
    ///
    /// Without a `verification` the receipt is still written — unverified, and paying only what a policy that
    /// does not require one would pay — which is the shape a game with no approved verifier has.
    pub fn record_signed_result(
        &self,
        event: &SignedEventInput,
        win: &WinInput,
        policy: &Policy,
        on_chain: bool,
        pool_units: u64,
        verification: Option<VerificationRecord>,
        verdict: Option<&super::adapter::ValidatedResult>,
        now: u64,
    ) -> Result<(RecordedSignedEvent, Recorded), StoreError> {
        if win.match_id.as_deref() != Some(event.match_id.as_str())
            || win.chain_id != Some(event.chain_id)
        {
            return Err(StoreError::Malformed(
                "a result win must name the match and chain its event did".into(),
            ));
        }
        if verification.is_some() && !win.verified {
            return Err(StoreError::Malformed(
                "a verification cannot be bound to a receipt that does not claim one".into(),
            ));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let recorded_event = Self::write_signed_event_in_transaction(&tx, event, now)?;
        // Written **unverified** whenever a binding follows. `verified` is a claim, and the claim is made true
        // below only after the evidence that supports it has been written.
        let (mut recorded, reward) = Self::insert_win_in_transaction(
            &tx,
            win,
            policy,
            on_chain,
            pool_units,
            now,
            win.verified && verification.is_none(),
            // Judged by the binding this same transaction is about to write: `win.verified` is required to be true
            // when a verification is bound, so the rule may rely on it before the column says so.
            win.verified,
        )?;
        Self::bind_and_settle_in_transaction(
            &tx,
            &mut recorded,
            win,
            policy,
            verification,
            verdict,
            reward,
            now,
        )?;
        tx.commit()?;
        Ok((recorded_event, recorded))
    }

    /// The half of a result that a binding changes, shared by every path that can produce one.
    ///
    /// In order, and for a reason: the binding is written against the row this transaction just inserted, the
    /// receipt's claim is made true only once that binding exists, and the money moves only after both. A game whose
    /// results an approved module must judge pays from **its own pool**, never from the legacy balance, and
    /// `reserve_in` re-checks the module hash against the pool's pinned identity — so a verdict from anything but the
    /// approved module reserves nothing. A refusal is a fact about today's money: the result stands, recorded, with
    /// the reason and nothing paid.
    #[allow(clippy::too_many_arguments)]
    fn bind_and_settle_in_transaction(
        tx: &rusqlite::Transaction<'_>,
        recorded: &mut Recorded,
        win: &WinInput,
        policy: &Policy,
        verification: Option<VerificationRecord>,
        verdict: Option<&super::adapter::ValidatedResult>,
        reward: u64,
        now: u64,
    ) -> Result<(), StoreError> {
        // **A replay is answered with the row that already exists, and its verdict is not rewritten.** A duplicate is
        // the same game reported again — by a retrying client, or by a player who has just seen a referee get approved
        // — and the judgement in *that* request was not the judgement the row was written with. Binding it would
        // rewrite history in two ways at once: the receipt's own `detail` says `judged_by: "none"`, so a `verified`
        // column beside it would contradict the evidence it carries, and "recorded, unpaid" would stop being a fact an
        // auditor can read. Money is not at risk either way (a `recorded` outcome reserves nothing), which is exactly
        // why this has to be refused here rather than by the payout path noticing later.
        if let Some(mut record) = verification.filter(|_| !recorded.duplicate) {
            // The id is the row this transaction just inserted, not anything a caller could name: a
            // verification cannot be bound to a result that does not exist, or to somebody else's.
            record.evidence_id = to_u64(recorded.win.id)?;
            Self::record_verification_in(tx, &record)
                .map_err(|error| StoreError::Verification(error.to_string()))?;
            tx.execute("UPDATE wins SET verified = 1 WHERE id = ?1", params![recorded.win.id])?;
            recorded.win.verified = true;
        }
        // The money moves last: everything the receipt claims is written, and only then may it be paid.
        //
        // A game whose results an approved module must judge pays from **its own pool**, never from the legacy
        // balance — otherwise the two paths could pay the same result. The verdict that unlocked the binding is the
        // same `RunRecord` the referee produced; it is not run again here. `reserve_in` re-checks the module hash
        // against the pool's pinned identity, so a verdict from anything but the approved module reserves nothing.
        let game = policy
            .game(win.game)
            .ok_or_else(|| StoreError::Malformed(format!("unknown game {}", win.game)))?;
        let pool_pays = game.verification == rules::Verification::AdapterRegistry;
        if pool_pays && recorded.win.outcome == Outcome::Rewarded {
            // The obligation is named by the receipt it pays. `wins.id` is assigned in this transaction, so a
            // caller cannot name somebody else's row; and because the table requires exactly 32 characters, the
            // id is written as 32 hex digits rather than as a path through the game, the player and the item.
            let credit_id = format!("{:032x}", to_u64(recorded.win.id)?);
            let result_id = format!("{}/{}", win.game, win.item);
            // The reservation and the payout are one commitment, so they are one transaction: `reserve_in`
            // promises the money and `enqueue_reward_in` holds the network fee that will send it. Left to the
            // worker's sweep, the second half happens minutes later, and a fee the pool cannot hold would be
            // discovered after the player had already been told they won.
            let reserved = super::pools::reserve_in(
                tx,
                super::identity::CHESS_REGISTRY_ID,
                &result_id,
                &win.address,
                &credit_id,
                match verdict {
                    Some(verdict) => verdict,
                    // A reward without the verdict that justifies it is a bug, not a refusal: say so rather than
                    // credit a balance that the pool was supposed to own.
                    None => {
                        return Err(StoreError::Malformed(
                            "a pool-paid result arrived without the verdict that judged it".into(),
                        ))
                    }
                },
                None,
                now,
            )
            .and_then(|(credit, created)| {
                super::pool_payouts::enqueue_reward_in(tx, &credit_id, now)?;
                Ok((credit, created))
            });
            match reserved {
                Ok((credit, _created)) => {
                    // The amount is the approved policy's, which is why the receipt is corrected here and not
                    // promised before the reservation succeeded. Both writes are in this one transaction.
                    tx.execute(
                        "UPDATE wins SET reward_units = ?2 WHERE id = ?1",
                        params![recorded.win.id, to_i64(credit.amount_units)?],
                    )?;
                    recorded.win.reward_units = credit.amount_units;
                }
                // A refusal is a fact about today's money, and the result stands: the win is recorded with the
                // reason, nothing is paid, and nothing falls back to the legacy balance.
                Err(error) => match completion_reason(&error) {
                    Ok(reason) => {
                        tx.execute(
                            "UPDATE wins SET reward_units = 0, outcome = 'recorded', reason = ?2 WHERE id = ?1",
                            params![recorded.win.id, reason.code()],
                        )?;
                        recorded.win.reward_units = 0;
                        recorded.win.outcome = Outcome::Recorded;
                        recorded.win.reason = Some(reason);
                    }
                    // An integrity failure — a verdict from a module nobody approved, a chain mismatch, a second
                    // claim on the same result — is not dressed up as "your win was recorded".
                    Err(integrity) => return Err(integrity),
                },
            }
        } else {
            Self::credit_in_transaction(tx, &win.address, reward)?;
        }
        Ok(())
    }

    /// Record a reported result an approved verifier judged, with the binding that proves it.
    ///
    /// The report route has no signed event to write beside the receipt, so this is `record_signed_result` with the
    /// event removed and nothing else changed: the receipt is inserted, the binding is written against it, the claim
    /// is made true, and only then may the pool pay. `verification: None` is the unjudged path — recorded, and worth
    /// nothing for a game whose results an approved module must judge.
    #[allow(clippy::too_many_arguments)]
    pub fn record_reported_result(
        &self,
        win: &WinInput,
        policy: &Policy,
        on_chain: bool,
        pool_units: u64,
        verification: Option<VerificationRecord>,
        verdict: Option<&super::adapter::ValidatedResult>,
        now: u64,
    ) -> Result<Recorded, StoreError> {
        if verification.is_some() && !win.verified {
            return Err(StoreError::Malformed(
                "a verification cannot be bound to a receipt that does not claim one".into(),
            ));
        }
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut recorded, reward) = Self::insert_win_in_transaction(
            &tx,
            win,
            policy,
            on_chain,
            pool_units,
            now,
            win.verified && verification.is_none(),
            // Judged by the binding this same transaction is about to write.
            win.verified,
        )?;
        Self::bind_and_settle_in_transaction(
            &tx,
            &mut recorded,
            win,
            policy,
            verification,
            verdict,
            reward,
            now,
        )?;
        tx.commit()?;
        Ok(recorded)
    }

    /// The event recorded for one match, if any. Used by tests and by the operator's report.
    pub fn signed_event(&self, game: &str, match_id: &str) -> Result<Option<RecordedSignedEvent>, StoreError> {
        let connection = self.lock()?;
        let row = connection
            .query_row(
                "SELECT outcome, digest, created_at FROM signed_events WHERE game = ?1 AND match_id = ?2",
                params![game, match_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        match row {
            Some((outcome, digest, created_at)) => {
                let digest: [u8; 32] = digest
                    .try_into()
                    .map_err(|_| StoreError::Malformed("a stored event digest is not 32 bytes".into()))?;
                Ok(Some(RecordedSignedEvent { outcome, digest, created_at: to_u64(created_at)? }))
            }
            None => Ok(None),
        }
    }

    /// Totals for the operator's status line.
    pub fn totals(&self) -> Result<(u64, u64, u64), StoreError> {
        let connection = self.lock()?;
        let row = connection.query_row(
            "SELECT COALESCE(SUM(credited),0), COALESCE(SUM(paid),0), COALESCE(SUM(reserved),0) FROM balances",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
        )?;
        Ok((to_u64(row.0)?, to_u64(row.1)?, to_u64(row.2)?))
    }
}

/// One match registration, as it is written down.
#[derive(Clone, Debug)]
pub struct MatchInput {
    /// The registry game id the event will also name — the platform's identity, not a display name.
    pub game: String,
    pub match_id: String,
    pub chain_id: u32,
    pub white: String,
    pub black: String,
    /// The wallet that signed the declaration first. Only the *other* player may accept it.
    pub creator: String,
    /// The ruleset the declaration fixed. A declaration that names none is `Classic`, which is also the column's
    /// default, so a row written before the mode existed reads as what it was.
    pub mode: super::matches::PvpMode,
    /// `Active` when the other side has no wallet, `Pending` when it must still sign.
    pub state: super::matches::MatchState,
    pub digest: [u8; 32],
    /// The declaration's nonce and timestamp: what the second signature has to reproduce, so a joiner who knows
    /// only the match id can rebuild the same digest.
    pub nonce: String,
    pub declared_at: u64,
}

/// A registered match, as it is read back.
#[derive(Clone, Debug)]
pub struct MatchRow {
    pub game: String,
    pub match_id: String,
    pub chain_id: u32,
    pub white: String,
    pub black: String,
    pub creator: String,
    /// The ruleset this match is played under. Read from this row — never from a request — by the transcript, the
    /// payload the referee is given, and the receipt.
    pub mode: super::matches::PvpMode,
    pub state: super::matches::MatchState,
    /// The result an event decided, once one has. `None` until the match is settled.
    pub outcome: Option<String>,
    /// The digest of the latest declaration this match was accepted with.
    pub digest: [u8; 32],
    pub created_at: u64,
    pub activated_at: Option<u64>,
    /// When a player began the game, and which one. `None` until the match is `playing`, and `None` for every
    /// match that existed before schema 28.
    pub started_at: Option<u64>,
    pub started_by: Option<String>,
    pub settled_at: Option<u64>,
    /// The declaration's own terms, `None` for a match registered before schema 27.
    pub nonce: Option<String>,
    pub declared_at: Option<u64>,
}

/// One ply of a PvP game, as the player who moved signed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRow {
    pub ply: u32,
    pub by_address: String,
    /// UCI: `e2e4`, or `e7e8q`.
    pub mv: String,
    pub nonce: String,
    pub timestamp: u64,
    pub signature: String,
    pub public_key: String,
    pub received_at: u64,
}

/// A ply about to be appended: everything the signature covered, plus the proof over it.
#[derive(Clone, Debug)]
pub struct MoveInput<'a> {
    pub game: &'a str,
    pub match_id: &'a str,
    pub ply: u32,
    pub by_address: &'a str,
    pub mv: &'a str,
    pub nonce: &'a str,
    pub timestamp: u64,
    pub signature: &'a str,
    pub public_key: &'a str,
}

/// One wallet's stake for one match: the transfer it signed, and what that transfer is allowed to be used for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StakeRow {
    pub match_id: String,
    pub payer: String,
    pub payee: String,
    pub amount_units: u64,
    pub nonce: String,
    pub expires_at: u64,
    /// The signed transfer, exactly as it must be submitted.
    pub envelope: String,
    pub envelope_hash: String,
    /// `held`, `charged` or `released`.
    pub state: String,
    pub held_at: u64,
}

/// The one charge a finished match may produce. Keyed by `match_id`, so there is never a second one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchChargeRow {
    pub match_id: String,
    pub winner: String,
    pub loser: String,
    pub amount_units: u64,
    pub envelope_hash: String,
    /// `queued`, `submitted`, `settled` or `failed`.
    pub state: String,
    pub tx_hash: Option<String>,
    pub detail: Option<String>,
    /// How many times this charge was submitted. The bytes never change; only this number does.
    pub attempts: u32,
    pub last_attempt_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// One count per state a charge can be in. `open` is the two the worker is still responsible for; `failed` is
/// the one a person is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchChargeCounts {
    pub queued: u64,
    pub submitted: u64,
    pub settled: u64,
    pub failed: u64,
}

impl MatchChargeCounts {
    pub fn open(&self) -> u64 {
        self.queued.saturating_add(self.submitted)
    }

    pub fn any(&self) -> bool {
        self.queued > 0 || self.submitted > 0 || self.settled > 0 || self.failed > 0
    }
}

/// Which side owes the other, from the outcome the referee gave and the wallets the match names. `None` for a
/// draw, and `None` for a match against a machine: nobody's wallet is charged for a game a program played.
fn stake_claim(
    tx: &rusqlite::Transaction<'_>,
    game: &str,
    match_id: &str,
    outcome: &str,
) -> Result<Option<(String, String)>, StoreError> {
    let (white, black): (String, String) = tx.query_row(
        "SELECT white, black FROM matches WHERE game = ?1 AND match_id = ?2",
        params![game, match_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if white == super::matches::NO_WALLET || black == super::matches::NO_WALLET {
        return Ok(None);
    }
    Ok(match outcome {
        "white_wins" => Some((white, black)),
        "black_wins" => Some((black, white)),
        // A draw charges nobody, and neither does an outcome this service does not use to decide a winner.
        _ => None,
    })
}

/// Release every stake still held for one match, inside the caller's transaction.
///
/// [`stake_claim`] answers `None` when nobody owes anything: a draw has no loser, and a match against a machine
/// names no wallet. Nothing is collected in that case, so the stakes that were held for the match have to go back.
/// Left `held`, a player's own units stay locked behind a game that is already over, until the expiry worker
/// happens to look — and that worker releases on a timer, not on the result.
fn stakes_release_match(tx: &rusqlite::Transaction<'_>, match_id: &str) -> Result<usize, StoreError> {
    Ok(tx.execute(
        "UPDATE match_stakes SET state = 'released' WHERE match_id = ?1 AND state = 'held'",
        params![match_id],
    )?)
}

/// Claim the loser's stake for one finish, inside the caller's transaction.
///
/// `Ok(None)` is the friendly match: nothing was staked, so nothing is owed. A refusal (`NotFound`, `Expired`,
/// `Mismatch`, `AlreadyClaimed`) is a fact about the stakes, not about the result, and the caller records the
/// result either way. Only a `Store` failure is the transaction's problem.
fn charge_in_tx(
    tx: &rusqlite::Transaction<'_>,
    match_id: &str,
    winner: &str,
    loser: &str,
    now: u64,
) -> Result<Option<MatchChargeRow>, super::matches::StakeError> {
    use super::matches::{StakeError, PVP_STAKE_UNITS};
    if winner == loser {
        return Err(StakeError::Invalid(
            "a charge needs a winner and a loser; a draw charges neither",
        ));
    }
    if let Some(existing) = read_charge(tx, match_id).map_err(|e| StakeError::Store(e.to_string()))? {
        if existing.winner == winner && existing.loser == loser {
            return Ok(Some(existing));
        }
        return Err(StakeError::Conflict(
            "this match has already been charged against a different result",
        ));
    }
    let loser_stake = tx
        .query_row(
            "SELECT payee, amount_units, envelope_hash, state, expires_at FROM match_stakes \
             WHERE match_id = ?1 AND payer = ?2",
            params![match_id, loser],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| StakeError::Store(e.to_string()))?;
    let Some((payee, amount_units, envelope_hash, state, expires_at)) = loser_stake else {
        return Ok(None);
    };
    if payee != winner {
        return Err(StakeError::Mismatch(
            "the loser's stake names a different opponent than the winner",
        ));
    }
    if state != "held" {
        if state == "charged" {
            return Err(StakeError::AlreadyClaimed);
        }
        return Err(StakeError::Conflict(
            "the stake expired and was released; nothing may be charged",
        ));
    }
    if to_u64(expires_at)? <= now {
        return Err(StakeError::Expired);
    }
    if to_u64(amount_units)? != PVP_STAKE_UNITS {
        return Err(StakeError::Mismatch("a PvP stake is exactly 100 base units"));
    }
    // A staked match is symmetric: if the winner never staked, this was not the game the loser signed up for,
    // and nothing is taken. A friendly match is one where neither side staked.
    let winner_stake: Option<String> = tx
        .query_row(
            "SELECT state FROM match_stakes WHERE match_id = ?1 AND payer = ?2",
            params![match_id, winner],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| StakeError::Store(e.to_string()))?;
    match winner_stake.as_deref() {
        Some(state) if state != "released" => {}
        _ => {
            return Err(StakeError::Mismatch(
                "only one side staked this match, so nothing is collected",
            ))
        }
    }
    let inserted = tx.execute(
        "INSERT INTO match_charges (match_id, winner, loser, amount_units, envelope_hash, state, \
         created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 'queued', ?6, ?6)",
        params![
            match_id,
            winner,
            loser,
            to_i64(PVP_STAKE_UNITS)?,
            envelope_hash,
            to_i64(now)?,
        ],
    );
    match inserted {
        Ok(_) => {}
        // Two finishes racing for one match: the key decides, and the loser of the race is told so.
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(StakeError::AlreadyClaimed)
        }
        Err(other) => return Err(StakeError::Store(other.to_string())),
    }
    tx.execute(
        "UPDATE match_stakes SET state = 'charged' WHERE match_id = ?1 AND payer = ?2",
        params![match_id, loser],
    )
    .map_err(|e| StakeError::Store(e.to_string()))?;
    read_charge(tx, match_id).map_err(|e| StakeError::Store(e.to_string()))
}

fn read_charge(connection: &Connection, match_id: &str) -> Result<Option<MatchChargeRow>, StoreError> {
    let row = connection
        .query_row(
            "SELECT winner, loser, amount_units, envelope_hash, state, tx_hash, detail, attempts, \
             last_attempt_at, created_at, updated_at FROM match_charges WHERE match_id = ?1",
            params![match_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, i64>(9)?,
                    row.get::<_, i64>(10)?,
                ))
            },
        )
        .optional()?;
    let Some((
        winner,
        loser,
        amount_units,
        envelope_hash,
        state,
        tx_hash,
        detail,
        attempts,
        last_attempt_at,
        created_at,
        updated_at,
    )) = row
    else {
        return Ok(None);
    };
    Ok(Some(MatchChargeRow {
        match_id: match_id.to_string(),
        winner,
        loser,
        amount_units: to_u64(amount_units)?,
        envelope_hash,
        state,
        tx_hash,
        detail,
        attempts: u32::try_from(attempts).unwrap_or(u32::MAX),
        last_attempt_at: last_attempt_at.map(to_u64).transpose()?,
        created_at: to_u64(created_at)?,
        updated_at: to_u64(updated_at)?,
    }))
}

/// One authenticated event, as it is written down.
#[derive(Clone, Debug)]
pub struct SignedEventInput {
    pub game: String,
    pub chain_id: u32,
    pub match_id: String,
    pub kind: String,
    /// The commitment the players signed, recomputed by the service from `payload` — never the client's copy.
    pub state_commitment: [u8; 32],
    /// The `result/v1` bytes the referee judged, stored so the evidence can be re-checked later.
    pub payload: Vec<u8>,
    /// The referee's outcome byte for that payload at acceptance.
    pub board_outcome: u8,
    pub outcome: String,
    pub digest: [u8; 32],
    pub nonce: String,
    pub timestamp: u64,
    /// The proofs as JSON: public key and signature per signer, exactly as received.
    pub proofs: String,
}

/// What an event decided, once it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedSignedEvent {
    pub outcome: String,
    pub digest: [u8; 32],
    pub created_at: u64,
}

fn migrate(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )?;
    let version: Option<i64> = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .and_then(|value| value.parse().ok());
    // Every schema step, in order. An older database runs the steps it lacks; a new one runs them all. Each step
    // is its own transaction and adds tables, columns and indexes only — never a row — so a database is plainly
    // at one version or the next.
    let steps: [(i64, fn(&Connection) -> Result<(), StoreError>); 29] = [
        (2, upgrade_to_registry),
        (3, upgrade_to_peer_usage),
        (4, upgrade_to_registry_anchors),
        (5, upgrade_to_auth),
        (6, upgrade_to_catalog),
        (7, upgrade_to_pools),
        (8, upgrade_to_pool_payouts),
        (9, upgrade_to_catalog_config),
        (10, upgrade_to_catalog_hosting),
        (11, upgrade_to_verifier_registry),
        (12, upgrade_to_checkpoints),
        (13, upgrade_to_verifier_vector_bytes),
        (14, upgrade_to_signed_events),
        (15, upgrade_to_match_registration),
        (16, upgrade_to_grid_boards),
        (17, upgrade_to_grid_boards_retention),
        (18, upgrade_to_evidence_binding),
        (19, upgrade_to_verified_state),
        (20, upgrade_to_pool_evidence_link),
        (21, upgrade_to_entry_charges),
        (22, upgrade_to_result_evidence),
        (23, upgrade_to_verification_kind),
        (24, upgrade_to_game_identities),
        (25, upgrade_to_chess_start),
        (26, upgrade_to_match_stakes),
        (27, upgrade_to_match_declaration_fields),
        (28, upgrade_to_match_playing),
        (29, upgrade_to_match_moves),
        (30, upgrade_to_match_mode),
    ];
    match version {
        Some(SCHEMA_VERSION) => return Ok(()),
        Some(found) if (1..SCHEMA_VERSION).contains(&found) => {
            for (_, step) in steps.iter().filter(|(to, _)| *to > found) {
                step(connection)?;
            }
            return Ok(());
        }
        Some(other) => {
            return Err(StoreError::Malformed(format!(
                "database schema {other} is not understood by this build (expects {SCHEMA_VERSION})"
            )))
        }
        None => {}
    }
    connection.execute_batch(
        "CREATE TABLE service_state (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             accepting INTEGER NOT NULL,
             paying INTEGER NOT NULL,
             reason TEXT,
             updated_at INTEGER NOT NULL
         );
         INSERT INTO service_state (id, accepting, paying, reason, updated_at) VALUES (1, 1, 1, NULL, 0);

         CREATE TABLE wins (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             game TEXT NOT NULL,
             address TEXT NOT NULL,
             day TEXT NOT NULL,
             item TEXT NOT NULL,
             moves INTEGER NOT NULL,
             detail TEXT NOT NULL,
             verified INTEGER NOT NULL,
             reward_units INTEGER NOT NULL CHECK (reward_units >= 0),
             outcome TEXT NOT NULL CHECK (outcome IN ('rewarded','recorded')),
             reason TEXT,
             client BLOB,
             created_at INTEGER NOT NULL,
             UNIQUE (game, address, day, item)
         );
         CREATE UNIQUE INDEX wins_chess_game ON wins (game, item) WHERE game = 'chess';
         CREATE INDEX wins_by_address_day ON wins (game, address, day, outcome);
         CREATE INDEX wins_by_day ON wins (day, outcome);
         CREATE INDEX wins_by_client_day ON wins (day, client, outcome);

         CREATE TABLE balances (
             address TEXT PRIMARY KEY,
             credited INTEGER NOT NULL DEFAULT 0 CHECK (credited >= 0),
             paid INTEGER NOT NULL DEFAULT 0 CHECK (paid >= 0),
             reserved INTEGER NOT NULL DEFAULT 0 CHECK (reserved >= 0),
             CHECK (paid + reserved <= credited)
         );

         CREATE TABLE payouts (
             id TEXT PRIMARY KEY,
             address TEXT NOT NULL,
             amount_units INTEGER NOT NULL CHECK (amount_units > 0),
             fee_units INTEGER,
             state TEXT NOT NULL CHECK (state IN ('queued','signed','submitted','confirmed','failed')),
             envelope TEXT,
             tx_hash TEXT,
             nonce INTEGER,
             attempts INTEGER NOT NULL DEFAULT 0,
             last_error TEXT,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             signed_at INTEGER
         );
         CREATE UNIQUE INDEX payouts_one_open_per_address ON payouts (address)
             WHERE state IN ('queued','signed','submitted');
         CREATE INDEX payouts_by_state ON payouts (state, created_at);

         CREATE TABLE days (
             day TEXT NOT NULL,
             game TEXT NOT NULL,
             prev_root BLOB,
             prev_anchor_seq INTEGER,
             seed BLOB,
             commitment BLOB,
             results_root BLOB,
             day_root BLOB,
             state TEXT NOT NULL,
             anchor_tx TEXT,
             attempts INTEGER NOT NULL DEFAULT 0,
             last_error TEXT,
             updated_at INTEGER NOT NULL,
             PRIMARY KEY (day, game)
         );",
    )?;
    connection.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', '1')",
        [],
    )?;
    for (_, step) in steps.iter() {
        step(connection)?;
    }
    Ok(())
}

/// Schema 1 to 2, inside one transaction so a crash leaves a database that is plainly 1 or plainly 2.
fn upgrade_to_registry(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::registry::REGISTRY_SCHEMA, 2)
}

/// Schema 2 to 3, likewise: plainly 2 or plainly 3, never in between.
fn upgrade_to_peer_usage(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::peer_usage::PEER_USAGE_SCHEMA, 3)
}

/// Schema 3 to 4, likewise: plainly 3 or plainly 4, never in between.
fn upgrade_to_registry_anchors(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::registry_anchor::REGISTRY_ANCHOR_SCHEMA, 4)
}

/// Schema 4 to 5, likewise: plainly 4 or plainly 5, never in between. Adds only the sign-in tables.
fn upgrade_to_auth(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::auth::AUTH_SCHEMA, 5)
}

/// Schema 5 to 6, likewise: plainly 5 or plainly 6, never in between. Adds only the catalog tables.
fn upgrade_to_catalog(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::catalog::CATALOG_SCHEMA, 6)
}

/// Schema 6 to 7, likewise: plainly 6 or plainly 7, never in between. Adds only the reward-pool tables.
fn upgrade_to_pools(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::pools::POOLS_SCHEMA, 7)
}

/// Schema 7 to 8, likewise: plainly 7 or plainly 8, never in between. Adds only the pool payout table.
fn upgrade_to_pool_payouts(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::pool_payouts::POOL_PAYOUTS_SCHEMA, 8)
}

/// Schema 8 to 9, likewise: plainly 8 or plainly 9, never in between. Adds columns to the catalog only.
///
/// A closure rather than a batch, because adding a column cannot be written idempotently in SQLite's own
/// dialect — `ALTER TABLE … ADD COLUMN` has no `IF NOT EXISTS` — and every step here is expected to be safe
/// to replay against a database whose marker is older than its contents.
fn upgrade_to_catalog_config(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 9, super::catalog::upgrade_catalog_config)
}

/// Schema 9 to 10, likewise: plainly 9 or plainly 10. Adds the endpoint-observation columns and the index a
/// probe pass orders by. A database from before this build reads every existing game as `unknown`, which is
/// the truth: nothing has asked its endpoint yet.
fn upgrade_to_catalog_hosting(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 10, super::catalog::upgrade_catalog_hosting)
}

/// Schema 22 to 23: plainly 22 or plainly 23. Adds the column that says which kind of judge a game's payments
/// rest on, defaulting to the kind every payable game had before it existed.
fn upgrade_to_verification_kind(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 23, super::catalog::upgrade_verification_kind)
}

/// Schema 10 to 11, likewise: plainly 10 or plainly 11. Adds the verifier registry and its test vectors.
///
/// A database from before this build has no approved verifier for any game, which is the honest state: no
/// module has been reviewed for any of them, so none of them may authorise a reward-bearing result. The
/// delegation table belongs to the node's own database and is deliberately absent from this sequence.
/// The audit action a chess identity link is recorded under. One string, so the trail can be read by it.
pub const LINK_IDENTITY_ACTION: &str = "identity-linked";

/// The links, read through an open connection or transaction.
///
/// Separate from the store method so a caller already holding the lock (every verifier write holds it inside a
/// transaction) can resolve an identity without taking the lock a second time.
pub(super) fn identity_links_in(connection: &Connection) -> Result<Vec<(String, String)>, StoreError> {
    let mut statement =
        connection.prepare("SELECT listing_id, runtime_id FROM game_identities ORDER BY listing_id")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut links = Vec::new();
    for row in rows {
        links.push(row?);
    }
    Ok(links)
}

/// Step 24: the one table that joins an owner's listing to a built-in runtime. A table and nothing else — the
/// first link is written by the chain owner's signature, so it has an author on record rather than arriving as a
/// side effect of a migration.
fn upgrade_to_game_identities(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::identity::IDENTITY_SCHEMA, 24)
}

/// Step 25: the Random start a wallet was issued for one UTC day.
///
/// A database from before this build has no issued starts, which is the honest state: no Random game can be
/// reported until one is asked for, and that is a refusal at report time rather than a start nobody issued.
fn upgrade_to_chess_start(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::chess_start::CHESS_START_SCHEMA, 25)
}

fn upgrade_to_verifier_registry(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::verifier::VERIFIER_SCHEMA, 11)
}

/// Step 12: checkpoint policy, checkpoints and — the part Stage 6 depends on — exact evidence membership.
/// A checkpoint's evidence is a set of rows, not a date and not a range, so a deletion guard can ask which
/// checkpoint covers one record and whether that checkpoint is confirmed.
fn upgrade_to_checkpoints(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::checkpoint::CHECKPOINT_SCHEMA, 12)
}

/// Step 13: the bytes behind each published vector hash.
///
/// A hash commits to an input but cannot be run, so an approval that had only hashes could not check that the
/// module produces the published answers — it could only check that someone wrote the hashes down. The
/// columns are nullable on purpose: a row written before this step has hashes and no bytes, and NULL says
/// exactly that. A default of zero bytes would instead look like a vector of length zero that had been
/// executed, which is the one reading this step must not create.
fn upgrade_to_verifier_vector_bytes(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::verifier::VECTOR_BYTES_SCHEMA, 13)
}

/// The events a resignation or an agreed draw is proved by.
///
/// One row per event, keyed twice: `digest` refuses the same event twice, and `(game, match_id)` refuses a
/// *different* event for a match that already has one — so re-signing a resignation with a fresh nonce is
/// still one resignation, and a draw cannot be added beside it. The payload, the commitment and every
/// proof are stored verbatim: the row is evidence, and what makes it evidence is that anyone can re-check
/// it without asking this service.
const SIGNED_EVENTS_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS signed_events (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        game TEXT NOT NULL,
        chain_id INTEGER NOT NULL,
        match_id TEXT NOT NULL,
        kind TEXT NOT NULL CHECK (kind IN ('resign','draw_agreed','result')),
        state_commitment BLOB NOT NULL CHECK (length(state_commitment) = 32),
        payload BLOB NOT NULL,
        board_outcome INTEGER NOT NULL,
        outcome TEXT NOT NULL CHECK (outcome IN ('white_wins','black_wins','draw')),
        digest BLOB NOT NULL UNIQUE CHECK (length(digest) = 32),
        nonce TEXT NOT NULL,
        timestamp INTEGER NOT NULL,
        proofs TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        UNIQUE (game, match_id)
    );
    CREATE INDEX IF NOT EXISTS signed_events_by_created ON signed_events (created_at);
";

fn upgrade_to_signed_events(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, SIGNED_EVENTS_SCHEMA, 14)
}

/// The matches an event is bound to.
///
/// The primary key is the pair every event already names, so a match cannot be registered twice and cannot be
/// addressed two ways. `state` is a one-way ladder — `pending`, then `active`, then `settled` — and the event
/// write moves `active` to `settled` in the same transaction that stores the event, which is what makes "one
/// match, one result" a fact about the database rather than a hope about the service. `creator` is kept so
/// that only the *other* participant can accept a pending match.
const MATCHES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS matches (
        game TEXT NOT NULL,
        match_id TEXT NOT NULL,
        chain_id INTEGER NOT NULL CHECK (chain_id > 0),
        white TEXT NOT NULL,
        black TEXT NOT NULL,
        creator TEXT NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('pending','active','settled')),
        outcome TEXT,
        digest BLOB NOT NULL CHECK (length(digest) = 32),
        created_at INTEGER NOT NULL,
        activated_at INTEGER,
        settled_at INTEGER,
        PRIMARY KEY (game, match_id),
        CHECK (white <> black)
    );
    CREATE INDEX IF NOT EXISTS matches_by_player ON matches (white, game, state);
    CREATE INDEX IF NOT EXISTS matches_by_opponent ON matches (black, game, state);
";

fn upgrade_to_match_registration(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, MATCHES_SCHEMA, 15)
}

/// Schema 25 to 26: the PvP stake — a transfer the payer signed in advance, and the one charge it may produce.
///
/// A PvP win is paid from the **loser's wallet**, so the service cannot pay it the way it pays a pool reward.
/// It holds the payer's pre-signed transfer instead, bound by a second signature to one match, one opponent,
/// 100 base units, one nonce and one deadline (`matches::stake_digest`).
///
/// Two tables, and the safety is in their keys rather than in the code around them:
///
/// * `match_stakes` is keyed by `(match_id, payer)`, so one wallet has one stake per match — a second
///   declaration replaces nothing and adds nothing.
/// * `match_charges` is keyed by `match_id` alone, so **one finish produces at most one charge**, which is the
///   rule the whole mechanism exists to enforce. The stake's own nonce is the ledger's half of the same
///   guarantee: the node will not mine the same transfer twice.
///
/// `envelope` holds the signed transfer exactly as it must be submitted; `envelope_hash` names it, so the row
/// states which bytes it is holding and a substituted envelope cannot pass as the one that was verified.
const MATCH_STAKES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS match_stakes (
        match_id TEXT NOT NULL,
        payer TEXT NOT NULL,
        payee TEXT NOT NULL,
        amount_units INTEGER NOT NULL CHECK (amount_units > 0),
        nonce TEXT NOT NULL,
        expires_at INTEGER NOT NULL,
        envelope TEXT NOT NULL,
        envelope_hash TEXT NOT NULL CHECK (length(envelope_hash) = 64),
        state TEXT NOT NULL CHECK (state IN ('held','charged','released')),
        held_at INTEGER NOT NULL,
        PRIMARY KEY (match_id, payer),
        CHECK (payer <> payee)
    );
    CREATE TABLE IF NOT EXISTS match_charges (
        match_id TEXT PRIMARY KEY,
        winner TEXT NOT NULL,
        loser TEXT NOT NULL,
        amount_units INTEGER NOT NULL CHECK (amount_units > 0),
        envelope_hash TEXT NOT NULL CHECK (length(envelope_hash) = 64),
        state TEXT NOT NULL CHECK (state IN ('queued','submitted','settled','failed')),
        tx_hash TEXT UNIQUE,
        detail TEXT,
        attempts INTEGER NOT NULL DEFAULT 0,
        last_attempt_at INTEGER,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        CHECK (winner <> loser)
    );
    CREATE INDEX IF NOT EXISTS match_stakes_by_payer ON match_stakes (payer, state);
";

fn upgrade_to_match_stakes(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, MATCH_STAKES_SCHEMA, 26)
}

/// Schema 26 to 27: the declaration's own nonce and timestamp, kept beside the digest they produced.
///
/// A second player joins by entering a match id and nothing else, and to produce the second signature it must
/// rebuild exactly the digest the first player signed — which covers that player's nonce and its timestamp. Those
/// two were only ever inside the digest, where nothing can read them back, so a joiner could not sign at all. They
/// are recorded now, at the moment the declaration is accepted. Rows written before this step carry NULL, which a
/// client reads as "sign a fresh declaration" rather than as a zero.
fn upgrade_to_match_declaration_fields(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 27, |connection| {
        add_column_if_missing(connection, "matches", "nonce", "TEXT")?;
        add_column_if_missing(connection, "matches", "declared_at", "INTEGER")?;
        Ok(())
    })
}

/// The matches table with `playing` among its states, and the two columns that say who began the game.
///
/// The copy names every column explicitly, including `nonce` and `declared_at` (added at 27) so a database that
/// has them keeps them, and writes NULL into the two new ones: no match that exists at this moment has begun.
const MATCHES_PLAYING_SCHEMA: &str = "
    CREATE TABLE matches_v28 (
        game TEXT NOT NULL,
        match_id TEXT NOT NULL,
        chain_id INTEGER NOT NULL CHECK (chain_id > 0),
        white TEXT NOT NULL,
        black TEXT NOT NULL,
        creator TEXT NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('pending','active','playing','settled')),
        outcome TEXT,
        digest BLOB NOT NULL CHECK (length(digest) = 32),
        created_at INTEGER NOT NULL,
        activated_at INTEGER,
        started_at INTEGER,
        started_by TEXT,
        settled_at INTEGER,
        nonce TEXT,
        declared_at INTEGER,
        PRIMARY KEY (game, match_id),
        CHECK (white <> black)
    );
    INSERT INTO matches_v28
        (game, match_id, chain_id, white, black, creator, state, outcome, digest, created_at,
         activated_at, started_at, started_by, settled_at, nonce, declared_at)
        SELECT game, match_id, chain_id, white, black, creator, state, outcome, digest, created_at,
               activated_at, NULL, NULL, settled_at, nonce, declared_at
          FROM matches;
    DROP TABLE matches;
    ALTER TABLE matches_v28 RENAME TO matches;
    CREATE INDEX IF NOT EXISTS matches_by_player ON matches (white, game, state);
    CREATE INDEX IF NOT EXISTS matches_by_opponent ON matches (black, game, state);
";

/// Schema 27 to 28: a staked match can be `playing`, and the row records who began it and when.
///
/// SQLite cannot widen a `CHECK`, so the table is rebuilt the way [`widen_signed_event_kinds`] rebuilds
/// `signed_events`: every row is copied explicitly, the old table is dropped, the new one takes its name, and the
/// two player indexes are recreated. `started_at` and `started_by` ride along in the rebuild rather than as
/// `ALTER TABLE` steps, because a rebuild is already the only way to change the check.
///
/// **No historical row changes meaning.** A `pending`, `active` or `settled` match keeps its state, and every match
/// that exists at this moment reads `started_at` NULL — "no game has begun", which is exactly what was true of it.
fn upgrade_to_match_playing(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 28, |connection| {
        // Re-runnable like every other step: a table that already allows `playing` is not rebuilt again. The
        // skip lives *inside* the step on purpose — returning before `upgrade_step_with` would leave the version
        // at 27, and a database that was already correct would then be reopened as an older one for ever.
        let existing: Option<String> = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'matches'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(existing) = existing else {
            return Ok(());
        };
        if existing.contains("'playing'") {
            return Ok(());
        }
        connection
            .execute_batch(MATCHES_PLAYING_SCHEMA)
            .map_err(StoreError::from)
    })
}

/// The plies of a PvP game, each as the player who moved signed it.
///
/// No foreign key, like the stakes: the match row is read before a ply is written, and a cascade would let deleting
/// a match rewrite a game. The primary key is the rule that matters — **one ply, one move** — so a resend is
/// idempotent and a *different* move for a ply that already has one is a refusal rather than a fork of the game.
///
/// `by_address` and `move` are the facts the signature covered; `nonce`, `timestamp`, `public_key` and `signature`
/// are kept so the transcript can be re-checked later without trusting this service's memory of who signed what.
/// Nothing here is validated as chess: under the C2.3 decision a stored ply is a claim, and the referee is what
/// turns the transcript into a board.
const MATCH_MOVES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS match_moves (
        game TEXT NOT NULL,
        match_id TEXT NOT NULL,
        ply INTEGER NOT NULL CHECK (ply > 0),
        by_address TEXT NOT NULL,
        move TEXT NOT NULL,
        nonce TEXT NOT NULL,
        timestamp INTEGER NOT NULL,
        signature TEXT NOT NULL,
        public_key TEXT NOT NULL,
        received_at INTEGER NOT NULL,
        PRIMARY KEY (game, match_id, ply)
    );
";

/// Schema 28 to 29: where a PvP game's plies are kept. A new table only, so an older database keeps every row it
/// had and a newer one fails on the version check rather than writing a game nothing can read back.
fn upgrade_to_match_moves(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, MATCH_MOVES_SCHEMA, 29)
}

/// Schema 29 to 30: the ruleset a match is played under.
///
/// The column is additive and has a default, and the default is the truth: every match that exists at this moment
/// was played as Classic, because a match had no way to say anything else. Nothing is rewritten, and a build without
/// this step cannot open the database rather than reading rows it does not understand.
///
/// `CHECK (mode IN ('classic','anti'))` is on the column itself, so a mode this service does not know is refused by
/// the database and not only by the caller that parsed it. Random is absent on purpose: a Random game is played from
/// a position the service issues to one wallet, and a match carries no start.
///
/// The index exists for one question the operator has to answer before a rollback — "is any match still open?" — and
/// it answers it by `(mode, state)` instead of scanning a table that grows with every game played.
const MATCH_MODE_SCHEMA: &str = "
    CREATE INDEX IF NOT EXISTS matches_by_mode ON matches (mode, state);
";

fn upgrade_to_match_mode(connection: &Connection) -> Result<(), StoreError> {
    // The column addition is separate from the batch for the reason step 16 gives: `ALTER TABLE … ADD COLUMN` is
    // the one DDL SQLite cannot repeat, so it is made re-runnable by looking first.
    upgrade_step_with(connection, 30, |connection| {
        add_column_if_missing(
            connection,
            "matches",
            "mode",
            "TEXT NOT NULL DEFAULT 'classic' CHECK (mode IN ('classic','anti'))",
        )?;
        connection.execute_batch(MATCH_MODE_SCHEMA)?;
        Ok(())
    })
}

/// Schema 15 to 16: one Grid board per address, and the day columns that name the derivation.
///
/// v2 derives a board for a wallet, so a day no longer has one seed and one commitment. The day row keeps
/// `prev_root` (its inputs) and gains `root_version`, which records how the day was opened, and
/// `aggregate`, the commitment every accepted player's board folds into. Each player's frozen board lives
/// in `grid_boards`, written once, first come.
///
/// **No historical row is rewritten.** `days.seed` and `days.commitment` are already nullable, so a v2 day
/// simply leaves them NULL; `root_version` defaults to 1, so every day that exists at the moment of the
/// upgrade keeps its own seed, its own commitment and its own v1 root, byte for byte, and closes under the
/// rules it was opened under.
const GRID_BOARDS_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS grid_boards (
        day TEXT NOT NULL,
        address TEXT NOT NULL,
        seed BLOB NOT NULL CHECK (length(seed) = 32),
        commitment BLOB NOT NULL CHECK (length(commitment) = 32),
        created_at INTEGER NOT NULL,
        PRIMARY KEY (day, address)
    );
    CREATE INDEX IF NOT EXISTS grid_boards_by_day ON grid_boards (day);
";

fn upgrade_to_grid_boards(connection: &Connection) -> Result<(), StoreError> {
    // The two column additions are separate from the batch above because `ALTER TABLE … ADD COLUMN` is the
    // one DDL SQLite cannot repeat: a rolled-back version marker would make the second run fail with
    // "duplicate column name" and the database would never open again. Every other step here is re-runnable
    // by construction; these two are made so by looking first.
    upgrade_step_with(connection, 16, |connection| {
        connection.execute_batch(GRID_BOARDS_SCHEMA)?;
        add_column_if_missing(connection, "days", "root_version", "INTEGER NOT NULL DEFAULT 1")?;
        add_column_if_missing(connection, "days", "aggregate", "BLOB")?;
        Ok(())
    })
}

/// How long a per-player board is kept, in seconds: the approved 30 days.
///
/// A board is a deterministic function of public inputs — the chain, the date, the previous anchor root and
/// the player — so pruning one destroys nothing: the same bytes are re-derived the next time anyone asks for
/// that day. What the row is worth keeping for is being the *frozen* copy a day's aggregate was taken over.
pub const GRID_BOARDS_RETENTION_SECONDS: u64 = 30 * 24 * 60 * 60;

/// The index the retention pass deletes by. `created_at` is the column an expired board is found by, and
/// without this index every pass is a full scan of every board the platform has ever served.
const GRID_BOARDS_RETENTION_SCHEMA: &str = "
    CREATE INDEX IF NOT EXISTS grid_boards_by_created ON grid_boards (created_at);
";

/// Step 17: the index, and nothing else.
///
/// The delete is deliberately **not** here. A migration cannot be scheduled, cannot be handed a clock in a
/// test, and runs once per database — which would leave the table growing again the moment the upgrade was
/// behind it. `upgrade_step` wraps this in one transaction and the index says `IF NOT EXISTS`, so a
/// rolled-back version marker re-runs it harmlessly and no row is ever touched by the upgrade.
fn upgrade_to_grid_boards_retention(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, GRID_BOARDS_RETENTION_SCHEMA, 17)
}

/// Step 18: the per-row verification binding, and nothing else.
///
/// The plan reserved this step for `evidence` when it was written; steps 13–17 were then spent by separately
/// approved work (verifier vector bytes, signed events, matches, per-player Grid boards, the retention index).
/// The step number moved, the contents did not, and no earlier step is renumbered — a database that already ran
/// 13–17 must keep opening, which is the whole point of an append-only sequence.
///
/// Nothing is backfilled. A row written before this build has no binding, and "no binding" is the fact the
/// deletion guard reads as *not verified*. Inventing bindings for history would be the one thing this table
/// exists to prevent.
fn upgrade_to_evidence_binding(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::evidence::EVIDENCE_SCHEMA, 18)
}

/// Step 19: the lifecycle record — the dispute window, disputes, holds, the permanent replay key and the
/// tombstone. Separate from step 18 so that a database which already holds bindings can be opened by a build
/// that only just learned to record lifecycle state, and so each migration stays a single, reviewable idea.
fn upgrade_to_verified_state(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::evidence::VERIFIED_STATE_SCHEMA, 19)
}

/// Step 20: the immutable link from a reward obligation to the evidence that justified it.
///
/// Additive and re-runnable: two nullable columns and the indexes over them. Nothing is backfilled — a credit or
/// payout written before this step predates the link, and a fabricated `evidence_id` would be worse than the
/// absence it replaces.
fn upgrade_to_pool_evidence_link(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 20, super::pools::upgrade_evidence_link)
}

/// Step 21: entry charges. A table of its own so entry money can never be mistaken for prize money: nothing in
/// this table is read by, or written to, the reward pools.
fn upgrade_to_entry_charges(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step(connection, super::entry_payments::ENTRY_CHARGES_SCHEMA, 21)
}

/// The unique key a result's match gives it: one result per match, and only for rows that name one.
const WINS_MATCH_SCHEMA: &str = "
    CREATE UNIQUE INDEX IF NOT EXISTS wins_by_match ON wins (game, chain_id, match_id)
        WHERE match_id IS NOT NULL;
";

/// Step 22: which match a result belongs to.
///
/// The two columns are nullable on purpose. A `wins` row written before this step came from an ingestion path
/// that knew no match — Grid has levels, not matches, and chess reported a game id, not the match it was
/// played in — and NULL says exactly that. A backfilled value would be a fabricated link, which is the one
/// thing the column exists to prevent.
///
/// The index covers only rows that name a match: "no match" is not a match two rows may share.
///
/// `signed_events` is rebuilt because SQLite cannot widen a `CHECK`. The rebuild is skipped when the table
/// already admits `result` — a fresh database runs step 14 with the widened definition and then this step, so
/// the condition is what makes the step re-runnable instead of a second copy of the table.
fn upgrade_to_result_evidence(connection: &Connection) -> Result<(), StoreError> {
    upgrade_step_with(connection, 22, |connection| {
        add_column_if_missing(connection, "wins", "match_id", "TEXT")?;
        add_column_if_missing(connection, "wins", "chain_id", "INTEGER")?;
        connection.execute_batch(WINS_MATCH_SCHEMA)?;
        widen_signed_event_kinds(connection)?;
        Ok(())
    })
}

/// Rebuild `signed_events` with `result` among the kinds a match may be settled by.
///
/// Every row, both anti-replay constraints (`digest` and `(game, match_id)`) and the `AUTOINCREMENT` sequence
/// carry over: the ids are copied explicitly, so a later insert continues after the highest one recorded
/// rather than starting again at one. Nothing is dropped but the table's old definition.
fn widen_signed_event_kinds(connection: &Connection) -> Result<(), StoreError> {
    let existing: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'signed_events'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(existing) = existing else {
        return Ok(());
    };
    if existing.contains("'result'") {
        return Ok(());
    }
    connection.execute_batch(
        "CREATE TABLE signed_events_v22 (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             game TEXT NOT NULL,
             chain_id INTEGER NOT NULL,
             match_id TEXT NOT NULL,
             kind TEXT NOT NULL CHECK (kind IN ('resign','draw_agreed','result')),
             state_commitment BLOB NOT NULL CHECK (length(state_commitment) = 32),
             payload BLOB NOT NULL,
             board_outcome INTEGER NOT NULL,
             outcome TEXT NOT NULL CHECK (outcome IN ('white_wins','black_wins','draw')),
             digest BLOB NOT NULL UNIQUE CHECK (length(digest) = 32),
             nonce TEXT NOT NULL,
             timestamp INTEGER NOT NULL,
             proofs TEXT NOT NULL,
             created_at INTEGER NOT NULL,
             UNIQUE (game, match_id)
         );
         INSERT INTO signed_events_v22
             (id, game, chain_id, match_id, kind, state_commitment, payload, board_outcome, outcome,
              digest, nonce, timestamp, proofs, created_at)
             SELECT id, game, chain_id, match_id, kind, state_commitment, payload, board_outcome, outcome,
                    digest, nonce, timestamp, proofs, created_at
               FROM signed_events;
         DROP TABLE signed_events;
         ALTER TABLE signed_events_v22 RENAME TO signed_events;
         CREATE INDEX IF NOT EXISTS signed_events_by_created ON signed_events (created_at);",
    )?;
    Ok(())
}

/// Add a column only when the table does not already have it, so a step can run twice.
pub(super) fn add_column_if_missing(
    connection: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), StoreError> {
    let present = {
        let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
        let names = statement.query_map([], |row| row.get::<_, String>(1))?;
        let mut present = false;
        for name in names {
            if name? == column {
                present = true;
                break;
            }
        }
        present
    };
    if !present {
        connection.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {definition}"
        ))?;
    }
    Ok(())
}

fn upgrade_step(connection: &Connection, schema: &str, to_version: i64) -> Result<(), StoreError> {
    upgrade_step_with(connection, to_version, |connection| {
        connection.execute_batch(schema).map_err(StoreError::from)
    })
}

fn upgrade_step_with(
    connection: &Connection,
    to_version: i64,
    apply: impl Fn(&Connection) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    connection.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<(), StoreError> {
        apply(connection)?;
        connection.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            params![to_version.to_string()],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => connection
            .execute_batch("COMMIT;")
            .map_err(StoreError::from),
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK;");
            Err(error)
        }
    }
}

/// Why a pool refused a completion, said as the reason a player is shown.
///
/// A refusal that is about today's money — no policy, a short pool, a frozen one, a limit — is a fact worth
/// recording, and the day still stands. A refusal that means the service is misconfigured, or that a different
/// result already holds the credit, is an error and is not dressed up as "your day was recorded": a plausible
/// sentence is exactly what would hide the fault.
fn completion_reason(error: &super::pools::PoolError) -> Result<RecordedReason, StoreError> {
    use super::pools::PoolError;
    Ok(match error {
        // A pool refuses a game it cannot find. For a built-in game that is a deployment whose rows were never
        // written (`run_server` writes them); recording without paying is the safe answer, and failing the
        // player's tenth answer would not fix it.
        PoolError::NoActivePolicy | PoolError::NotEligible | PoolError::NotFound(_) => RecordedReason::NotPaying,
        PoolError::InsufficientFunds { .. } | PoolError::Frozen => RecordedReason::PoolLow,
        PoolError::LimitReached => RecordedReason::AddressLimit,
        PoolError::AlreadyClaimed | PoolError::Conflict | PoolError::Released | PoolError::NotVerified
        | PoolError::ChainMismatch { .. } => return Err(StoreError::Conflict),
        other => {
            return Err(StoreError::Malformed(format!(
                "a Grid completion could not be reserved: {other}"
            )))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
    const B: &str = "3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c";
    const DAY: &str = "2026-11-16";
    const NOW: u64 = 1_794_800_000;

    fn store() -> GamesStore {
        GamesStore::open(Path::new(":memory:")).unwrap()
    }

    /// Most tests here credit a balance with a chess win, which is worth 100 units, so they run with
    /// chess paying. Whether chess pays by default is a *rule*, proved in `rules.rs` and `config.rs`;
    /// these tests are about what the store does once money exists.
    /// A policy in which a per-result game still pays. These tests are about what the store does once money
    /// exists — balances, caps, duplicates — not about Grid's economics: a Grid *level* is worth nothing at all
    /// now (see `a_level_is_recorded_and_never_paid`), and the day pays once from its pool (`record_grid_completion`).
    /// So the label stays `grid` and the amount is put back, which is what a per-result game looks like.
    fn paying() -> Policy {
        let mut policy = Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID).with_chess_paying();
        policy.grid.reward_units = 10;
        policy.grid.rewarded_per_address_per_day = 3;
        policy
    }

    fn grid_win(address: &str, level: u32) -> WinInput {
        WinInput {
            game: "grid",
            address: address.to_string(),
            day: DAY.to_string(),
            item: level.to_string(),
            moves: 5,
            detail: format!("{{\"puzzle\":\"p{level}\"}}"),
            verified: true,
            client_digest: None,
            match_id: None,
            chain_id: None,
            // A result the per-result rule decides. A real level is `WinKind::Level`, tested separately.
            kind: WinKind::Result,
        }
    }

    /// A chess win an approved referee judged: the only shape in which a paying chess game pays at all
    /// (`an_unverified_chess_win_is_recorded_and_pays_nothing` is the other side of that rule).
    fn chess_win(address: &str, game_id: &str) -> WinInput {
        WinInput {
            game: "chess",
            address: address.to_string(),
            day: DAY.to_string(),
            item: game_id.to_string(),
            moves: 40,
            detail: "{\"mode\":\"classic\",\"plies\":40}".to_string(),
            verified: true,
            client_digest: None,
            match_id: None,
            chain_id: None,
            kind: WinKind::Result,
        }
    }

    #[test]
    fn an_unverified_chess_win_is_recorded_and_pays_nothing() {
        // The rule that makes a chess reward mean something: a result is worth money only once a verifier judged it,
        // and the report endpoint has no verifier to point at.
        let store = store();
        let policy = paying();
        let mut win = chess_win(A, "unjudged-1");
        win.verified = false;
        let recorded = store.record_win_unlimited(&win, &policy, true, NOW).unwrap();
        assert_eq!(recorded.win.outcome, Outcome::Recorded);
        assert_eq!(recorded.win.reason, Some(RecordedReason::Unverified));
        assert_eq!(recorded.win.reward_units, 0);
        assert_eq!(
            store.wallet(A, DAY).unwrap().credited,
            0,
            "nothing may be credited for a result nobody judged"
        );
        // It is still recorded, and still counts: the win happened, the money did not.
        assert_eq!(store.wins_for_day("chess", DAY).unwrap().len(), 1);
        assert!(store.audit().unwrap().ok());
    }

    #[test]
    fn a_rewarded_win_credits_the_balance_and_the_audit_agrees() {
        let store = store();
        let policy = paying();
        let recorded = store
            .record_win_unlimited(&grid_win(A, 0), &policy, true, NOW)
            .unwrap();
        assert!(!recorded.duplicate);
        assert_eq!(recorded.win.outcome, Outcome::Rewarded);
        assert_eq!(recorded.win.reward_units, 10);
        let wallet = store.wallet(A, DAY).unwrap();
        assert_eq!((wallet.credited, wallet.available), (10, 10));
        assert!(store.audit().unwrap().ok());
    }

    #[test]
    fn the_same_win_twice_is_replayed_and_paid_once() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&grid_win(A, 0), &policy, true, NOW)
            .unwrap();
        let again = store
            .record_win_unlimited(&grid_win(A, 0), &policy, true, NOW + 5)
            .unwrap();
        assert!(again.duplicate);
        assert_eq!(again.win.reward_units, 10);
        assert_eq!(store.wallet(A, DAY).unwrap().credited, 10);
        assert_eq!(store.wins_for_day("grid", DAY).unwrap().len(), 1);
    }

    #[test]
    fn the_fourth_grid_win_of_a_day_is_recorded_and_unpaid() {
        let store = store();
        let policy = paying();
        for level in 0..3 {
            let r = store
                .record_win_unlimited(&grid_win(A, level), &policy, true, NOW)
                .unwrap();
            assert_eq!(r.win.outcome, Outcome::Rewarded, "level {level}");
        }
        let fourth = store
            .record_win_unlimited(&grid_win(A, 3), &policy, true, NOW)
            .unwrap();
        assert_eq!(fourth.win.outcome, Outcome::Recorded);
        assert_eq!(fourth.win.reason, Some(RecordedReason::AddressLimit));
        assert_eq!(fourth.win.reward_units, 0);
        // The win still exists, so it still anchors; it just carries no money.
        assert_eq!(store.wins_for_day("grid", DAY).unwrap().len(), 4);
        assert_eq!(store.wallet(A, DAY).unwrap().credited, 30);
        // Another address is unaffected by A's limit.
        assert_eq!(
            store
                .record_win_unlimited(&grid_win(B, 0), &policy, true, NOW)
                .unwrap()
                .win
                .outcome,
            Outcome::Rewarded
        );
        assert!(store.audit().unwrap().ok());
    }

    #[test]
    fn limits_are_per_game_so_chess_still_pays_after_grid_is_spent() {
        let store = store();
        let policy = paying();
        for level in 0..4 {
            store
                .record_win_unlimited(&grid_win(A, level), &policy, true, NOW)
                .unwrap();
        }
        let chess = store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        assert_eq!(chess.win.outcome, Outcome::Rewarded);
        assert_eq!(chess.win.reward_units, 100);
        assert_eq!(store.wallet(A, DAY).unwrap().credited, 130);
    }

    #[test]
    fn an_address_that_is_not_on_the_chain_is_recorded_with_a_reason() {
        let store = store();
        let r = store
            .record_win_unlimited(&grid_win(A, 0), &Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID), false, NOW)
            .unwrap();
        assert_eq!(r.win.outcome, Outcome::Recorded);
        assert_eq!(r.win.reason, Some(RecordedReason::NotOnChain));
        assert_eq!(store.wallet(A, DAY).unwrap().credited, 0);
    }

    #[test]
    fn a_chess_game_id_pays_once_and_cannot_be_reused_by_someone_else() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        // Same address, same game: replayed.
        assert!(
            store
                .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
                .unwrap()
                .duplicate
        );
        // Another address claiming the same game id is a conflict, not a second prize.
        assert!(matches!(
            store.record_win_unlimited(&chess_win(B, "game-aaaa-0001"), &policy, true, NOW),
            Err(StoreError::Conflict)
        ));
        assert_eq!(store.wallet(B, DAY).unwrap().credited, 0);
    }

    #[test]
    fn the_per_client_limit_counts_across_addresses() {
        let store = store();
        let mut policy = paying();
        policy.rewarded_per_client_per_day = 2;
        let digest = Some([9u8; 32]);
        let win = |address: &str, level| WinInput {
            client_digest: digest,
            ..grid_win(address, level)
        };
        assert_eq!(
            store
                .record_win_unlimited(&win(A, 0), &policy, true, NOW)
                .unwrap()
                .win
                .outcome,
            Outcome::Rewarded
        );
        assert_eq!(
            store
                .record_win_unlimited(&win(B, 0), &policy, true, NOW)
                .unwrap()
                .win
                .outcome,
            Outcome::Rewarded
        );
        let third = store
            .record_win_unlimited(&win(A, 1), &policy, true, NOW)
            .unwrap();
        assert_eq!(third.win.reason, Some(RecordedReason::ClientLimit));
    }

    #[test]
    fn the_games_and_global_ceilings_stop_payment_not_recording() {
        let store = store();
        let mut policy = paying();
        policy.grid.rewarded_per_day = 2;
        let addresses: Vec<String> = (0..4).map(|i| format!("{:064x}", i + 1)).collect();
        let outcomes: Vec<Option<RecordedReason>> = addresses
            .iter()
            .map(|a| {
                store
                    .record_win_unlimited(&grid_win(a, 0), &policy, true, NOW)
                    .unwrap()
                    .win
                    .reason
            })
            .collect();
        assert_eq!(
            outcomes,
            vec![
                None,
                None,
                Some(RecordedReason::GameLimit),
                Some(RecordedReason::GameLimit)
            ]
        );

        let mut policy = paying();
        policy.rewarded_global_per_day = 1;
        let store = self::store();
        let first = store
            .record_win_unlimited(&grid_win(A, 0), &policy, true, NOW)
            .unwrap();
        let second = store
            .record_win_unlimited(&grid_win(B, 0), &policy, true, NOW)
            .unwrap();
        assert_eq!(first.win.outcome, Outcome::Rewarded);
        assert_eq!(second.win.reason, Some(RecordedReason::GlobalLimit));
    }

    #[test]
    fn the_pool_is_checked_against_everything_owed_inside_the_same_transaction() {
        let store = store();
        let policy = paying();
        // The reserve is 1,000, so a wallet of 1,020 leaves room for exactly 20 units of promises.
        let pool = 1_020;
        let first = store
            .record_win(&grid_win(A, 0), &policy, true, pool, NOW)
            .unwrap();
        let second = store
            .record_win(&grid_win(B, 0), &policy, true, pool, NOW)
            .unwrap();
        let third = store
            .record_win(&grid_win(A, 1), &policy, true, pool, NOW)
            .unwrap();
        assert_eq!(first.win.outcome, Outcome::Rewarded);
        assert_eq!(second.win.outcome, Outcome::Rewarded);
        assert_eq!(
            (third.win.outcome, third.win.reason),
            (Outcome::Recorded, Some(RecordedReason::PoolLow))
        );
        assert_eq!(store.totals().unwrap().0, 20);
        // Paying a balance out frees room for new promises: the wallet shrank by the same amount.
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        store.settle_payout("p1", true, None, NOW).unwrap();
        assert_eq!(store.totals().unwrap(), (120, 110, 0));
    }

    #[test]
    fn a_new_day_resets_the_limits() {
        let store = store();
        let policy = paying();
        for level in 0..4 {
            store
                .record_win_unlimited(&grid_win(A, level), &policy, true, NOW)
                .unwrap();
        }
        let next = WinInput {
            day: "2026-11-17".to_string(),
            ..grid_win(A, 0)
        };
        assert_eq!(
            store
                .record_win_unlimited(&next, &policy, true, NOW + 86_400)
                .unwrap()
                .win
                .outcome,
            Outcome::Rewarded
        );
    }

    #[test]
    fn a_withdrawal_needs_the_minimum_and_pays_the_whole_balance() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&grid_win(A, 0), &policy, true, NOW)
            .unwrap();
        assert!(matches!(
            store.create_payout(A, &policy, "p1", NOW, NOW),
            Err(StoreError::BelowMinimum {
                available: 10,
                minimum: 100
            })
        ));
        // Chess pays 100, so one chess win clears the minimum; the whole 110 is withdrawn.
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        let (payout, created) = store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        assert!(created);
        assert_eq!(payout.amount_units, 110);
        assert_eq!(payout.state, PayoutState::Queued);
        let wallet = store.wallet(A, DAY).unwrap();
        assert_eq!(
            (wallet.credited, wallet.reserved, wallet.available),
            (110, 110, 0)
        );
        assert!(store.audit().unwrap().ok());
    }

    #[test]
    fn asking_again_returns_the_open_payout_and_reserves_nothing_twice() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        let (first, created) = store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        assert!(created);
        let (again, created_again) = store.create_payout(A, &policy, "p2", NOW, NOW + 1).unwrap();
        assert!(!created_again);
        assert_eq!(again.id, first.id);
        assert_eq!(store.wallet(A, DAY).unwrap().reserved, 100);
    }

    #[test]
    fn a_confirmed_payout_moves_reserved_to_paid_and_new_wins_can_be_withdrawn_later() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        store.mark_signed("p1", "{}", "abcd", 7, 1, NOW).unwrap();
        store.mark_submitted("p1", NOW).unwrap();
        store.settle_payout("p1", true, None, NOW + 10).unwrap();
        let wallet = store.wallet(A, DAY).unwrap();
        assert_eq!(
            (
                wallet.credited,
                wallet.paid,
                wallet.reserved,
                wallet.available
            ),
            (100, 100, 0, 0)
        );
        assert!(wallet.open_payout.is_none());
        assert!(store.audit().unwrap().ok());

        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0002"), &policy, true, NOW + 20)
            .unwrap();
        let (second, created) = store
            .create_payout(A, &policy, "p2", NOW, NOW + 30)
            .unwrap();
        assert!(created);
        assert_eq!(second.amount_units, 100);
    }

    #[test]
    fn a_failed_payout_releases_the_reservation() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        store
            .settle_payout("p1", false, Some("pool empty"), NOW + 1)
            .unwrap();
        let wallet = store.wallet(A, DAY).unwrap();
        assert_eq!(
            (
                wallet.credited,
                wallet.paid,
                wallet.reserved,
                wallet.available
            ),
            (100, 0, 0, 100)
        );
        assert!(store.audit().unwrap().ok());
        // The player can ask again.
        assert!(
            store
                .create_payout(A, &policy, "p2", NOW, NOW + 2)
                .unwrap()
                .1
        );
    }

    #[test]
    fn a_payout_settles_once() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        store.settle_payout("p1", true, None, NOW).unwrap();
        assert!(matches!(
            store.settle_payout("p1", true, None, NOW),
            Err(StoreError::NotSettleable(_))
        ));
        assert!(matches!(
            store.settle_payout("p1", false, None, NOW),
            Err(StoreError::NotSettleable(_))
        ));
        assert_eq!(store.wallet(A, DAY).unwrap().paid, 100);
    }

    #[test]
    fn a_payout_is_signed_exactly_once() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        store
            .mark_signed("p1", "{\"a\":1}", "abcd", 3, 1, NOW)
            .unwrap();
        assert!(matches!(
            store.mark_signed("p1", "{\"a\":2}", "ffff", 4, 1, NOW),
            Err(StoreError::NotSettleable(_))
        ));
        let row = store.payout("p1").unwrap().unwrap();
        assert_eq!(
            row.envelope.as_deref(),
            Some("{\"a\":1}"),
            "the persisted envelope never changes"
        );
        assert_eq!(row.tx_hash.as_deref(), Some("abcd"));
    }

    #[test]
    fn the_daily_withdrawal_ceiling_holds() {
        let store = store();
        let mut policy = paying();
        policy.payout_daily_cap_units = 150;
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store
            .record_win_unlimited(&chess_win(B, "game-bbbb-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        assert!(matches!(
            store.create_payout(B, &policy, "p2", NOW, NOW),
            Err(StoreError::PayoutDailyCap)
        ));
        // B's balance is untouched and still withdrawable tomorrow.
        assert_eq!(store.wallet(B, DAY).unwrap().available, 100);
        assert!(store
            .create_payout(B, &policy, "p3", NOW + 86_400, NOW + 86_400)
            .is_ok());
    }

    #[test]
    fn payouts_are_handled_oldest_first() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store
            .record_win_unlimited(&chess_win(B, "game-bbbb-0001"), &policy, true, NOW)
            .unwrap();
        store
            .create_payout(B, &policy, "second", NOW, NOW + 5)
            .unwrap();
        store.create_payout(A, &policy, "first", NOW, NOW).unwrap();
        assert_eq!(store.next_open_payout().unwrap().unwrap().id, "first");
        store.settle_payout("first", true, None, NOW + 9).unwrap();
        assert_eq!(store.next_open_payout().unwrap().unwrap().id, "second");
    }

    #[test]
    fn the_audit_catches_a_balance_that_money_does_not_explain() {
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&grid_win(A, 0), &policy, true, NOW)
            .unwrap();
        assert!(store.audit().unwrap().ok());
        // Tamper: credit that no win accounts for.
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE balances SET credited = credited + 7 WHERE address = ?1",
                params![A],
            )
            .unwrap();
        let report = store.audit().unwrap();
        assert!(!report.ok());
        // The message names what the sum is made of. Since Stage 6 it is "rewarded wins and deleted evidence",
        // because a credited result whose payload was deleted is still owed and is still read here.
        assert!(
            report.issues[0].contains("credited 17 but its rewarded wins and deleted evidence sum to 10"),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn the_database_refuses_to_over_reserve() {
        let store = store();
        store
            .record_win_unlimited(&grid_win(A, 0), &paying(), true, NOW)
            .unwrap();
        // The schema itself rejects paid + reserved > credited, independent of the service code.
        let result = store.lock().unwrap().execute(
            "UPDATE balances SET reserved = 11 WHERE address = ?1",
            params![A],
        );
        assert!(result.is_err());
    }

    #[test]
    fn the_service_state_defaults_to_open_and_changes_one_switch_at_a_time() {
        let store = store();
        let state = store.state().unwrap();
        assert!(state.accepting && state.paying);
        store
            .set_state(None, Some(false), Some("pool below reserve"), NOW)
            .unwrap();
        let state = store.state().unwrap();
        assert!(state.accepting && !state.paying);
        assert_eq!(state.reason.as_deref(), Some("pool below reserve"));
    }

    #[test]
    fn a_grid_days_seed_inputs_are_fixed_the_first_time_they_are_stored() {
        let store = store();
        store
            .put_grid_day(DAY, &[1u8; 32], Some(1), &[2u8; 32], &[3u8; 32], NOW)
            .unwrap();
        // A second write with different inputs must not change the day: its puzzles are already public.
        store
            .put_grid_day(DAY, &[9u8; 32], Some(5), &[8u8; 32], &[7u8; 32], NOW + 1)
            .unwrap();
        let row = store.day_row(DAY, "grid").unwrap().unwrap();
        assert_eq!(row.prev_root, Some(vec![1u8; 32]));
        assert_eq!(row.seed, Some(vec![2u8; 32]));
        assert_eq!(row.prev_anchor_sequence, Some(1));
        // The default is what makes every pre-existing row a v1 day without being rewritten.
        assert_eq!(row.root_version, 1);
        assert!(row.aggregate.is_none());
    }

    #[test]
    fn a_v2_day_stores_its_inputs_and_no_single_board() {
        let store = store();
        store
            .put_grid_day_v2(DAY, &[4u8; 32], Some(6), NOW)
            .unwrap();
        let row = store.day_row(DAY, "grid").unwrap().unwrap();
        assert_eq!(row.prev_root, Some(vec![4u8; 32]));
        assert_eq!(row.prev_anchor_sequence, Some(6));
        assert_eq!(row.root_version, 2);
        assert!(
            row.seed.is_none() && row.commitment.is_none(),
            "a day with a board per player has no board of its own"
        );
        // And it is never opened a second time, whatever a later caller would derive.
        store
            .put_grid_day_v2(DAY, &[9u8; 32], None, NOW + 1)
            .unwrap();
        assert_eq!(
            store.day_row(DAY, "grid").unwrap().unwrap().prev_root,
            Some(vec![4u8; 32])
        );
    }

    #[test]
    fn a_players_board_is_written_once_and_never_replaced() {
        let store = store();
        store
            .put_grid_board(DAY, "a", &[1u8; 32], &[2u8; 32], NOW)
            .unwrap();
        // A concurrent or later derivation must not be able to change what this player was served.
        store
            .put_grid_board(DAY, "a", &[9u8; 32], &[8u8; 32], NOW + 1)
            .unwrap();
        let board = store.grid_board(DAY, "a").unwrap().unwrap();
        assert_eq!(board.seed, [1u8; 32]);
        assert_eq!(board.commitment, [2u8; 32]);

        store
            .put_grid_board(DAY, "b", &[3u8; 32], &[4u8; 32], NOW)
            .unwrap();
        let boards = store.grid_boards_for_day(DAY).unwrap();
        assert_eq!(boards.len(), 2, "one board per address, and both are kept");
        assert!(store.grid_boards_for_day("another-day").unwrap().is_empty());
        assert!(store.grid_board(DAY, "c").unwrap().is_none());
    }

    #[test]
    fn the_aggregate_is_written_once() {
        let store = store();
        store
            .put_grid_day_v2(DAY, &[0u8; 32], None, NOW)
            .unwrap();
        store.set_day_aggregate(DAY, &[7u8; 32], NOW).unwrap();
        store.set_day_aggregate(DAY, &[8u8; 32], NOW + 1).unwrap();
        assert_eq!(
            store.day_row(DAY, "grid").unwrap().unwrap().aggregate,
            Some(vec![7u8; 32]),
            "the first aggregate is the one the day commits to"
        );
    }

    #[test]
    fn a_day_closes_once_and_the_first_root_is_the_one_kept() {
        let store = store();
        let first = store
            .close_day(DAY, "grid", &[1u8; 32], &[2u8; 32], NOW)
            .unwrap();
        assert_eq!(first.day_root, Some(vec![2u8; 32]));
        assert_eq!(first.state, "closing");
        // Recomputing (even with different results) must never replace what may already be anchored.
        let again = store
            .close_day(DAY, "grid", &[5u8; 32], &[6u8; 32], NOW + 1)
            .unwrap();
        assert_eq!(again.day_root, Some(vec![2u8; 32]));
        assert_eq!(again.results_root, Some(vec![1u8; 32]));
        store
            .set_anchor(DAY, "grid", Some("abc123"), "anchored", NOW + 2)
            .unwrap();
        assert_eq!(
            store
                .day_row(DAY, "grid")
                .unwrap()
                .unwrap()
                .anchor_tx
                .as_deref(),
            Some("abc123")
        );
    }

    #[test]
    fn a_backup_is_a_complete_consistent_copy_that_audits_clean_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("games-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = store();
        let policy = paying();
        store
            .record_win_unlimited(&chess_win(A, "game-aaaa-0001"), &policy, true, NOW)
            .unwrap();
        store.create_payout(A, &policy, "p1", NOW, NOW).unwrap();
        store
            .record_win_unlimited(&grid_win(B, 0), &policy, true, NOW)
            .unwrap();

        let copy = dir.join("games-backup.db");
        store.backup_to(&copy).unwrap();
        let restored = GamesStore::open(&copy).unwrap();
        assert_eq!(restored.totals().unwrap(), store.totals().unwrap());
        assert_eq!(
            restored.open_payouts().unwrap(),
            store.open_payouts().unwrap()
        );
        assert_eq!(
            restored.wins_for_day("grid", DAY).unwrap(),
            store.wins_for_day("grid", DAY).unwrap()
        );
        assert!(
            restored.audit().unwrap().ok(),
            "a restored backup must pass the audit"
        );

        // Taking a second backup to the same name must fail and leave the first intact.
        assert!(matches!(
            store.backup_to(&copy),
            Err(StoreError::Malformed(_))
        ));
        assert_eq!(
            GamesStore::open(&copy).unwrap().totals().unwrap(),
            store.totals().unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A database written before match registration existed upgrades to it, and the upgrade can run twice:
    /// the step adds tables only and says so with `IF NOT EXISTS`, so a version marker that was rolled back
    /// does not turn into a startup failure.
    #[test]
    fn a_database_from_before_match_registration_upgrades_to_it() {
        let dir = std::env::temp_dir().join(format!("games-schema-15-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("games.db");
        {
            let store = GamesStore::open(&path).unwrap();
            let connection = store.lock().unwrap();
            connection.execute_batch("DROP TABLE matches;").unwrap();
            connection
                .execute("UPDATE meta SET value = '14' WHERE key = 'schema_version'", [])
                .unwrap();
        }
        let store = GamesStore::open(&path).expect("a schema-14 database upgrades");
        assert!(
            store
                .match_row(super::super::identity::CHESS_REGISTRY_ID, "abcdef0123456789")
                .unwrap()
                .is_none(),
            "the table exists and is empty"
        );
        // Running the same step again is a no-op rather than an error, which is what makes a rolled-back
        // version marker recoverable instead of fatal.
        let connection = store.lock().unwrap();
        connection
            .execute("UPDATE meta SET value = '14' WHERE key = 'schema_version'", [])
            .unwrap();
        drop(connection);
        assert!(GamesStore::open(&path).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A database written before per-player boards existed upgrades to 16 **without losing a day**: the
    /// v1 row comes back with its own version, seed and commitment, and can still rebuild its v1 root.
    ///
    /// The step is also re-runnable. That matters because the marker can be rolled back — and because
    /// `ALTER TABLE ... ADD COLUMN` is the one statement SQLite refuses to repeat, so it has to look first.
    #[test]
    fn a_database_from_before_per_player_boards_upgrades_and_keeps_every_v1_day() {
        let dir = std::env::temp_dir().join(format!("games-schema-16-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("games.db");
        let seed = [0x21u8; 32];
        let commitment = [0x22u8; 32];
        {
            let store = GamesStore::open(&path).unwrap();
            store
                .put_grid_day(DAY, &[0x11u8; 32], Some(3), &seed, &commitment, NOW)
                .unwrap();
            let connection = store.lock().unwrap();
            // Put the file back the way a build from before boards left it: no table, marker at 15. The two
            // columns cannot be dropped on every SQLite this runs on, which is exactly why the step has to
            // tolerate finding them already there.
            connection
                .execute_batch(
                    "DROP TABLE grid_boards;
                     UPDATE meta SET value = '15' WHERE key = 'schema_version';",
                )
                .unwrap();
        }

        let store = GamesStore::open(&path).expect("a schema-15 database upgrades");
        let row = store.day_row(DAY, "grid").unwrap().unwrap();
        assert_eq!(row.root_version, 1, "the day is still a v1 day");
        assert_eq!(row.seed.as_deref(), Some(seed.as_slice()), "its own seed");
        assert_eq!(
            row.commitment.as_deref(),
            Some(commitment.as_slice()),
            "its own commitment"
        );
        assert_eq!(row.prev_root, Some(vec![0x11u8; 32]));
        assert!(row.aggregate.is_none(), "nothing was invented for it");
        // The new table exists, empty, and is usable.
        assert!(store.grid_boards_for_day(DAY).unwrap().is_empty());
        store
            .put_grid_board(DAY, "a", &[0x31u8; 32], &[0x32u8; 32], NOW)
            .unwrap();
        assert_eq!(
            store.grid_board(DAY, "a").unwrap().unwrap().seed,
            [0x31u8; 32]
        );

        // A failed upgrade rolls back rather than leaving a half-upgraded file: the step is inside one
        // transaction, so re-running it over a database that already has the columns must be a no-op.
        {
            let connection = store.lock().unwrap();
            super::upgrade_to_grid_boards(&connection).expect("the step runs again without failing");
            super::upgrade_to_grid_boards(&connection).expect("and again");
        }
        assert_eq!(
            store.day_row(DAY, "grid").unwrap().unwrap().seed.as_deref(),
            Some(seed.as_slice()),
            "re-running the step changed nothing"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The retention rule, on a fixed clock: a board strictly older than 30 days goes, a board at exactly
    /// the boundary stays, and nothing younger is touched.
    ///
    /// The five fixtures differ by one second where it matters, so a `<` that became `<=` — the whole of the
    /// rule — fails here rather than silently deleting a board a day early.
    #[test]
    fn only_boards_past_the_thirty_day_window_are_pruned() {
        let store = store();
        let window = super::GRID_BOARDS_RETENTION_SECONDS;
        // The policy is thirty days, not merely "some window": every assertion below is written against the
        // constant, so without this line a shortened window would keep all of them passing.
        assert_eq!(window, 30 * super::UTC_DAY_SECONDS, "the approved retention window");
        let seed = [0x31u8; 32];
        let commitment = [0x32u8; 32];
        let cases: [(&str, &str, u64); 5] = [
            ("2026-10-01", A, NOW - window - 1), // one second past the window: expired
            ("2026-10-17", A, NOW - window),     // exactly 30 days: kept
            ("2026-10-18", B, NOW - window + 1), // one second inside: kept
            ("2026-11-16", A, NOW),              // today
            ("2026-11-15", B, NOW - 86_400),     // yesterday
        ];
        for (day, address, created) in cases {
            store
                .put_grid_board(day, address, &seed, &commitment, created)
                .unwrap();
        }

        assert_eq!(
            store.prune_grid_boards(NOW).unwrap(),
            1,
            "exactly one board is past the window"
        );
        let kept = |day: &str| store.grid_boards_for_day(day).unwrap().len();
        assert_eq!(kept("2026-10-01"), 0, "the expired board is gone");
        assert_eq!(kept("2026-10-17"), 1, "exactly 30 days old is still inside the window");
        assert_eq!(kept("2026-10-18"), 1, "one second younger than the window");
        assert_eq!(kept("2026-11-16"), 1, "today's board");
        assert_eq!(kept("2026-11-15"), 1, "yesterday's board");

        // A pruned board is reproducible rather than lost: the row is a frozen copy, and the seed it was
        // frozen from is derived from public inputs. Asking for that day again re-inserts the same bytes.
        store
            .put_grid_board("2026-10-01", A, &seed, &commitment, NOW)
            .unwrap();
        let back = store.grid_board("2026-10-01", A).unwrap().unwrap();
        assert_eq!(back.seed, seed);
        assert_eq!(back.commitment, commitment);
        // And with nothing expired, a second pass on the same clock deletes nothing and says so.
        assert_eq!(store.prune_grid_boards(NOW).unwrap(), 0);
        // A clock smaller than the window is a cutoff at the epoch, not an underflow: no row is that old.
        assert_eq!(
            store.prune_grid_boards(0).unwrap(),
            0,
            "an earlier clock deletes nothing rather than everything"
        );
    }

    /// Step 22 rebuilds a table SQLite cannot alter in place, so the question worth asking is what the rebuild
    /// keeps: every row, its id, both anti-replay constraints — and that the new columns behave.
    #[test]
    fn step_22_rebuilds_signed_events_keeping_rows_constraints_and_ids() {
        let store = store();
        let connection = store.lock().unwrap();
        // A schema-21 table with one event in it, exactly as a database from the previous build has it.
        connection
            .execute_batch(
                "DROP TABLE signed_events;
                 CREATE TABLE signed_events (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     game TEXT NOT NULL,
                     chain_id INTEGER NOT NULL,
                     match_id TEXT NOT NULL,
                     kind TEXT NOT NULL CHECK (kind IN ('resign','draw_agreed')),
                     state_commitment BLOB NOT NULL CHECK (length(state_commitment) = 32),
                     payload BLOB NOT NULL,
                     board_outcome INTEGER NOT NULL,
                     outcome TEXT NOT NULL CHECK (outcome IN ('white_wins','black_wins','draw')),
                     digest BLOB NOT NULL UNIQUE CHECK (length(digest) = 32),
                     nonce TEXT NOT NULL,
                     timestamp INTEGER NOT NULL,
                     proofs TEXT NOT NULL,
                     created_at INTEGER NOT NULL,
                     UNIQUE (game, match_id)
                 );
                 INSERT INTO signed_events
                     (id, game, chain_id, match_id, kind, state_commitment, payload, board_outcome, outcome,
                      digest, nonce, timestamp, proofs, created_at)
                     VALUES (7, 'chess', 3, 'match-a', 'resign', zeroblob(32), x'00', 4, 'white_wins',
                             randomblob(32), '0123456789abcdef', 1, '[]', 2);
                 UPDATE meta SET value = '21' WHERE key = 'schema_version';",
            )
            .unwrap();
        upgrade_to_result_evidence(&connection).unwrap();

        // The row is the same row.
        let (id, kind): (i64, String) = connection
            .query_row(
                "SELECT id, kind FROM signed_events WHERE match_id = 'match-a'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((id, kind.as_str()), (7, "resign"), "the rebuild kept the event");

        // The widened kind is accepted, and the id sequence continued rather than restarting at one.
        let insert = "INSERT INTO signed_events
                          (game, chain_id, match_id, kind, state_commitment, payload, board_outcome, outcome,
                           digest, nonce, timestamp, proofs, created_at)
                      VALUES ('chess', 3, ?1, ?2, zeroblob(32), x'00', 1, 'white_wins', randomblob(32),
                              '0123456789abcdef', 1, '[]', 2)";
        connection.execute(insert, rusqlite::params!["match-b", "result"]).unwrap();
        let next: i64 = connection
            .query_row("SELECT id FROM signed_events WHERE match_id = 'match-b'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(next, 8, "the sequence continued");
        // One match, one event is still the rule after the rebuild.
        assert!(
            connection.execute(insert, rusqlite::params!["match-b", "resign"]).is_err(),
            "the match key survived the rebuild"
        );

        // And the receipt columns: nullable, set together, unique per match while set.
        let receipt = "INSERT INTO wins
                           (game, address, day, item, moves, detail, verified, reward_units, outcome, created_at,
                            match_id, chain_id)
                       VALUES ('chess', ?1, '2026-11-16', ?2, 5, '{}', 0, 0, 'recorded', 1, ?3, 3)";
        connection.execute(receipt, rusqlite::params![A, "item-1", "match-b"]).unwrap();
        assert!(
            connection.execute(receipt, rusqlite::params![B, "item-2", "match-b"]).is_err(),
            "one result per match"
        );
        // Rows that name no match are not covered by that key, which is what keeps every earlier row valid.
        connection.execute(receipt, rusqlite::params![A, "item-3", rusqlite::types::Null]).unwrap();
        connection.execute(receipt, rusqlite::params![B, "item-4", rusqlite::types::Null]).unwrap();
    }

    /// Only `grid_boards` rows are deleted. The day a board was played for, and the wins that named it, are
    /// the day's evidence and are not the retention policy's business.
    #[test]
    fn pruning_boards_never_deletes_a_day_or_a_win() {
        let store = store();
        let window = super::GRID_BOARDS_RETENTION_SECONDS;
        let old = NOW - window - 86_400;
        store
            .put_grid_day(DAY, &[0x11u8; 32], Some(3), &[0x21u8; 32], &[0x22u8; 32], old)
            .unwrap();
        store
            .put_grid_board(DAY, A, &[0x31u8; 32], &[0x32u8; 32], old)
            .unwrap();
        store
            .record_win_unlimited(&grid_win(A, 0), &paying(), true, NOW)
            .unwrap();

        assert_eq!(store.prune_grid_boards(NOW).unwrap(), 1, "the board went");
        assert!(
            store.day_row(DAY, "grid").unwrap().is_some(),
            "the day itself is untouched"
        );
        assert_eq!(
            store.wins_for_day("grid", DAY).unwrap().len(),
            1,
            "and the win that named the board"
        );
    }

    /// A database written before the retention index upgrades to 17 **without losing a board**, and the
    /// upgrade deletes nothing: pruning is the service's pass, on the service's clock, and a migration that
    /// deleted rows would be a delete nobody could schedule or test.
    ///
    /// The step is also re-runnable — `IF NOT EXISTS`, inside one transaction — which is what keeps a
    /// rolled-back version marker recoverable instead of fatal.
    #[test]
    fn a_database_from_before_board_retention_upgrades_and_loses_no_board() {
        let dir = std::env::temp_dir().join(format!("games-schema-17-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("games.db");
        let window = super::GRID_BOARDS_RETENTION_SECONDS;
        let expired_at = NOW - window - 86_400;
        {
            let store = GamesStore::open(&path).unwrap();
            store
                .put_grid_board(DAY, A, &[0x31u8; 32], &[0x32u8; 32], expired_at)
                .unwrap();
            store
                .put_grid_board(DAY, B, &[0x33u8; 32], &[0x34u8; 32], NOW)
                .unwrap();
            // Put the file back the way a build from before this step left it.
            let connection = store.lock().unwrap();
            connection
                .execute_batch(
                    "DROP INDEX grid_boards_by_created;
                     UPDATE meta SET value = '16' WHERE key = 'schema_version';",
                )
                .unwrap();
        }

        let store = GamesStore::open(&path).expect("a schema-16 database upgrades");
        assert_eq!(
            store.grid_boards_for_day(DAY).unwrap().len(),
            2,
            "the upgrade itself deleted no board, expired ones included"
        );
        let index: i64 = store
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'grid_boards_by_created'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index, 1, "the pass has an index to delete by");
        // And the pass uses it. The step exists so an expired board is found by an index rather than by
        // scanning every board the platform has ever served, so the plan is what makes the step worth
        // having — the index merely existing would not.
        let plan: String = store
            .lock()
            .unwrap()
            .query_row(
                "EXPLAIN QUERY PLAN DELETE FROM grid_boards WHERE created_at < 0",
                [],
                |row| row.get(3),
            )
            .unwrap();
        assert!(
            plan.contains("grid_boards_by_created"),
            "the delete finds expired boards by the step's index: {plan}"
        );

        // Re-running the step is a no-op rather than an error, and damages nothing.
        {
            let connection = store.lock().unwrap();
            super::upgrade_to_grid_boards_retention(&connection).expect("the step runs again");
            super::upgrade_to_grid_boards_retention(&connection).expect("and again");
        }
        assert_eq!(
            store.grid_boards_for_day(DAY).unwrap().len(),
            2,
            "re-running the step changed no row"
        );

        // The existing database, once the service runs its pass, keeps every board inside the window.
        assert_eq!(store.prune_grid_boards(NOW).unwrap(), 1);
        let left = store.grid_boards_for_day(DAY).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].address, B, "the board inside the window survived");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_schema_version_is_checked_on_open() {
        let dir = std::env::temp_dir().join(format!("games-schema-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("games.db");
        {
            let store = GamesStore::open(&path).unwrap();
            store
                .lock()
                .unwrap()
                .execute(
                    "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
                    [],
                )
                .unwrap();
        }
        assert!(matches!(
            GamesStore::open(&path),
            Err(StoreError::Malformed(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Schema 27 to 28 rebuilds `matches` to admit `playing`. Every existing row keeps its meaning, and the two new
    /// columns are NULL on all of them: no match that existed before this step could have begun.
    #[test]
    fn the_playing_step_preserves_every_existing_match() {
        let dir = std::env::temp_dir().join(format!("games-playing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("games.db");
        {
            // A database at 27, with the table as it was then: three states, no `started_at`, no check that
            // admits `playing`.
            let connection = rusqlite::Connection::open(&path).unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                     INSERT INTO meta (key, value) VALUES ('schema_version', '27');
                     CREATE TABLE service_state (
                         id INTEGER PRIMARY KEY CHECK (id = 1),
                         accepting INTEGER NOT NULL,
                         paying INTEGER NOT NULL,
                         reason TEXT,
                         updated_at INTEGER NOT NULL
                     );
                     INSERT INTO service_state (id, accepting, paying, reason, updated_at) VALUES (1, 1, 1, NULL, 0);
                     CREATE TABLE matches (
                         game TEXT NOT NULL,
                         match_id TEXT NOT NULL,
                         chain_id INTEGER NOT NULL CHECK (chain_id > 0),
                         white TEXT NOT NULL,
                         black TEXT NOT NULL,
                         creator TEXT NOT NULL,
                         state TEXT NOT NULL CHECK (state IN ('pending','active','settled')),
                         outcome TEXT,
                         digest BLOB NOT NULL CHECK (length(digest) = 32),
                         created_at INTEGER NOT NULL,
                         activated_at INTEGER,
                         settled_at INTEGER,
                         nonce TEXT,
                         declared_at INTEGER,
                         PRIMARY KEY (game, match_id),
                         CHECK (white <> black)
                     );
                     CREATE INDEX matches_by_player ON matches (white, game, state);
                     CREATE INDEX matches_by_opponent ON matches (black, game, state);
                     INSERT INTO matches VALUES
                         ('g','m1',3,'aa','bb','aa','pending',NULL,zeroblob(32),5,NULL,NULL,'n1',5);
                     INSERT INTO matches VALUES
                         ('g','m2',3,'aa','bb','aa','active',NULL,zeroblob(32),6,6,NULL,'n1',6);
                     INSERT INTO matches VALUES
                         ('g','m3',3,'aa','bb','aa','settled','white_wins',zeroblob(32),7,7,8,'n1',7);",
                )
                .unwrap();
        }

        let store = GamesStore::open(&path).expect("a schema 27 database upgrades to 28");
        let pending = store.match_row("g", "m1").unwrap().expect("the pending match");
        assert_eq!(pending.state, super::super::matches::MatchState::Pending);
        assert_eq!(pending.nonce.as_deref(), Some("n1"), "the declaration's terms survive the rebuild");
        let active = store.match_row("g", "m2").unwrap().expect("the active match");
        assert_eq!(active.state, super::super::matches::MatchState::Active);
        assert_eq!(active.activated_at, Some(6));
        let settled = store.match_row("g", "m3").unwrap().expect("the settled match");
        assert_eq!(settled.state, super::super::matches::MatchState::Settled);
        assert_eq!(settled.outcome.as_deref(), Some("white_wins"));
        assert_eq!(settled.settled_at, Some(8));
        assert_eq!(settled.started_at, None, "no match that existed then could have begun");
        assert_eq!(settled.started_by, None);

        // The widened check is real, the player indexes came back, and a `playing` row can now be written.
        {
            let connection = store.lock().unwrap();
            connection
                .execute("UPDATE matches SET state = 'playing', started_at = 9, started_by = 'aa' WHERE match_id = 'm2'", [])
                .expect("playing is a state the table now admits");
            let indexes: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name IN ('matches_by_player','matches_by_opponent')",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(indexes, 2, "both player indexes were recreated with the table");
        }
        assert_eq!(
            store.match_row("g", "m2").unwrap().unwrap().state,
            super::super::matches::MatchState::Playing
        );

        // The step is re-runnable: a second pass sees `playing` in the table and does nothing.
        {
            let connection = store.lock().unwrap();
            super::upgrade_to_match_playing(&connection).expect("the step runs again");
            super::upgrade_to_match_playing(&connection).expect("and again");
        }
        assert_eq!(
            store.match_row("g", "m3").unwrap().unwrap().settled_at,
            Some(8),
            "re-running the step changed no row"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Schema 29 to 30 adds the ruleset a match is played under. Every match that exists at the upgrade was played
    /// as Classic — a match had no way to say anything else — so the default is the truth and no row is rewritten.
    ///
    /// The check is on the column, not only in the caller: a mode this service does not play cannot be written by
    /// anything, including a future code path that forgets to validate it.
    #[test]
    fn the_mode_step_reads_every_existing_match_as_classic_and_refuses_another_ruleset() {
        let dir = std::env::temp_dir().join(format!("games-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("games.db");
        {
            // A database at 29: the table as schema 28 left it, with no `mode` column.
            let connection = rusqlite::Connection::open(&path).unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                     INSERT INTO meta (key, value) VALUES ('schema_version', '29');
                     CREATE TABLE service_state (
                         id INTEGER PRIMARY KEY CHECK (id = 1),
                         accepting INTEGER NOT NULL,
                         paying INTEGER NOT NULL,
                         reason TEXT,
                         updated_at INTEGER NOT NULL
                     );
                     INSERT INTO service_state (id, accepting, paying, reason, updated_at) VALUES (1, 1, 1, NULL, 0);
                     CREATE TABLE matches (
                         game TEXT NOT NULL,
                         match_id TEXT NOT NULL,
                         chain_id INTEGER NOT NULL CHECK (chain_id > 0),
                         white TEXT NOT NULL,
                         black TEXT NOT NULL,
                         creator TEXT NOT NULL,
                         state TEXT NOT NULL CHECK (state IN ('pending','active','playing','settled')),
                         outcome TEXT,
                         digest BLOB NOT NULL CHECK (length(digest) = 32),
                         created_at INTEGER NOT NULL,
                         activated_at INTEGER,
                         started_at INTEGER,
                         started_by TEXT,
                         settled_at INTEGER,
                         nonce TEXT,
                         declared_at INTEGER,
                         PRIMARY KEY (game, match_id),
                         CHECK (white <> black)
                     );
                     CREATE INDEX matches_by_player ON matches (white, game, state);
                     CREATE INDEX matches_by_opponent ON matches (black, game, state);
                     INSERT INTO matches (game, match_id, chain_id, white, black, creator, state, outcome,
                                          digest, created_at, activated_at, started_at, started_by, settled_at,
                                          nonce, declared_at) VALUES
                         ('g','m1',3,'aa','bb','aa','pending',NULL,zeroblob(32),5,NULL,NULL,NULL,NULL,'n1',5);
                     INSERT INTO matches (game, match_id, chain_id, white, black, creator, state, outcome,
                                          digest, created_at, activated_at, started_at, started_by, settled_at,
                                          nonce, declared_at) VALUES
                         ('g','m2',3,'aa','bb','aa','settled','white_wins',zeroblob(32),7,7,8,'aa',9,'n1',7);",
                )
                .unwrap();
        }

        let store = GamesStore::open(&path).expect("a schema 29 database upgrades to 30");
        let pending = store.match_row("g", "m1").unwrap().expect("the pending match");
        assert_eq!(
            pending.mode,
            super::super::matches::PvpMode::Classic,
            "a match that never named a ruleset was played as Classic"
        );
        let settled = store.match_row("g", "m2").unwrap().expect("the settled match");
        assert_eq!(settled.mode, super::super::matches::PvpMode::Classic);
        assert_eq!(settled.outcome.as_deref(), Some("white_wins"), "and nothing else about it moved");

        {
            let connection = store.lock().unwrap();
            connection
                .execute("UPDATE matches SET mode = 'anti' WHERE match_id = 'm1'", [])
                .expect("a ruleset the service plays is a value the column admits");
            assert!(
                connection
                    .execute("UPDATE matches SET mode = 'blitz' WHERE match_id = 'm1'", [])
                    .is_err(),
                "a ruleset this service does not play is refused by the database"
            );
            let index: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'matches_by_mode'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(index, 1, "the operator's open-match query has its index");
            // The step is re-runnable: a second pass finds the column and does nothing.
            super::upgrade_to_match_mode(&connection).expect("the step runs again");
            super::upgrade_to_match_mode(&connection).expect("and again");
        }
        let unchanged = store.match_row("g", "m1").unwrap().unwrap();
        assert_eq!(unchanged.mode, super::super::matches::PvpMode::Anti, "re-running the step changed no row");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

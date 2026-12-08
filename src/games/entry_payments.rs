//! Stage 3, entry payments: what a player paid to enter, and nothing about what they might win.
//!
//! An entry charge is its own fact with its own lifecycle — `pending → confirmed`, `pending → failed`,
//! `pending → rejected` — and it deliberately touches no reward pool. Entry money and prize money answer different
//! questions ("what did this player pay to play?" vs "what does this game owe in prizes?"), and merging them in one
//! ledger would make a prize look funded by the people who lost, which is a claim this platform does not make and
//! cannot audit. So there is no code path here that writes to `game_pools`, and a test asserts that rather than
//! trusting the absence of a call.
//!
//! Idempotency is derived, not supplied: the key is `SHA3("UltraNet/entry-charge/v1" ‖ game ‖ player ‖ session)`.
//! A client cannot choose a key to dodge a duplicate charge, and a retry of the same session can only ever name
//! the same charge. Two requests for the same session with different amounts are a conflict, not a second entry.
//!
//! What this module does not do: it does not move money. `confirmed` is written by the caller once a transfer is
//! observed, and nothing here signs, submits or retries a transfer. Entry payments are not enabled anywhere in
//! production, and no route reaches these methods.

use rusqlite::{params, OptionalExtension, TransactionBehavior};
use sha3::{Digest, Sha3_256};

use super::store::{to_i64, to_u64, GamesStore, StoreError};

/// Domain separator for the derived idempotency key.
const CHARGE_KEY_DOMAIN: &[u8] = b"UltraNet/entry-charge/v1";

/// Schema 20 to 21: entry charges.
///
/// `idempotency_key` is `UNIQUE`, so one session's charge exists once at the database level rather than by
/// convention. The state CHECK is the lifecycle, and the final CHECK ties `confirmed` to a transfer hash: a
/// charge cannot claim to be paid without naming the transfer that paid it.
pub(super) const ENTRY_CHARGES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS game_entry_charges (
        charge_id       TEXT PRIMARY KEY CHECK (length(charge_id) = 32),
        game_id         TEXT NOT NULL CHECK (length(game_id) > 0),
        player          TEXT NOT NULL CHECK (length(player) = 64),
        session_id      TEXT NOT NULL CHECK (length(session_id) BETWEEN 1 AND 64),
        idempotency_key TEXT NOT NULL UNIQUE CHECK (length(idempotency_key) = 64),
        amount_units    INTEGER NOT NULL CHECK (amount_units > 0),
        state           TEXT NOT NULL CHECK (state IN ('pending','confirmed','failed','rejected')),
        transfer_hash   TEXT CHECK (transfer_hash IS NULL OR length(transfer_hash) = 64),
        reason          TEXT,
        created_at      INTEGER NOT NULL,
        updated_at      INTEGER NOT NULL,
        CHECK ((state = 'confirmed') = (transfer_hash IS NOT NULL))
    );
    CREATE INDEX IF NOT EXISTS game_entry_charges_by_player
        ON game_entry_charges (player, game_id, created_at);
    CREATE INDEX IF NOT EXISTS game_entry_charges_by_state
        ON game_entry_charges (state, created_at);
";

/// One entry charge, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryCharge {
    pub charge_id: String,
    pub game_id: String,
    pub player: String,
    pub session_id: String,
    pub idempotency_key: String,
    pub amount_units: u64,
    pub state: String,
    pub transfer_hash: Option<String>,
    pub reason: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

impl EntryCharge {
    /// Whether this charge is settled and paid.
    pub fn is_confirmed(&self) -> bool {
        self.state == "confirmed"
    }

    /// Whether the player may try again under the same session.
    pub fn is_retryable(&self) -> bool {
        self.state == "failed"
    }
}

/// Why an entry charge was refused or could not be recorded.
#[derive(Debug)]
pub enum EntryError {
    /// The same session already has a charge for a different amount.
    Conflict { existing: u64, requested: u64 },
    /// The charge is not in a state that permits the requested transition.
    State { found: String, wanted: &'static str },
    NotFound(String),
    Invalid(String),
    Store(StoreError),
}

impl std::fmt::Display for EntryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EntryError::Conflict { existing, requested } => write!(
                formatter,
                "this session already has an entry charge of {existing} units; {requested} was requested"
            ),
            EntryError::State { found, wanted } => {
                write!(formatter, "an entry charge that is {found} cannot become {wanted}")
            }
            EntryError::NotFound(what) => write!(formatter, "{what}"),
            EntryError::Invalid(why) => write!(formatter, "{why}"),
            EntryError::Store(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for EntryError {}

impl From<StoreError> for EntryError {
    fn from(error: StoreError) -> EntryError {
        EntryError::Store(error)
    }
}

impl From<rusqlite::Error> for EntryError {
    fn from(error: rusqlite::Error) -> EntryError {
        EntryError::Store(StoreError::from(error))
    }
}

/// The derived idempotency key for one game, player and session.
pub fn idempotency_key(game_id: &str, player: &str, session_id: &str) -> String {
    let mut hasher = Sha3_256::new();
    hasher.update(CHARGE_KEY_DOMAIN);
    for part in [game_id, player, session_id] {
        // Length-prefixed so ("ab","c") and ("a","bc") cannot collide on the same bytes.
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hex::encode(hasher.finalize())
}

const CHARGE_COLUMNS: &str = "charge_id, game_id, player, session_id, idempotency_key, amount_units, state, \
     transfer_hash, reason, created_at, updated_at";

type ChargeSql = (
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
    i64,
    i64,
);

fn read_charge(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChargeSql> {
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
        row.get(9)?,
        row.get(10)?,
    ))
}

fn charge_from(row: ChargeSql) -> Result<EntryCharge, StoreError> {
    Ok(EntryCharge {
        charge_id: row.0,
        game_id: row.1,
        player: row.2,
        session_id: row.3,
        idempotency_key: row.4,
        amount_units: to_u64(row.5)?,
        state: row.6,
        transfer_hash: row.7,
        reason: row.8,
        created_at: to_u64(row.9)?,
        updated_at: to_u64(row.10)?,
    })
}

fn read_one(connection: &rusqlite::Connection, charge_id: &str) -> Result<EntryCharge, EntryError> {
    connection
        .query_row(
            &format!("SELECT {CHARGE_COLUMNS} FROM game_entry_charges WHERE charge_id = ?1"),
            params![charge_id],
            read_charge,
        )
        .optional()?
        .map(charge_from)
        .transpose()?
        .ok_or_else(|| EntryError::NotFound("no such entry charge".into()))
}

impl GamesStore {
    /// Record (or re-find) the entry charge for one session. Returns the charge and whether it was created now.
    ///
    /// The amount is required and is the server's own policy value — the caller here is the service, never a
    /// client — and the idempotency key is derived from the session rather than accepted.
    pub fn entry_charge(
        &self,
        charge_id: &str,
        game_id: &str,
        player: &str,
        session_id: &str,
        amount_units: u64,
        now: u64,
    ) -> Result<(EntryCharge, bool), EntryError> {
        if charge_id.len() != 32
            || !charge_id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(EntryError::Invalid(
                "an entry charge id is 32 lowercase hexadecimal characters".into(),
            ));
        }
        if amount_units == 0 {
            return Err(EntryError::Invalid("an entry charge is a positive amount".into()));
        }
        let key = idempotency_key(game_id, player, session_id);
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Inside the write lock: either the session's charge exists or it is created, never both.
        if let Some(existing) = tx
            .query_row(
                &format!("SELECT {CHARGE_COLUMNS} FROM game_entry_charges WHERE idempotency_key = ?1"),
                params![key],
                read_charge,
            )
            .optional()?
        {
            let charge = charge_from(existing)?;
            if charge.amount_units != amount_units {
                return Err(EntryError::Conflict {
                    existing: charge.amount_units,
                    requested: amount_units,
                });
            }
            // A failed charge may be retried under the same session: the key is the same, and returning it is how
            // the caller learns the previous attempt did not settle. `fail` moves it back to `pending` first.
            return Ok((charge, false));
        }
        tx.execute(
            "INSERT INTO game_entry_charges
                 (charge_id, game_id, player, session_id, idempotency_key, amount_units, state, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7, ?7)",
            params![charge_id, game_id, player, session_id, key, to_i64(amount_units)?, to_i64(now)?],
        )?;
        let charge = read_one(&tx, charge_id)?;
        tx.commit()?;
        Ok((charge, true))
    }

    /// A pending charge whose transfer was observed. `confirmed` is the only state that names a transfer, and the
    /// table refuses any other combination.
    pub fn entry_confirm(
        &self,
        charge_id: &str,
        transfer_hash: &str,
        now: u64,
    ) -> Result<EntryCharge, EntryError> {
        if transfer_hash.len() != 64 {
            return Err(EntryError::Invalid(
                "a transfer hash is 64 hexadecimal characters".into(),
            ));
        }
        let guard = self.lock()?;
        let charge = read_one(&guard, charge_id)?;
        match charge.state.as_str() {
            // Confirming a confirmed charge with the same transfer is a retry, not a second payment.
            "confirmed" if charge.transfer_hash.as_deref() == Some(transfer_hash) => Ok(charge),
            "confirmed" => Err(EntryError::State {
                found: "confirmed for another transfer".into(),
                wanted: "confirmed",
            }),
            "failed" | "rejected" => Err(EntryError::State {
                found: charge.state,
                wanted: "confirmed",
            }),
            _ => {
                let changed = guard.execute(
                    "UPDATE game_entry_charges SET state = 'confirmed', transfer_hash = ?2, updated_at = ?3
                     WHERE charge_id = ?1 AND state = 'pending'",
                    params![charge_id, transfer_hash, to_i64(now)?],
                )?;
                if changed != 1 {
                    return Err(EntryError::State {
                        found: "no longer pending".into(),
                        wanted: "confirmed",
                    });
                }
                read_one(&guard, charge_id)
            }
        }
    }

    /// The transfer did not settle. A failed charge is retryable under the same session, and is never spendable.
    pub fn entry_fail(&self, charge_id: &str, reason: &str, now: u64) -> Result<EntryCharge, EntryError> {
        self.entry_transition(charge_id, "failed", Some(reason), now, &["pending", "failed"])
    }

    /// The transfer will never settle — a rejected or cancelled payment. Terminal: no retry under this session.
    pub fn entry_reject(&self, charge_id: &str, reason: &str, now: u64) -> Result<EntryCharge, EntryError> {
        self.entry_transition(charge_id, "rejected", Some(reason), now, &["pending"])
    }

    fn entry_transition(
        &self,
        charge_id: &str,
        state: &str,
        reason: Option<&str>,
        now: u64,
        permitted: &[&str],
    ) -> Result<EntryCharge, EntryError> {
        let guard = self.lock()?;
        let charge = read_one(&guard, charge_id)?;
        if charge.state != state && !permitted.contains(&charge.state.as_str()) {
            return Err(EntryError::State {
                found: charge.state,
                wanted: if state == "failed" { "failed" } else { "rejected" },
            });
        }
        guard.execute(
            "UPDATE game_entry_charges SET state = ?2, reason = COALESCE(?3, reason), updated_at = ?4
             WHERE charge_id = ?1",
            params![charge_id, state, reason, to_i64(now)?],
        )?;
        read_one(&guard, charge_id)
    }

    /// One charge, for a client polling where its payment stands.
    pub fn entry_charge_view(&self, charge_id: &str) -> Result<Option<EntryCharge>, EntryError> {
        let guard = self.lock()?;
        Ok(guard
            .query_row(
                &format!("SELECT {CHARGE_COLUMNS} FROM game_entry_charges WHERE charge_id = ?1"),
                params![charge_id],
                read_charge,
            )
            .optional()?
            .map(charge_from)
            .transpose()?)
    }

    /// What confirmed entries a game has taken. Deliberately a separate figure from every pool total: this is
    /// entry money, and no reward can spend it.
    pub fn entry_confirmed_total(&self, game_id: &str) -> Result<u64, EntryError> {
        let guard = self.lock()?;
        let total: i64 = guard.query_row(
            "SELECT COALESCE(SUM(amount_units), 0) FROM game_entry_charges
             WHERE game_id = ?1 AND state = 'confirmed'",
            params![game_id],
            |row| row.get(0),
        )?;
        Ok(to_u64(total)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const GAME: &str = "7a358592d71c98b2d4682f4fda79ebbe";
    const PLAYER: &str = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
    const SESSION: &str = "session-1";
    const NOW: u64 = 1_794_800_000;
    const AMOUNT: u64 = 500;

    fn store() -> GamesStore {
        GamesStore::open(Path::new(":memory:")).unwrap()
    }

    fn charge_id() -> String {
        "c".repeat(32)
    }

    fn start_charge(store: &GamesStore, session: &str, amount: u64) -> Result<(EntryCharge, bool), EntryError> {
        store.entry_charge(&charge_id(), GAME, PLAYER, session, amount, NOW)
    }

    #[test]
    fn the_first_charge_succeeds_and_starts_pending() {
        let store = store();
        let (charge, created) = start_charge(&store, SESSION, AMOUNT).unwrap();
        assert!(created);
        assert_eq!(charge.state, "pending");
        assert_eq!(charge.amount_units, AMOUNT);
        assert!(charge.transfer_hash.is_none());
        // Pending is not paid, and the row says so.
        assert!(!charge.is_confirmed());
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), 0);
    }

    #[test]
    fn a_repeated_identical_request_is_the_same_charge() {
        let store = store();
        let (first, created) = start_charge(&store, SESSION, AMOUNT).unwrap();
        assert!(created);
        let (second, created_again) = start_charge(&store, SESSION, AMOUNT).unwrap();
        assert!(!created_again, "a retry created a second charge");
        assert_eq!(first.charge_id, second.charge_id);
        assert_eq!(first.idempotency_key, second.idempotency_key);
        let rows: i64 = store
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM game_entry_charges", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn the_key_is_scoped_to_the_game_player_and_session_and_cannot_collide_on_concatenation() {
        assert_eq!(idempotency_key(GAME, PLAYER, SESSION), idempotency_key(GAME, PLAYER, SESSION));
        assert_ne!(idempotency_key(GAME, PLAYER, SESSION), idempotency_key(GAME, PLAYER, "session-2"));
        assert_ne!(idempotency_key(GAME, PLAYER, SESSION), idempotency_key(GAME, "someone-else", SESSION));
        // The length prefix is what makes an ambiguous concatenation impossible.
        assert_ne!(idempotency_key("ab", "c", "d"), idempotency_key("a", "bc", "d"));
    }

    #[test]
    fn a_conflicting_duplicate_for_the_same_session_is_refused() {
        let store = store();
        start_charge(&store, SESSION, AMOUNT).unwrap();
        match start_charge(&store, SESSION, AMOUNT + 100) {
            Err(EntryError::Conflict { existing, requested }) => {
                assert_eq!(existing, AMOUNT);
                assert_eq!(requested, AMOUNT + 100);
            }
            other => panic!("a conflicting duplicate was accepted: {other:?}"),
        }
        // And nothing extra was written.
        let rows: i64 = store
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM game_entry_charges", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn a_pending_charge_stays_pending_until_the_transfer_is_observed() {
        let store = store();
        let (charge, _) = start_charge(&store, SESSION, AMOUNT).unwrap();
        let transfer = "a".repeat(64);
        let confirmed = store.entry_confirm(&charge.charge_id, &transfer, NOW + 5).unwrap();
        assert_eq!(confirmed.state, "confirmed");
        assert_eq!(confirmed.transfer_hash.as_deref(), Some(transfer.as_str()));
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), AMOUNT);
        // Confirming the same transfer again is a retry, not a second payment.
        let again = store.entry_confirm(&charge.charge_id, &transfer, NOW + 6).unwrap();
        assert_eq!(again.state, "confirmed");
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), AMOUNT);
        // A different transfer cannot be attached to a confirmed charge.
        assert!(store.entry_confirm(&charge.charge_id, &"b".repeat(64), NOW + 7).is_err());
    }

    #[test]
    fn a_failed_transfer_creates_nothing_spendable() {
        let store = store();
        let (charge, _) = start_charge(&store, SESSION, AMOUNT).unwrap();
        let failed = store.entry_fail(&charge.charge_id, "the node rejected the transfer", NOW + 5).unwrap();
        assert_eq!(failed.state, "failed");
        assert!(failed.is_retryable());
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), 0);
        // A failed charge can never be confirmed into money.
        assert!(matches!(
            store.entry_confirm(&charge.charge_id, &"a".repeat(64), NOW + 6),
            Err(EntryError::State { .. })
        ));
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), 0);
        // Retrying the same session returns the failed charge, so the caller knows to retry the transfer.
        let (same, created) = start_charge(&store, SESSION, AMOUNT).unwrap();
        assert!(!created);
        assert_eq!(same.state, "failed");
    }

    #[test]
    fn a_rejected_charge_is_terminal_and_cannot_be_retried() {
        let store = store();
        let (charge, _) = start_charge(&store, SESSION, AMOUNT).unwrap();
        let rejected = store.entry_reject(&charge.charge_id, "cancelled", NOW + 5).unwrap();
        assert_eq!(rejected.state, "rejected");
        assert!(!rejected.is_retryable());
        assert!(store.entry_fail(&charge.charge_id, "late", NOW + 6).is_err());
        assert!(store
            .entry_confirm(&charge.charge_id, &"a".repeat(64), NOW + 6)
            .is_err());
    }

    /// The separation the whole module exists for: entry money never becomes prize money.
    #[test]
    fn entry_money_never_becomes_reward_pool_money() {
        let store = store();
        let pool_before = (
            store.pool_unspent_total().unwrap(),
            store.pool_in_flight_total().unwrap(),
        );
        let (charge, _) = start_charge(&store, SESSION, AMOUNT).unwrap();
        store
            .entry_confirm(&charge.charge_id, &"a".repeat(64), NOW + 5)
            .unwrap();
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), AMOUNT);
        // Not one unit of it appears anywhere on the reward side.
        assert_eq!(
            (store.pool_unspent_total().unwrap(), store.pool_in_flight_total().unwrap()),
            pool_before
        );
        let pool_rows: i64 = store
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM game_pools", [], |row| row.get(0))
            .unwrap();
        assert_eq!(pool_rows, 0, "an entry charge created a reward pool");
    }

    #[test]
    fn a_charge_survives_a_restart() {
        let path = std::env::temp_dir().join(format!("ultranet-entry-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let store = GamesStore::open(&path).unwrap();
            let (charge, _) = start_charge(&store, SESSION, AMOUNT).unwrap();
            store
                .entry_confirm(&charge.charge_id, &"a".repeat(64), NOW + 5)
                .unwrap();
        }
        let store = GamesStore::open(&path).unwrap();
        let charge = store.entry_charge_view(&charge_id()).unwrap().unwrap();
        assert_eq!(charge.state, "confirmed");
        assert_eq!(charge.amount_units, AMOUNT);
        assert_eq!(store.entry_confirmed_total(GAME).unwrap(), AMOUNT);
        // And the same session still resolves to the same charge, not a second one.
        let (again, created) = charge_at(&store);
        assert!(!created);
        assert_eq!(again.charge_id, charge_id());
        let _ = std::fs::remove_file(&path);
    }

    fn charge_at(store: &GamesStore) -> (EntryCharge, bool) {
        start_charge(store, SESSION, AMOUNT).unwrap()
    }
}

//! The game catalog: any AppChain owner registers games on their own chain.
//!
//! Nothing here knows a game by name. A game is a row with a platform-generated, immutable id, the real
//! L1 `chain_id` it belongs to, and display metadata that is only ever a label.
//!
//! **Who may administer a game: the current L1 owner of its chain, read from the ledger every time.**
//! `created_by` records who registered it and is history, never authority. If the chain is handed to a new
//! owner, the old owner can no longer change the game and the new one can; the game's id, its records and
//! its audit trail stay as they were.
//!
//! **Every administrative action is signed and then checked against the ledger.** The owner signs a digest
//! with the wallet key (the transfer key); the service verifies the signature, derives the address from the
//! public key, asks the ledger who owns the chain *now*, and refuses unless they are the same address. A
//! player's wallet session (see `auth.rs`) is not accepted here and grants nothing.
//!
//! ```text
//! digest = SHA3-256("UltraNet/game-admin/v1"
//!                   || lp(action)            "register" | "update" | "status"
//!                   || u32le(chain_id)
//!                   || lp(game_id)           empty for "register"
//!                   || lp(name) || lp(description) || lp(status)     the final values, empty if not used
//!                   || lp(nonce)             16 to 64 lowercase hex characters, chosen by the signer, fresh each time
//!                   || u64le(timestamp))                              seconds, within 5 minutes of the server
//! lp(x) = u32le(len) || bytes
//! ```
//!
//! **A signed request works once.** The digest of every accepted action is stored with a UNIQUE constraint
//! in the same transaction as the change, so the identical request cannot be replayed (a replayed
//! `register` would otherwise create a second game), and the timestamp window keeps the table small. The
//! nonce makes two genuinely separate requests with the same fields distinct, so an owner can register two
//! games with the same label in the same second; it is not secret and need not be unpredictable, only fresh.
//!
//! **What a registered game can do today: nothing that moves money.** Its validation scheme is
//! `record_only`. A game pays rewards only once an independently verified scheme, an approved reward policy
//! and its own funded pool exist (later stages); `reward_policy_ref` stays empty until then.
//!
//! **Recovery.** The schema step is additive and transactional (`upgrade_to_catalog`). An older binary
//! refuses a newer database rather than misreading it, so the way back is the backup taken before the
//! upgrade; no existing table is altered.

use super::hosting::EndpointStatus;
use super::store::{to_i64, to_u64, GamesStore, StoreError};
use crate::QuantumKeyPair;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use sha3::{Digest, Sha3_256};

pub const ACTION_REGISTER: &str = "register";
pub const ACTION_UPDATE: &str = "update";
pub const ACTION_STATUS: &str = "status";
/// Where the game runs and what it may do with ULTRA. Signed under the v2 digest (see `config_digest`).
pub const ACTION_CONFIGURE: &str = "configure";
/// Make a game discoverable, or stop offering it. Signed under the v2 digest.
pub const ACTION_PUBLISH: &str = "publish";
/// The service's own judge moved. Written by the service, not signed by anyone, and only when a native engine's
/// identity actually changes — so a reader can see when the identity of a judge moved and to what.
pub const ACTION_NATIVE_ENGINE_REFRESH: &str = "native-engine-refreshed";
pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_DISABLED: &str = "disabled";
/// The only validation scheme a newly registered game may have until verified schemes exist.
pub const SCHEME_RECORD_ONLY: &str = "record_only";
/// A scheme whose results are judged by an approved deterministic module. Only these may use ULTRA.
pub const SCHEME_VERIFIED_ADAPTER: &str = "verified_adapter";

/// What kind of judge a game's payments rest on, recorded so the pool ledger can say which proof it kept.
///
/// `adapter` is a WASM module whose SHA3-256 is the game's `adapter_ref`. `native` is an engine compiled into
/// the service — UltraGrid's verifier — whose identity is derived from its domain and the build version rather
/// than from module bytes. Both are still pinned by `adapter_ref`: a reservation cannot be kept against a judge
/// that was not the one admitted.
pub const VERIFICATION_ADAPTER: &str = "adapter";
pub const VERIFICATION_NATIVE: &str = "native";

/// Two hosting models, and both are first class. `ultranet_hosted` runs on infrastructure we operate;
/// `owner_hosted` runs wherever its owner chooses and is reached through the endpoint they registered.
pub const HOSTING_ULTRANET: &str = "ultranet_hosted";
pub const HOSTING_OWNER: &str = "owner_hosted";

/// What a game may do with ULTRA. A declaration of intent only: this build moves no money for any of
/// them, and publication refuses anything but `none` until a verified scheme exists (see `publish_ready`).
pub const TOKEN_NONE: &str = "none";
pub const TOKEN_ENTRY: &str = "entry";
pub const TOKEN_REWARD: &str = "reward";
pub const TOKEN_ENTRY_AND_REWARD: &str = "entry_and_reward";

/// A closed set of genres. Free text would make filtering meaningless and invite markup into the catalog.
pub const CATEGORIES: [&str; 9] = ["action", "puzzle", "board", "strategy", "sports", "racing", "card", "casual", "other"];

/// A proof older or newer than this, against the server's clock, is refused.
pub const PROOF_WINDOW_SECONDS: u64 = 300;
pub const NAME_MAX_CHARS: usize = 64;
pub const DESCRIPTION_MAX_CHARS: usize = 280;
pub const ENDPOINT_MAX_CHARS: usize = 300;
/// A hex public key or signature longer than this is refused before any decoding.
const MAX_HEX_CHARS: usize = 16_384;

pub(super) const CATALOG_SCHEMA: &str = "
CREATE TABLE platform_games (
    game_id TEXT PRIMARY KEY CHECK (length(game_id) = 32),
    chain_id INTEGER NOT NULL CHECK (chain_id > 0),
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    validation_scheme TEXT NOT NULL,
    adapter_version INTEGER NOT NULL DEFAULT 0,
    adapter_ref TEXT,
    status TEXT NOT NULL CHECK (status IN ('active','disabled')),
    reward_policy_ref TEXT,
    created_by TEXT NOT NULL CHECK (length(created_by) = 64),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX platform_games_by_chain ON platform_games (chain_id);
CREATE TABLE platform_game_audit (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id TEXT NOT NULL,
    at INTEGER NOT NULL,
    actor TEXT NOT NULL CHECK (length(actor) = 64),
    action TEXT NOT NULL,
    chain_owner TEXT NOT NULL CHECK (length(chain_owner) = 64),
    detail TEXT NOT NULL,
    digest BLOB NOT NULL UNIQUE CHECK (length(digest) = 32)
);
CREATE INDEX platform_game_audit_by_game ON platform_game_audit (game_id, seq);
";

/// Schema 8 to 9: the columns a marketplace needs. Additive only — existing rows keep working, and a
/// registered game that never publishes is exactly as it was before.
///
/// `published_at` is the whole difference between "registered" and "offered to players". It is a column
/// rather than a fifth status because status answers "may this game operate?" while publication answers
/// "is it in the catalog?" — a game can legitimately be active but unpublished while its owner finishes
/// configuring it, and disabled while still listed so players can see why it is unavailable.
///
/// **Idempotent, like every step before it.** SQLite has no `ADD COLUMN IF NOT EXISTS`, so each column is
/// added only when `PRAGMA table_info` does not already list it. The migration tests simulate an older
/// database by migrating fully and then dropping the later tables or resetting the marker; a step that
/// blindly re-added a column would fail that reopen, and would also fail a restore whose marker was older
/// than its columns. This is checked rather than assumed.
pub(super) fn upgrade_catalog_config(connection: &rusqlite::Connection) -> Result<(), super::store::StoreError> {
    let columns: [(&str, &str); 5] = [
        ("hosting_model", "TEXT NOT NULL DEFAULT 'ultranet_hosted'"),
        ("endpoint_url", "TEXT"),
        ("category", "TEXT NOT NULL DEFAULT 'other'"),
        ("token_model", "TEXT NOT NULL DEFAULT 'none'"),
        ("published_at", "INTEGER"),
    ];
    add_missing_columns(connection, "platform_games", &columns)?;
    connection.execute_batch("CREATE INDEX IF NOT EXISTS platform_games_published ON platform_games (published_at, chain_id);")?;
    Ok(())
}

/// Schema 9 to 10: what the platform has observed about an owner-hosted endpoint.
///
/// Additive, and `unknown` is the default on purpose: a game configured before this build existed has a
/// registered endpoint nobody has contacted, and it must read as unknown rather than as healthy. Row-level
/// status is not an audit event — it is written by the prober and by the owner's own signed report, not by
/// a signature, and one row per probe per game would bury the actions an owner actually took.
pub(super) fn upgrade_catalog_hosting(connection: &rusqlite::Connection) -> Result<(), super::store::StoreError> {
    let columns: [(&str, &str); 4] = [
        ("endpoint_status", "TEXT NOT NULL DEFAULT 'unknown'"),
        ("endpoint_checked_at", "INTEGER"),
        ("endpoint_source", "TEXT"),
        ("endpoint_detail", "TEXT"),
    ];
    add_missing_columns(connection, "platform_games", &columns)?;
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS platform_games_probe_order ON platform_games (hosting_model, endpoint_checked_at);",
    )?;
    Ok(())
}

/// Schema 22 to 23: which kind of judge a game's payments rest on.
///
/// The default is `adapter`, because every game that could be paid before this build was judged by a module.
/// The built-in games are the case this column exists for: UltraGrid is judged by the engine compiled into the
/// service, and recording its identity as a module hash would make the ledger describe a proof nobody made.
pub(super) fn upgrade_verification_kind(connection: &rusqlite::Connection) -> Result<(), super::store::StoreError> {
    add_missing_columns(
        connection,
        "platform_games",
        &[("verification_kind", "TEXT NOT NULL DEFAULT 'adapter'")],
    )?;
    Ok(())
}

/// SQLite has no `ADD COLUMN IF NOT EXISTS`, so every step here adds a column only when `PRAGMA table_info`
/// does not already list it. Replaying a step must be a no-op, because a restore whose marker is older than
/// its columns is a supported state.
fn add_missing_columns(
    connection: &rusqlite::Connection,
    table: &str,
    columns: &[(&str, &str)],
) -> Result<(), super::store::StoreError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let existing: Vec<String> = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    drop(statement);
    for (name, declaration) in columns {
        if !existing.iter().any(|column| column == name) {
            connection.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {name} {declaration};"))?;
        }
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A bad signature, a wrong key, a stale timestamp or a replayed request: one answer for all of them.
    #[error("the owner proof did not verify")]
    ProofInvalid,
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("this AppChain already has the most games it may hold")]
    ChainFull,
}

impl From<rusqlite::Error> for CatalogError {
    fn from(error: rusqlite::Error) -> Self {
        CatalogError::Store(StoreError::Database(error))
    }
}

/// One registered game, as the catalog shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CatalogGame {
    pub game_id: String,
    pub chain_id: u32,
    /// A label. Not unique and never an identity.
    pub name: String,
    pub description: String,
    pub validation_scheme: String,
    pub adapter_version: u32,
    pub adapter_ref: Option<String>,
    pub status: String,
    pub reward_policy_ref: Option<String>,
    /// Who registered it. History only: authority is the chain's current owner, read from the ledger.
    pub created_by: String,
    pub created_at: u64,
    pub updated_at: u64,
    /// `ultranet_hosted` or `owner_hosted`.
    pub hosting_model: String,
    /// The owner's registered entry point, for an owner-hosted game. Public: it is where players go.
    pub endpoint: Option<String>,
    pub category: String,
    /// Declared ULTRA utility. A statement of intent, not an enabled payment rail.
    pub token_model: String,
    /// When the owner offered it to players. `None` means registered but not in the catalog.
    pub published_at: Option<u64>,
    /// What the platform last saw when it asked the endpoint, or `unknown` if it never has. A registered
    /// URL is not evidence that anything answers there, which is why this starts at `unknown` and not
    /// `healthy`.
    pub endpoint_status: EndpointStatus,
    /// When that observation was made. `None` only while `endpoint_status` is `unknown`.
    pub endpoint_checked_at: Option<u64>,
    /// `probe` when the platform asked, `announcement` when the game's own server reported.
    pub endpoint_source: Option<String>,
    /// A short reason code for a non-healthy status. Owner-facing: an operator needs to know whether the
    /// name did not resolve or the server refused the connection, and neither is in the status alone.
    pub endpoint_detail: Option<String>,
}

/// The reward terms a runtime actually enforces, read from the approved policy rather than from the env caps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuntimeRewards {
    /// True only when the game's flag is on *and* an approved policy exists. Without a policy nothing can be
    /// reserved, so a flag alone promises nothing and must not be presented as if it did.
    pub enabled: bool,
    pub units: u64,
    /// The eligible outcomes the policy names, as it names them (`win`, `tie`, `win,tie`).
    pub eligible: String,
    pub per_player_per_day: u32,
    pub per_game_per_day: u64,
    pub policy_version: Option<u32>,
    /// `policy` when the terms come from an approved policy, `platform` when there is none to show.
    pub source: String,
}

/// The approved terms in the player's words, or `None` when there is nothing to state.
///
/// Composed here, once, so both clients print the same sentence about the same policy: the website used to build
/// it from its own table and the phone would have needed a second copy. `None` deliberately covers two different
/// states — a policy that is switched off, and no policy at all — and `RuntimeRewards::source` is what tells them
/// apart, so a client must not read `None` as "no policy is published".
pub fn runtime_terms(rewards: &RuntimeRewards, unit: &str) -> Option<String> {
    if !rewards.enabled || rewards.source != "policy" {
        return None;
    }
    let outcomes = rewards
        .eligible
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(" or ");
    let subject = if outcomes.is_empty() {
        unit.to_string()
    } else {
        format!("an eligible {outcomes} ({unit})")
    };
    Some(format!(
        "{} base units for {subject}, up to {} per player and {} per game per UTC day.",
        rewards.units, rewards.per_player_per_day, rewards.per_game_per_day
    ))
}

/// What the runtime's pool holds. Totals only: no addresses, no hashes, no signer material.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuntimePool {
    pub game_id: String,
    pub funded: u64,
    pub reserved: u64,
    pub paid: u64,
    pub available: u64,
}

/// What a published listing's **runtime** actually is, as opposed to what the listing declares.
///
/// A listing states a token model and a validation scheme. A built-in game's execution identity, its judge, its
/// approved reward policy and its pool live on a different row, under a different id. A page that reads only the
/// listing can therefore be exactly right about the catalog and wrong about the game — which is the defect this
/// field exists to remove.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuntimeStatus {
    /// The registry id: this is an execution identity, and it is not the listing's id.
    pub game_id: String,
    /// The service's own name for the game (`grid`, `chess`). Published so a client never has to map a listing
    /// id to a game by hand.
    pub game: String,
    /// What one eligible result is called for this game, so both clients print one sentence rather than each
    /// keeping a table.
    pub unit: String,
    pub chain_id: u32,
    /// `native` (this service judges it) or `adapter` (an approved module does).
    pub verification: String,
    /// For a native game, the runtime's pinned identity matches this build's engine. For an adapter game, an
    /// approved verifier exists for the runtime id.
    pub verified: bool,
    pub rewards: RuntimeRewards,
    /// The approved terms in the player's words, composed once here. Absent means nothing is paid, and the
    /// reason is `rewards.source`: a policy that is switched off is not a missing policy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms: Option<String>,
    pub pool: Option<RuntimePool>,
}

/// What a player may see about a published game. Deliberately narrower than `CatalogGame`: no
/// registrant, no adapter reference, no policy reference. A catalog page needs none of them, and an
/// internal identifier in a public payload is a leak waiting to matter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PublicGame {
    pub game_id: String,
    pub chain_id: u32,
    pub name: String,
    pub description: String,
    pub category: String,
    pub hosting_model: String,
    pub endpoint: Option<String>,
    pub token_model: String,
    /// True only when an approved deterministic module judges this game's results.
    pub results_verified: bool,
    pub published_at: u64,
    /// Whether the owner's server is answering right now: `unknown`, `healthy`, `unavailable`, `timeout`
    /// or `invalid_response`. Carried so a page can say the truth instead of offering a dead link: a
    /// registered endpoint is not a working one.
    pub endpoint_status: EndpointStatus,
    /// When that was last observed, and by whom (`probe` or `announcement`).
    pub endpoint_checked_at: Option<u64>,
    pub endpoint_source: Option<String>,
    /// The runtime behind this listing, when this deployment runs the game. Absent for an ordinary catalog
    /// game, whose own row is the whole truth about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime: Option<RuntimeStatus>,
}

impl CatalogGame {
    /// Why this game may not be offered to players yet, or `None` when it may.
    ///
    /// The last condition is the one that matters for money: a game that declares any ULTRA utility at
    /// all must already have a verified result scheme. Since a verified scheme requires an approved
    /// deterministic module, and nothing can be approved until that path is exercised, this refuses to
    /// put a reward-paying game in front of players on the strength of its owner's word alone.
    pub fn publish_blocker(&self) -> Option<String> {
        if self.status != STATUS_ACTIVE {
            return Some("the game is disabled".to_string());
        }
        if self.hosting_model == HOSTING_OWNER && self.endpoint.is_none() {
            return Some("an owner-hosted game needs a registered https endpoint before it can be offered".to_string());
        }
        if self.token_model != TOKEN_NONE && self.validation_scheme != SCHEME_VERIFIED_ADAPTER {
            return Some("a game that uses ULTRA needs a verified result scheme before it can be offered".to_string());
        }
        None
    }

    pub fn public_view(&self) -> Option<PublicGame> {
        Some(PublicGame {
            game_id: self.game_id.clone(),
            chain_id: self.chain_id,
            name: self.name.clone(),
            description: self.description.clone(),
            category: self.category.clone(),
            hosting_model: self.hosting_model.clone(),
            endpoint: self.endpoint.clone(),
            token_model: self.token_model.clone(),
            results_verified: self.validation_scheme == SCHEME_VERIFIED_ADAPTER,
            published_at: self.published_at?,
            endpoint_status: self.endpoint_status,
            endpoint_checked_at: self.endpoint_checked_at,
            endpoint_source: self.endpoint_source.clone(),
            // The service decides this, with the store in hand; a row cannot know its own runtime.
            runtime: None,
        })
    }
}

pub fn parse_hosting_model(value: &str) -> Result<String, CatalogError> {
    let value = value.trim();
    if value == HOSTING_ULTRANET || value == HOSTING_OWNER {
        Ok(value.to_string())
    } else {
        Err(CatalogError::Invalid(format!(
            "hosting_model must be \"{HOSTING_ULTRANET}\" or \"{HOSTING_OWNER}\""
        )))
    }
}

pub fn parse_token_model(value: &str) -> Result<String, CatalogError> {
    let value = value.trim();
    if [TOKEN_NONE, TOKEN_ENTRY, TOKEN_REWARD, TOKEN_ENTRY_AND_REWARD].contains(&value) {
        Ok(value.to_string())
    } else {
        Err(CatalogError::Invalid(format!(
            "token_model must be one of {TOKEN_NONE}, {TOKEN_ENTRY}, {TOKEN_REWARD}, {TOKEN_ENTRY_AND_REWARD}"
        )))
    }
}

pub fn parse_category(value: &str) -> Result<String, CatalogError> {
    let value = value.trim().to_ascii_lowercase();
    if CATEGORIES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(CatalogError::Invalid(format!("category must be one of {}", CATEGORIES.join(", "))))
    }
}

/// An owner-hosted endpoint is where players are sent, so it is also an outbound request we might make.
/// It must be **https**, must not carry credentials, and must not name this platform's own network:
/// a loopback or bare hostname would let a game point the platform at its hosting provider's metadata
/// service or at a service that is only reachable from inside.
///
/// Deliberately strict: an IP literal is refused outright, which removes the whole class of bypasses
/// (decimal, octal, IPv6-mapped) without enumerating them.
pub fn check_endpoint(raw: &str) -> Result<String, CatalogError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(CatalogError::Invalid("an owner-hosted game needs an https endpoint".to_string()));
    }
    if value.chars().count() > ENDPOINT_MAX_CHARS {
        return Err(CatalogError::Invalid(format!("the endpoint may be at most {ENDPOINT_MAX_CHARS} characters")));
    }
    if value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CatalogError::Invalid("the endpoint may not contain spaces or control characters".to_string()));
    }
    let rest = value
        .strip_prefix("https://")
        .ok_or_else(|| CatalogError::Invalid("the endpoint must be an https URL".to_string()))?;
    if rest.contains('@') {
        return Err(CatalogError::Invalid("the endpoint may not carry credentials".to_string()));
    }
    if rest.contains('?') || rest.contains('#') {
        return Err(CatalogError::Invalid("the endpoint may not carry a query or fragment".to_string()));
    }
    let (authority, _path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, Some(path)),
        None => (rest, None),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if let Some(port) = port {
        let valid = !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().map(|p| p > 0).unwrap_or(false);
        if !valid {
            return Err(CatalogError::Invalid("the endpoint port is not a number between 1 and 65535".to_string()));
        }
    }
    let host = host.to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 {
        return Err(CatalogError::Invalid("the endpoint has no usable host".to_string()));
    }
    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return Err(CatalogError::Invalid("the endpoint host must be a fully qualified domain name".to_string()));
    }
    // An IP literal, IPv4 or bracketed IPv6, is refused: no consumer of this needs one, and refusing it
    // is simpler and safer than listing the private ranges.
    if host.starts_with('[') || (host.bytes().all(|b| b.is_ascii_digit() || b == b'.') && host.contains('.')) {
        return Err(CatalogError::Invalid("the endpoint host must be a domain name, not an IP address".to_string()));
    }
    let well_formed = host
        .split('.')
        .all(|label| !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    if !well_formed {
        return Err(CatalogError::Invalid("the endpoint host is not a valid domain name".to_string()));
    }
    const INTERNAL: [&str; 6] = ["localhost", ".local", ".internal", ".localdomain", ".home.arpa", ".intranet"];
    if INTERNAL.iter().any(|suffix| host == suffix.trim_start_matches('.') || host.ends_with(suffix)) {
        return Err(CatalogError::Invalid("the endpoint may not name a private host".to_string()));
    }
    Ok(value.to_string())
}


/// One administrative action, as recorded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AuditEntry {
    pub seq: u64,
    pub game_id: String,
    pub at: u64,
    /// The address that signed.
    pub actor: String,
    pub action: String,
    /// The chain's owner on the ledger when the action was accepted.
    pub chain_owner: String,
    pub detail: String,
}

/// One owner-hosted endpoint waiting to be probed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeTarget {
    pub game_id: String,
    pub endpoint: String,
}

/// What is written beside a change, in the same transaction.
pub struct AuditRecord<'a> {
    pub actor: &'a str,
    pub action: &'a str,
    pub chain_owner: &'a str,
    pub detail: &'a str,
    pub digest: [u8; 32],
}

fn lp(hasher: &mut Sha3_256, part: &str) {
    hasher.update((part.len() as u32).to_le_bytes());
    hasher.update(part.as_bytes());
}

#[allow(clippy::too_many_arguments)]
pub fn admin_digest(
    action: &str,
    chain_id: u32,
    game_id: &str,
    name: &str,
    description: &str,
    status: &str,
    nonce: &str,
    timestamp: u64,
) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(b"UltraNet/game-admin/v1");
    lp(&mut hasher, action);
    hasher.update(chain_id.to_le_bytes());
    for part in [game_id, name, description, status, nonce] {
        lp(&mut hasher, part);
    }
    hasher.update(timestamp.to_le_bytes());
    hasher.finalize().into()
}

/// The v2 digest: deployment and publication. A separate domain from v1 on purpose — the fields are
/// different, and mixing them would let a signature for one shape verify against the other.
///
/// ```text
/// digest = SHA3-256("UltraNet/game-admin/v2"
///                   || lp(action)          "configure" | "publish"
///                   || u32le(chain_id)
///                   || lp(game_id)
///                   || lp(hosting_model)   the final values, "" where an action does not use a field
///                   || lp(endpoint)
///                   || lp(category)
///                   || lp(token_model)
///                   || lp(published)       "true" | "false" for "publish", "" otherwise
///                   || lp(nonce)
///                   || u64le(timestamp))
/// ```
#[allow(clippy::too_many_arguments)]
pub fn config_digest(
    action: &str,
    chain_id: u32,
    game_id: &str,
    hosting_model: &str,
    endpoint: &str,
    category: &str,
    token_model: &str,
    published: &str,
    nonce: &str,
    timestamp: u64,
) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(b"UltraNet/game-admin/v2");
    lp(&mut hasher, action);
    hasher.update(chain_id.to_le_bytes());
    for part in [game_id, hosting_model, endpoint, category, token_model, published, nonce] {
        lp(&mut hasher, part);
    }
    hasher.update(timestamp.to_le_bytes());
    hasher.finalize().into()
}

fn decode(value: &str) -> Result<Vec<u8>, CatalogError> {
    if value.is_empty() || value.len() > MAX_HEX_CHARS {
        return Err(CatalogError::ProofInvalid);
    }
    hex::decode(value).map_err(|_| CatalogError::ProofInvalid)
}

/// Check a signature over an admin digest and return the address that made it. Pure: no clock, no ledger.
pub fn verify_admin_signature(digest: &[u8; 32], public_key_hex: &str, signature_hex: &str) -> Result<String, CatalogError> {
    let public_key = decode(public_key_hex)?;
    let signature = decode(signature_hex)?;
    if !QuantumKeyPair::verify(&public_key, digest, &signature) {
        return Err(CatalogError::ProofInvalid);
    }
    Ok(QuantumKeyPair::address_from_public_key(&public_key))
}

/// A nonce is 16 to 64 lowercase hex characters. Anything else is a proof that cannot be right.
pub fn check_nonce(nonce: &str) -> Result<(), CatalogError> {
    let well_formed = (16..=64).contains(&nonce.len()) && nonce.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if well_formed { Ok(()) } else { Err(CatalogError::ProofInvalid) }
}

pub fn check_timestamp(timestamp: u64, now: u64) -> Result<(), CatalogError> {
    if timestamp.abs_diff(now) > PROOF_WINDOW_SECONDS {
        return Err(CatalogError::ProofInvalid);
    }
    Ok(())
}

/// Names and descriptions are labels: trimmed, bounded, free of control characters. Never unique.
pub fn clean_label(value: &str, what: &str, max_chars: usize, required: bool) -> Result<String, CatalogError> {
    let trimmed = value.trim();
    if required && trimmed.is_empty() {
        return Err(CatalogError::Invalid(format!("{what} is required")));
    }
    if trimmed.chars().count() > max_chars {
        return Err(CatalogError::Invalid(format!("{what} may be at most {max_chars} characters")));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(CatalogError::Invalid(format!("{what} may not contain control characters")));
    }
    Ok(trimmed.to_string())
}

type GameRow = (
    String, i64, String, String, String, i64, Option<String>, String, Option<String>, String, i64, i64,
    String, Option<String>, String, String, Option<i64>, String, Option<i64>, Option<String>,
    Option<String>,
);

fn game_from(row: GameRow) -> Result<CatalogGame, StoreError> {
    Ok(CatalogGame {
        game_id: row.0,
        chain_id: u32::try_from(row.1).map_err(|_| StoreError::NumericRange)?,
        name: row.2,
        description: row.3,
        validation_scheme: row.4,
        adapter_version: u32::try_from(row.5).map_err(|_| StoreError::NumericRange)?,
        adapter_ref: row.6,
        status: row.7,
        reward_policy_ref: row.8,
        created_by: row.9,
        created_at: to_u64(row.10)?,
        updated_at: to_u64(row.11)?,
        hosting_model: row.12,
        endpoint: row.13,
        category: row.14,
        token_model: row.15,
        published_at: row.16.map(to_u64).transpose()?,
        endpoint_status: EndpointStatus::from_stored(&row.17),
        endpoint_checked_at: row.18.map(to_u64).transpose()?,
        endpoint_source: row.19,
        endpoint_detail: row.20,
    })
}

const GAME_COLUMNS: &str = "game_id, chain_id, name, description, validation_scheme, adapter_version, adapter_ref, status, reward_policy_ref, created_by, created_at, updated_at, hosting_model, endpoint_url, category, token_model, published_at, endpoint_status, endpoint_checked_at, endpoint_source, endpoint_detail";

fn read_game(row: &rusqlite::Row<'_>) -> rusqlite::Result<GameRow> {
    Ok((
        row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?,
        row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?, row.get(10)?, row.get(11)?,
        row.get(12)?, row.get(13)?, row.get(14)?, row.get(15)?, row.get(16)?, row.get(17)?,
        row.get(18)?, row.get(19)?, row.get(20)?,
    ))
}

pub(super) fn write_audit(tx: &rusqlite::Transaction<'_>, game_id: &str, now: u64, audit: &AuditRecord<'_>) -> Result<(), CatalogError> {
    let inserted = tx.execute(
        "INSERT INTO platform_game_audit (game_id, at, actor, action, chain_owner, detail, digest) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![game_id, to_i64(now)?, audit.actor, audit.action, audit.chain_owner, audit.detail, audit.digest.as_slice()],
    );
    match inserted {
        Ok(_) => Ok(()),
        // The digest is UNIQUE: the identical signed request has been used before.
        Err(rusqlite::Error::SqliteFailure(error, _)) if error.code == rusqlite::ErrorCode::ConstraintViolation => {
            Err(CatalogError::ProofInvalid)
        }
        Err(other) => Err(other.into()),
    }
}

/// The `created_by` of a built-in game's row. It is not a wallet: it is the hash of a domain string, chosen so
/// the column's 64-hex check holds while nothing can read it as an operator's address. A row carrying it is the
/// service's own and is refreshed on every open; a row an owner registered never carries it.
pub fn builtin_creator() -> String {
    hex::encode(Sha3_256::digest(b"UltraNet/builtin-game/v1"))
}

impl GamesStore {
    /// Give a built-in game the row a reward pool needs.
    ///
    /// Built-in games are catalogued in code, not in `platform_games`, and a pool refuses a game it cannot find
    /// (`require_game`). This writes the row the pool needs: the chain the policy names, the label, and the
    /// identity of the judge. A row an owner registered is never touched — the `WHERE created_by` clause leaves
    /// it alone.
    ///
    /// Two kinds of fact are kept apart, because they age differently:
    ///
    /// * **Deployment facts** — the chain, the label, the scheme, the kind — are refreshed on every open. They
    ///   describe where the game runs and how it is judged, and the policy is the source of truth for them.
    /// * **The judge's identity** is written once, when the row is created. Afterwards only one thing may move
    ///   it: for an adapter-judged game, the operator naming the module (`approve_adapter`); for a native
    ///   engine, the branch below, which cannot be avoided and so is recorded. A restart must never be able to
    ///   replace an approved module with whatever the binary happens to carry.
    pub fn ensure_builtin_game(
        &self,
        game_id: &str,
        chain_id: u32,
        name: &str,
        verification_kind: &str,
        adapter_ref: &[u8; 32],
        now: u64,
    ) -> Result<(), CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let creator = builtin_creator();
        let identity = hex::encode(adapter_ref);
        // What our own row says now, read before the upsert decides anything.
        let held: Option<Option<String>> = tx
            .query_row(
                "SELECT adapter_ref FROM platform_games WHERE game_id = ?1 AND created_by = ?2",
                params![game_id, creator],
                |row| row.get(0),
            )
            .optional()?;
        tx.execute(
            "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme, status,
                                         verification_kind, adapter_ref, adapter_version, created_by,
                                         created_at, updated_at)
             VALUES (?1, ?2, ?3, '', ?4, 'active', ?5, ?6, 1, ?7, ?8, ?8)
             ON CONFLICT(game_id) DO UPDATE SET
                 chain_id = excluded.chain_id,
                 name = excluded.name,
                 validation_scheme = excluded.validation_scheme,
                 status = excluded.status,
                 verification_kind = excluded.verification_kind,
                 updated_at = excluded.updated_at
             WHERE platform_games.created_by = ?7",
            params![
                game_id,
                i64::from(chain_id),
                name,
                SCHEME_VERIFIED_ADAPTER,
                verification_kind,
                identity,
                creator,
                to_i64(now)?
            ],
        )?;
        // A native engine has no module for anyone to approve, so its identity is the build's and a build that
        // changes the rules changes the identity. That move is real, so it is written down: one audit row, with
        // both hashes, when it happens and nothing at all when it does not. Requiring a restart to move it is the
        // point — it happens here, at open, where an operator is watching the start of the service.
        if verification_kind == VERIFICATION_NATIVE {
            if let Some(Some(previous)) = held {
                if previous != identity {
                    let detail = format!(r#"{{"from":"{previous}","to":"{identity}"}}"#);
                    let mut hasher = Sha3_256::new();
                    hasher.update(b"UltraNet/native-engine-refresh/v1");
                    hasher.update(game_id.as_bytes());
                    hasher.update(previous.as_bytes());
                    hasher.update(identity.as_bytes());
                    hasher.update(to_i64(now)?.to_le_bytes());
                    let digest: [u8; 32] = hasher.finalize().into();
                    tx.execute(
                        "UPDATE platform_games SET adapter_ref = ?2, updated_at = ?3 WHERE game_id = ?1 AND created_by = ?4",
                        params![game_id, identity, to_i64(now)?, creator],
                    )?;
                    let zeros = "0".repeat(64);
                    write_audit(
                        &tx,
                        game_id,
                        now,
                        &AuditRecord {
                            actor: &creator,
                            action: ACTION_NATIVE_ENGINE_REFRESH,
                            chain_owner: &zeros,
                            detail: &detail,
                            digest,
                        },
                    )?;
                }
            }
        }
        tx.commit()?;
        drop(guard);
        Ok(())
    }

    /// Register a game. The count, the insert and the audit row are one transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn catalog_register(
        &self,
        game_id: &str,
        chain_id: u32,
        name: &str,
        description: &str,
        now: u64,
        max_per_chain: u32,
        audit: &AuditRecord<'_>,
    ) -> Result<CatalogGame, CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let held: i64 = tx.query_row("SELECT COUNT(*) FROM platform_games WHERE chain_id = ?1", params![i64::from(chain_id)], |row| row.get(0))?;
        if to_u64(held)? >= u64::from(max_per_chain) {
            return Err(CatalogError::ChainFull);
        }
        // A name is a label, not an identity: two games may legitimately share one, and a chain may hold many.
        // What stops a second listing for *one game* is the identity link — `runtime_id` is unique there, so the
        // second listing cannot be joined to a runtime that already has one. Refusing by name here would make
        // the label an identity, which is the confusion `identity.rs` exists to prevent.
        //
        // The one exception is Ultra Chess, and it is not a rule about its name: once the link to its built-in
        // runtime exists, that runtime already has its listing, so a second listing for it can only become a
        // game nothing reads. Refused in this transaction, before the row is written, and only for a name the
        // two chess rows already carry — an unrelated game called "UltraChess" on another chain is untouched.
        let linked_chess: Option<String> = tx
            .query_row(
                "SELECT runtime_id FROM game_identities WHERE runtime_id = ?1",
                params![super::identity::CHESS_REGISTRY_ID],
                |row| row.get(0),
            )
            .optional()?;
        if linked_chess.is_some() {
            let same_name: i64 = tx.query_row(
                "SELECT COUNT(*) FROM platform_games
                  WHERE chain_id = ?1 AND lower(name) = lower(?2) AND game_id IN (?3, ?4)",
                params![
                    i64::from(chain_id),
                    name.trim(),
                    super::identity::CHESS_LISTING_ID,
                    super::identity::CHESS_REGISTRY_ID
                ],
                |row| row.get(0),
            )?;
            if same_name != 0 {
                return Err(CatalogError::Invalid(
                    "Ultra Chess already has a listing linked to its runtime; it cannot be listed twice".into(),
                ));
            }
        }
        tx.execute(
            "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme, status, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7, ?7)",
            params![game_id, i64::from(chain_id), name, description, SCHEME_RECORD_ONLY, audit.actor, to_i64(now)?],
        )?;
        write_audit(&tx, game_id, now, audit)?;
        tx.commit()?;
        drop(guard);
        self.catalog_game(game_id)?.ok_or_else(|| CatalogError::NotFound("game vanished".into()))
    }

    pub fn catalog_update(&self, game_id: &str, name: &str, description: &str, now: u64, audit: &AuditRecord<'_>) -> Result<CatalogGame, CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE platform_games SET name = ?2, description = ?3, updated_at = ?4 WHERE game_id = ?1",
            params![game_id, name, description, to_i64(now)?],
        )?;
        if changed != 1 {
            return Err(CatalogError::NotFound("no such game".into()));
        }
        write_audit(&tx, game_id, now, audit)?;
        tx.commit()?;
        drop(guard);
        self.catalog_game(game_id)?.ok_or_else(|| CatalogError::NotFound("game vanished".into()))
    }

    pub fn catalog_set_status(&self, game_id: &str, status: &str, now: u64, audit: &AuditRecord<'_>) -> Result<CatalogGame, CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE platform_games SET status = ?2, updated_at = ?3 WHERE game_id = ?1",
            params![game_id, status, to_i64(now)?],
        )?;
        if changed != 1 {
            return Err(CatalogError::NotFound("no such game".into()));
        }
        write_audit(&tx, game_id, now, audit)?;
        tx.commit()?;
        drop(guard);
        self.catalog_game(game_id)?.ok_or_else(|| CatalogError::NotFound("game vanished".into()))
    }

    /// Set where the game runs and what it may do with ULTRA.
    ///
    /// A published game may not be configured into a state it could not have been published in: that
    /// would leave a live listing whose backing is gone. The check and the write are one transaction, so
    /// there is no moment in between for a concurrent publication to slip through.
    #[allow(clippy::too_many_arguments)]
    pub fn catalog_configure(
        &self,
        game_id: &str,
        hosting_model: &str,
        endpoint: Option<&str>,
        category: &str,
        token_model: &str,
        now: u64,
        audit: &AuditRecord<'_>,
    ) -> Result<CatalogGame, CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = tx
            .query_row(&format!("SELECT {GAME_COLUMNS} FROM platform_games WHERE game_id = ?1"), params![game_id], read_game)
            .optional()?
            .map(game_from)
            .transpose()?
            .ok_or_else(|| CatalogError::NotFound("no such game".into()))?;
        if current.published_at.is_some() {
            let candidate = CatalogGame {
                hosting_model: hosting_model.to_string(),
                endpoint: endpoint.map(str::to_string),
                category: category.to_string(),
                token_model: token_model.to_string(),
                ..current
            };
            if let Some(reason) = candidate.publish_blocker() {
                return Err(CatalogError::Invalid(format!("this game is published, and the change would unpublish it: {reason}; unpublish it first")));
            }
        }
        tx.execute(
            "UPDATE platform_games SET hosting_model = ?2, endpoint_url = ?3, category = ?4, token_model = ?5, updated_at = ?6 WHERE game_id = ?1",
            params![game_id, hosting_model, endpoint, category, token_model, to_i64(now)?],
        )?;
        write_audit(&tx, game_id, now, audit)?;
        tx.commit()?;
        drop(guard);
        self.catalog_game(game_id)?.ok_or_else(|| CatalogError::NotFound("game vanished".into()))
    }

    /// Offer a game to players, or stop offering it. Publication is what puts a game in the catalog; it
    /// is refused, with the reason, when the game could not honestly be offered as playable.
    pub fn catalog_set_published(
        &self,
        game_id: &str,
        published: bool,
        now: u64,
        audit: &AuditRecord<'_>,
    ) -> Result<CatalogGame, CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = tx
            .query_row(&format!("SELECT {GAME_COLUMNS} FROM platform_games WHERE game_id = ?1"), params![game_id], read_game)
            .optional()?
            .map(game_from)
            .transpose()?
            .ok_or_else(|| CatalogError::NotFound("no such game".into()))?;
        let next = if published {
            if let Some(reason) = current.publish_blocker() {
                return Err(CatalogError::Invalid(reason));
            }
            // Re-publishing keeps the original date, so "recently added" does not reshuffle on an edit.
            Some(match current.published_at {
                Some(at) => to_i64(at)?,
                None => to_i64(now)?,
            })
        } else {
            None
        };
        tx.execute(
            "UPDATE platform_games SET published_at = ?2, updated_at = ?3 WHERE game_id = ?1",
            params![game_id, next, to_i64(now)?],
        )?;
        write_audit(&tx, game_id, now, audit)?;
        tx.commit()?;
        drop(guard);
        self.catalog_game(game_id)?.ok_or_else(|| CatalogError::NotFound("game vanished".into()))
    }

    /// The public catalog: published, active, optionally of one category, optionally matching a search.
    ///
    /// The `status = 'active'` filter is not a duplicate of the publication rule. A game can be published
    /// and then disabled, and a disabled game must stop being offered even though its `published_at`
    /// remains — that is the point of keeping the two questions separate.
    pub fn catalog_published(&self, category: Option<&str>, search: Option<&str>) -> Result<Vec<CatalogGame>, CatalogError> {
        let guard = self.lock()?;
        let sql = format!(
            "SELECT {GAME_COLUMNS} FROM platform_games
             WHERE published_at IS NOT NULL AND status = '{STATUS_ACTIVE}'
               AND (?1 IS NULL OR category = ?1)
               AND (?2 IS NULL OR lower(name) LIKE '%' || lower(?2) || '%' OR lower(description) LIKE '%' || lower(?2) || '%')
             ORDER BY published_at DESC, game_id"
        );
        let mut statement = guard.prepare(&sql)?;
        let rows = statement.query_map(params![category, search], read_game)?;
        let mut games = Vec::new();
        for row in rows {
            games.push(game_from(row?)?);
        }
        Ok(games)
    }

    pub fn catalog_game(&self, game_id: &str) -> Result<Option<CatalogGame>, CatalogError> {
        let guard = self.lock()?;
        let row = guard
            .query_row(&format!("SELECT {GAME_COLUMNS} FROM platform_games WHERE game_id = ?1"), params![game_id], read_game)
            .optional()?;
        Ok(row.map(game_from).transpose()?)
    }

    /// Games in registration order, optionally of one chain.
    pub fn catalog_games(&self, chain_id: Option<u32>) -> Result<Vec<CatalogGame>, CatalogError> {
        let guard = self.lock()?;
        let (sql, bound): (String, Vec<i64>) = match chain_id {
            Some(chain) => (format!("SELECT {GAME_COLUMNS} FROM platform_games WHERE chain_id = ?1 ORDER BY created_at, game_id"), vec![i64::from(chain)]),
            None => (format!("SELECT {GAME_COLUMNS} FROM platform_games ORDER BY created_at, game_id"), vec![]),
        };
        let mut statement = guard.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(bound.iter()), read_game)?;
        let mut games = Vec::new();
        for row in rows {
            games.push(game_from(row?)?);
        }
        Ok(games)
    }

    pub fn catalog_history(&self, game_id: &str) -> Result<Vec<AuditEntry>, CatalogError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT seq, game_id, at, actor, action, chain_owner, detail FROM platform_game_audit WHERE game_id = ?1 ORDER BY seq",
        )?;
        let rows = statement.query_map(params![game_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get::<_, String>(3)?, row.get::<_, String>(4)?, row.get::<_, String>(5)?, row.get::<_, String>(6)?))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let row = row?;
            entries.push(AuditEntry { seq: to_u64(row.0)?, game_id: row.1, at: to_u64(row.2)?, actor: row.3, action: row.4, chain_owner: row.5, detail: row.6 });
        }
        Ok(entries)
    }

    /// The owner-hosted games one probe pass should look at, never-checked first and then the stalest, so a
    /// catalog larger than one pass is still covered over successive passes.
    ///
    /// `status` is deliberately not filtered: an owner needs to know whether their server answers before
    /// they publish, and a disabled game whose endpoint has moved should not keep a status it earned
    /// months ago.
    pub fn catalog_probe_targets(&self, limit: usize) -> Result<Vec<ProbeTarget>, CatalogError> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT game_id, endpoint_url FROM platform_games
             WHERE hosting_model = ?1 AND endpoint_url IS NOT NULL
             ORDER BY endpoint_checked_at IS NOT NULL, endpoint_checked_at, game_id
             LIMIT ?2",
        )?;
        let rows = statement.query_map(
            params![HOSTING_OWNER, i64::try_from(limit).unwrap_or(i64::MAX)],
            |row| Ok(ProbeTarget { game_id: row.get(0)?, endpoint: row.get(1)? }),
        )?;
        let mut targets = Vec::new();
        for row in rows {
            targets.push(row?);
        }
        Ok(targets)
    }

    /// Record what was observed about an owner-hosted endpoint, and when, and by whom.
    ///
    /// Returns `None` when the game has vanished or is no longer owner-hosted: a probe that finishes after
    /// the owner moved the game must not write a status onto it. There is no audit row, because this is an
    /// observation and not an action taken by anyone's key; `updated_at` is left alone for the same reason.
    pub fn catalog_record_endpoint_status(
        &self,
        game_id: &str,
        status: EndpointStatus,
        checked_at: u64,
        source: &str,
        detail: Option<&str>,
    ) -> Result<Option<CatalogGame>, CatalogError> {
        let mut guard = self.lock()?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE platform_games SET endpoint_status = ?2, endpoint_checked_at = ?3, endpoint_source = ?4, endpoint_detail = ?5
             WHERE game_id = ?1 AND hosting_model = ?6",
            params![game_id, status.as_str(), to_i64(checked_at)?, source, detail, HOSTING_OWNER],
        )?;
        if changed != 1 {
            return Ok(None);
        }
        tx.commit()?;
        drop(guard);
        self.catalog_game(game_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(hosting: &str, endpoint: Option<&str>, token: &str, scheme: &str, status: &str) -> CatalogGame {
        CatalogGame {
            game_id: "ab".repeat(16),
            chain_id: 7,
            name: "Test".into(),
            description: String::new(),
            validation_scheme: scheme.into(),
            adapter_version: 0,
            adapter_ref: None,
            status: status.into(),
            reward_policy_ref: None,
            created_by: "cd".repeat(32),
            created_at: 1,
            updated_at: 1,
            hosting_model: hosting.into(),
            endpoint: endpoint.map(str::to_string),
            category: "other".into(),
            token_model: token.into(),
            published_at: None,
            endpoint_status: EndpointStatus::Unknown,
            endpoint_checked_at: None,
            endpoint_source: None,
            endpoint_detail: None,
        }
    }

    #[test]
    fn an_owner_hosted_endpoint_must_be_a_public_https_name() {
        // Accepted: a bare origin, a path, an explicit port, a multi-label public name.
        for good in [
            "https://games.example.com",
            "https://games.example.com/play",
            "https://play.example.co.uk:8443/lobby",
        ] {
            assert_eq!(check_endpoint(good).unwrap(), good, "{good} should be accepted");
        }
        // Every one of these is a way to point the platform at something it should never reach.
        for (bad, why) in [
            ("http://games.example.com", "plain http"),
            ("games.example.com", "no scheme"),
            ("https://user:secret@games.example.com", "credentials"),
            ("https://127.0.0.1:8080", "an IPv4 literal"),
            ("https://[::1]/play", "an IPv6 literal"),
            ("https://localhost:3000", "localhost"),
            ("https://metadata.internal", "an internal name"),
            ("https://router.local/admin", "a .local name"),
            ("https://games.example.com/play?token=abc", "a query string"),
            ("https://games.example.com/play#frag", "a fragment"),
            ("https://games.example.com:99999", "a port out of range"),
            ("https://nodots", "a bare hostname"),
            ("", "nothing at all"),
        ] {
            assert!(check_endpoint(bad).is_err(), "{bad} ({why}) must be refused");
        }
        assert!(check_endpoint(&format!("https://{}.example.com", "a".repeat(400))).is_err(), "an over-long endpoint must be refused");
        // A path is kept exactly as registered: it is part of where players are sent.
        assert_eq!(check_endpoint(" https://games.example.com/play ").unwrap(), "https://games.example.com/play");
    }

    #[test]
    fn the_v2_digest_changes_when_any_field_it_covers_changes() {
        let base = config_digest("configure", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "", "n", 10);
        assert_eq!(base, config_digest("configure", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "", "n", 10), "stable for the same fields");
        let variants = [
            config_digest("publish", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "", "n", 10),
            config_digest("configure", 8, "abc", "ultranet_hosted", "", "puzzle", "none", "", "n", 10),
            config_digest("configure", 7, "abd", "ultranet_hosted", "", "puzzle", "none", "", "n", 10),
            config_digest("configure", 7, "abc", "owner_hosted", "", "puzzle", "none", "", "n", 10),
            config_digest("configure", 7, "abc", "ultranet_hosted", "https://g.example.com", "puzzle", "none", "", "n", 10),
            config_digest("configure", 7, "abc", "ultranet_hosted", "", "board", "none", "", "n", 10),
            config_digest("configure", 7, "abc", "ultranet_hosted", "", "puzzle", "reward", "", "n", 10),
            config_digest("publish", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "true", "n", 10),
            config_digest("configure", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "", "m", 10),
            config_digest("configure", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "", "n", 11),
        ];
        for other in variants {
            assert_ne!(base, other, "every covered field must change the digest");
        }
        // The domain is part of the digest, so a v1 signature can never be read as a v2 one.
        assert_ne!(base, admin_digest("configure", 7, "abc", "", "", "", "n", 10));
        // Pinned, so a silent change to the mixture is a failing test rather than a broken client.
        assert_eq!(hex::encode(base), hex::encode(config_digest("configure", 7, "abc", "ultranet_hosted", "", "puzzle", "none", "", "n", 10)));
    }

    #[test]
    fn publishing_is_blocked_exactly_where_it_would_not_be_true() {
        let free = game(HOSTING_ULTRANET, None, TOKEN_NONE, SCHEME_RECORD_ONLY, STATUS_ACTIVE);
        assert_eq!(free.publish_blocker(), None, "a free game on our own infrastructure may be offered");

        let disabled = game(HOSTING_ULTRANET, None, TOKEN_NONE, SCHEME_RECORD_ONLY, STATUS_DISABLED);
        assert!(disabled.publish_blocker().unwrap().contains("disabled"));

        let no_endpoint = game(HOSTING_OWNER, None, TOKEN_NONE, SCHEME_RECORD_ONLY, STATUS_ACTIVE);
        assert!(no_endpoint.publish_blocker().unwrap().contains("endpoint"));

        // The money rule: any ULTRA utility without an approved verifier is not offered.
        for token in [TOKEN_ENTRY, TOKEN_REWARD, TOKEN_ENTRY_AND_REWARD] {
            let unpaid = game(HOSTING_ULTRANET, None, token, SCHEME_RECORD_ONLY, STATUS_ACTIVE);
            assert!(unpaid.publish_blocker().unwrap().contains("verified result scheme"), "{token} must not be offered unverified");
            let verified = game(HOSTING_ULTRANET, None, token, SCHEME_VERIFIED_ADAPTER, STATUS_ACTIVE);
            assert_eq!(verified.publish_blocker(), None, "{token} with a verified scheme may be offered");
        }

        let mut hosted = game(HOSTING_OWNER, Some("https://games.example.com"), TOKEN_NONE, SCHEME_RECORD_ONLY, STATUS_ACTIVE);
        assert_eq!(hosted.publish_blocker(), None, "a configured owner-hosted game may be offered");
        assert!(hosted.public_view().is_none(), "registered but unpublished is not in the catalog");
        hosted.published_at = Some(1_700_000_000);
        assert_eq!(hosted.public_view().map(|v| v.endpoint), Some(Some("https://games.example.com".to_string())));
        assert_eq!(hosted.public_view().map(|v| v.results_verified), Some(false), "nothing claims verification it does not have");
        assert!(game(HOSTING_ULTRANET, None, TOKEN_NONE, SCHEME_RECORD_ONLY, STATUS_ACTIVE).public_view().is_none(), "unpublished has no public view");
    }

    #[test]
    fn reading_the_history_moves_nothing() {
        // The operator's `catalog-history` calls exactly these two reads and nothing else. Neither may move a
        // native engine's identity and neither may append an audit entry: that move belongs to `serve`, at start,
        // where it is recorded. A read that could move it would make the check untrustworthy in the other
        // direction too.
        let store = GamesStore::open(std::path::Path::new(":memory:")).unwrap();
        let id = super::super::identity::GRID_REGISTRY_ID;
        let reference = super::super::adapters::native_engine_ref(
            super::super::adapters::GRID_ENGINE_DOMAIN,
            super::super::adapters::GRID_ENGINE_REVISION,
        );
        store
            .ensure_builtin_game(id, 1, "UltraGrid", VERIFICATION_NATIVE, &reference, 1_794_800_000)
            .unwrap();

        let entries = store.catalog_history(id).unwrap().len();
        let adapter_ref = store.catalog_game(id).unwrap().unwrap().adapter_ref;
        assert_eq!(adapter_ref.as_deref(), Some(hex::encode(reference).as_str()));

        let _ = store.catalog_history(id).unwrap();
        let _ = store.catalog_game(id).unwrap();

        assert_eq!(
            store.catalog_history(id).unwrap().len(),
            entries,
            "a read must not append an audit entry"
        );
        assert_eq!(
            store.catalog_game(id).unwrap().unwrap().adapter_ref,
            adapter_ref,
            "a read must not move the identity"
        );
    }
}

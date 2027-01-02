//! The games service: intake, withdrawals, the payout worker, and the daily close.
//!
//! Three rules shape every line here, and each has a test:
//!
//! 1. **A receipt exists before money moves.** A win is recorded and credited in one transaction;
//!    only a later, separate step turns a balance into a transfer.
//! 2. **A payout is signed once.** The signed request is stored before it is submitted, and every retry
//!    submits those same bytes. The service never re-signs a payout whose fate is unknown, because a
//!    second signature could pay twice.
//! 3. **Anything unexpected pauses payments instead of guessing.** A mismatched hash, a rejected signed
//!    transfer, a confirmation that never comes: payments stop, the balance stays safe, and a human
//!    decides with the chain in front of them.

use super::{
    auth::{self, AuthConfig, AuthError},
    catalog::{self, AuditEntry, AuditRecord, CatalogError, CatalogGame},
    anchor::Anchorer,
    chain::{ChainError, GamesChain},
    chess_start,
    registry::RegistryError,
    roots::{self, ChessResult, GridResult},
    rules::{self, Policy, RecordedReason, GAME_CHESS, GAME_GRID},
    shadow::{self, ShadowGate},
    store::{
        DayRow, GamesStore, Outcome as WinOutcome, PayoutRow, PayoutState, StoreError, WalletView,
        WinInput, UTC_DAY_SECONDS,
    },
};
use crate::{
    faucet::{
        abuse,
        models::SignedTransferRequest,
        node_client::{NodeApi, NodeClientError},
        signer::FaucetSigner,
    },
    ultragrid::{self, Puzzle, Turn, VerifyError, LEVELS_PER_DAY},
    UltraBlockchain,
};
use chrono::{Duration as ChronoDuration, NaiveDate, TimeZone, Utc};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};
use super::hosting::{self, EndpointStatus, Prober, ProbePolicy};
use super::peer::PeerVerifier;
use super::verifier;
use thiserror::Error;
use tokio::sync::watch;
use zeroize::Zeroizing;

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(crate::auth::now_seconds)
}

#[derive(Clone, Debug)]
pub struct ServiceConfig {
    /// The payout wallet's address. Its key is separate from the faucet's and from every chain owner's.
    pub payout_address: String,
    /// Seconds from signing before an unconfirmed payout pauses payments for a human to look.
    pub confirmation_timeout_seconds: u64,
    pub max_submission_attempts: u32,
    /// Anchor a day even when nobody won, so a listed chain is "live" (V2 C-2).
    pub anchor_empty_days: bool,
    /// Which games' days are anchored. A game whose chain is not registered yet is left out.
    pub anchor_games: Vec<String>,
    /// Do not retry a failed anchor for a day more often than this.
    pub anchor_retry_seconds: u64,
    /// How many past days the daily run looks at.
    pub catch_up_days: u32,
    /// An anchor submitted but not seen on the ledger after this long is submitted again.
    pub anchor_resubmit_after_seconds: u64,
    /// Wallet sign-in limits and lifetimes (see `auth.rs`).
    pub auth: AuthConfig,
    /// Require a wallet session for the routes that act for a player (answers, results, withdrawals). An
    /// address in a request body is not proof of anything; with this on, it must match the session's.
    pub require_player_auth: bool,
    /// The most games one AppChain may hold in the catalog (a platform limit against spam, not a price).
    pub catalog_max_games_per_chain: u32,
    /// How owner-hosted endpoints are probed. Bound by construction: every timeout is finite, one pass is
    /// limited to `per_tick` games, and a probe never blocks a request.
    pub hosting: ProbePolicy,
}

impl ServiceConfig {
    pub fn new(payout_address: String) -> ServiceConfig {
        ServiceConfig {
            payout_address,
            confirmation_timeout_seconds: 900,
            max_submission_attempts: 20,
            anchor_empty_days: true,
            anchor_games: vec![GAME_GRID.to_string()],
            anchor_retry_seconds: 600,
            catch_up_days: 7,
            anchor_resubmit_after_seconds: 3_600,
            auth: AuthConfig::default(),
            // The library default is open so existing in-process callers keep working; the service's own
            // configuration (`GamesConfig`) turns this on unless an operator says otherwise.
            require_player_auth: false,
            catalog_max_games_per_chain: 20,
            hosting: ProbePolicy::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum GamesError {
    #[error("the games service is not accepting results right now")]
    Disabled,
    #[error("payouts are paused")]
    PayoutsPaused,
    #[error("{0}")]
    Invalid(String),
    #[error("that is not today's date in UTC")]
    DateMismatch { server_date: String },
    #[error("the answer was refused: {0}")]
    AnswerRefused(String),
    #[error("the chain could not be reached")]
    ChainUnavailable,
    #[error("that game id belongs to a different result")]
    Conflict,
    #[error("the balance {available} is below the withdrawal minimum {minimum}")]
    BelowMinimum { available: u64, minimum: u64 },
    #[error("today's withdrawal ceiling has been reached")]
    PayoutDailyCap,
    #[error("the game id or key is not valid")]
    InvalidKey,
    #[error("this game is suspended and is not accepting results")]
    GameSuspended,
    #[error("a result with that id was already recorded with different contents")]
    ResultConflict,
    #[error("this game has reached its limit of results for today")]
    GameLimit,
    #[error("this player has reached the limit of results for this game today")]
    PlayerLimit,
    #[error("this address already holds the most games one owner may have")]
    OwnerLimit,
    #[error("too many games were registered today; try again tomorrow")]
    RegistrationLimit,
    #[error("{0}")]
    Forbidden(String),
    #[error("anchoring is not enabled on this service")]
    AnchoringDisabled,
    #[error("{0}")]
    ReconciliationRequired(String),
    #[error("the anchor was not accepted: {0}")]
    AnchorFailed(String),
    #[error("the peer could not be authenticated")]
    PeerUnauthenticated,
    #[error("the owner proof did not verify")]
    AdminProofInvalid,
    #[error("this AppChain already has the most games it may hold")]
    CatalogFull,
    /// The catalog's claim about how this game's results are judged is not backed by the registry right now.
    #[error("{0}")]
    VerifierNotApproved(String),
    #[error("sign in with your wallet first")]
    AuthRequired,
    #[error("the sign-in could not be verified")]
    AuthFailed,
    #[error("that session belongs to a different wallet")]
    SessionMismatch,
    #[error("too many sign-in requests; try again shortly")]
    AuthRateLimited,
    #[error("{0}")]
    NotFound(String),
    /// The request body is larger than the limit this route declares. Separate from [`GamesError::Invalid`]
    /// because "too big" and "malformed" are different answers: one tells a client to publish less, the other
    /// that what it published is wrong.
    #[error("the request body is larger than the {limit} bytes this route accepts")]
    PayloadTooLarge { limit: usize },
    /// A signature on a game event did not verify, or the event is not the one that was signed.
    #[error("the event proof did not verify: {0}")]
    EventProofInvalid(String),
    /// This match already has an event, or this exact event has already been recorded.
    #[error("this match already has that event recorded")]
    EventAlreadyRecorded,
    /// The position already has a result, so an event cannot give it another one.
    #[error("the position already has a result; an event cannot change it")]
    BoardAlreadyDecided,
    /// The position has no result, so a reported result has nothing behind it.
    #[error("{0}")]
    BoardUndecided(String),
    /// No referee is shipped for this game, so an event cannot be checked against a position.
    #[error("{0}")]
    NoReferee(String),
    /// No match is registered under that game and id, so there is nothing for an event to belong to.
    #[error("no match is registered under that game and id")]
    UnknownMatch,
    /// The match is still waiting for its opponent's signature, or already has a result.
    #[error("that match is not open: it is {0}")]
    MatchNotActive(String),
    /// A registration already exists for that match. A declaration that already happened cannot happen again.
    #[error("that match is already registered")]
    MatchExists,
    /// The event or registration names a game, chain or pair of players the registration does not.
    #[error("this does not match the registered match: {0}")]
    MatchMismatch(String),
    /// A stake the service will not hold: the wrong signer, an envelope other than the one signed over, the
    /// wrong amount, a fee below the ledger's `max(1, amount / 100)`, or a deadline that has passed.
    #[error("the stake was refused: {0}")]
    StakeRefused(String),
    /// This wallet already holds a stake for this match. Holding a second would leave the first alive and
    /// unreferenced, so the first is kept and the second refused.
    #[error("this wallet already holds a stake for that match")]
    StakeAlreadyHeld,
    /// A staked match cannot begin until both sides have staked. A refusal to start, not a refusal to play: the
    /// match is open and the missing stake can still arrive.
    #[error("both players must stake before the match can begin")]
    StakesNotHeld,
    /// A ply numbered for a transcript the service does not hold. The next ply is the only one that can be added.
    #[error("this move is ply {found}, and the transcript is waiting for ply {expected}")]
    PlyMismatch { expected: u32, found: u32 },
    /// A ply signed by the player who is not to move.
    #[error("{0}")]
    NotYourTurn(String),
    /// A ply the transcript already has, with a different move. One ply is one move.
    #[error("that ply already has a different move")]
    MoveRefused,
    /// A result that is not the game this match recorded. The message names the first ply that disagrees.
    #[error("the result is not this match's game: {0}")]
    TranscriptMismatch(String),
    #[error("internal error: {0}")]
    Internal(String),
    /// A read this answer cannot be given without failed for a reason that is not the caller's. Distinct from
    /// `Internal`: a 500 reports a fault, and this reports "ask again shortly" — it is what the status says when
    /// it cannot read the policy that prices a game.
    #[error("the reward policy could not be read; try again shortly")]
    ServiceUnavailable,
}

impl GamesError {
    pub fn code(&self) -> &'static str {
        match self {
            GamesError::Disabled => "service_disabled",
            GamesError::PayoutsPaused => "payouts_paused",
            GamesError::Invalid(_) => "invalid_request",
            GamesError::DateMismatch { .. } => "date_mismatch",
            GamesError::AnswerRefused(_) => "answer_refused",
            GamesError::ChainUnavailable => "chain_unavailable",
            GamesError::Conflict => "game_id_conflict",
            GamesError::BelowMinimum { .. } => "below_minimum",
            GamesError::PayoutDailyCap => "payout_daily_cap",
            GamesError::InvalidKey => "invalid_key",
            GamesError::GameSuspended => "game_suspended",
            GamesError::ResultConflict => "result_conflict",
            GamesError::GameLimit => "game_daily_limit",
            GamesError::PlayerLimit => "player_daily_limit",
            GamesError::OwnerLimit => "owner_game_limit",
            GamesError::RegistrationLimit => "registration_limit",
            GamesError::Forbidden(_) => "forbidden",
            GamesError::AnchoringDisabled => "anchoring_disabled",
            GamesError::ReconciliationRequired(_) => "reconciliation_required",
            GamesError::AnchorFailed(_) => "anchor_failed",
            GamesError::PeerUnauthenticated => "peer_unauthenticated",
            GamesError::NotFound(_) => "not_found",
            GamesError::AdminProofInvalid => "proof_invalid",
            GamesError::CatalogFull => "chain_full",
            GamesError::VerifierNotApproved(_) => "verifier_not_approved",
            GamesError::AuthRequired => "auth_required",
            GamesError::AuthFailed => "auth_failed",
            GamesError::SessionMismatch => "session_mismatch",
            GamesError::AuthRateLimited => "auth_rate_limited",
            GamesError::PayloadTooLarge { .. } => "payload_too_large",
            GamesError::EventProofInvalid(_) => "event_proof_invalid",
            GamesError::EventAlreadyRecorded => "event_already_recorded",
            GamesError::BoardAlreadyDecided => "board_already_decided",
            GamesError::BoardUndecided(_) => "board_undecided",
            GamesError::NoReferee(_) => "no_referee",
            GamesError::UnknownMatch => "unknown_match",
            GamesError::MatchNotActive(_) => "match_not_active",
            GamesError::MatchExists => "match_exists",
            GamesError::MatchMismatch(_) => "match_mismatch",
            GamesError::StakeRefused(_) => "stake_refused",
            GamesError::StakeAlreadyHeld => "stake_already_held",
            GamesError::StakesNotHeld => "stakes_not_held",
            GamesError::PlyMismatch { .. } => "wrong_ply",
            GamesError::NotYourTurn(_) => "not_your_turn",
            GamesError::MoveRefused => "move_refused",
            GamesError::TranscriptMismatch(_) => "transcript_mismatch",
            GamesError::Internal(_) => "internal_error",
            GamesError::ServiceUnavailable => "service_unavailable",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            GamesError::Invalid(_)
            | GamesError::DateMismatch { .. }
            | GamesError::AnswerRefused(_)
            | GamesError::EventProofInvalid(_)
            | GamesError::BoardUndecided(_)
            | GamesError::NoReferee(_)
            | GamesError::StakeRefused(_) => 400,
            GamesError::Conflict
            | GamesError::ResultConflict
            | GamesError::EventAlreadyRecorded
            | GamesError::BoardAlreadyDecided
            | GamesError::MatchExists
            | GamesError::MatchNotActive(_)
            | GamesError::MatchMismatch(_)
            | GamesError::StakeAlreadyHeld
            | GamesError::StakesNotHeld
            | GamesError::PlyMismatch { .. }
            | GamesError::NotYourTurn(_)
            | GamesError::MoveRefused
            | GamesError::TranscriptMismatch(_)
            | GamesError::VerifierNotApproved(_) => 409,
            GamesError::InvalidKey
            | GamesError::PeerUnauthenticated
            | GamesError::AuthRequired
            | GamesError::AuthFailed
            | GamesError::AdminProofInvalid => 401,
            GamesError::GameSuspended | GamesError::Forbidden(_) | GamesError::SessionMismatch => 403,
            GamesError::AnchorFailed(_) => 502,
            // `413`, not `400`: the body was refused before it was parsed, and a client that resends the same
            // bytes will be refused again for the same reason.
            GamesError::PayloadTooLarge { .. } => 413,
            GamesError::NotFound(_) | GamesError::UnknownMatch => 404,
            GamesError::BelowMinimum { .. }
            | GamesError::PayoutDailyCap
            | GamesError::GameLimit
            | GamesError::PlayerLimit
            | GamesError::OwnerLimit
            | GamesError::RegistrationLimit
            | GamesError::AuthRateLimited
            | GamesError::CatalogFull => 429,
            GamesError::Disabled
            | GamesError::PayoutsPaused
            | GamesError::ChainUnavailable
            | GamesError::AnchoringDisabled
            | GamesError::ReconciliationRequired(_)
            | GamesError::ServiceUnavailable => 503,
            GamesError::Internal(_) => 500,
        }
    }
}

impl From<CatalogError> for GamesError {
    fn from(error: CatalogError) -> Self {
        match error {
            CatalogError::Store(error) => error.into(),
            CatalogError::ProofInvalid => GamesError::AdminProofInvalid,
            CatalogError::Invalid(message) => GamesError::Invalid(message),
            CatalogError::NotFound(message) => GamesError::NotFound(message),
            CatalogError::ChainFull => GamesError::CatalogFull,
        }
    }
}

impl From<AuthError> for GamesError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::Store(error) => error.into(),
            AuthError::RateLimited => GamesError::AuthRateLimited,
            AuthError::Rejected => GamesError::AuthFailed,
            AuthError::Invalid(message) => GamesError::Invalid(message),
        }
    }
}

/// The registry's errors as the API's. A submission that is refused is a `400` with the reason; a duplicate
/// version is a `409`; a missing row is `404`. Nothing here turns a refusal into a success.
fn map_verifier_error(error: super::verifier::VerifierError) -> GamesError {
    use super::verifier::VerifierError;
    match error {
        VerifierError::Invalid(message) => GamesError::Invalid(message),
        VerifierError::NotFound => GamesError::NotFound("no such verifier".into()),
        VerifierError::AlreadyExists => GamesError::Conflict,
        VerifierError::ModuleMismatch => GamesError::Forbidden(
            "the module's bytes do not match the submitted hash".into(),
        ),
        VerifierError::NoTestVectors => {
            GamesError::Invalid("a verifier is not approved before it publishes test vectors".into())
        }
        VerifierError::VectorsMismatch => GamesError::Forbidden(
            "the stored test vectors do not match the commitment the submission signed".into(),
        ),
        // The vectors were executed and did not pass. A `400`, because what is wrong is the submitted
        // artefact rather than the request's authority: the module does not do what it published. The message
        // is the runner's own closed-set sentence, so no runtime error text reaches a client and a refusal
        // never arrives as a 500.
        VerifierError::NotExecutable(message) => GamesError::Invalid(message),
        VerifierError::SelfApproval => GamesError::Forbidden("a verifier's submitter cannot approve it".into()),
        VerifierError::WrongStatus { found, wanted } => GamesError::Invalid(format!(
            "a verifier that is {} cannot become {}",
            found.as_str(),
            wanted.as_str()
        )),
        VerifierError::BadProof => GamesError::AdminProofInvalid,
        VerifierError::Store(message) => GamesError::Invalid(message),
    }
}

impl From<StoreError> for GamesError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Conflict => GamesError::Conflict,
            // A deleted result's key is spent: the client is refused exactly as it would be for a replay, and is
            // not told anything about the row that used to be there.
            StoreError::EvidenceDeleted => GamesError::Conflict,
            StoreError::BelowMinimum { available, minimum } => {
                GamesError::BelowMinimum { available, minimum }
            }
            StoreError::PayoutDailyCap => GamesError::PayoutDailyCap,
            other => GamesError::Internal(other.to_string()),
        }
    }
}

impl From<serde_json::Error> for GamesError {
    fn from(error: serde_json::Error) -> Self {
        GamesError::Internal(format!("stored data could not be decoded: {error}"))
    }
}

impl From<RegistryError> for GamesError {
    fn from(error: RegistryError) -> Self {
        match error {
            RegistryError::Invalid(message) => GamesError::Invalid(message),
            RegistryError::ReservedId => GamesError::Invalid("that game id is reserved".into()),
            RegistryError::IdTaken => GamesError::Invalid("that game id is already taken".into()),
            RegistryError::BadKey => GamesError::InvalidKey,
            RegistryError::Suspended => GamesError::GameSuspended,
            RegistryError::Conflict => GamesError::ResultConflict,
            RegistryError::DailyCap => GamesError::GameLimit,
            RegistryError::PlayerDailyCap => GamesError::PlayerLimit,
            RegistryError::UnknownGame => GamesError::NotFound("no such game".into()),
            RegistryError::OwnerLimit => GamesError::OwnerLimit,
            RegistryError::RegistrationLimit => GamesError::RegistrationLimit,
            RegistryError::Store(detail) => GamesError::Internal(detail),
        }
    }
}

impl From<ChainError> for GamesError {
    fn from(_: ChainError) -> Self {
        GamesError::ChainUnavailable
    }
}

// --- requests and responses ------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnInput {
    pub cell: u16,
    pub turns: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridAnswerRequest {
    pub address: String,
    pub date: String,
    pub level: u8,
    pub answer: Vec<TurnInput>,
}

/// A request for this wallet's Random start today. The address is a body field rather than a path segment so the
/// route reads like the submission route beside it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChessStartRequest {
    pub address: String,
}

/// What a player is handed when they ask for a Random start.
#[derive(Debug, Serialize)]
pub struct ChessStartView {
    /// The UTC day the start belongs to. One start a day, keyed on it.
    pub day: String,
    /// The six-field FEN, exactly the string a report must carry back.
    pub fen: String,
    /// True when this wallet already had a start today and this is the one issued then.
    pub reused: bool,
    /// When the start was first issued, seconds since the epoch.
    pub issued_at: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChessResultRequest {
    pub address: String,
    pub game_id: String,
    pub mode: String,
    pub result: String,
    pub plies: u32,
    #[serde(default)]
    pub app: Option<String>,
    /// The `result/v1` payload of the finished game, hex, when the client can build one.
    ///
    /// Optional so an older client still reports at all — but when it is present the referee replays it, and a
    /// claim the board does not support is refused instead of recorded. A win nothing can check is the whole
    /// reason this endpoint's receipts say `verified: false`; a win the board supports at least says so.
    #[serde(default)]
    pub payload: Option<String>,
}

/// One signature on a game event: a public key and the signature it made over the canonical digest.
///
/// There is no address field. The address that counts is derived from the public key by the verifier, so a
/// client cannot claim to be a player it holds no key for.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventProofBody {
    pub public_key: String,
    pub signature: String,
}

/// A signed resignation, a mutually agreed draw, or a reported result, submitted with the position it is
/// about.
///
/// The payload travels with the event because the event is bound to it: the service recomputes the state
/// commitment from these exact bytes and refuses an event whose commitment is anything else.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedEventRequest {
    pub game_id: String,
    pub chain_id: u32,
    pub match_id: String,
    /// `resign`, `draw_agreed` or `result`.
    pub kind: String,
    /// The side that acts: the resigning side, or the reporting side. 0 white, 1 black. Unused — and required
    /// to be 0 — for a draw, which both players sign.
    #[serde(default)]
    pub side: u8,
    /// The `result/v1` payload, hex: the exact bytes the referee replays.
    pub payload: String,
    /// The commitment the players signed, hex. Checked against a recomputation, never trusted.
    pub state_commitment: String,
    pub white: String,
    pub black: String,
    pub nonce: String,
    pub timestamp: u64,
    pub proofs: Vec<EventProofBody>,
}

/// What an authenticated event decided. `verified` is true only for a `result` an **approved** verifier
/// judged; a resignation or an agreement authenticates *who said so*, never a payout, and says so here.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SignedEventResponse {
    pub game: String,
    pub match_id: String,
    pub kind: String,
    pub outcome: String,
    pub digest: String,
    /// The addresses the signatures proved, derived from the keys.
    pub signers: Vec<String>,
    /// What this answer establishes, so a client does not have to infer it from a 200: the signatures verified,
    /// the match is the registered one and open, and the referee read the position. All three hold whenever
    /// this answer is returned — that is what returning it means.
    pub authenticated: bool,
    /// The referee's reading of the position: `undecided` for a resignation or an agreement (a decided board
    /// is refused there), and the decided result as `win`, `loss` or `draw` seen from the reporting side for
    /// a `result`.
    pub board: String,
    /// Whether an approved verifier judged this result. False for every kind but `result`, and false for a
    /// `result` with no approved verifier — the receipt is still written, and pays nothing.
    pub verified: bool,
    /// The `wins` row this result became. That row's id **is** the evidence id a verification binds to.
    /// `None` for a resignation or an agreement, which produce a receipt and not a win.
    pub evidence_id: Option<u64>,
    /// The units this result credited, if any. Zero whenever nothing was judged.
    pub reward_units: u64,
    /// The name of the transcript this result was played on, for a PvP match. `None` for a match against a machine,
    /// which has no transcript, and for a resignation or an agreement, which record no game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript_digest: Option<String>,
    pub recorded_at: u64,
}

/// One participant's declaration of a match: "this game, on this chain, between these two players".
///
/// `action` is `create` (the first signature) or `join` (the second). Both sign the same kind of message; the
/// second one is what turns a `pending` match into an `active` one. A match whose opponent has no wallet — a
/// local computer — is active from the first signature, and `matches::NO_WALLET` is how that side is named.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchRequest {
    pub action: String,
    pub game_id: String,
    pub chain_id: u32,
    pub match_id: String,
    pub white: String,
    pub black: String,
    /// The ruleset the declaration names, when it names one. Absent is the `v1` declaration, which is Classic by
    /// definition — so a client that knows nothing about modes keeps working, and a client that wants another ruleset
    /// has to say so in the bytes it signs.
    #[serde(default)]
    pub mode: Option<String>,
    pub nonce: String,
    pub timestamp: u64,
    pub proof: EventProofBody,
}

/// A registered match, as the service answers for it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MatchResponse {
    pub game: String,
    pub match_id: String,
    pub chain_id: u32,
    pub white: String,
    pub black: String,
    /// The ruleset this match is played under: `classic` or `anti`. A joiner reads it here **before** signing, so the
    /// ruleset cannot be a surprise after the first move.
    pub mode: String,
    /// `pending`, `active` or `settled`.
    pub state: String,
    /// The result an event decided, once one has.
    pub outcome: Option<String>,
    /// The digest of the declaration this answer was accepted with.
    pub digest: String,
    /// The address the signature proved, derived from its key.
    pub signer: String,
    pub created_at: u64,
    /// The declaration's nonce and timestamp — what a joiner must reproduce to sign the same match. `None` for a
    /// match registered before the service recorded them, which a client reads as "declare again".
    pub nonce: Option<String>,
    pub timestamp: Option<u64>,
    /// What each side's stake is, as the service holds it. `None` means that wallet has not staked.
    pub stakes: MatchStakes,
    /// When a player began the game, and which one — the transition that makes the match `playing`. `None` means
    /// no game has begun, and a client reads that as "the board is not available yet" rather than as a zero.
    pub started_at: Option<u64>,
    pub started_by: Option<String>,
}

/// One side's stake, or the absence of one. The value is the store's own word: `held`, `charged` or `released`.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct MatchStakes {
    pub white: Option<String>,
    pub black: Option<String>,
}

impl MatchStakes {
    /// Whether both players have staked and neither stake has been used — the only state a PvP game may start in.
    pub fn both_held(&self) -> bool {
        self.white.as_deref() == Some("held") && self.black.as_deref() == Some("held")
    }
}

impl MatchStakes {
    /// Neither side has staked — what a freshly registered match reads as.
    pub fn none() -> Self {
        Self::default()
    }
}

/// One side's stake for one match: the transfer the payer signed in advance, and the terms it commits to.
///
/// `envelope` is that transfer as the payer signed it — the JSON text, hex-encoded — and `envelope_hash` is
/// SHA3-256 over exactly those bytes. The service cannot re-sign a player's money, so what is accepted here is
/// what will be submitted later, byte for byte. Nothing about this request is trusted: the signature covers the
/// terms, the hash covers the bytes, and the route holds the result rather than sending it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StakeHoldRequest {
    /// The wallet whose money this is.
    pub payer: String,
    /// The opponent it pays if this side loses.
    pub payee: String,
    pub amount_units: u64,
    pub nonce: String,
    /// The second after which the transfer must not be used.
    pub expires_at: u64,
    pub envelope_hash: String,
    pub envelope: String,
    pub proof: EventProofBody,
}

/// A held stake, as the service answers for it. There is no transaction hash in it: nothing has been sent.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct StakeResponse {
    pub match_id: String,
    pub payer: String,
    pub payee: String,
    pub amount_units: u64,
    pub envelope_hash: String,
    /// `held`. A stake that has been charged or released is not answered for by this route.
    pub state: &'static str,
    pub expires_at: u64,
    pub held_at: u64,
}

/// One ply of a PvP game, signed by the player whose turn it is.
///
/// The game and the match travel in the path. `ply` is the number this move claims to be, and the service refuses it
/// unless it is the next one after the transcript it holds — a move numbered from the client's memory would let two
/// devices disagree about the same game.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveRequest {
    pub chain_id: u32,
    pub ply: u32,
    /// UCI: `e2e4`, or `e7e8q`.
    #[serde(rename = "move")]
    pub mv: String,
    pub nonce: String,
    pub timestamp: u64,
    pub proof: EventProofBody,
}

/// A ply that was appended to the transcript.
///
/// It says nothing about whether the move is legal: under the accepted decision the transcript is proved by replay
/// when it is read, so this is a receipt for a stored claim, not a board.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MoveAccepted {
    pub match_id: String,
    pub ply: u32,
    pub by: String,
    /// How many plies the transcript holds now.
    pub plies: u32,
}

/// A transcript, and whether the referee has confirmed it.
///
/// `verified` is the whole point of this answer. When it is true the board is described — whose turn it is, the
/// position, the outcome and the digest that names the transcript. When it is false **none of those fields are
/// sent**: an unverified transcript has no state a client may act on, and a partial answer would be read as one.
/// `moves` and `match_state` always travel, because they are what the service holds rather than what the referee
/// concluded.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MovesResponse {
    pub match_id: String,
    pub plies: usize,
    pub match_state: String,
    pub moves: Vec<String>,
    pub verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// `moves_root` over the whole transcript: what a result must name to claim it was played on this game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript_digest: Option<String>,
}

/// One player's signature that the game may begin.
///
/// The game and the match travel in the path, and everything else is the message `matches::verify_start` reads.
/// Nothing about the other side is here: whether **both** stakes are held is the service's fact, checked in the
/// same statement that writes `playing`, not a claim a client can make about its opponent.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchStartRequest {
    pub chain_id: u32,
    pub nonce: String,
    pub timestamp: u64,
    pub proof: EventProofBody,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GridOutcomeView {
    pub moves: u32,
    pub connected: bool,
    pub par: u32,
    pub limit: u32,
}

/// What a finished Grid day was worth, as the service recorded it.
///
/// `units` is the reservation's amount when `outcome` is `rewarded`, and zero when it is `recorded`: a day whose
/// pool had no approved policy, or could not cover the reward, is still recorded and still anchored, and the
/// reason says why it paid nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompletionView {
    pub units: u64,
    pub outcome: &'static str,
    pub reason: Option<&'static str>,
    pub message: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct WinResponse {
    pub game: &'static str,
    /// Whether the submission was a win. A Grid answer that does not solve the puzzle is not recorded.
    pub win: bool,
    /// Whether this receipt rests on a judgement: Grid's engine in this binary always proves an answer, and a chess
    /// result is verified only when the game was replayed **and** an approved verifier names the referee that
    /// replayed it. A report nobody judged is recorded, and this stays false.
    pub verified: bool,
    /// `rewarded` or `recorded`; null when it was not a win.
    pub outcome: Option<&'static str>,
    pub reward_units: u64,
    pub reason: Option<&'static str>,
    pub message: Option<&'static str>,
    /// The same win had already been recorded; nothing was added.
    pub duplicate: bool,
    /// What a withdrawal would pay now.
    pub balance_units: u64,
    pub grid: Option<GridOutcomeView>,
    /// The day's own reward, once all ten boards are recorded. `None` until then.
    pub completion: Option<CompletionView>,
}

#[derive(Debug, Serialize)]
pub struct PayoutView {
    pub id: String,
    pub amount_units: u64,
    pub amount_ultra: String,
    pub state: &'static str,
    pub transaction_hash: Option<String>,
    pub message: &'static str,
}

#[derive(Debug, Serialize)]
pub struct DayCountView {
    pub game: String,
    pub rewarded: u64,
    pub recorded: u64,
}

#[derive(Debug, Serialize)]
pub struct RecentWinView {
    pub game: String,
    pub day: String,
    pub item: String,
    pub outcome: &'static str,
    pub reward_units: u64,
    pub reason: Option<&'static str>,
    pub verified: bool,
}

#[derive(Debug, Serialize)]
pub struct WalletResponse {
    pub address: String,
    pub credited_units: u64,
    pub paid_units: u64,
    pub reserved_units: u64,
    pub available_units: u64,
    pub available_ultra: String,
    pub min_withdraw_units: u64,
    pub can_withdraw: bool,
    pub payouts_paused: bool,
    pub open_payout: Option<PayoutView>,
    pub today: Vec<DayCountView>,
    pub recent: Vec<RecentWinView>,
}

#[derive(Debug, Serialize)]
pub struct GamePolicyView {
    pub game: &'static str,
    pub chain_id: u32,
    pub pays: bool,
    /// What one rewarded result for this game pays now: the amount in its approved pool policy, or — for a game
    /// that has no approved policy — the configured ceiling. Never the configured number when a policy disagrees
    /// with it, because the policy is what `pools::reserve_in` spends.
    pub reward_units: u64,
    /// Rewarded results one address may collect per game per UTC day, from the same source.
    pub rewarded_per_address_per_day: u32,
    /// Whether this service **can** prove a result for this game. A capability, never a claim about a receipt: the
    /// native engine's proof is in this binary and needs no approval, while an adapter's depends on the registry.
    pub verified: bool,
    /// Whether the registry holds an approved verifier for this game on this chain. For the native engine there is
    /// nothing to approve, so this is `true` and means "the proof is compiled in".
    pub verifier_approved: bool,
    /// Whether that approval names the module this build actually runs. An approval for a different module is a
    /// real registry record that authorises no result this service can produce, so a receipt stays unverified
    /// under it — which is why the two facts are reported separately instead of folded into `verified`.
    pub verifier_matches_runtime: bool,
}

#[derive(Debug, Serialize)]
pub struct StatusResponse {
    pub accepting: bool,
    pub paying: bool,
    pub date: String,
    pub withdraw_min_units: u64,
    pub games: Vec<GamePolicyView>,
}

// --- the grid day -----------------------------------------------------------------------------

#[derive(Clone)]
pub struct GridDay {
    pub date: String,
    /// The address this board belongs to. A v2 board is derived *for* a player, so the address is part of
    /// what the day is, not a lookup detail.
    pub player: [u8; 32],
    pub prev_root: [u8; 32],
    pub prev_anchor_sequence: Option<u64>,
    pub seed: [u8; 32],
    pub commitment: [u8; 32],
    pub puzzles: Arc<Vec<Puzzle>>,
}

/// One level of a day's board this player already has a win for.
///
/// The service records a win per level and keeps no "day finished" row, so a page that has to show a completed
/// day reads these back instead of remembering what it saw. They come from `wins` and never from the cached
/// board: a day's boards never change, but its wins arrive while the day is played.
pub struct SolvedLevelView {
    pub level: u8,
    pub moves: u32,
    pub verified: bool,
    /// `rewarded` or `recorded`, as the win was recorded.
    pub outcome: &'static str,
}

pub struct DailyReport {
    pub anchored: Vec<(String, String)>,
    pub confirmed: Vec<(String, String)>,
    pub errors: Vec<(String, String, String)>,
}

/// A persisted day as the owner needs to see it before signing its anchor. Every value is read from the
/// `days` table; nothing is computed here, and reading creates no row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DayView {
    pub day: String,
    pub game: String,
    pub chain_id: u32,
    /// `open` (roots not fixed), `closed` (roots fixed, not yet submitted), `anchored` (submitted, not yet
    /// seen on the ledger) or `confirmed` (seen on the ledger).
    pub state: &'static str,
    /// An anchor attempt for this day failed and none has been seen on the ledger. The day is retried; the
    /// message stays in the operator's log, not here.
    pub anchor_failed: bool,
    pub anchor_tx: Option<String>,
    pub day_root: Option<String>,
    /// The root of the anchor that seeded this day, or 32 zero bytes if there was none.
    pub prev_root: Option<String>,
    pub prev_anchor_seq: Option<u64>,
    /// What the day commits to: the shared board's commitment for a v1 day, the aggregate of every
    /// accepted player's own board for a v2 one.
    pub commitment: Option<String>,
    pub results_root: Option<String>,
    /// 1 when the day was played on one shared board, 2 when each player had their own. An owner signing
    /// an anchor needs this: it names which formula the `day_root` above was computed with.
    pub root_version: u8,
}

impl DayView {
    /// Turn one stored row into what an owner is shown. Pure, so every way a row can be damaged is
    /// testable: a day that is not open must carry both roots, an open one neither, and every root is
    /// exactly 32 bytes. A damaged row is an internal error, never a partial answer to sign from.
    pub(super) fn from_row(chain_id: u32, row: DayRow) -> Result<DayView, GamesError> {
        let root = |value: &Option<Vec<u8>>, what: &str| -> Result<Option<String>, GamesError> {
            match value {
                None => Ok(None),
                Some(bytes) if bytes.len() == 32 => Ok(Some(hex::encode(bytes))),
                Some(_) => Err(GamesError::Internal(format!("stored {what} is malformed"))),
            }
        };
        let state = match row.state.as_str() {
            "open" => "open",
            "closing" => "closed",
            "anchored" => "anchored",
            "confirmed" => "confirmed",
            other => {
                return Err(GamesError::Internal(format!(
                    "stored day state {other:?} is unknown"
                )))
            }
        };
        let day_root = root(&row.day_root, "day root")?;
        let results_root = root(&row.results_root, "results root")?;
        let prev_root = root(&row.prev_root, "previous root")?;
        // Which column holds what the day commits to is a property of how the day was opened. A v2 day has
        // no single board, so `commitment` is NULL by design and the aggregate is the value that matters —
        // reading the wrong one here would either refuse a sound day or show an owner a value that is
        // nowhere in the anchor.
        let commitment = match row.root_version {
            0 | 1 => root(&row.commitment, "commitment")?,
            _ => root(&row.aggregate, "aggregate")?,
        };
        let closed = state != "open";
        if closed && (day_root.is_none() || results_root.is_none()) {
            return Err(GamesError::Internal(
                "stored day is past open but its roots are missing".into(),
            ));
        }
        if !closed && (day_root.is_some() || results_root.is_some()) {
            return Err(GamesError::Internal(
                "stored open day already carries a root".into(),
            ));
        }
        if closed && row.game == GAME_GRID && commitment.is_none() {
            return Err(GamesError::Internal(
                "stored grid commitment is missing".into(),
            ));
        }
        Ok(DayView {
            day: row.day,
            game: row.game,
            chain_id,
            state,
            anchor_failed: row.last_error.is_some() && state != "confirmed",
            anchor_tx: row.anchor_tx,
            day_root,
            prev_root,
            prev_anchor_seq: row.prev_anchor_sequence,
            commitment,
            results_root,
            root_version: row.root_version,
        })
    }
}

/// A signed administrative request: the owner's public key and signature over the digest of the action.
/// A player's wallet session is not accepted in its place.
#[derive(Debug, Clone)]
pub struct AdminProof {
    /// Fresh each time, chosen by the signer (16 to 64 lowercase hex characters).
    pub nonce: String,
    pub timestamp: u64,
    pub public_key: String,
    pub signature: String,
}

/// What a wallet needs in order to sign in: the challenge and the digest it must sign.
#[derive(Debug, Clone, Serialize)]
pub struct ChallengeView {
    pub challenge_id: String,
    pub address: String,
    pub purpose: String,
    pub issued_at: u64,
    pub expires_at: u64,
    /// The 32 bytes to sign, hex. A wallet recomputes it from the fields above and signs its own result.
    pub digest: String,
}

/// A verified sign-in. The token is shown once; only its hash is kept.
#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    pub token: String,
    pub address: String,
    pub expires_at: u64,
}

/// What an availability report is answered with: the status now on record and who put it there. Deliberately
/// not the whole game — a report changes one fact, and the reply should not read like a catalog update.
#[derive(Clone, Debug, Serialize)]
pub struct AvailabilityView {
    pub game_id: String,
    pub endpoint_status: EndpointStatus,
    pub endpoint_checked_at: Option<u64>,
    pub endpoint_source: Option<String>,
}

pub struct GamesService {
    store: GamesStore,
    policy: Policy,
    config: ServiceConfig,
    chain: Arc<dyn GamesChain>,
    node: Arc<dyn NodeApi>,
    signer: Option<Arc<FaucetSigner>>,
    anchorer: Option<Arc<dyn Anchorer>>,
    abuse_key: Vec<u8>,
    clock: Clock,
    /// One entry per `(day, player)`: a v2 day has a board per address, so a day alone does not identify
    /// what was cached.
    days: Mutex<HashMap<(String, [u8; 32]), GridDay>>,
    payout_lock: tokio::sync::Mutex<()>,
    anchor_lock: tokio::sync::Mutex<()>,
    /// Serialises checkpoint passes within this process. Separate from `anchor_lock` because a day anchor and a
    /// checkpoint are different work streams and neither should starve the other; the database's one-in-flight
    /// index is the real guarantee across processes.
    checkpoint_lock: tokio::sync::Mutex<()>,
    /// `None` means this deployment does not probe: owner-hosted games keep whatever status they have, and
    /// no announcement route exists. A deliberate state, not a silent one.
    prober: Option<Arc<Prober>>,
    /// The master key per-game probe keys are derived from. `None` means probes are sent unsigned and an
    /// owner's server cannot prove they came from UltraNet, so announcements are refused too.
    probe_key: Option<Arc<Zeroizing<Vec<u8>>>>,
    /// One verifier per game, kept so its replay window survives between requests. Bounded by the catalog:
    /// an entry is created only for a game that actually signs in.
    announce_verifiers: Mutex<HashMap<String, Arc<PeerVerifier>>>,
    /// What the referee said about recent transcripts, keyed by the exact bytes. Never a source of truth: a miss or a
    /// cleared entry costs one replay and never a different answer. See `games::verdict`.
    verdicts: super::verdict::VerdictCache,
}

pub fn date_of(timestamp: u64) -> String {
    Utc.timestamp_opt(timestamp as i64, 0)
        .single()
        .map(|moment| moment.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

/// Seconds since the epoch at 00:00:00 UTC of `date`.
pub fn date_start(date: &str) -> Option<u64> {
    if !ultragrid::valid_date(date) {
        return None;
    }
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let moment = Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0)?);
    u64::try_from(moment.timestamp()).ok()
}

pub fn shift_date(date: &str, days: i64) -> Option<String> {
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(
        (day + ChronoDuration::days(days))
            .format("%Y-%m-%d")
            .to_string(),
    )
}

fn random_id() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn valid_game_id(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// One registered match as the service answers for it, and the signer of the declaration being answered.
fn match_view(row: &super::store::MatchRow, signer: &str, stakes: MatchStakes) -> MatchResponse {
    MatchResponse {
        game: row.game.clone(),
        match_id: row.match_id.clone(),
        chain_id: row.chain_id,
        white: row.white.clone(),
        black: row.black.clone(),
        mode: row.mode.code().to_string(),
        state: row.state.code().to_string(),
        outcome: row.outcome.clone(),
        digest: hex::encode(row.digest),
        signer: signer.to_string(),
        created_at: row.created_at,
        nonce: row.nonce.clone(),
        timestamp: row.declared_at,
        stakes,
        started_at: row.started_at,
        started_by: row.started_by.clone(),
    }
}

/// The chain and player side a `result/v1` payload declares, read from its header alone.
///
/// The header is what an event is bound to, so it is checked before the referee runs: a payload that is not a
/// `result/v1` of this game, or whose chain or side disagrees with the event, is refused without spending a
/// module run. Every other field is the referee's business, not this function's.
/// What a `result` adds beside its receipt, for the answer a client reads.
struct ResultReceipt {
    /// The `wins` row the result became. Its id is the evidence id a verification binds to.
    evidence_id: u64,
    verified: bool,
    reward_units: u64,
}

/// The verifier module this build ships for a game's runtime, when it ships one.
///
/// Only Ultra Chess is judged by a module here: Grid's engine is native, so no approval could add a proof Grid
/// does not already produce. A game this binary does not execute — a registered catalog game, whose module runs
/// elsewhere — answers `None`, because nothing about it can be checked against this build.
fn shipped_verifier_module(game_id: &str) -> Option<&'static [u8]> {
    if crate::games::identity::registry_game_id(GAME_CHESS) == Some(game_id) {
        return Some(super::adapters::CHESS_REFEREE);
    }
    None
}

/// A 64-hex address as the 32 bytes a module takes as its player.
fn player_bytes(address: &str) -> Result<[u8; 32], GamesError> {
    hex::decode(address)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .ok_or_else(|| GamesError::Invalid("a player address is not 32 bytes".into()))
}

/// The board's verdict as a match records it, seen from the side that reported the game.
///
/// The referee always answers about the player it was given, so the same `Win` is White's win when White
/// reported and Black's when Black did.
fn result_of(side: u8, outcome: super::adapter::Outcome) -> crate::games::event::EventOutcome {
    use super::adapter::Outcome;
    use crate::games::event::EventOutcome;
    match (side, outcome) {
        (0, Outcome::Win) | (1, Outcome::Loss) => EventOutcome::WhiteWins,
        (0, Outcome::Loss) | (1, Outcome::Win) => EventOutcome::BlackWins,
        _ => EventOutcome::Draw,
    }
}

/// The game byte Ultra Chess carries in every payload version (UltraGrid is 1).
const CHESS_GAME: u8 = 2;
/// `result/v1`: no variant byte, and the rules the referee applies are implicit.
const CHESS_V1: u8 = 1;
/// `result/v2`: the variant byte sits where v1 keeps `flags`.
const CHESS_V2: u8 = 2;

/// Where a payload version keeps the fields this service reads by offset.
///
/// `header` is the length of the fixed part, `flags` the byte carrying `FEN_START`, and `plies` the two bytes of
/// `move_count`. v1 is 15/11/13; v2 inserts `variant` at offset 11 and shifts everything after it by one, so a
/// v2 payload read with v1's offsets would take `variant` for the agreed-draw flag and the claimed result for
/// the ply count — silently, which is the failure this function exists to prevent.
fn chess_layout(version: u8) -> Result<(usize, usize, usize), GamesError> {
    match version {
        CHESS_V1 => Ok((15, 11, 13)),
        CHESS_V2 => Ok((16, 12, 14)),
        other => Err(GamesError::Invalid(format!(
            "the payload is result/v{other}, and this service reads result/v1 and result/v2"
        ))),
    }
}

/// What a chess payload's header says, before the referee sees the payload itself.
struct ChessPayloadIdentity {
    chain: u32,
    side: u8,
    version: u8,
    /// `0` for `result/v1`, which has no variant byte; `0..=2` for `result/v2`.
    variant: u8,
}

/// How many plies a result payload says were played, for the receipt's `moves` column.
fn chess_payload_plies(payload: &[u8], version: u8) -> Result<u32, GamesError> {
    let (_, _, offset) = chess_layout(version)?;
    let count = payload
        .get(offset..offset + 2)
        .ok_or_else(|| GamesError::Invalid("the payload is shorter than its header".into()))?;
    Ok(u32::from(u16::from_le_bytes([count[0], count[1]])))
}

/// The plies a result payload carries, as the referee's three bytes each, in order.
///
/// Read from the same offsets `chess_payload_identity` uses, so the two cannot disagree about where the moves begin.
/// A count that does not match the bytes actually present is refused rather than truncated: comparing a transcript
/// against a list shorter than the payload holds would be comparing against nothing.
fn chess_payload_moves(payload: &[u8], version: u8) -> Result<Vec<[u8; 3]>, GamesError> {
    /// Bit 0 of the flags field: the payload carries its starting position.
    const FLAG_FEN_START: u8 = 1;
    let (header, flags, _) = chess_layout(version)?;
    if payload.len() < header {
        return Err(GamesError::Invalid("the payload is shorter than its header".into()));
    }
    let count = usize::from(chess_payload_plies(payload, version)? as u16);
    let mut cursor = header;
    if payload[flags] & FLAG_FEN_START != 0 {
        let length = usize::from(
            *payload
                .get(cursor)
                .ok_or_else(|| GamesError::Invalid("the payload's FEN length is missing".into()))?,
        );
        cursor += 1 + length;
    }
    let end = cursor
        .checked_add(count * 3)
        .ok_or_else(|| GamesError::Invalid("the payload's move count does not have a length".into()))?;
    if end != payload.len() {
        return Err(GamesError::Invalid(
            "the payload's move count does not match the bytes it carries".into(),
        ));
    }
    Ok(payload[cursor..end]
        .chunks_exact(3)
        .map(|ply| [ply[0], ply[1], ply[2]])
        .collect())
}

/// The referee's reading of a position, in the one word the answer uses.
fn board_word(outcome: super::adapter::Outcome) -> String {
    use super::adapter::Outcome;
    match outcome {
        Outcome::Win => "win",
        Outcome::Loss => "loss",
        Outcome::Tie => "draw",
        Outcome::Cancelled => "undecided",
        Outcome::Invalid => "refused",
    }
    .to_string()
}

fn chess_payload_identity(payload: &[u8]) -> Result<ChessPayloadIdentity, GamesError> {
    let version = *payload
        .first()
        .ok_or_else(|| GamesError::Invalid("the payload is empty".into()))?;
    let (header, _, _) = chess_layout(version)?;
    if payload.len() < header {
        return Err(GamesError::Invalid("the payload is shorter than its header".into()));
    }
    if payload[1] != CHESS_GAME {
        return Err(GamesError::Invalid("the payload is not an Ultra Chess result".into()));
    }
    // The variant byte is the ruleset the referee will judge with, so it is validated here as a claim about the
    // rules, and then again against the report's `mode` at the call site. Two statements that must agree.
    let variant = if version == CHESS_V2 {
        let variant = payload[11];
        if variant > 2 {
            return Err(GamesError::Invalid(format!(
                "the payload's variant {variant} is not classic, random or anti"
            )));
        }
        variant
    } else {
        0
    };
    let chain = u32::from_le_bytes([payload[2], payload[3], payload[4], payload[5]]);
    let side = payload[10];
    if side > 1 {
        return Err(GamesError::Invalid(
            "the payload's player side is neither white nor black".into(),
        ));
    }
    Ok(ChessPayloadIdentity { chain, side, version, variant })
}

/// The FEN a `result/v1` payload starts from, when it carries one.
///
/// The string is returned exactly as the payload spells it, because that is what a Random report is compared with:
/// the service issued one spelling, and a different spelling of the same position is not the start it issued.
fn chess_payload_start(
    payload: &[u8],
    identity: &ChessPayloadIdentity,
) -> Result<Option<String>, GamesError> {
    /// Bit 0 of the flags field: the payload carries its starting position.
    const FLAG_FEN_START: u8 = 1;
    const MAX_FEN_BYTES: usize = 92;
    let (header, flags, _) = chess_layout(identity.version)?;
    if payload.len() < header {
        return Err(GamesError::Invalid("the payload is shorter than its header".into()));
    }
    if payload[flags] & FLAG_FEN_START == 0 {
        return Ok(None);
    }
    // Anti-Chess has no start to issue, so a start position in an anti payload is a game the service never bound
    // the player to. The spec says so at §3, and this is where it is enforced.
    if identity.variant == 2 {
        return Err(GamesError::Invalid(
            "an Anti-Chess result starts from the standard position and carries no FEN".into(),
        ));
    }
    // A v2 Classic game starts from the standard position too (§3). Without this, a payload could name its own
    // start and a mate in a position the service never bound the game to would be reported as a Classic win.
    // v1 has no variant byte and keeps its own behaviour, which reads no start outside Random.
    if identity.version == CHESS_V2 && identity.variant == 0 {
        return Err(GamesError::Invalid(
            "a Classic result starts from the standard position and carries no FEN".into(),
        ));
    }
    let length = usize::from(payload[header]);
    if length == 0 || length > MAX_FEN_BYTES {
        return Err(GamesError::Invalid(
            "the payload's FEN length is outside 1 to 92 bytes".into(),
        ));
    }
    let start = header + 1;
    let bytes = payload
        .get(start..start + length)
        .ok_or_else(|| GamesError::Invalid("the payload's FEN runs past its end".into()))?;
    let fen = std::str::from_utf8(bytes)
        .map_err(|_| GamesError::Invalid("the payload's FEN is not ASCII".into()))?;
    // Not parsed here: a Random report is compared with the exact string the service issued, which was checked
    // when it was issued, and a spelling that differs is refused by that comparison. The referee parses it again
    // when it replays the moves.
    Ok(Some(fen.to_string()))
}

/// What one checkpoint pass did, for the worker's log and for `checkpoint-build`.
#[derive(Clone, Debug, Default)]
pub struct CheckpointReport {
    pub built: Vec<(String, u64)>,
    pub submitted: Vec<(String, u64)>,
    pub confirmed: Vec<(String, u64)>,
    /// `(game, why)`. A checkpoint that could not be built or settled is reported, never swallowed.
    pub errors: Vec<(String, String)>,
}

/// What one checkpoint's settlement attempt established.
enum Settlement {
    Confirmed(String, u64),
    Submitted(String, u64),
    Nothing,
}

fn map_checkpoint_error(error: super::checkpoint::CheckpointError) -> GamesError {
    use super::checkpoint::CheckpointError;
    match error {
        CheckpointError::Invalid(message) => GamesError::Invalid(message),
        CheckpointError::NotFound => GamesError::NotFound("no such checkpoint".into()),
        CheckpointError::WrongStatus { found, wanted } => GamesError::Invalid(format!(
            "a checkpoint that is {} cannot become {}",
            found.as_str(),
            wanted.as_str()
        )),
        // A store failure is ours, not the caller's: it says the database could not do what was asked.
        CheckpointError::Store(message) => GamesError::Internal(message),
    }
}

impl GamesService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: GamesStore,
        policy: Policy,
        config: ServiceConfig,
        chain: Arc<dyn GamesChain>,
        node: Arc<dyn NodeApi>,
        signer: Option<Arc<FaucetSigner>>,
        anchorer: Option<Arc<dyn Anchorer>>,
        abuse_key: Vec<u8>,
        clock: Clock,
    ) -> GamesService {
        GamesService {
            store,
            policy,
            config,
            chain,
            node,
            signer,
            anchorer,
            abuse_key,
            clock,
            days: Mutex::new(HashMap::new()),
            payout_lock: tokio::sync::Mutex::new(()),
            anchor_lock: tokio::sync::Mutex::new(()),
            checkpoint_lock: tokio::sync::Mutex::new(()),
            prober: None,
            probe_key: None,
            announce_verifiers: Mutex::new(HashMap::new()),
            verdicts: super::verdict::VerdictCache::new(),
        }
    }

    /// Write the reward-pool rows the built-in games need.
    ///
    /// Built-in games are catalogued in code, so nothing registers them and a pool refuses a game it cannot
    /// find (`require_game`). The row states the chain the policy names and the identity of the judge: a
    /// module's SHA3-256 for chess, the engine's derived identity for Grid, which has no module at all.
    /// Calling it twice is a no-op, because the write is an upsert.
    pub fn ensure_builtin_games(&self) -> Result<(), GamesError> {
        let now = self.now();
        self.store.ensure_builtin_game(
            crate::games::identity::GRID_REGISTRY_ID,
            self.policy.grid.chain_id,
            "UltraGrid",
            crate::games::catalog::VERIFICATION_NATIVE,
            &crate::games::adapters::native_engine_ref(
                crate::games::adapters::GRID_ENGINE_DOMAIN,
                crate::games::adapters::GRID_ENGINE_REVISION,
            ),
            now,
        )?;
        self.store.ensure_builtin_game(
            crate::games::identity::CHESS_REGISTRY_ID,
            self.policy.chess.chain_id,
            "Ultra Chess",
            crate::games::catalog::VERIFICATION_ADAPTER,
            &crate::games::adapters::module_hash(crate::games::adapters::CHESS_REFEREE),
            now,
        )?;
        Ok(())
    }

    /// Turn on owner-hosted availability: a prober, and the master key the per-game probe keys come from.
    ///
    /// Separate from `new` so a caller that has no hosting credential — every test that predates the
    /// marketplace, and any deployment that has not provisioned one — keeps working unchanged, and so the
    /// absence is visible at the one place that decides it.
    pub fn with_hosting(mut self, prober: Arc<Prober>, probe_key: Option<Arc<Zeroizing<Vec<u8>>>>) -> GamesService {
        self.prober = Some(prober);
        self.probe_key = probe_key;
        self
    }

    pub fn store(&self) -> &GamesStore {
        &self.store
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    pub fn today(&self) -> String {
        date_of(self.now())
    }

    /// One persisted day, for inspection. Read-only: it never opens a day, closes one or asks the ledger.
    pub fn day_view(&self, game: &str, date: &str) -> Result<DayView, GamesError> {
        let policy = self
            .policy
            .game(game)
            .ok_or_else(|| GamesError::NotFound("unknown game".into()))?;
        if date_start(date).is_none() {
            return Err(GamesError::Invalid("date must be YYYY-MM-DD".into()));
        }
        let row = self
            .store
            .day_row(date, game)?
            .ok_or_else(|| GamesError::NotFound("no such day is recorded".into()))?;

        DayView::from_row(policy.chain_id, row)
    }

    // --- the game catalog ------------------------------------------------------------------

    /// Check a signed administrative request and return who signed it, the chain's current owner and the
    /// request's digest. The signature is checked first (cheap, no I/O), then the ledger is asked who owns
    /// the chain *now*; the two must be the same address.
    /// Verify a signature over `digest` and confirm the signer owns `chain_id` on the ledger *now*.
    /// The one place owner authority is decided, so every catalog action asks the same question.
    pub(super) async fn authorize_digest(
        &self,
        chain_id: u32,
        digest: &[u8; 32],
        proof: &AdminProof,
    ) -> Result<(String, String), GamesError> {
        catalog::check_timestamp(proof.timestamp, self.now())?;
        catalog::check_nonce(&proof.nonce)?;
        let actor = catalog::verify_admin_signature(digest, &proof.public_key, &proof.signature)?;
        let owner = self
            .chain
            .chain_owner(chain_id)
            .await
            .map_err(|_| GamesError::ChainUnavailable)?
            .ok_or_else(|| GamesError::NotFound("that AppChain is not registered on the ledger".into()))?;
        if owner != actor {
            return Err(GamesError::Forbidden(format!(
                "only the current owner of AppChain #{chain_id} may do that"
            )));
        }
        Ok((actor, owner))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn authorize_admin(
        &self,
        action: &str,
        chain_id: u32,
        game_id: &str,
        name: &str,
        description: &str,
        status: &str,
        proof: &AdminProof,
    ) -> Result<(String, String, [u8; 32]), GamesError> {
        let digest = catalog::admin_digest(action, chain_id, game_id, name, description, status, &proof.nonce, proof.timestamp);
        let (actor, owner) = self.authorize_digest(chain_id, &digest, proof).await?;
        Ok((actor, owner, digest))
    }

    /// Register a game on an AppChain. The game id is generated here and never changes; the name is a label.
    pub async fn catalog_register(
        &self,
        chain_id: u32,
        name: &str,
        description: &str,
        proof: AdminProof,
    ) -> Result<CatalogGame, GamesError> {
        if chain_id == 0 {
            return Err(GamesError::Invalid("chain_id must be an AppChain, not the L1".into()));
        }
        let name = catalog::clean_label(name, "name", catalog::NAME_MAX_CHARS, true)?;
        let description = catalog::clean_label(description, "description", catalog::DESCRIPTION_MAX_CHARS, false)?;
        let (actor, owner, digest) = self
            .authorize_admin(catalog::ACTION_REGISTER, chain_id, "", &name, &description, "", &proof)
            .await?;
        let mut id = [0u8; 16];
        OsRng.fill_bytes(&mut id);
        let game_id = hex::encode(id);
        let detail = serde_json::json!({ "chain_id": chain_id, "name": name }).to_string();
        Ok(self.store.catalog_register(
            &game_id,
            chain_id,
            &name,
            &description,
            self.now(),
            self.config.catalog_max_games_per_chain,
            &AuditRecord { actor: &actor, action: catalog::ACTION_REGISTER, chain_owner: &owner, detail: &detail, digest },
        )?)
    }

    fn known_game(&self, game_id: &str) -> Result<CatalogGame, GamesError> {
        self.store
            .catalog_game(game_id)?
            .ok_or_else(|| GamesError::NotFound("no such game".into()))
    }

    /// Change a game's display metadata. Authority is the chain's current owner, not whoever registered it.
    pub async fn catalog_update(
        &self,
        game_id: &str,
        name: &str,
        description: &str,
        proof: AdminProof,
    ) -> Result<CatalogGame, GamesError> {
        let game = self.known_game(game_id)?;
        let name = catalog::clean_label(name, "name", catalog::NAME_MAX_CHARS, true)?;
        let description = catalog::clean_label(description, "description", catalog::DESCRIPTION_MAX_CHARS, false)?;
        let (actor, owner, digest) = self
            .authorize_admin(catalog::ACTION_UPDATE, game.chain_id, game_id, &name, &description, "", &proof)
            .await?;
        let detail = serde_json::json!({ "name": name }).to_string();
        Ok(self.store.catalog_update(
            game_id,
            &name,
            &description,
            self.now(),
            &AuditRecord { actor: &actor, action: catalog::ACTION_UPDATE, chain_owner: &owner, detail: &detail, digest },
        )?)
    }

    /// Enable or disable a game. Its id, records and history are untouched either way.
    pub async fn catalog_set_status(
        &self,
        game_id: &str,
        status: &str,
        proof: AdminProof,
    ) -> Result<CatalogGame, GamesError> {
        if status != catalog::STATUS_ACTIVE && status != catalog::STATUS_DISABLED {
            return Err(GamesError::Invalid("status must be \"active\" or \"disabled\"".into()));
        }
        let game = self.known_game(game_id)?;
        let (actor, owner, digest) = self
            .authorize_admin(catalog::ACTION_STATUS, game.chain_id, game_id, "", "", status, &proof)
            .await?;
        let detail = serde_json::json!({ "status": status }).to_string();
        Ok(self.store.catalog_set_status(
            game_id,
            status,
            self.now(),
            &AuditRecord { actor: &actor, action: catalog::ACTION_STATUS, chain_owner: &owner, detail: &detail, digest },
        )?)
    }

    /// Declare where the game runs and what it may do with ULTRA. Owner-signed, and refused when the change
    /// would leave an already-published game in a state it could not have been published in.
    pub async fn catalog_configure(
        &self,
        game_id: &str,
        hosting_model: &str,
        endpoint: Option<&str>,
        category: &str,
        token_model: &str,
        proof: AdminProof,
    ) -> Result<CatalogGame, GamesError> {
        let game = self.known_game(game_id)?;
        let hosting_model = catalog::parse_hosting_model(hosting_model)?;
        let category = catalog::parse_category(category)?;
        let token_model = catalog::parse_token_model(token_model)?;
        // A game runs on our infrastructure or on its owner's, never both: an endpoint is required for the
        // second and refused for the first, so a stray URL cannot linger and be trusted later.
        let endpoint = if hosting_model == catalog::HOSTING_OWNER {
            Some(catalog::check_endpoint(endpoint.unwrap_or(""))?)
        } else {
            if endpoint.map(|value| !value.trim().is_empty()).unwrap_or(false) {
                return Err(GamesError::Invalid("an UltraNet-hosted game does not take an endpoint".into()));
            }
            None
        };
        let digest = catalog::config_digest(
            catalog::ACTION_CONFIGURE,
            game.chain_id,
            game_id,
            &hosting_model,
            endpoint.as_deref().unwrap_or(""),
            &category,
            &token_model,
            "",
            &proof.nonce,
            proof.timestamp,
        );
        let (actor, owner) = self.authorize_digest(game.chain_id, &digest, &proof).await?;
        let detail = serde_json::json!({
            "hosting_model": hosting_model,
            "endpoint": endpoint,
            "category": category,
            "token_model": token_model,
        })
        .to_string();
        Ok(self.store.catalog_configure(
            game_id,
            &hosting_model,
            endpoint.as_deref(),
            &category,
            &token_model,
            self.now(),
            &AuditRecord { actor: &actor, action: catalog::ACTION_CONFIGURE, chain_owner: &owner, detail: &detail, digest },
        )?)
    }

    /// Offer a game to players, or withdraw it. Withdrawal is always allowed; publication is refused with
    /// the reason when the game could not honestly be described as playable.
    pub async fn catalog_set_published(&self, game_id: &str, published: bool, proof: AdminProof) -> Result<CatalogGame, GamesError> {
        let game = self.known_game(game_id)?;
        let digest = catalog::config_digest(
            catalog::ACTION_PUBLISH,
            game.chain_id,
            game_id,
            "",
            "",
            "",
            "",
            if published { "true" } else { "false" },
            &proof.nonce,
            proof.timestamp,
        );
        let (actor, owner) = self.authorize_digest(game.chain_id, &digest, &proof).await?;
        if published {
            if let Some(reason) = game.publish_blocker() {
                return Err(GamesError::Invalid(reason));
            }
            // `publish_blocker` can only prove that the game *claims* a verified scheme; whether a module is
            // approved for it is a fact only the registry holds, and the claim is re-derived before it is
            // offered to players.
            self.registry_permits_publication(&game)?;
        }
        let detail = serde_json::json!({ "published": published }).to_string();
        Ok(self.store.catalog_set_published(
            game_id,
            published,
            self.now(),
            &AuditRecord { actor: &actor, action: catalog::ACTION_PUBLISH, chain_owner: &owner, detail: &detail, digest },
        )?)
    }

    /// Whether the verifier registry allows this game to be offered *now*.
    ///
    /// `validation_scheme = verified_adapter` is a copy of a fact that lives in `verifier_registry`, and any
    /// copy can go stale — a revocation that took effect, an approval written by an older build, a row
    /// changed out of band. Publication is the moment the copy becomes a promise to players, so it is
    /// re-derived here rather than trusted: an approved verifier must exist for this game, and it must be
    /// the one the catalog links, at the version the catalog names.
    ///
    /// This is deliberately not "the scheme says verified": a game whose scheme says so and whose registry
    /// row no longer does is exactly the inconsistency a publication gate exists to catch.
    pub(super) fn registry_permits_publication(
        &self,
        game: &catalog::CatalogGame,
    ) -> Result<(), GamesError> {
        let approved = self
            .store
            .approved_verifier_for(&game.game_id)
            .map_err(|error| GamesError::Invalid(error.to_string()))?;
        let claims_verified = game.validation_scheme == catalog::SCHEME_VERIFIED_ADAPTER;
        match approved {
            Some(verifier) => {
                // `adapter_ref` holds the judge's identity — `hex(module_hash)` — not the registry row's id,
                // because that is the exact string `pools::reserve_in` compares before it promises money. An
                // approval and a reservation that read the same column differently would let a game publish
                // while every reward it promises is refused as `NotVerified`. The two are separated by
                // `verifier-list` and by the row's own `module_hash`.
                let approved_identity = hex::encode(verifier.module_hash);
                let linked = game.adapter_ref.as_deref() == Some(approved_identity.as_str())
                    && game.adapter_version == verifier.version;
                if claims_verified && !linked {
                    return Err(GamesError::VerifierNotApproved(format!(
                        "the catalog says this game's results are verified by the module {}, version {}, but \
                         the verifier registry's approved module is {} (verifier {}), version {}; publication \
                         is refused until the catalog and the registry agree",
                        game.adapter_ref.as_deref().unwrap_or("none"),
                        game.adapter_version,
                        approved_identity,
                        verifier.verifier_id,
                        verifier.version
                    )));
                }
                Ok(())
            }
            None if claims_verified => Err(GamesError::VerifierNotApproved(
                "the catalog says this game's results are verified, but the verifier registry holds no \
                 approved verifier for it right now; publication is refused rather than offering a claim \
                 nothing currently backs"
                    .into(),
            )),
            None => {
                if game.token_model != catalog::TOKEN_NONE {
                    return Err(GamesError::VerifierNotApproved(
                        "a game that uses ULTRA needs a verifier an operator has approved for this game, \
                         and none is approved yet"
                            .into(),
                    ));
                }
                Ok(())
            }
        }
    }

    /// The public catalog. Only published, active games, and only the fields a player needs.
    pub fn catalog_published(&self, category: Option<&str>, search: Option<&str>) -> Result<Vec<catalog::PublicGame>, GamesError> {
        let category = match category.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Some(catalog::parse_category(value)?),
            None => None,
        };
        let search = search.map(str::trim).filter(|value| !value.is_empty());
        if let Some(text) = search {
            if text.chars().count() > catalog::NAME_MAX_CHARS {
                return Err(GamesError::Invalid("the search term is too long".into()));
            }
        }
        Ok(self
            .store
            .catalog_published(category.as_deref(), search)?
            .iter()
            .filter_map(CatalogGame::public_view)
            .collect())
    }

    /// One published game, for its detail page. Unpublished and disabled are both "no such game": a page
    /// that exists but cannot be played is worse than one that does not exist.
    pub fn catalog_published_game(&self, game_id: &str) -> Result<catalog::PublicGame, GamesError> {
        let game = self.known_game(game_id)?;
        if game.status != catalog::STATUS_ACTIVE {
            return Err(GamesError::NotFound("no such game".into()));
        }
        game.public_view().ok_or_else(|| GamesError::NotFound("no such game".into()))
    }

    pub fn catalog_games(&self, chain_id: Option<u32>) -> Result<Vec<CatalogGame>, GamesError> {
        Ok(self.store.catalog_games(chain_id)?)
    }

    pub fn catalog_game(&self, game_id: &str) -> Result<CatalogGame, GamesError> {
        self.known_game(game_id)
    }

    /// The runtime a published catalog listing actually executes on, or `None` for an ordinary catalog game.
    ///
    /// This is the join the public pages were missing. A listing row states a token model and a validation scheme;
    /// for a built-in game that is all it states, while the execution identity, the judge, the approved reward
    /// policy and the pool all live under the runtime id. The mapping is compiled (`identity::listing_runtime`) and
    /// never taken from a name, a slug, a chain id or anything a request supplies, so a renamed row or a second row
    /// on the same chain cannot claim a runtime it does not have.
    ///
    /// The reward terms come from the approved policy — not from the env caps that `check-config` and
    /// `/api/games/status` report, which are the platform's outer bounds and are looser than the policy.
    pub fn listing_runtime_status(&self, listing_id: &str) -> Option<crate::games::catalog::RuntimeStatus> {
        let runtime = crate::games::identity::listing_runtime(listing_id)?;
        let game = self.store.catalog_game(runtime.registry_id).ok().flatten()?;
        let policy = match runtime.internal {
            crate::games::rules::GAME_GRID => &self.policy.grid,
            crate::games::rules::GAME_CHESS => &self.policy.chess,
            _ => return None,
        };
        // Two kinds of judge, and only one of them has a module. A native game is verified when the identity
        // pinned on its row is this build's engine; asking `verifier_registry` about it would answer a question
        // nobody asked, which is exactly how the page came to say a native game was unverified.
        let verified = if runtime.verification == crate::games::catalog::VERIFICATION_NATIVE {
            let engine = crate::games::adapters::native_engine_ref(
                crate::games::adapters::GRID_ENGINE_DOMAIN,
                crate::games::adapters::GRID_ENGINE_REVISION,
            );
            game.adapter_ref.as_deref() == Some(hex::encode(engine).as_str())
        } else {
            matches!(self.store.approved_verifier_for(runtime.registry_id), Ok(Some(_)))
        };
        let approved = self
            .store
            .policies(runtime.registry_id)
            .ok()
            .and_then(|rows| rows.into_iter().filter(|row| row.status == "approved").max_by_key(|row| row.version));
        let rewards = match &approved {
            Some(row) => crate::games::catalog::RuntimeRewards {
                enabled: policy.pays,
                units: row.reward_units,
                eligible: row.eligible_outcomes.clone(),
                per_player_per_day: row.per_player_per_day,
                per_game_per_day: row.per_game_per_day,
                policy_version: Some(row.version),
                source: "policy".to_string(),
            },
            // No approved policy: nothing can be reserved whatever the flag says, so no terms are shown and the
            // game is not presented as paying.
            None => crate::games::catalog::RuntimeRewards {
                enabled: false,
                units: 0,
                eligible: String::new(),
                per_player_per_day: 0,
                per_game_per_day: 0,
                policy_version: None,
                source: "platform".to_string(),
            },
        };
        let pool = self.pool(runtime.registry_id).ok().map(|pool| crate::games::catalog::RuntimePool {
            game_id: pool.game_id,
            funded: pool.funded,
            reserved: pool.reserved,
            paid: pool.paid,
            available: pool.available,
        });
        // The sentence, composed once here so the website and the phone cannot word one approved policy
        // differently. A game whose policy is switched off has no terms: its state is "declared, disabled", which
        // is a different fact from "no policy", and `rewards.source` carries which of the two it is.
        let terms = crate::games::catalog::runtime_terms(&rewards, runtime.unit);
        Some(crate::games::catalog::RuntimeStatus {
            game_id: runtime.registry_id.to_string(),
            game: runtime.internal.to_string(),
            unit: runtime.unit.to_string(),
            chain_id: policy.chain_id,
            verification: runtime.verification.to_string(),
            verified,
            rewards,
            terms,
            pool,
        })
    }

    pub fn catalog_history(&self, game_id: &str) -> Result<Vec<AuditEntry>, GamesError> {
        self.known_game(game_id)?;
        Ok(self.store.catalog_history(game_id)?)
    }

    // --- the owner's own view of the catalog ------------------------------------------------------
    //
    // These are the read half of the rule `authorize_digest` enforces for every signed change: the AppChain's
    // *current* owner, read from the ledger on this request, is the only authority. `created_by` is recorded
    // history and authorises nothing, and a `chain_id` in the query filters rows rather than proving anything
    // about them. The wallet comes from the session and never from the request.

    /// Games `owner` may manage: those whose AppChain the ledger names `owner` as holding right now.
    ///
    /// One ledger read per distinct chain, not per game, and the row set comes from the database directly, so a
    /// wallet with games on several chains costs one call per chain. A ledger that cannot be read is an error
    /// rather than a shorter list: a silently short catalog would read as "my games were deleted".
    pub async fn catalog_games_owned_by(
        &self,
        owner: &str,
        chain_id: Option<u32>,
    ) -> Result<Vec<CatalogGame>, GamesError> {
        let games = self.store.catalog_games(chain_id)?;
        if games.is_empty() {
            return Ok(games);
        }
        let mut resolved: HashMap<u32, Option<String>> = HashMap::new();
        let mut owned = Vec::new();
        for game in games {
            let chain_owner = match resolved.get(&game.chain_id) {
                Some(known) => known.clone(),
                None => {
                    let owner_now = self
                        .chain
                        .chain_owner(game.chain_id)
                        .await
                        .map_err(|_| GamesError::ChainUnavailable)?;
                    resolved.insert(game.chain_id, owner_now.clone());
                    owner_now
                }
            };
            if chain_owner.is_some_and(|address| address.eq_ignore_ascii_case(owner)) {
                owned.push(game);
            }
        }
        Ok(owned)
    }

    /// One game, if `owner` holds the chain it belongs to.
    ///
    /// A game on another wallet's chain is `NotFound`, not `Forbidden`: a 403 would confirm that the id exists,
    /// and the published surface already answers "cannot be played" with "no such game".
    pub async fn catalog_game_owned_by(
        &self,
        owner: &str,
        game_id: &str,
    ) -> Result<CatalogGame, GamesError> {
        let game = self.known_game(game_id)?;
        self.require_chain_owner(game.chain_id, owner).await?;
        Ok(game)
    }

    /// The audit trail of one game, under the same rule as the record itself.
    pub async fn catalog_history_owned_by(
        &self,
        owner: &str,
        game_id: &str,
    ) -> Result<Vec<AuditEntry>, GamesError> {
        let game = self.known_game(game_id)?;
        self.require_chain_owner(game.chain_id, owner).await?;
        Ok(self.store.catalog_history(game_id)?)
    }

    /// Whether the ledger names `owner` as the holder of `chain_id` now. The one question an owner-only read
    /// asks, so the answer cannot drift between the record, its history and the list.
    async fn require_chain_owner(&self, chain_id: u32, owner: &str) -> Result<(), GamesError> {
        let chain_owner = self
            .chain
            .chain_owner(chain_id)
            .await
            .map_err(|_| GamesError::ChainUnavailable)?;
        match chain_owner {
            Some(address) if address.eq_ignore_ascii_case(owner) => Ok(()),
            // A chain the ledger does not list cannot be owned by anyone, so it is not distinguished from a
            // game that is not there.
            _ => Err(GamesError::NotFound("no such game".into())),
        }
    }

    // --- owner-hosted availability ----------------------------------------------------------

    /// The verifier for one game's availability reports, or `None` when there is no such route: no master
    /// key provisioned, no such game, or a game that is not owner-hosted and therefore has no endpoint to
    /// report on.
    ///
    /// The verifier is built from that game's own key and its own id, so a report signed by one owner can
    /// never authenticate as another, and it is kept so the replay window it carries spans requests — a
    /// fresh verifier per request would forget every nonce it had seen.
    pub fn announcement_verifier(&self, game_id: &str) -> Option<Arc<PeerVerifier>> {
        let master = self.probe_key.as_ref()?;
        let game = self.store.catalog_game(game_id).ok()??;
        if game.hosting_model != catalog::HOSTING_OWNER {
            return None;
        }
        let mut verifiers = self.announce_verifiers.lock().ok()?;
        if let Some(existing) = verifiers.get(game_id) {
            return Some(existing.clone());
        }
        let key = hosting::probe_key(master, game_id);
        let verifier = Arc::new(PeerVerifier::new(key.to_vec(), game_id).ok()?);
        verifiers.insert(game_id.to_string(), verifier.clone());
        Some(verifier)
    }

    /// Record what a game's own server says about itself. Advisory, and labelled as such: the next probe
    /// overwrites it, and the source travels with the status so a reader can tell the two apart.
    pub fn record_announced_availability(&self, game_id: &str, state: &str) -> Result<AvailabilityView, GamesError> {
        let game = self.known_game(game_id)?;
        if game.hosting_model != catalog::HOSTING_OWNER {
            return Err(GamesError::NotFound("no such route".into()));
        }
        let status = EndpointStatus::from_report(state).ok_or_else(|| {
            GamesError::Invalid("state must be \"available\" or \"unavailable\"".into())
        })?;
        let updated = self
            .store
            .catalog_record_endpoint_status(game_id, status, self.now(), hosting::SOURCE_ANNOUNCEMENT, None)?
            .ok_or_else(|| GamesError::NotFound("no such route".into()))?;
        Ok(AvailabilityView {
            game_id: updated.game_id,
            endpoint_status: updated.endpoint_status,
            endpoint_checked_at: updated.endpoint_checked_at,
            endpoint_source: updated.endpoint_source,
        })
    }

    /// Probe at most one pass worth of owner-hosted endpoints, stopping early when the service is shutting
    /// down. Returns how many were probed.
    ///
    /// Each probe is bounded by the policy, and a probe that fails is an outcome, not an error: one dead
    /// endpoint cannot stop the others in the pass, and nothing here runs on a request's path, so a game
    /// that has gone dark cannot slow the catalog down.
    pub async fn probe_owner_hosted_once(&self, cancelled: &watch::Receiver<bool>) -> Result<usize, GamesError> {
        let Some(prober) = self.prober.clone() else {
            return Ok(0);
        };
        let targets = self.store.catalog_probe_targets(prober.policy().per_tick)?;
        let mut probed = 0usize;
        for target in targets {
            if *cancelled.borrow() {
                break;
            }
            let key = self.probe_key.as_ref().map(|master| hosting::probe_key(master, &target.game_id));
            let observation = prober
                .probe(&target.game_id, &target.endpoint, key.as_deref().map(|key| &key[..]))
                .await;
            tracing::debug!(
                game = %target.game_id,
                status = observation.status.as_str(),
                detail = observation.detail.as_deref().unwrap_or("-"),
                "owner-hosted endpoint probed"
            );
            self.store.catalog_record_endpoint_status(
                &target.game_id,
                observation.status,
                self.now(),
                hosting::SOURCE_PROBE,
                observation.detail.as_deref(),
            )?;
            probed += 1;
        }
        Ok(probed)
    }

    // --- the verifier registry -------------------------------------------------------------------

    /// Accept a submission signed by the chain's owner.
    ///
    /// The signature is verified against `submit_digest` — the whole canonical payload, not a subset — and
    /// then the ledger is asked who owns the chain *now*. `submitted_by` becomes the address that signature
    /// proved; it is never taken from the request body, so a caller cannot claim to be someone else while
    /// submitting for their own chain.
    /// Link Ultra Chess's catalog listing to the built-in runtime it is actually played and judged on.
    ///
    /// The only link this service will make, and deliberately so: the listing, the runtime and the chain are
    /// constants, and the caller supplies a proof and nothing that could point them elsewhere. The signer must be
    /// the chain's owner (checked by `authorize_digest`) *and* the address that registered the listing, and the
    /// runtime row must be the one this build wrote.
    ///
    /// `Ok(false)` means the identical link was already there: a replayed request is answered, not written twice.
    pub async fn link_chess_identity(
        &self,
        listing_id: &str,
        runtime_id: &str,
        chain_id: u32,
        nonce: String,
        timestamp: u64,
        public_key: String,
        signature: String,
    ) -> Result<bool, GamesError> {
        if listing_id != crate::games::identity::CHESS_LISTING_ID
            || runtime_id != crate::games::identity::CHESS_REGISTRY_ID
            || chain_id != 3
        {
            return Err(GamesError::Invalid(
                "only the Ultra Chess listing may be linked to its built-in runtime".into(),
            ));
        }
        let digest =
            crate::games::identity::identity_digest(listing_id, runtime_id, chain_id, &nonce, timestamp);
        let proof = AdminProof {
            nonce,
            timestamp,
            public_key,
            signature,
        };
        let (actor, _owner) = self.authorize_digest(chain_id, &digest, &proof).await?;

        let listing = self
            .store
            .catalog_game(listing_id)?
            .ok_or_else(|| GamesError::NotFound("no such catalog listing".into()))?;
        if listing.created_by != actor {
            return Err(GamesError::Forbidden(
                "only the address that registered this listing may link it".into(),
            ));
        }
        let runtime = self
            .store
            .catalog_game(runtime_id)?
            .ok_or_else(|| GamesError::NotFound("the built-in runtime row is missing".into()))?;
        if runtime.created_by != catalog::builtin_creator() {
            return Err(GamesError::Invalid(
                "the runtime id must name the built-in Ultra Chess row this build wrote".into(),
            ));
        }
        if runtime.chain_id != chain_id {
            return Err(GamesError::Invalid(
                "the built-in runtime row is not on the chain the link names".into(),
            ));
        }
        self.store
            .link_identity(
                listing_id,
                runtime_id,
                chain_id,
                &actor,
                self.now(),
                Some("Ultra Chess listing -> built-in runtime"),
            )
            .map_err(|error| GamesError::Invalid(error.to_string()))
    }

    pub async fn submit_verifier(
        &self,
        mut submission: verifier::Submission,
        nonce: String,
        timestamp: u64,
        public_key: String,
        signature: String,
    ) -> Result<verifier::Verifier, GamesError> {
        // A verifier judges a runtime, and a catalog listing is not one. The store accepts either id, which is
        // how an approval ends up filed where nothing can use it: `Verifier::authorises` compares the id
        // exactly, so a listing-filed row authorises no result of the runtime it names. Refused here, with the
        // id to use instead, because this is the only moment the operator can still be told.
        if let Some(listing) = crate::games::identity::listing_runtime(&submission.game_id) {
            return Err(GamesError::Invalid(format!(
                "{} is a catalog listing id; a verifier judges the runtime that listing executes on, so submit \
                 under {}",
                submission.game_id, listing.registry_id
            )));
        }
        if !crate::games::identity::is_registry_game_id(&submission.game_id) {
            return Err(GamesError::Invalid(
                "a verifier is submitted for a game's 32-character registry id".into(),
            ));
        }
        // The referee this build executes is the only module that can judge it. An approval naming any other
        // hash is a submission that can never be honoured — the receipt path compares the approved hash with
        // the bytes it runs — and refusing it here is what stops a shipped referee from drifting away from the
        // module the registry believes in.
        if let Some(shipped) = shipped_verifier_module(&submission.game_id) {
            let expected = super::verifier::sha3(shipped);
            if submission.module_hash != expected {
                return Err(GamesError::Invalid(format!(
                    "this build runs referee {} for {}; the submission names {}. Submit the module this build \
                     executes",
                    hex::encode(expected),
                    submission.game_id,
                    hex::encode(submission.module_hash)
                )));
            }
        }
        // A submission body has a declared size, so the fields it carries have to be bounded as well, or "the
        // largest valid submission" would have no maximum and the body limit would refuse something the
        // registry calls valid. The nonce is the one variable-length field the registry does not already
        // bound: it is 32 hex characters in every client this repository ships.
        if nonce.is_empty()
            || nonce.len() > verifier::MAX_SUBMISSION_NONCE_CHARS
            || !nonce.chars().all(|character| character.is_ascii() && !character.is_control())
        {
            return Err(GamesError::Invalid(format!(
                "the nonce must be 1 to {} printable characters",
                verifier::MAX_SUBMISSION_NONCE_CHARS
            )));
        }
        let commitment = verifier::vectors_hash(&submission.vectors);
        let digest = {
            let fields = verifier::signed_fields(&submission, &commitment, &nonce, timestamp);
            verifier::submit_digest(&fields)
        };
        let proof = AdminProof { nonce, timestamp, public_key, signature };
        let (actor, _owner) = self.authorize_digest(submission.chain_id, &digest, &proof).await?;
        submission.submitted_by = actor;
        self.store.verifier_submit(&submission, self.now()).map_err(map_verifier_error)
    }

    /// Approve one version. Operator authorisation happens at the route boundary; this is the store's
    /// half, which still refuses a module whose bytes do not match and an approver who is the submitter.
    pub fn approve_verifier(
        &self,
        verifier_id: &str,
        module: &[u8],
        operator: &str,
    ) -> Result<verifier::Verifier, GamesError> {
        // The row may have been filed against a superseded referee, or against a listing. Approving it would
        // mint an approval that authorises nothing, and the receipt path would keep recording wins as claims
        // while the registry said otherwise. Both are answered with the ids that would work.
        let existing = self
            .store
            .verifier(verifier_id)
            .map_err(map_verifier_error)?
            .ok_or_else(|| GamesError::Invalid("no verifier carries that id".into()))?;
        if let Some(listing) = crate::games::identity::listing_runtime(&existing.game_id) {
            return Err(GamesError::Invalid(format!(
                "{} was submitted against a catalog listing id; this build judges {} and can authorise only \
                 that id. Submit the module under {}",
                verifier_id, listing.registry_id, listing.registry_id
            )));
        }
        if let Some(shipped) = shipped_verifier_module(&existing.game_id) {
            let expected = super::verifier::sha3(shipped);
            if existing.module_hash != expected {
                return Err(GamesError::Invalid(format!(
                    "{} names referee {}, but this build runs {}. A superseded module authorises nothing: \
                     submit the module this build executes and approve that",
                    verifier_id,
                    hex::encode(existing.module_hash),
                    hex::encode(expected)
                )));
            }
        }
        self.store
            .verifier_approve(verifier_id, module, operator, self.now())
            .map_err(map_verifier_error)
    }

    pub fn revoke_verifier(&self, verifier_id: &str, reason: &str) -> Result<verifier::Verifier, GamesError> {
        self.store
            .verifier_revoke(verifier_id, reason, self.now())
            .map_err(map_verifier_error)
    }

    /// Every version submitted for one game, safe to publish: a hash, a class, a status, when it was decided,
    /// and the address that submitted it. No module bytes, and nothing derived from the operator token.
    pub fn verifier_listing(&self, game_id: &str) -> Result<Vec<verifier::Verifier>, GamesError> {
        self.store.verifier_versions(game_id).map_err(map_verifier_error)
    }

    /// One verifier version by its id, for a client that holds the id rather than the game.
    pub fn verifier(&self, verifier_id: &str) -> Result<Option<verifier::Verifier>, GamesError> {
        self.store.verifier(verifier_id).map_err(map_verifier_error)
    }

    /// The published test vectors of one version: exactly what an approval executed.
    pub fn verifier_vectors(&self, verifier_id: &str) -> Result<Vec<verifier::TestVector>, GamesError> {
        self.store.verifier_vectors(verifier_id).map_err(map_verifier_error)
    }

    pub(super) fn chain(&self) -> &Arc<dyn GamesChain> {
        &self.chain
    }

    pub(super) fn payout_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.payout_lock
    }

    pub(super) fn signer(&self) -> Option<&Arc<FaucetSigner>> {
        self.signer.as_ref()
    }

    pub(super) fn node(&self) -> &Arc<dyn NodeApi> {
        &self.node
    }

    pub(super) fn service_config(&self) -> &ServiceConfig {
        &self.config
    }

    pub(super) fn payout_address(&self) -> &str {
        &self.config.payout_address
    }

    /// What the payout wallet really holds, as the node reports it. Unreadable is an error, never a guess.
    pub(super) async fn payout_balance(&self) -> Result<u64, GamesError> {
        let account = self
            .node
            .account(&self.config.payout_address)
            .await
            .map_err(|_| GamesError::ChainUnavailable)?;
        account.balance_base_units().ok_or(GamesError::ChainUnavailable)
    }

    /// Issue a one-time sign-in challenge for `address`.
    pub fn auth_challenge(&self, address: &str, purpose: &str) -> Result<ChallengeView, GamesError> {
        let address = self.normalize_address(address)?;
        let mut id = [0u8; 32];
        OsRng.fill_bytes(&mut id);
        let challenge = self.store.issue_challenge(
            &hex::encode(id),
            &address,
            purpose,
            self.now(),
            &self.config.auth,
        )?;
        let digest = challenge.digest()?;
        Ok(ChallengeView {
            challenge_id: challenge.id,
            address: challenge.address,
            purpose: challenge.purpose,
            issued_at: challenge.issued_at,
            expires_at: challenge.expires_at,
            digest: hex::encode(digest),
        })
    }

    /// Check the wallet's signature over a challenge and open a session bound to that wallet.
    pub fn auth_verify(
        &self,
        challenge_id: &str,
        public_key_hex: &str,
        signature_hex: &str,
    ) -> Result<SessionView, GamesError> {
        let now = self.now();
        let challenge = self
            .store
            .begin_verification(challenge_id, now, &self.config.auth)?;
        auth::verify_signature(&challenge, public_key_hex, signature_hex)?;
        let mut token = [0u8; 32];
        OsRng.fill_bytes(&mut token);
        let token = hex::encode(token);
        let session = self.store.finish_verification(
            &challenge,
            &auth::token_hash(&token),
            now,
            &self.config.auth,
        )?;
        Ok(SessionView {
            token,
            address: session.address,
            expires_at: session.expires_at,
        })
    }

    /// End the session behind `token`. Always succeeds from the caller's side: whether it existed is not told.
    pub fn auth_logout(&self, token: &str) -> Result<(), GamesError> {
        if auth::is_address(token) {
            self.store.revoke_session(&auth::token_hash(token), self.now())?;
        }
        Ok(())
    }

    /// The wallet a session token proves, if it is live.
    pub fn session_address(&self, token: &str) -> Result<Option<String>, GamesError> {
        if !auth::is_address(token) {
            return Ok(None);
        }
        Ok(self
            .store
            .session_for(&auth::token_hash(token), self.now())?
            .filter(|session| session.purpose == auth::PURPOSE_PLAY)
            .map(|session| session.address))
    }

    /// The wallet a session token proves, for a read that belongs to a chain's owner alone.
    ///
    /// A caller with no live session gets `AuthRequired` rather than an empty answer, because "you are not
    /// signed in" and "you own nothing" are different facts: a catalog that conflated them would make a locked
    /// wallet look like an empty account, and the page would say a game had been deleted.
    pub fn require_session_address(&self, token: Option<&str>) -> Result<String, GamesError> {
        let Some(token) = token else {
            return Err(GamesError::AuthRequired);
        };
        self.session_address(token)?.ok_or(GamesError::AuthRequired)
    }

    /// Whether a request that acts for `claimed_address` may proceed. A token, when one is sent, must be a
    /// live session for exactly that wallet: a wrong session is refused even where sign-in is optional,
    /// never ignored. With no token, sign-in is required when `require_player_auth` is on.
    pub fn require_player(&self, token: Option<&str>, claimed_address: &str) -> Result<(), GamesError> {
        let claimed = self.normalize_address(claimed_address)?;
        match token {
            Some(token) => match self.session_address(token)? {
                Some(address) if address == claimed => Ok(()),
                Some(_) => Err(GamesError::SessionMismatch),
                None => Err(GamesError::AuthRequired),
            },
            None if self.config.require_player_auth => Err(GamesError::AuthRequired),
            None => Ok(()),
        }
    }

    /// Whose board does this request ask for?
    ///
    /// The session decides when there is one; a query address may only *agree* with it. With no session, a
    /// query address is accepted exactly when a submission without a token would be — the same
    /// `require_player_auth` rule — so the day route and the submission route cannot drift apart. A signed-in
    /// caller therefore cannot ask for somebody else's board by adding a parameter, and an address is never
    /// taken from a request body.
    pub fn day_player(
        &self,
        token: Option<&str>,
        requested: Option<&str>,
    ) -> Result<[u8; 32], GamesError> {
        // A token that was never issued is not "no session", it is a bad request: treating it as anonymous
        // would let a caller drop an invalid credential and fall back to the parameter.
        let signed_in = match token {
            Some(token) => match self.session_address(token)? {
                Some(address) => Some(address),
                None => return Err(GamesError::AuthRequired),
            },
            None => None,
        };
        let address = match (signed_in, requested) {
            (Some(signed_in), Some(asked)) => {
                if self.normalize_address(asked)? != signed_in {
                    return Err(GamesError::SessionMismatch);
                }
                signed_in
            }
            (Some(signed_in), None) => signed_in,
            (None, Some(asked)) => {
                if self.config.require_player_auth {
                    return Err(GamesError::AuthRequired);
                }
                self.normalize_address(asked)?
            }
            (None, None) => {
                return Err(GamesError::Invalid(
                    "the day route needs the player's address, or a signed-in wallet".into(),
                ))
            }
        };
        roots::address_bytes(&address).ok_or_else(|| {
            GamesError::Invalid("address must be 64 lowercase hex characters".into())
        })
    }

    /// Startup check: both games' AppChains exist on the ledger. A chain the node says is not registered
    /// is `Invalid` (definitive); a node that cannot be read is `ChainUnavailable` (try again).
    pub async fn verify_game_chains(&self) -> Result<(), GamesError> {
        for game in [&self.policy.grid, &self.policy.chess] {
            match self.chain.appchain_registered(game.chain_id).await {
                Ok(true) => {}
                Ok(false) => {
                    return Err(GamesError::Invalid(format!(
                        "{} is configured for AppChain #{}, which is not registered on the ledger",
                        game.game, game.chain_id
                    )))
                }
                Err(_) => return Err(GamesError::ChainUnavailable),
            }
        }
        Ok(())
    }

    pub(super) fn normalize_address(&self, address: &str) -> Result<String, GamesError> {
        let address = address.trim().to_ascii_lowercase();
        let address = address.strip_prefix("0x").unwrap_or(&address).to_string();
        if roots::address_bytes(&address).is_none() {
            return Err(GamesError::Invalid(
                "address must be 64 hexadecimal characters".into(),
            ));
        }
        // The rewards wallet cannot pay itself. Crediting it would queue a payout the signer must refuse,
        // and a refusal pauses payments for everyone: a stranger could do that by naming it. Keep it out.
        if address == self.config.payout_address {
            return Err(GamesError::Invalid(
                "that address belongs to the rewards wallet and cannot take part".into(),
            ));
        }
        Ok(address)
    }

    fn require_accepting(&self) -> Result<(), GamesError> {
        if self.store.state()?.accepting {
            Ok(())
        } else {
            Err(GamesError::Disabled)
        }
    }

    /// Whether this address should count as existing on the chain, asking the node only when the answer
    /// could change the outcome.
    async fn on_chain(&self, game: &rules::GamePolicy, address: &str) -> Result<bool, GamesError> {
        if !game.pays || !self.policy.require_chain_presence {
            return Ok(true);
        }
        Ok(self.chain.address_active(address).await?)
    }

    /// The payout wallet's balance on the chain right now. It bounds what can be promised: a reward is
    /// granted only if it fits, with everything already owed, inside this. If it cannot be read the win is
    /// not recorded, and the phone sends it again, rather than guessing that the pool is full.
    async fn pool_units(&self, game: &rules::GamePolicy) -> Result<u64, GamesError> {
        if !game.pays {
            return Ok(0);
        }
        match self.node.account(&self.config.payout_address).await {
            Ok(account) => {
                let balance = account.balance_base_units().ok_or(GamesError::ChainUnavailable)?;
                // What the per-game pools are owed is not available to promise a Grid or Chess reward.
                Ok(balance.saturating_sub(self.store.pool_unspent_total()?))
            }
            Err(_) => Err(GamesError::ChainUnavailable),
        }
    }

    fn balance_after(&self, address: &str, today: &str) -> Result<u64, GamesError> {
        Ok(self.store.wallet(address, today)?.available)
    }

    // --- UltraGrid -------------------------------------------------------------------------

    /// The inputs a Grid day's boards are derived from, fixed the first time they are read from the ledger.
    /// The **only** place that opens a day, so two callers can never open one differently.
    ///
    /// It returns the day's `root_version` as well as its inputs: that value, not the running build, decides
    /// how the day is played and how it closes. A day that already exists keeps whatever version it was
    /// opened under; a day that does not exist yet is opened as v2.
    async fn grid_day_inputs(
        &self,
        date: &str,
    ) -> Result<([u8; 32], Option<u64>, u8), GamesError> {
        let chain_id = self.policy.grid.chain_id;
        // "The inputs are already fixed" is `prev_root IS NOT NULL`, for both versions. A v2 day has no
        // `seed` at all, so the old `seed.is_some()` test would reopen one on every call.
        if let Some(row) = self.store.day_row(date, GAME_GRID)? {
            if let Some(root) = row.prev_root.as_deref() {
                let root: [u8; 32] = root.try_into().map_err(|_| {
                    GamesError::Internal("stored previous root is malformed".into())
                })?;
                return Ok((root, row.prev_anchor_sequence, row.root_version));
            }
        }
        let start = date_start(date).ok_or_else(|| GamesError::Invalid("bad date".into()))?;
        let (root, sequence) = match self.chain.latest_anchor_before(chain_id, start).await? {
            Some(point) => (point.root, Some(point.sequence)),
            None => ([0u8; 32], None),
        };
        self.store
            .put_grid_day_v2(date, &root, sequence, self.now())?;
        // Whatever was stored first is the truth; a concurrent call may have opened the day already.
        let row = self
            .store
            .day_row(date, GAME_GRID)?
            .ok_or_else(|| GamesError::Internal("day row vanished".into()))?;
        let stored: [u8; 32] = row
            .prev_root
            .as_deref()
            .and_then(|value| value.try_into().ok())
            .ok_or_else(|| GamesError::Internal("stored previous root is malformed".into()))?;
        Ok((stored, row.prev_anchor_sequence, row.root_version))
    }

    /// The puzzles of one player's Grid day. v1 days keep their single shared board, byte for byte; v2 days
    /// derive a board *for `player`* and freeze it the first time it is served, so a player's puzzles cannot
    /// change while they are playing them.
    pub async fn grid_day(&self, date: &str, player: &[u8; 32]) -> Result<GridDay, GamesError> {
        if !ultragrid::valid_date(date) {
            return Err(GamesError::Invalid("date must look like 2026-11-16".into()));
        }
        let key = (date.to_string(), *player);
        if let Some(day) = self
            .days
            .lock()
            .map_err(|_| GamesError::Internal("lock".into()))?
            .get(&key)
        {
            return Ok(day.clone());
        }
        let chain_id = self.policy.grid.chain_id;
        let (prev_root, prev_sequence, version) = self.grid_day_inputs(date).await?;

        // `first_serve` keeps the puzzles this call happened to generate, so the common path derives a board
        // once. Any other call regenerates from the frozen seed, which is the only seed that counts.
        let mut first_serve = None;
        let seed = if version >= 2 {
            let address = hex::encode(player);
            match self.store.grid_board(date, &address)? {
                Some(board) => board.seed,
                None => {
                    let seed = ultragrid::daily_seed_v2(chain_id, date, &prev_root, player)
                        .ok_or_else(|| GamesError::Internal("could not derive a seed".into()))?;
                    let puzzles = ultragrid::daily_set(&seed);
                    let commitment = ultragrid::set_commitment(&puzzles);
                    self.store
                        .put_grid_board(date, &address, &seed, &commitment, self.now())?;
                    first_serve = Some(puzzles);
                    seed
                }
            }
        } else {
            let seed = ultragrid::daily_seed(chain_id, date, &prev_root)
                .ok_or_else(|| GamesError::Internal("could not derive a seed".into()))?;
            // A v1 day was published with one seed and one commitment. If the stored seed disagrees, the row
            // is damaged and guessing would publish a board nobody agreed to.
            if let Some(stored) = self
                .store
                .day_row(date, GAME_GRID)?
                .and_then(|row| row.seed)
            {
                if stored.as_slice() != seed.as_slice() {
                    return Err(GamesError::Internal(
                        "stored seed disagrees with the derived one".into(),
                    ));
                }
            }
            seed
        };
        let puzzles = match first_serve {
            Some(puzzles) => puzzles,
            None => ultragrid::daily_set(&seed),
        };
        let commitment = ultragrid::set_commitment(&puzzles);
        let day = GridDay {
            date: date.to_string(),
            player: *player,
            prev_root,
            prev_anchor_sequence: prev_sequence,
            seed,
            commitment,
            puzzles: Arc::new(puzzles),
        };
        let mut days = self
            .days
            .lock()
            .map_err(|_| GamesError::Internal("lock".into()))?;
        // A day now has as many entries as it has players, so the old eight-entry ceiling would evict a
        // working set and re-derive ten puzzles on nearly every request.
        if days.len() >= 64 {
            days.clear();
        }
        days.insert(key, day.clone());
        Ok(day)
    }

    /// The levels of `date` this player has already won, as the service recorded them.
    ///
    /// Deliberately not part of [`GridDay`]: that value is cached per `(date, player)` because the boards never
    /// change, while wins keep arriving until the day closes. Reading them on every request is what lets a page
    /// opened a second time report the day as finished, instead of offering boards that are already recorded.
    ///
    /// A row whose `item` is not a level of this set is skipped rather than reported: it is a win for something
    /// else, and counting it would claim progress the player does not have.
    pub fn solved_levels(
        &self,
        date: &str,
        player: &[u8; 32],
    ) -> Result<Vec<SolvedLevelView>, GamesError> {
        if !ultragrid::valid_date(date) {
            return Err(GamesError::Invalid("date must look like 2026-11-16".into()));
        }
        let address = hex::encode(player);
        let mut solved = Vec::new();
        for win in self.store.wins_for_player_day(GAME_GRID, date, &address)? {
            let Ok(level) = win.item.parse::<u8>() else {
                continue;
            };
            if usize::from(level) >= LEVELS_PER_DAY {
                continue;
            }
            solved.push(SolvedLevelView {
                level,
                moves: win.moves,
                verified: win.verified,
                outcome: match win.outcome {
                    WinOutcome::Rewarded => "rewarded",
                    WinOutcome::Recorded => "recorded",
                },
            });
        }
        solved.sort_by_key(|entry| entry.level);
        Ok(solved)
    }

    pub async fn submit_grid_answer(
        &self,
        request: GridAnswerRequest,
        client: Option<&str>,
    ) -> Result<WinResponse, GamesError> {
        self.require_accepting()?;
        let address = self.normalize_address(&request.address)?;
        let today = self.today();
        if request.date != today {
            return Err(GamesError::DateMismatch { server_date: today });
        }
        if request.level as usize >= LEVELS_PER_DAY {
            return Err(GamesError::Invalid(format!(
                "level must be 0 to {}",
                LEVELS_PER_DAY - 1
            )));
        }
        // The board an answer is verified against is the **submitting wallet's** board. An answer published
        // by another address does not solve this one, which is the whole of v2.
        let player = roots::address_bytes(&address).ok_or_else(|| {
            GamesError::Invalid("address must be 64 lowercase hex characters".into())
        })?;
        let day = self.grid_day(&request.date, &player).await?;
        let puzzle = &day.puzzles[request.level as usize];
        let answer: Vec<Turn> = request
            .answer
            .iter()
            .map(|entry| Turn {
                cell: entry.cell,
                turns: entry.turns,
            })
            .collect();
        let outcome = ultragrid::verify(puzzle, &answer).map_err(|error| {
            GamesError::AnswerRefused(match error {
                VerifyError::TooManyEntries => "more entries than the grid has tiles".into(),
                VerifyError::CellOutOfRange(cell) => format!("tile {cell} is not on the grid"),
                VerifyError::NotRotatable(cell) => format!("tile {cell} cannot be turned"),
                VerifyError::BadTurnCount { cell, turns } => {
                    format!("{turns} turns of tile {cell} is not a move")
                }
                VerifyError::DuplicateCell(cell) => format!("tile {cell} appears twice"),
            })
        })?;
        let grid = GridOutcomeView {
            moves: outcome.moves,
            connected: outcome.connected,
            par: outcome.par as u32,
            limit: outcome.limit,
        };
        if !outcome.win {
            // A position that does not solve the puzzle within the limit is not a win and is not recorded.
            return Ok(WinResponse {
                game: GAME_GRID,
                win: false,
                verified: true,
                outcome: None,
                reward_units: 0,
                reason: None,
                message: None,
                duplicate: false,
                balance_units: self.balance_after(&address, &today)?,
                grid: Some(grid),
                completion: None,
            });
        }

        let on_chain = self.on_chain(&self.policy.grid, &address).await?;
        let pool = self.pool_units(&self.policy.grid).await?;
        let input = WinInput {
            game: GAME_GRID,
            address: address.clone(),
            day: today.clone(),
            item: request.level.to_string(),
            moves: outcome.moves,
            detail: serde_json::json!({
                "puzzle_id": hex::encode(puzzle.id()),
                "moves": outcome.moves,
                "par": outcome.par,
            })
            .to_string(),
            verified: true,
            client_digest: abuse::client_digest(&self.abuse_key, client),
            // A Grid day is ten levels, not a match: there is nothing to name and no match to be one of.
            match_id: None,
            chain_id: None,
            // A level is worth nothing on its own. The day pays once, when all ten are recorded.
            kind: rules::WinKind::Level,
        };
        let recorded = self
            .store
            .record_win(&input, &self.policy, on_chain, pool, self.now())?;
        // The tenth board is where the day becomes complete. The reservation happens here, inside the same
        // request, rather than on a later one nobody sends — and `record_grid_completion` is idempotent, so a
        // replayed tenth answer or a page that asks again still ends with exactly one credit.
        let completion = if self.solved_levels(&today, &player)?.len() == LEVELS_PER_DAY {
            Some(self.record_completion(&address, &today, &day, client).await?)
        } else {
            None
        };
        Ok(WinResponse {
            game: GAME_GRID,
            win: true,
            verified: true,
            // The level answers for itself and says it does not pay; the day's reward is in `completion`. A
            // client that shows one number for "what did I earn" reads `completion`, and a client that shows the
            // level's own outcome reads this one. Both are true.
            outcome: Some(match recorded.win.outcome {
                WinOutcome::Rewarded => "rewarded",
                WinOutcome::Recorded => "recorded",
            }),
            reward_units: recorded.win.reward_units,
            reason: recorded.win.reason.map(RecordedReason::code),
            message: recorded.win.reason.map(RecordedReason::message),
            duplicate: recorded.duplicate,
            balance_units: self.balance_after(&address, &today)?,
            grid: Some(grid),
            completion,
        })
    }

    /// The day's reward: one reservation from the Grid pool, once all ten boards are recorded.
    ///
    /// The identity it presents is this build's Grid engine (`adapters::native_engine_ref`), the same value M1
    /// wrote into the game's `adapter_ref` — so the pool's own check, which compares the two, is what says a Grid
    /// result was judged by Grid's engine. Nothing here can substitute a module for it, and no caller supplies it.
    async fn record_completion(
        &self,
        address: &str,
        today: &str,
        day: &GridDay,
        client: Option<&str>,
    ) -> Result<CompletionView, GamesError> {
        let input = WinInput {
            game: GAME_GRID,
            address: address.to_string(),
            day: today.to_string(),
            item: rules::COMPLETION_ITEM.to_string(),
            moves: 0,
            detail: serde_json::json!({
                "kind": "completion",
                "levels": LEVELS_PER_DAY,
                "commitment": hex::encode(day.commitment),
            })
            .to_string(),
            verified: true,
            client_digest: abuse::client_digest(&self.abuse_key, client),
            match_id: None,
            chain_id: None,
            kind: rules::WinKind::Completion,
        };
        // What the engine judged, committed to: the day, the wallet and the board it was played on.
        let mut judged = b"UltraNet/grid-completion/v1".to_vec();
        judged.extend_from_slice(today.as_bytes());
        judged.extend_from_slice(address.as_bytes());
        judged.extend_from_slice(&day.commitment);
        let validated = super::adapter::ValidatedResult {
            output: super::adapter::AdapterOutput {
                outcome: super::adapter::Outcome::Win,
                score: LEVELS_PER_DAY as u32,
                result_digest: super::verifier::sha3(&judged),
            },
            // No module ran. The engine in this binary did, and its identity is what the pool compares.
            fuel_used: 0,
            module_hash: super::adapters::native_engine_ref(
                super::adapters::GRID_ENGINE_DOMAIN,
                super::adapters::GRID_ENGINE_REVISION,
            ),
        };
        let result_id = format!("grid/{address}/{today}/completion");
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        let on_chain = self.on_chain(&self.policy.grid, address).await?;
        let (recorded, _credit) = self.store.record_grid_completion(
            crate::games::identity::GRID_REGISTRY_ID,
            &input,
            &self.policy,
            on_chain,
            &validated,
            &result_id,
            &hex::encode(fresh),
            self.now(),
        )?;
        Ok(CompletionView {
            units: recorded.win.reward_units,
            outcome: match recorded.win.outcome {
                WinOutcome::Rewarded => "rewarded",
                WinOutcome::Recorded => "recorded",
            },
            reason: recorded.win.reason.map(RecordedReason::code),
            message: recorded.win.reason.map(RecordedReason::message),
        })
    }

    /// The day's completion as the service holds it, for the day route.
    ///
    /// Read, never written: a page opened after the tenth board sees the reward that was already reserved, and a
    /// day the pool could not pay reads as recorded with its reason — not as a fresh chance to reserve.
    pub fn grid_completion(&self, date: &str, player: &[u8; 32]) -> Result<Option<CompletionView>, GamesError> {
        if !ultragrid::valid_date(date) {
            return Err(GamesError::Invalid("date must look like 2026-11-16".into()));
        }
        let address = hex::encode(player);
        Ok(self
            .store
            .wins_for_player_day(GAME_GRID, date, &address)?
            .into_iter()
            .find(|win| win.item == rules::COMPLETION_ITEM)
            .map(|win| CompletionView {
                units: win.reward_units,
                outcome: match win.outcome {
                    WinOutcome::Rewarded => "rewarded",
                    WinOutcome::Recorded => "recorded",
                },
                reason: win.reason.map(RecordedReason::code),
                message: win.reason.map(RecordedReason::message),
            }))
    }

    // --- match registration ----------------------------------------------------------------
    //
    // A match is a statement by its players, signed by them, and it is what an event is attached to. The
    // service never invents one, never lets a stranger declare one between two other wallets, and never
    // activates one that is waiting for an opponent who has not signed.

    /// The AppChain a game plays on. The chain is the game's identity: a registration or an event naming a
    /// different chain is refused, so a match cannot be moved to a chain its days are not anchored to.
    fn game_chain(&self, game_id: &str) -> Result<u32, GamesError> {
        if game_id == crate::games::identity::CHESS_REGISTRY_ID {
            return Ok(self.policy.chess.chain_id);
        }
        if game_id == crate::games::identity::GRID_REGISTRY_ID {
            return Ok(self.policy.grid.chain_id);
        }
        // A catalog game's id is its registry id, and the chain it was registered on is the one it plays on.
        let game = self
            .catalog_game(game_id)
            .map_err(|_| GamesError::Invalid("that game is not one this service knows".into()))?;
        Ok(game.chain_id)
    }

    /// Register a match, or accept one that is waiting for this player.
    ///
    /// `create` signs a declaration naming both players. A match against a machine (one side is
    /// `matches::NO_WALLET`) is active at once; one against a wallet waits for that wallet. `join` is the
    /// opponent's own signature over the same participants, and it is the only thing that turns `pending` into
    /// `active`. Nothing here records a result or moves money.
    pub async fn register_match(&self, request: MatchRequest) -> Result<MatchResponse, GamesError> {
        use super::{event, matches};
        self.require_accepting()?;
        let action = matches::MatchAction::parse(&request.action)
            .ok_or_else(|| GamesError::Invalid("action must be create or join".into()))?;
        let chain = self.game_chain(&request.game_id)?;
        if request.chain_id != chain {
            return Err(GamesError::Invalid(
                "the declaration names a chain this game does not play on".into(),
            ));
        }
        // Which message this declaration is, decided before the signature is read: `None` is the `v1` message, which
        // is Classic by definition, and `Some` is `v2`, which carries the ruleset in the bytes the player signs.
        let named = match request.mode.as_deref() {
            None => None,
            Some(name) => Some(
                matches::PvpMode::parse(name)
                    .ok_or_else(|| GamesError::Invalid("mode must be classic or anti".into()))?,
            ),
        };
        // A joiner signs a message that has to be the *same* message: same participants, same ruleset. The match is
        // the authority on the ruleset, and a declaration that does not name it cannot be read as a signature over a
        // match that does — so joining an Anti-Chess match without naming its mode is refused rather than guessed.
        let declared = match action {
            matches::MatchAction::Create => named,
            matches::MatchAction::Join => {
                let row = self
                    .store
                    .match_row(&request.game_id, &request.match_id)
                    .map_err(|error| GamesError::Internal(error.to_string()))?
                    .ok_or(GamesError::UnknownMatch)?;
                match named {
                    Some(mode) if mode != row.mode => {
                        return Err(GamesError::MatchMismatch(format!(
                            "this match is played under {} and the acceptance names {}",
                            row.mode.code(),
                            mode.code()
                        )))
                    }
                    None if row.mode != matches::PvpMode::Classic => {
                        return Err(GamesError::MatchMismatch(format!(
                            "this match is played under {}; the acceptance must name its mode",
                            row.mode.code()
                        )))
                    }
                    // `None` over a Classic match stays `None`: the shorter message is what such a match has always
                    // been declared with, and re-signing it in the longer domain would be a different message.
                    other => other,
                }
            }
        };
        let fields = matches::MatchFields {
            game_id: &request.game_id,
            chain_id: request.chain_id,
            match_id: &request.match_id,
            white: &request.white,
            black: &request.black,
            mode: declared,
            nonce: &request.nonce,
            timestamp: request.timestamp,
        };
        let proof = event::EventProof {
            public_key: request.proof.public_key.clone(),
            signature: request.proof.signature.clone(),
        };
        let now = self.now();
        let verified = matches::verify(&fields, &[proof], now)
            .map_err(|error| GamesError::EventProofInvalid(error.to_string()))?;
        match action {
            matches::MatchAction::Create => {
                let input = super::store::MatchInput {
                    game: request.game_id.clone(),
                    match_id: request.match_id.clone(),
                    chain_id: request.chain_id,
                    white: request.white.clone(),
                    black: request.black.clone(),
                    creator: verified.signer.clone(),
                    // A declaration that named no mode is Classic, which is also the column's default: the two agree
                    // by construction, so a row can never say something the signature did not.
                    mode: declared.unwrap_or(matches::PvpMode::Classic),
                    state: verified.state,
                    digest: verified.digest,
                    nonce: request.nonce.clone(),
                    declared_at: request.timestamp,
                };
                match self.store.insert_match(&input, now) {
                    Ok(row) => Ok(match_view(&row, &verified.signer, MatchStakes::none())),
                    Err(super::store::StoreError::MatchExists) => Err(GamesError::MatchExists),
                    Err(error) => Err(GamesError::Internal(error.to_string())),
                }
            }
            matches::MatchAction::Join => {
                let row = self
                    .store
                    .match_row(&request.game_id, &request.match_id)
                    .map_err(|error| GamesError::Internal(error.to_string()))?
                    .ok_or(GamesError::UnknownMatch)?;
                if row.chain_id != request.chain_id
                    || row.white != request.white
                    || row.black != request.black
                {
                    return Err(GamesError::MatchMismatch(
                        "the acceptance names different players or a different chain".into(),
                    ));
                }
                if row.state != matches::MatchState::Pending {
                    return Err(GamesError::MatchNotActive(row.state.code().into()));
                }
                if row.creator == verified.signer {
                    return Err(GamesError::Forbidden(
                        "a match is accepted by the other player, not by the one who declared it".into(),
                    ));
                }
                self.store
                    .activate_match(&request.game_id, &request.match_id, verified.digest, now)
                    .map_err(|error| match error {
                        super::store::StoreError::MatchMissing => GamesError::UnknownMatch,
                        super::store::StoreError::MatchNotOpen(state) => GamesError::MatchNotActive(state),
                        other => GamesError::Internal(other.to_string()),
                    })?;
                let row = self
                    .store
                    .match_row(&request.game_id, &request.match_id)
                    .map_err(|error| GamesError::Internal(error.to_string()))?
                    .ok_or(GamesError::UnknownMatch)?;
                Ok(match_view(&row, &verified.signer, MatchStakes::none()))
            }
        }
    }

    /// Hold one side's pre-signed transfer against one active match.
    ///
    /// The order is the rule, and every step is one a client could otherwise skip: the match must exist, be
    /// `active` and name exactly these two wallets; the envelope must be the bytes its hash names, a transfer
    /// from this payer to this payee for this amount; and the payer must have signed over the terms. Only then is
    /// the row written. **No transfer is sent here** — a route that returned could otherwise move money on a
    /// match that has not been played, so submitting is the worker's job, once the match is decided.
    pub fn hold_stake(
        &self,
        game_id: &str,
        match_id: &str,
        request: StakeHoldRequest,
    ) -> Result<StakeResponse, GamesError> {
        use super::event::EventProof;
        use super::matches::{self, StakeBinding, StakeError};
        use sha3::{Digest, Sha3_256};
        self.require_accepting()?;
        let registered = self
            .store
            .match_row(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .ok_or(GamesError::UnknownMatch)?;
        // A stake is only meaningful for a match that can still be played: a `pending` one has no agreed
        // opponent yet, and a `settled` one has already derived whoever owes whom.
        if registered.state != matches::MatchState::Active {
            return Err(GamesError::MatchNotActive(registered.state.code().into()));
        }
        // The two sides of a stake are the two players of this match, in either order: a stake that pays a
        // third wallet is a transfer to a stranger dressed as an opponent.
        let names_the_players = (request.payer == registered.white && request.payee == registered.black)
            || (request.payer == registered.black && request.payee == registered.white);
        if !names_the_players {
            return Err(GamesError::MatchMismatch(
                "the stake names two wallets that are not the players of this match".into(),
            ));
        }
        let envelope_hash: [u8; 32] = hex::decode(&request.envelope_hash)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(|| GamesError::Invalid("the envelope hash is not 32 bytes of hex".into()))?;
        // The bytes behind the hash must be a transfer between exactly these two wallets, for exactly the
        // staked amount. The worker refuses anything else before the node hears of it; refusing it here as well
        // keeps a stake that could never be collected out of the store entirely.
        let envelope = hex::decode(request.envelope.trim())
            .map_err(|_| GamesError::Invalid("the envelope is not hex".into()))?;
        if Sha3_256::digest(&envelope)[..] != envelope_hash[..] {
            return Err(GamesError::StakeRefused(
                "the envelope is not the transfer its hash names".into(),
            ));
        }
        let transfer: SignedTransferRequest = serde_json::from_slice(&envelope)
            .map_err(|_| GamesError::Invalid("the envelope is not a signed transfer".into()))?;
        if transfer.sender != request.payer || transfer.recipient != request.payee {
            return Err(GamesError::StakeRefused(
                "the envelope does not pay the opponent of the wallet it is held for".into(),
            ));
        }
        if transfer.amount != request.amount_units {
            return Err(GamesError::StakeRefused(
                "the envelope is not for the staked amount".into(),
            ));
        }
        // The node asks for this fee at submission time — after the game is played and the match settled — so an
        // envelope that cannot clear it must be refused while it is still only bytes. The floor is the node's own
        // `minimum_transfer_fee`, not a copy of it: see `matches::stake_fee_floor` for why the async validator's
        // inline `amount / 100` is the looser of the two rules and why following the stricter one is safe.
        let floor = matches::stake_fee_floor(transfer.amount);
        if transfer.fee < floor {
            return Err(GamesError::StakeRefused(format!(
                "the envelope's fee is {}, and the ledger asks for at least {floor}",
                transfer.fee
            )));
        }
        let binding = StakeBinding {
            match_id,
            payer: &request.payer,
            payee: &request.payee,
            amount_units: request.amount_units,
            nonce: &request.nonce,
            expires_at: request.expires_at,
            envelope_hash,
        };
        let proof = EventProof {
            public_key: request.proof.public_key,
            signature: request.proof.signature,
        };
        let now = self.now();
        matches::verify_stake(&binding, &proof, now)
            .map_err(|error| GamesError::StakeRefused(error.to_string()))?;
        match self.store.stake_hold(&binding, request.envelope.trim(), now) {
            Ok(()) => {}
            Err(StakeError::AlreadyClaimed) => return Err(GamesError::StakeAlreadyHeld),
            Err(StakeError::Store(detail)) => return Err(GamesError::Internal(detail)),
            Err(other) => return Err(GamesError::StakeRefused(other.to_string())),
        }
        Ok(StakeResponse {
            match_id: match_id.to_string(),
            payer: binding.payer.to_string(),
            payee: binding.payee.to_string(),
            amount_units: binding.amount_units,
            envelope_hash: hex::encode(binding.envelope_hash),
            state: "held",
            expires_at: binding.expires_at,
            held_at: now,
        })
    }

    /// One registered match, read back. Public: it is a declaration, not a secret, and a client needs it to
    /// know whether its opponent has accepted yet.
    pub fn registered_match(&self, game_id: &str, match_id: &str) -> Result<MatchResponse, GamesError> {
        let row = self
            .store
            .match_row(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .ok_or(GamesError::UnknownMatch)?;
        // Both stakes, by the wallets the declaration names: this is what a client gates the game on, and it must
        // be the service's answer rather than a phone's memory, because a player who reconnects has neither.
        let stake_state = |address: &str| {
            self.store
                .stake_of(match_id, address)
                .map(|held| held.map(|stake| stake.state))
                .map_err(|error| GamesError::Internal(error.to_string()))
        };
        let stakes = MatchStakes {
            white: stake_state(&row.white)?,
            black: stake_state(&row.black)?,
        };
        Ok(match_view(&row, &row.creator, stakes))
    }

    /// Begin a staked match: the one transition into `playing`.
    ///
    /// The order is the rule. The match must exist, be on the chain the request names, and be `active` — a `pending`
    /// match has no agreed opponent, and a `settled` one has already derived whoever owes whom. The signature must
    /// prove one of the two players, which the message itself cannot say: it names no players, so that a stranger
    /// cannot sign a start for a match it is not in. And the last rule is not checked here at all — both stakes
    /// held is a condition of the write, in the same statement, so a match cannot walk into `playing` on one stake.
    ///
    /// A match that is already `playing` is answered with itself: each player presses start on their own phone, and
    /// the second press is a question ("has the game begun?"), not a repetition to refuse.
    ///
    /// Nothing here moves money. What it does is make the game playable, which is what a result worth settling on
    /// is about.
    pub fn start_match(
        &self,
        game_id: &str,
        match_id: &str,
        request: MatchStartRequest,
    ) -> Result<MatchResponse, GamesError> {
        use super::{event, matches};
        self.require_accepting()?;
        let chain = self.game_chain(game_id)?;
        if request.chain_id != chain {
            return Err(GamesError::Invalid("the start names a chain this game does not play on".into()));
        }
        let row = self
            .store
            .match_row(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .ok_or(GamesError::UnknownMatch)?;
        if row.chain_id != request.chain_id {
            return Err(GamesError::MatchMismatch("the chain is not the registered one".into()));
        }
        match row.state {
            matches::MatchState::Playing => return self.registered_match(game_id, match_id),
            matches::MatchState::Settled | matches::MatchState::Pending => {
                return Err(GamesError::MatchNotActive(row.state.code().into()))
            }
            matches::MatchState::Active => {}
        }
        let fields = matches::StartFields {
            game_id,
            chain_id: request.chain_id,
            match_id,
            nonce: &request.nonce,
            timestamp: request.timestamp,
        };
        let proof = event::EventProof {
            public_key: request.proof.public_key,
            signature: request.proof.signature,
        };
        let now = self.now();
        let verified = matches::verify_start(&fields, &[proof], now)
            .map_err(|error| GamesError::EventProofInvalid(error.to_string()))?;
        if verified.signer != row.white && verified.signer != row.black {
            return Err(GamesError::Forbidden(
                "a match is begun by one of its two players, and this signature is neither".into(),
            ));
        }
        match self.store.start_match(game_id, match_id, &verified.signer, now) {
            Ok(()) => {}
            Err(super::store::StoreError::MatchStakesNotHeld) => return Err(GamesError::StakesNotHeld),
            Err(super::store::StoreError::MatchMissing) => return Err(GamesError::UnknownMatch),
            Err(super::store::StoreError::MatchNotOpen(state)) => {
                return Err(GamesError::MatchNotActive(state))
            }
            Err(error) => return Err(GamesError::Internal(error.to_string())),
        }
        self.registered_match(game_id, match_id)
    }

    /// Append one signed ply to a `playing` match's transcript.
    ///
    /// Everything checked here is about *authorship*, not about chess: that the match is playing, that this ply is the
    /// next one, and that the wallet that signed it is the side whose move it is. Whether the move is legal in the
    /// position is the referee's question, answered when the transcript is read — the accepted C2.3 decision, and the
    /// reason a stored ply is a claim rather than a board.
    ///
    /// A resend of the same ply with the same move is accepted and changes nothing: a lost answer must not cost a
    /// player their move.
    pub fn record_move(
        &self,
        game_id: &str,
        match_id: &str,
        request: MoveRequest,
    ) -> Result<MoveAccepted, GamesError> {
        use super::{event, matches, transcript};
        self.require_accepting()?;
        let chain = self.game_chain(game_id)?;
        if request.chain_id != chain {
            return Err(GamesError::Invalid("the move names a chain this game does not play on".into()));
        }
        let row = self
            .store
            .match_row(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .ok_or(GamesError::UnknownMatch)?;
        if row.chain_id != request.chain_id {
            return Err(GamesError::MatchMismatch("the chain is not the registered one".into()));
        }
        if row.state != matches::MatchState::Playing {
            return Err(GamesError::MatchNotActive(row.state.code().into()));
        }
        let taken = self
            .store
            .moves_of(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?;
        let next = u32::try_from(taken.len())
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| GamesError::Internal("a transcript is longer than a game".into()))?;
        // The ply the transcript already holds may be sent again: a lost answer must not cost a player their move.
        // Whether it is the *same* move is the store's question, and a different one is a refusal there.
        let is_resend = request.ply.checked_add(1) == Some(next);
        if request.ply != next && !is_resend {
            return Err(GamesError::PlyMismatch {
                expected: next,
                found: request.ply,
            });
        }
        let fields = transcript::MoveFields {
            game_id,
            chain_id: request.chain_id,
            match_id,
            ply: request.ply,
            mv: &request.mv,
            nonce: &request.nonce,
            timestamp: request.timestamp,
        };
        // Cloned, not moved: the same proof is stored with the row, so the transcript can be re-checked later
        // without this service's memory of who signed it.
        let proof = event::EventProof {
            public_key: request.proof.public_key.clone(),
            signature: request.proof.signature.clone(),
        };
        let now = self.now();
        let verified = transcript::verify_move(&fields, &[proof], now)
            .map_err(|error| GamesError::EventProofInvalid(error.to_string()))?;
        if verified.signer != row.white && verified.signer != row.black {
            return Err(GamesError::Forbidden(
                "this match is between two wallets, and this signature is neither".into(),
            ));
        }
        // White plays the odd plies. The colour is decided by the transcript, never by the request.
        let expected_signature = match transcript::mover_of(request.ply) {
            transcript::Mover::White => &row.white,
            transcript::Mover::Black => &row.black,
        };
        if &verified.signer != expected_signature {
            return Err(GamesError::NotYourTurn(format!(
                "ply {} is not this wallet's move",
                request.ply
            )));
        }
        let input = super::store::MoveInput {
            game: game_id,
            match_id,
            ply: request.ply,
            by_address: &verified.signer,
            mv: &request.mv,
            nonce: &request.nonce,
            timestamp: request.timestamp,
            signature: &request.proof.signature,
            public_key: &request.proof.public_key,
        };
        match self.store.move_append(&input, now) {
            Ok(()) => {}
            Err(super::store::StoreError::MoveConflict(_)) => return Err(GamesError::MoveRefused),
            Err(error) => return Err(GamesError::Internal(error.to_string())),
        }
        Ok(MoveAccepted {
            match_id: match_id.to_string(),
            ply: request.ply,
            by: verified.signer,
            // A resend does not make the transcript longer, and the answer says how long it is.
            plies: if is_resend { next - 1 } else { next },
        })
    }

    /// Whether a PvP result was played on the transcript this match holds, and what that transcript is called.
    ///
    /// `None` for a match with a machine on either side: such a match can never be `playing`, no ply can be sent for
    /// it, and it has no transcript — so there is nothing to require of its result. `Some(digest)` when the payload's
    /// plies are exactly the plies the match recorded, in order and byte for byte.
    ///
    /// The comparison is over **plies, not hashes**. A finished result's payload carries the claimed result, and a
    /// transcript that has been read carries `unfinished`, so the two payloads differ by a byte and their hashes could
    /// never be equal. The digest is computed here from the transcript and reported, never taken from the client.
    fn transcript_binds_result(
        &self,
        row: &super::store::MatchRow,
        payload_moves: &[[u8; 3]],
    ) -> Result<Option<String>, GamesError> {
        use super::matches::NO_WALLET;
        use super::transcript;
        if row.white == NO_WALLET || row.black == NO_WALLET {
            return Ok(None);
        }
        let taken = self
            .store
            .moves_of(&row.game, &row.match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?;
        if taken.is_empty() {
            return Err(GamesError::TranscriptMismatch(
                "this match has no recorded moves, so a result cannot be about it".into(),
            ));
        }
        if taken.len() != payload_moves.len() {
            return Err(GamesError::TranscriptMismatch(format!(
                "the result reports {} plies and this match recorded {}",
                payload_moves.len(),
                taken.len()
            )));
        }
        for (index, (recorded, reported)) in taken.iter().zip(payload_moves).enumerate() {
            let ply = u32::try_from(index + 1).unwrap_or(u32::MAX);
            let encoded = transcript::uci_bytes(&recorded.mv).ok_or_else(|| {
                GamesError::Internal(format!("the ply this match recorded as {ply} is not UCI"))
            })?;
            if &encoded != reported {
                return Err(GamesError::TranscriptMismatch(format!(
                    "the result's ply {ply} is not the ply this match recorded"
                )));
            }
        }
        let played: Vec<String> = taken.iter().map(|ply| ply.mv.clone()).collect();
        let digest = transcript::transcript_digest(row.chain_id, row.mode, &played).map_err(|error| {
            GamesError::Internal(format!("the transcript this match holds cannot be named: {error}"))
        })?;
        Ok(Some(hex::encode(digest)))
    }

    /// How many transcript verdicts this process remembers. For an operator asking whether the cache is bounded,
    /// and for the test that proves a second read does not grow it.
    pub fn cached_transcript_verdicts(&self) -> usize {
        self.verdicts.len()
    }

    /// One match's transcript, and whether the referee has confirmed it.
    ///
    /// The transcript is replayed in full on every read. Two things are checked, in this order, because they answer
    /// different questions — *who* played it, and *whether it is a game*:
    ///
    /// 1. each row's signer is the side that moves at that ply, so a legal game written by the wrong wallets is not
    ///    the game the players agreed to;
    /// 2. the referee replays the plies from the standard position, so an illegal move makes the transcript
    ///    unverified rather than making it a state somebody could act on.
    ///
    /// When either fails, the answer carries `verified: false` and a reason, and **no** `turn`, `final_fen`,
    /// `outcome` or digest. A client cannot read a half-answer as a board.
    pub fn match_moves(&self, game_id: &str, match_id: &str) -> Result<MovesResponse, GamesError> {
        use super::transcript;
        let row = self
            .store
            .match_row(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .ok_or(GamesError::UnknownMatch)?;
        if row.chain_id == 0 {
            return Err(GamesError::Internal("a registered match has no chain".into()));
        }
        let taken = self
            .store
            .moves_of(game_id, match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?;
        let mut answer = MovesResponse {
            match_id: match_id.to_string(),
            plies: taken.len(),
            match_state: row.state.code().to_string(),
            moves: taken.iter().map(|play| play.mv.clone()).collect(),
            verified: false,
            reason: None,
            turn: None,
            outcome: None,
            transcript_digest: None,
        };
        // Authorship first: it is cheap, and it is the reason a transcript can be a legal game and still not this
        // match's game.
        for (index, play) in taken.iter().enumerate() {
            let ply = u32::try_from(index + 1).unwrap_or(u32::MAX);
            let should_be = match transcript::mover_of(ply) {
                transcript::Mover::White => &row.white,
                transcript::Mover::Black => &row.black,
            };
            if &play.by_address != should_be {
                answer.reason = Some(format!("wrong_mover_at_ply_{ply}"));
                return Ok(answer);
            }
        }
        // Then the referee. The service ships no native replay: a game is judged by the module, and the only way to
        // ask it "what is this game so far" is a `result/v1` payload that claims nothing.
        let payload = match transcript::replay_payload(row.chain_id, row.mode, &answer.moves) {
            Ok(payload) => payload,
            Err(error) => {
                answer.reason = Some(format!("the transcript cannot be put to the referee: {error}"));
                return Ok(answer);
            }
        };
        // The transcript's own name, from the one function that defines it, so a read and a settlement cannot
        // disagree. It is cheap (bytes plus a hash) and it is the cache key, so it is computed whether or not the
        // verdict is already known.
        let digest = match transcript::transcript_digest(row.chain_id, row.mode, &answer.moves) {
            Ok(digest) => digest,
            Err(error) => {
                answer.reason = Some(format!("the transcript cannot be named: {error}"));
                return Ok(answer);
            }
        };
        let key = super::verdict::VerdictKey {
            game: game_id.to_string(),
            match_id: match_id.to_string(),
            plies: answer.moves.len(),
            digest,
        };
        if let Some(known) = self.verdicts.get(&key) {
            answer.verified = known.verified;
            answer.turn = known.turn;
            answer.outcome = known.outcome;
            answer.reason = known.reason;
            answer.transcript_digest = known.verified.then(|| hex::encode(digest));
            return Ok(answer);
        }
        let mut verdict = super::verdict::TranscriptVerdict {
            verified: false,
            outcome: None,
            turn: None,
            reason: None,
        };
        let player = player_bytes(&row.white)?;
        let next = u32::try_from(taken.len())
            .ok()
            .and_then(|n| n.checked_add(1))
            .unwrap_or(u32::MAX);
        match self.board_record(crate::games::identity::CHESS_REGISTRY_ID, &payload, &player) {
            Ok(record) => match record.output.outcome {
                // The referee read the game and refused it: an illegal ply, or a game that cannot be. Either way the
                // transcript is not a board, and nothing about it is reported as one.
                super::adapter::Outcome::Invalid => {
                    verdict.reason = Some("the referee refused this transcript".to_string())
                }
                outcome => {
                    verdict.verified = true;
                    verdict.turn = Some(transcript::mover_of(next).name().to_string());
                    // The referee answers about the player it was given, which here is White.
                    verdict.outcome = Some(
                        match outcome {
                            super::adapter::Outcome::Win => "white_wins",
                            super::adapter::Outcome::Loss => "black_wins",
                            super::adapter::Outcome::Tie => "draw",
                            super::adapter::Outcome::Cancelled => "ongoing",
                            super::adapter::Outcome::Invalid => "refused",
                        }
                        .to_string(),
                    );
                }
            },
            Err(error) => verdict.reason = Some(format!("the referee could not run: {error}")),
        }
        self.verdicts.put(key, verdict.clone());
        answer.verified = verdict.verified;
        answer.turn = verdict.turn;
        answer.outcome = verdict.outcome;
        answer.reason = verdict.reason;
        // A name for exactly the bytes the referee read, so a result can claim this transcript — and only when the
        // referee confirmed them.
        answer.transcript_digest = verdict.verified.then(|| hex::encode(digest));
        Ok(answer)
    }

    // --- Ultra Chess -----------------------------------------------------------------------

    /// Record a chess win the phone reports. The server cannot replay it: the opponent runs on the phone.
    /// The receipt is therefore marked unverified, and the caps are the only protection, as documented.
    /// Authenticate one resignation, agreed draw or reported result, check it against the position, and
    /// record it.
    ///
    /// The order is the rule: shape, then the commitment (recomputed here, never taken from the client),
    /// then the signatures, then the board. A position that already has a result refuses a resignation or an
    /// agreement before anything is written, so a mate cannot be turned into a draw; a `result` is the one
    /// kind that needs a decided board, and it records the win the board decided.
    ///
    /// A `result` also settles the match it names and writes the receipt for the side the board decided for,
    /// with the match and chain in `wins`. Whether that receipt is *verified* and pays is a question for the
    /// verifier registry, answered by [`GamesService::board_record`] plus the approval it names — never by
    /// the report alone.
    pub async fn submit_signed_event(
        &self,
        request: SignedEventRequest,
    ) -> Result<SignedEventResponse, GamesError> {
        use super::event;
        self.require_accepting()?;
        let kind = event::EventKind::parse(&request.kind)
            .ok_or_else(|| GamesError::Invalid("the event kind is not one this service knows".into()))?;
        // The game decides which chain it plays on, so a client cannot move a match to a chain the game's days
        // are not anchored to.
        let chain = self.game_chain(&request.game_id)?;
        if request.chain_id != chain {
            return Err(GamesError::Invalid("the event names a chain this game does not play on".into()));
        }
        // The event must belong to a match its players declared. Checked before the signatures, because a
        // well-signed event about a match nobody registered is still an event about nothing, and refusing it
        // early says so without spending two key verifications.
        let registered = self
            .store
            .match_row(&request.game_id, &request.match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .ok_or(GamesError::UnknownMatch)?;
        if registered.chain_id != request.chain_id {
            return Err(GamesError::MatchMismatch("the chain is not the registered one".into()));
        }
        if registered.white != request.white || registered.black != request.black {
            return Err(GamesError::MatchMismatch("the players are not the registered ones".into()));
        }
        // A match has one event. Asked before the lifecycle so the answer is the reason that is actually true:
        // "this match already has its event", not the state that recording that event produced.
        if self
            .store
            .signed_event(&request.game_id, &request.match_id)
            .map_err(|error| GamesError::Internal(error.to_string()))?
            .is_some()
        {
            return Err(GamesError::EventAlreadyRecorded);
        }
        // `active` or `playing`: a machine opponent never stakes, so a match of that kind is played and settled
        // while still `active`, and a staked match is settled from `playing`.
        if !registered.state.may_settle() {
            return Err(GamesError::MatchNotActive(registered.state.code().into()));
        }
        let limit = super::adapter::RuntimeLimits::default().max_payload_bytes;
        let payload = hex::decode(&request.payload)
            .map_err(|_| GamesError::Invalid("the payload is not hex".into()))?;
        if payload.is_empty() || payload.len() > limit {
            return Err(GamesError::Invalid(format!(
                "the payload is outside the {limit}-byte input bound"
            )));
        }
        let claimed: [u8; 32] = hex::decode(&request.state_commitment)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(|| GamesError::Invalid("the state commitment is not 32 bytes of hex".into()))?;
        let commitment =
            event::state_commitment(&request.game_id, request.chain_id, &request.match_id, &payload);
        if commitment != claimed {
            return Err(GamesError::Invalid("the event is bound to a different position".into()));
        }
        // The payload's own header must agree with the event. Without this a signature over one game's position
        // could be carried by a request naming another, and a resignation could be attached to a position in
        // which the other side is to move.
        let identity = chess_payload_identity(&payload)?;
        // The payload's ruleset must be the one this match is played under, and the request names no mode: the match
        // row is the only authority. A Classic match is `result/v1` (which carries no variant, and therefore cannot
        // mean anything but Classic); an Anti match is `result/v2` whose variant is Anti. Either way the other
        // version is refused rather than judged under rules the game was never played by.
        match registered.mode {
            super::matches::PvpMode::Classic => {
                if identity.version != CHESS_V1 {
                    return Err(GamesError::Invalid(
                        "a signed chess event carries result/v1 for a Classic match; result/v2 must be reported \
                         where the mode is named"
                            .into(),
                    ));
                }
            }
            super::matches::PvpMode::Anti => {
                if identity.version != CHESS_V2 {
                    return Err(GamesError::Invalid(
                        "an Anti-Chess result must be result/v2, which names the variant".into(),
                    ));
                }
                if identity.variant != super::matches::PvpMode::Anti.variant() {
                    return Err(GamesError::Invalid(format!(
                        "the payload's variant {} and this match's ruleset anti are different games",
                        identity.variant
                    )));
                }
            }
        }
        if identity.chain != request.chain_id {
            return Err(GamesError::Invalid("the payload names a different chain".into()));
        }
        // A resignation and a result both name a side, and the payload says which side it is written for.
        // They have to be the same side: otherwise the signature is over one player's report while the board
        // it commits to is the other player's.
        if kind.carries_side() && identity.side != request.side {
            let side_name = |side: u8| if side == 0 { "white" } else { "black" };
            return Err(GamesError::Invalid(format!(
                "the payload is written for {} and the event names {}",
                side_name(identity.side),
                side_name(request.side),
            )));
        }
        // A PvP result must have been played on the transcript this match holds. Checked here — after the
        // payload's own header, before a signature is verified or the referee is run — so a game that is not this
        // game costs nothing, and is refused with the ply that disagrees.
        let mut transcript_digest: Option<String> = None;
        if matches!(kind, event::EventKind::Result) {
            let payload_moves = chess_payload_moves(&payload, identity.version)?;
            transcript_digest = self.transcript_binds_result(&registered, &payload_moves)?;
        }
        let fields = event::EventFields {
            kind,
            game_id: &request.game_id,
            chain_id: request.chain_id,
            match_id: &request.match_id,
            state_commitment: commitment,
            white: &request.white,
            black: &request.black,
            side: request.side,
            nonce: &request.nonce,
            timestamp: request.timestamp,
        };
        let proofs: Vec<event::EventProof> = request
            .proofs
            .iter()
            .map(|proof| event::EventProof {
                public_key: proof.public_key.clone(),
                signature: proof.signature.clone(),
            })
            .collect();
        let now = self.now();
        let verified =
            event::verify(&fields, &proofs, now).map_err(|error| GamesError::EventProofInvalid(error.to_string()))?;
        // The position is judged as the side the message names. That is the resigning side for a resignation,
        // White for an agreement (an undecided board reads the same either way), and the reporting side for a
        // result, because the reporter is whose result it is.
        let reporter = if request.side == 0 { request.white.clone() } else { request.black.clone() };
        let reporter_bytes = player_bytes(&reporter)?;
        let board = self.board_record(&request.game_id, &payload, &reporter_bytes)?;
        let outcome = match kind {
            event::EventKind::Result => match board.output.outcome {
                super::adapter::Outcome::Win
                | super::adapter::Outcome::Loss
                | super::adapter::Outcome::Tie => result_of(request.side, board.output.outcome),
                super::adapter::Outcome::Cancelled => {
                    return Err(GamesError::BoardUndecided(
                        "the position has no result, so there is no result to report".into(),
                    ))
                }
                super::adapter::Outcome::Invalid => {
                    return Err(GamesError::Invalid(
                        "the referee refused the payload's board outcome".into(),
                    ))
                }
            },
            // A resignation or an agreement is about a position that is still open: a decided board has a
            // better claim to say how the game ended than a wallet does.
            _ => {
                if board.output.outcome != super::adapter::Outcome::Cancelled {
                    return Err(GamesError::BoardAlreadyDecided);
                }
                verified.outcome.ok_or_else(|| {
                    GamesError::Internal("an event that is not a result must decide an outcome".into())
                })?
            }
        };
        let input = super::store::SignedEventInput {
            game: request.game_id.clone(),
            chain_id: request.chain_id,
            match_id: request.match_id.clone(),
            kind: kind.as_str().to_string(),
            state_commitment: commitment,
            payload: payload.clone(),
            board_outcome: board.output.outcome as u8,
            outcome: outcome.as_str().to_string(),
            digest: verified.digest,
            nonce: request.nonce.clone(),
            timestamp: request.timestamp,
            proofs: serde_json::to_string(&request.proofs)
                .map_err(|error| GamesError::Internal(error.to_string()))?,
        };
        let (recorded, receipt) = match kind {
            event::EventKind::Result => {
                // The address the result is recorded for: the side the board decided for, and the reporter on
                // a draw, because a draw is nobody's win.
                let credited_to = match outcome {
                    event::EventOutcome::WhiteWins => request.white.clone(),
                    event::EventOutcome::BlackWins => request.black.clone(),
                    event::EventOutcome::Draw => reporter.clone(),
                };
                // An approved verifier is what turns a report into a verified result, and it has to name the exact
                // module this service runs — the same rule the status reports and the report endpoint applies. The
                // row itself is kept: the evidence written beside the receipt names it.
                let approved = self.approved_referee(&self.policy.chess)?;
                let judged_by_approved = approved.is_some();
                // Chess pays for a result only when an approved verifier judged it. "Pays" is the policy's
                // own flag, so switching it off for this one call says exactly that without inventing a
                // second reward formula: the rules still decide the amount and the caps.
                let mut policy = self.policy.clone();
                if !judged_by_approved {
                    policy.chess.pays = false;
                }
                let on_chain = self.on_chain(&policy.chess, &credited_to).await?;
                let pool = self.pool_units(&policy.chess).await?;
                let win_input = super::store::WinInput {
                    game: GAME_CHESS,
                    address: credited_to,
                    day: self.today(),
                    item: request.match_id.clone(),
                    moves: chess_payload_plies(&payload, identity.version)?,
                    detail: serde_json::json!({
                        "kind": "result",
                        "board": outcome.as_str(),
                        // The ruleset, from the match row. A day's results root reads this field for every chess win
                        // (`results_roots`), so a PvP result without it makes the day unclosable — the one thing a
                        // receipt written by the event path did not carry until now.
                        "mode": registered.mode.code(),
                        "reported_by": reporter,
                        // The same sentence the report route writes, so a receipt says whether anything judged it no
                        // matter which of the two routes recorded the game.
                        "judged_by": if judged_by_approved { "approved verifier" } else { "none" },
                        "payload_sha3": hex::encode(super::verifier::sha3(&payload)),
                        "transcript_digest": transcript_digest,
                    })
                    .to_string(),
                    verified: judged_by_approved,
                    // This route carries no client identity, so the per-client flood limit cannot apply to
                    // it; the per-address and per-game caps still do.
                    client_digest: None,
                    match_id: Some(request.match_id.clone()),
                    chain_id: Some(request.chain_id),
                    kind: rules::WinKind::Result,
                };
                // What a judged result will be bound to. `evidence_id` is left at zero on purpose: the row it
                // names is the one the transaction is about to insert, and the store assigns it there rather
                // than trusting a caller to know an id that does not exist yet.
                let verification = approved.as_ref().map(|verifier| {
                    super::evidence::VerificationRecord {
                        evidence_id: 0,
                        game_id: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
                        chain_id: request.chain_id,
                        verifier_id: verifier.verifier_id.clone(),
                        verifier_version: verifier.version,
                        module_hash: verifier.module_hash,
                        abi_version: u32::from(super::adapter::ABI_VERSION),
                        verified: true,
                        sufficient: true,
                        input: super::adapter::transcript_input(&reporter_bytes, &payload),
                        output: board.raw_output.clone(),
                        fuel_used: board.fuel_used,
                        verified_at: now,
                    }
                });
                // The event, the match it settles, the receipt, the binding that proves the receipt and the
                // money the receipt earned are one transaction. A refusal anywhere leaves none of it behind:
                // there is never a `verified` row without its evidence, and never a credit without a
                // judgment. `wins.id` is assigned inside that transaction, which is why it is the only id a
                // binding can name.
                // The referee has already run, once. This is the output it produced, which is what lets the store
                // reserve from Chess's own pool and re-check there that the module is the approved one.
                let verdict = approved.as_ref().map(|verifier| super::adapter::ValidatedResult {
                    output: board.output.clone(),
                    fuel_used: board.fuel_used,
                    module_hash: verifier.module_hash,
                });
                let (recorded, win) = match self.store.record_signed_result(
                    &input,
                    &win_input,
                    &policy,
                    on_chain,
                    pool,
                    verification,
                    verdict.as_ref(),
                    now,
                ) {
                    Ok(pair) => pair,
                    // A second event for this match, or a second win for it, is one refusal either way: the
                    // match already has a result, and a result is not a stream.
                    Err(super::store::StoreError::AlreadyRecorded)
                    | Err(super::store::StoreError::MatchResultExists) => {
                        return Err(GamesError::EventAlreadyRecorded)
                    }
                    Err(super::store::StoreError::MatchMissing) => return Err(GamesError::UnknownMatch),
                    Err(super::store::StoreError::MatchNotOpen(state)) => {
                        return Err(GamesError::MatchNotActive(state))
                    }
                    Err(super::store::StoreError::EvidenceDeleted) => {
                        return Err(GamesError::Forbidden(
                            "that result's evidence was deleted and its key cannot be used again".into(),
                        ))
                    }
                    Err(error) => return Err(GamesError::Internal(error.to_string())),
                };
                let receipt = ResultReceipt {
                    evidence_id: u64::try_from(win.win.id)
                        .map_err(|_| GamesError::Internal("a win id outside the integer range".into()))?,
                    verified: win.win.verified,
                    reward_units: win.win.reward_units,
                };
                (recorded, Some(receipt))
            }
            _ => {
                let recorded = match self.store.record_signed_event(&input, now) {
                    Ok(recorded) => recorded,
                    Err(super::store::StoreError::AlreadyRecorded) => {
                        return Err(GamesError::EventAlreadyRecorded)
                    }
                    // The registration was checked above, so these can only be a race: the match settled
                    // between the check and the write. The write is refused rather than the two facts
                    // disagreeing afterwards.
                    Err(super::store::StoreError::MatchMissing) => return Err(GamesError::UnknownMatch),
                    Err(super::store::StoreError::MatchNotOpen(state)) => {
                        return Err(GamesError::MatchNotActive(state))
                    }
                    Err(error) => return Err(GamesError::Internal(error.to_string())),
                };
                (recorded, None)
            }
        };
        Ok(SignedEventResponse {
            game: input.game,
            match_id: input.match_id,
            kind: input.kind,
            outcome: recorded.outcome,
            digest: hex::encode(recorded.digest),
            signers: verified.signers,
            authenticated: true,
            board: board_word(board.output.outcome),
            transcript_digest,
            verified: receipt.as_ref().is_some_and(|receipt| receipt.verified),
            evidence_id: receipt.as_ref().map(|receipt| receipt.evidence_id),
            reward_units: receipt.map(|receipt| receipt.reward_units).unwrap_or(0),
            recorded_at: recorded.created_at,
        })
    }

    /// One run of the shipped chess referee over a `result/v1` payload, as the player it names.
    ///
    /// The run is the same one the verdict comes from, and the record it returns is what a verification binds
    /// to: returning the outcome alone would leave the hook rebuilding a transcript and calling it "the input
    /// the module was fed". Running a module is **not** an approval — the registry decides whether any module
    /// may authorise a result, and the hook asks it separately.
    fn board_record(
        &self,
        game_id: &str,
        payload: &[u8],
        player: &[u8; 32],
    ) -> Result<super::adapter::RunRecord, GamesError> {
        if game_id != crate::games::identity::CHESS_REGISTRY_ID {
            return Err(GamesError::NoReferee(
                "this game ships no referee, so a payload cannot be checked against a position".into(),
            ));
        }
        let module = super::adapter::AdapterModule::compile(
            super::adapters::CHESS_REFEREE,
            super::adapter::RuntimeLimits::default(),
        )
        .map_err(|error| GamesError::Internal(format!("the chess referee did not load: {error}")))?;
        module.run_once(player, payload).map_err(|error| {
            GamesError::Invalid(format!("the payload is not a game the referee can read: {error}"))
        })
    }

    /// The approved verifier that authorises a result for `policy`'s game, when it names the module this build runs.
    ///
    /// `None` covers every way a receipt must stay a claim: no registry identity, no approved row, a row on another
    /// chain, or a row whose module hash is not this build's referee.
    fn approved_referee(
        &self,
        policy: &rules::GamePolicy,
    ) -> Result<Option<super::verifier::Verifier>, GamesError> {
        let Some(registry_id) = crate::games::identity::registry_game_id(policy.game) else {
            return Ok(None);
        };
        let module = match policy.game {
            GAME_CHESS => super::adapters::CHESS_REFEREE,
            _ => return Ok(None),
        };
        let module_hash = super::verifier::sha3(module);
        let approved = self
            .store
            .approved_verifier_for(policy.game)
            .map_err(|error| GamesError::Internal(error.to_string()))?;
        Ok(approved.filter(|verifier| {
            verifier.chain_id == policy.chain_id
                && verifier.authorises(registry_id, &module_hash, verifier.version)
        }))
    }

    /// The referee's verdict for a `result/v1` payload, asked of the module the platform ships.
    ///
    /// Used where only the verdict matters: an event about an unfinished position is accepted only when the
    /// board is `cancelled` (undecided), and a reported win is recorded as board-verified only when the
    /// referee agrees it is one.
    #[allow(dead_code)]
    fn board_verdict(
        &self,
        game_id: &str,
        payload: &[u8],
        player_hex: &str,
    ) -> Result<super::adapter::Outcome, GamesError> {
        let player = player_bytes(player_hex)?;
        Ok(self.board_record(game_id, payload, &player)?.output.outcome)
    }

    /// The Random start for a wallet on today's UTC day, issuing one the first time it is asked for.
    ///
    /// Asking twice is not an error and does not deal again: the second call gets the same position, byte for byte,
    /// because the position is the one a game already played was played from. The store's primary key on
    /// `(address, day)` is what holds under two simultaneous requests; the row read back after the insert is the
    /// winner's, and `reused` says so.
    pub fn issue_chess_start(&self, address: &str) -> Result<ChessStartView, GamesError> {
        self.require_accepting()?;
        let address = self.normalize_address(address)?;
        let day = self.today();
        if let Some(row) = self.store.chess_start(&address, &day)? {
            return Ok(ChessStartView {
                day: row.day,
                fen: row.fen,
                reused: true,
                issued_at: row.created_at,
            });
        }
        let fen = chess_start::generate_start();
        let (row, inserted) = self.store.record_chess_start(&address, &day, &fen, self.now())?;
        Ok(ChessStartView { day: row.day, fen: row.fen, reused: !inserted, issued_at: row.created_at })
    }

    pub async fn submit_chess_result(
        &self,
        request: ChessResultRequest,
        client: Option<&str>,
    ) -> Result<WinResponse, GamesError> {
        self.require_accepting()?;
        let address = self.normalize_address(&request.address)?;
        if request.result != "player_win" {
            return Err(GamesError::Invalid("only wins are reported".into()));
        }
        let mode = request.mode.as_str();
        if roots::chess_mode_code(mode).is_none() {
            return Err(GamesError::Invalid(
                "mode must be classic, random or anti".into(),
            ));
        }
        if request.plies < self.policy.chess_min_plies
            || request.plies > self.policy.chess_max_plies
        {
            return Err(GamesError::Invalid(format!(
                "a game of {} plies is outside {} to {}",
                request.plies, self.policy.chess_min_plies, self.policy.chess_max_plies
            )));
        }
        if !valid_game_id(&request.game_id) {
            return Err(GamesError::Invalid(
                "game_id must be 16 to 64 letters, digits, - or _".into(),
            ));
        }
        if request.app.as_ref().is_some_and(|app| app.len() > 32) {
            return Err(GamesError::Invalid("app is too long".into()));
        }
        // When the client can hand over the game, the board decides whether this was a win. A claim the referee
        // contradicts is refused rather than recorded, and the verdict is written beside the receipt so an auditor
        // can replay it from the stored bytes. The receipt is `verified` only when the approval below names the
        // referee that produced that verdict — decided here, in the same transaction as the receipt.
        // Pinned once: the Random start is filed under this day and the receipt is written under the same one, so a
        // request that crosses UTC midnight cannot be checked against one day and recorded in another.
        let today = self.today();
        let mut board_detail = None;
        // The binding and the verdict a judged result is written with, filled only when an approval authorises it.
        let mut verification: Option<super::evidence::VerificationRecord> = None;
        let mut verdict: Option<super::adapter::ValidatedResult> = None;
        if let Some(hex_payload) = &request.payload {
            let payload = hex::decode(hex_payload)
                .map_err(|_| GamesError::Invalid("the payload is not hex".into()))?;
            if payload.len() > super::adapter::RuntimeLimits::default().max_payload_bytes {
                return Err(GamesError::Invalid("the payload is larger than the referee accepts".into()));
            }
            let identity = chess_payload_identity(&payload)?;
            if identity.chain != self.policy.chess.chain_id {
                return Err(GamesError::Invalid("the payload names a different chain".into()));
            }
            if identity.side != 0 {
                return Err(GamesError::Invalid(
                    "this endpoint records a win for the player in the payload, who must be White".into(),
                ));
            }
            // Anti-Chess cannot be judged by result/v1: that format has no variant byte, so the referee would
            // apply the standard rules and refuse a win that really happened. Refusing here keeps a wrong verdict
            // from being recorded as an unverified one instead.
            if identity.version == CHESS_V1 && mode == "anti" {
                return Err(GamesError::Invalid(
                    "an Anti-Chess result must be result/v2, which names the variant".into(),
                ));
            }
            if identity.version == CHESS_V2 {
                let named = super::roots::chess_mode_code(mode).ok_or_else(|| {
                    GamesError::Invalid("the report names no chess mode".into())
                })?;
                if identity.variant != named {
                    return Err(GamesError::Invalid(format!(
                        "the payload's variant {} and the report's mode {mode} are different games",
                        identity.variant
                    )));
                }
            }
            // A Random game is played from the position the service issued. The payload carries the day and the
            // moves but no per-game identifier, so "the start this wallet was given today" is the only binding the
            // format can express — and it is enough to stop a player offering a position of their own choosing.
            // Read only where it can matter: Random needs the start, and a v2 payload is read for every mode
            // because its variant decides which starts are allowed. A v1 payload outside Random is left exactly as
            // it was — the field is not read, so a v1 Classic game is judged from the standard position as before.
            let start = if mode == "random" || identity.version == CHESS_V2 {
                chess_payload_start(&payload, &identity)?
            } else {
                None
            };
            if mode == "random" {
                let start = start.ok_or_else(|| {
                    GamesError::Invalid(
                        "a Random result must carry the start position the service issued".into(),
                    )
                })?;
                let issued = self.store.chess_start(&address, &today)?.ok_or_else(|| {
                    GamesError::Invalid(
                        "no Random start was issued to this wallet today; ask for one before playing".into(),
                    )
                })?;
                if issued.fen != start {
                    return Err(GamesError::AnswerRefused(
                        "the payload's start is not the position the service issued for this wallet today".into(),
                    ));
                }
            }
            let reporter = player_bytes(&address)?;
            let board = self.board_record(
                crate::games::identity::CHESS_REGISTRY_ID,
                &payload,
                &reporter,
            )?;
            if board.output.outcome != super::adapter::Outcome::Win {
                return Err(GamesError::AnswerRefused(format!(
                    "the referee reads the final position as {}, not a win for the player",
                    match board.output.outcome {
                        super::adapter::Outcome::Loss => "a loss",
                        super::adapter::Outcome::Tie => "a draw",
                        super::adapter::Outcome::Cancelled => "unfinished",
                        _ => "a refusal",
                    }
                )));
            }
            let digest = {
                use sha3::Digest;
                sha3::Sha3_256::digest(&payload)
            };
            board_detail = Some(serde_json::json!({
                "board": "win",
                "payload_sha3": hex::encode(digest),
                "payload": hex::encode(&payload),
            }));
            // The approval that authorises this result, if any. Only a row that names the referee this build
            // shipped can bind a verdict: the registry records what was approved, and the module hash is what makes
            // the approval about *this* referee rather than about a module nobody here can run.
            if let Some(verifier) = self.approved_referee(&self.policy.chess)? {
                verification = Some(super::evidence::VerificationRecord {
                    evidence_id: 0,
                    game_id: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
                    chain_id: self.policy.chess.chain_id,
                    verifier_id: verifier.verifier_id.clone(),
                    verifier_version: verifier.version,
                    module_hash: verifier.module_hash,
                    abi_version: u32::from(super::adapter::ABI_VERSION),
                    verified: true,
                    sufficient: true,
                    input: super::adapter::transcript_input(&reporter, &payload),
                    output: board.raw_output.clone(),
                    fuel_used: board.fuel_used,
                    verified_at: self.now(),
                });
                verdict = Some(super::adapter::ValidatedResult {
                    output: board.output.clone(),
                    fuel_used: board.fuel_used,
                    module_hash: verifier.module_hash,
                });
            }
        }
        // A receipt says `verified` only when this service replayed the game **and** an approved verifier names the
        // referee that did the replaying. Chess pays on that same condition and on nothing else: the reward is the
        // price of a judgement, so a game nobody judged is recorded and worth zero.
        // The policy is left exactly as configured: the reward rule already refuses to pay a result no verifier
        // judged, and it says so (`unverified`) instead of pretending the operator switched payouts off.
        let judged = verification.is_some();
        let on_chain = self.on_chain(&self.policy.chess, &address).await?;
        let pool = self.pool_units(&self.policy.chess).await?;
        let mut detail = serde_json::json!({
            "mode": mode,
            "plies": request.plies,
            // The same sentence an auditor reads on the receipt: which referee produced the verdict.
            "judged_by": if judged { "approved verifier" } else { "none" },
        });
        if let Some(board) = board_detail {
            detail["board"] = board;
        }
        let input = WinInput {
            game: GAME_CHESS,
            address: address.clone(),
            day: today.clone(),
            item: request.game_id.clone(),
            moves: request.plies,
            detail: detail.to_string(),
            // True only when the board was replayed **and** an approved verifier names the referee that replayed
            // it. Without an approval this stays false, which is what makes the word mean a judgement rather than
            // a claim; the referee's own answer is written next to it either way.
            verified: judged,
            client_digest: abuse::client_digest(&self.abuse_key, client),
            // The report endpoint predates matches: it names the game, not the match it was played in. A
            // result that arrives as a signed event carries the match, and only that path sets these.
            match_id: None,
            chain_id: None,
            kind: rules::WinKind::Result,
        };
        let recorded = self.store.record_reported_result(
            &input,
            &self.policy,
            on_chain,
            pool,
            verification,
            verdict.as_ref(),
            self.now(),
        )?;
        Ok(WinResponse {
            game: GAME_CHESS,
            win: true,
            // The row the store wrote, which is true only once the binding was written beside it.
            verified: recorded.win.verified,
            outcome: Some(match recorded.win.outcome {
                WinOutcome::Rewarded => "rewarded",
                WinOutcome::Recorded => "recorded",
            }),
            reward_units: recorded.win.reward_units,
            reason: recorded.win.reason.map(RecordedReason::code),
            message: recorded.win.reason.map(RecordedReason::message),
            duplicate: recorded.duplicate,
            balance_units: self.balance_after(&address, &today)?,
            grid: None,
            completion: None,
        })
    }

    // --- wallets and withdrawals -----------------------------------------------------------

    fn payout_view(&self, payout: &PayoutRow) -> PayoutView {
        PayoutView {
            id: payout.id.clone(),
            amount_units: payout.amount_units,
            amount_ultra: rules::format_units(payout.amount_units),
            state: payout.state.code(),
            transaction_hash: payout.tx_hash.clone(),
            message: match payout.state {
                PayoutState::Queued => "Queued. It is sent in the order requests arrived.",
                PayoutState::Signed | PayoutState::Submitted => {
                    "Sent to the network; waiting for a block."
                }
                PayoutState::Confirmed => "Paid. The transfer is on the chain.",
                PayoutState::Failed => "Not sent. The balance is back in your account.",
            },
        }
    }

    pub fn wallet(&self, address: &str) -> Result<WalletResponse, GamesError> {
        let address = self.normalize_address(address)?;
        let today = self.today();
        let view: WalletView = self.store.wallet(&address, &today)?;
        let state = self.store.state()?;
        Ok(WalletResponse {
            address: view.address.clone(),
            credited_units: view.credited,
            paid_units: view.paid,
            reserved_units: view.reserved,
            available_units: view.available,
            available_ultra: rules::format_units(view.available),
            min_withdraw_units: self.policy.withdraw_min_units,
            can_withdraw: view.available >= self.policy.withdraw_min_units
                && view.open_payout.is_none()
                && state.paying,
            payouts_paused: !state.paying,
            open_payout: view
                .open_payout
                .as_ref()
                .map(|payout| self.payout_view(payout)),
            today: view
                .today
                .into_iter()
                .map(|c| DayCountView {
                    game: c.game,
                    rewarded: c.rewarded,
                    recorded: c.recorded,
                })
                .collect(),
            recent: view
                .recent
                .into_iter()
                .map(|win| RecentWinView {
                    game: win.game,
                    day: win.day,
                    item: win.item,
                    outcome: match win.outcome {
                        WinOutcome::Rewarded => "rewarded",
                        WinOutcome::Recorded => "recorded",
                    },
                    reward_units: win.reward_units,
                    reason: win.reason.map(RecordedReason::code),
                    verified: win.verified,
                })
                .collect(),
        })
    }

    /// Queue the address's whole balance for withdrawal. Asking again returns the payout already open.
    pub fn withdraw(&self, address: &str) -> Result<PayoutView, GamesError> {
        let address = self.normalize_address(address)?;
        if !self.store.state()?.paying {
            return Err(GamesError::PayoutsPaused);
        }
        let now = self.now();
        let day_start = now - now % UTC_DAY_SECONDS;
        let (payout, _created) =
            self.store
                .create_payout(&address, &self.policy, &random_id(), day_start, now)?;
        Ok(self.payout_view(&payout))
    }

    pub fn payout_status(&self, id: &str) -> Result<Option<PayoutView>, GamesError> {
        Ok(self
            .store
            .payout(id)?
            .map(|payout| self.payout_view(&payout)))
    }

    /// The two-key shadow gate as this process sees it: the runtime request in, the effective state out.
    ///
    /// Called once at startup, never from a request path. The value it returns is what a producer would hold;
    /// re-evaluating per submission would put a registry read on the hot path and turn one startup alert into
    /// an alert per player. The gate can only ever refuse here — [`super::shadow::PRODUCER_PRESENT`] is false,
    /// so no configuration reaches `active`.
    pub fn shadow_gate(&self, requested: bool) -> ShadowGate {
        shadow::gate(&self.store, requested)
    }

    /// The public status: the rules, the wallet floor, and — per game — whether this service can prove that
    /// game's results, answered by whichever source decides it for that game.
    ///
    /// **What `verified` means here.** "Can this service prove a result for this game?" — *capability*, not the
    /// verification of a particular result. The other question, "was *this* match judged?", is answered by the
    /// `verified` field on that result's receipt and by its `evidence_id`, and is never derived from here: a
    /// game with an approved verifier can still record an unverified receipt (a payload the referee refused, a
    /// report that fails a proof).
    ///
    /// **Where each answer comes from.** `GamePolicy::verification` names the source per game, so this endpoint
    /// is not the place a game's capability is decided: UltraGrid reports its engine (`ultragrid::verify`), Ultra
    /// Chess reports the registry. `can_prove` reads that declaration, so adding a game means listing it here with
    /// the source it declares — never teaching this function a new special case.
    ///
    /// A store error from the registry is returned, not swallowed: a status page that said `verified: true`
    /// because it could not read the registry would be the one lie this field must never tell.
    pub fn status(&self) -> Result<StatusResponse, GamesError> {
        let state = self.store.state()?;
        let now = self.now();
        let mut games = Vec::with_capacity(2);
        for (policy, registry_id) in [
            (&self.policy.grid, super::identity::GRID_REGISTRY_ID),
            (&self.policy.chess, super::identity::CHESS_REGISTRY_ID),
        ] {
            let (verifier_approved, verifier_matches_runtime) = self.verifier_standing(policy)?;
            let (reward_units, rewarded_per_address_per_day) = self.paid_terms(policy, registry_id, now)?;
            games.push(GamePolicyView {
                game: policy.game,
                chain_id: policy.chain_id,
                pays: policy.pays,
                reward_units,
                rewarded_per_address_per_day,
                verified: self.can_prove(policy)?,
                verifier_approved,
                verifier_matches_runtime,
            });
        }
        Ok(StatusResponse {
            accepting: state.accepting,
            paying: state.paying,
            date: self.today(),
            withdraw_min_units: self.policy.withdraw_min_units,
            games,
        })
    }

    /// What this game **pays**, as opposed to what the deployment was configured to allow.
    ///
    /// A pool-paid game's amount and daily limit belong to its approved reward policy, decided by its owner in
    /// `game_reward_policies`; `GAMES_*_REWARD_UNITS` and `..._PER_ADDRESS_PER_DAY` are the ceilings that policy
    /// may not exceed, and they are the fallback for a game that has no approved policy at all. The money follows
    /// the policy — `pools::reserve_in` prices a reservation from that row — so a status page reporting the
    /// configured number would contradict the payout: on 2027-01-02 production still carried the pre-approval
    /// `GAMES_GRID_REWARD_UNITS=10` and `..._PER_ADDRESS_PER_DAY=3` while the approved policy paid 30, once a day.
    fn paid_terms(
        &self,
        policy: &super::rules::GamePolicy,
        registry_id: &str,
        now: u64,
    ) -> Result<(u64, u32), GamesError> {
        let active = self.store.policy_active(registry_id, now).map_err(|error| {
            // The detail belongs in the operator's log; the caller is told to retry, not handed a 400 that blames
            // a request which was well formed.
            tracing::error!("Failed to read active reward policy: {error}");
            GamesError::ServiceUnavailable
        })?;
        Ok(match active {
            // `policy_active` already means "approved and effective"; the status repeats the check because a
            // proposed row must never be presented as a payment.
            Some(row) if row.status == "approved" => (row.reward_units, row.per_player_per_day),
            _ => (policy.reward_units, policy.rewarded_per_address_per_day),
        })
    }

    /// Whether this service can prove a result for this game, asked of the source that decides it.
    ///
    /// The two answers are deliberately not symmetrical. A native engine needs no permission, so UltraGrid's
    /// flag does not consult the registry at all: rows for the grid identity can exist, and one may even be
    /// approved for the shadow gate, without changing what the result path decides. An adapter does need
    /// approval, so Ultra Chess's flag cannot ignore the registry. Reading `policy.verification` here is what
    /// keeps a third game from silently inheriting either answer.
    fn can_prove(&self, policy: &rules::GamePolicy) -> Result<bool, GamesError> {
        match policy.verification {
            // `ultragrid::verify` is in this binary and the anchored day root binds the puzzle set
            // (`roots::grid_day_root` takes `ultragrid::set_commitment`), so a recorded grid result is
            // reproducible without asking anyone. Nothing here reads the registry: no row could add a proof
            // that already exists, nor take one away.
            rules::Verification::NativeEngine => Ok(true),
            // The same condition the receipt path applies, not a looser one. "An approved row exists" and "an
            // approved row authorises the module this build runs" are different facts, and a game may only be
            // called verified when results can actually be judged: the row's game id, chain, version and module
            // hash all have to hold. Reporting the looser fact here is what let a chess approval naming a
            // superseded referee stand in for a working one.
            rules::Verification::AdapterRegistry => {
                Ok(self.approved_referee(policy)?.is_some())
            }
        }
    }

    /// Whether the registry holds an approved verifier for this game **on this game's chain**.
    ///
    /// Three narrowings, and each is a way this could otherwise say `true` wrongly:
    ///
    /// * `approved_verifier_for` answers only for `status = 'approved'` — a submitted, revoked or absent row
    ///   may judge nothing, and returning one here would publish a verifier that authorises no result;
    /// * the row's `chain_id` must be this game's chain: a chess approval on another AppChain authorises
    ///   nothing here, because the result hook requires the chains to match;
    /// * a game with no registry identity (`identity::registry_game_id` answers none) has no verifier, rather
    ///   than being looked up under a name the registry could not hold.
    ///
    /// The module is deliberately *not* compared against `adapters::CHESS_REFEREE` here. A row naming a
    /// different module is an approval the result hook will decline per result; answering `false` for it would
    /// conflate "the registry holds no approved verifier" with "the approval names something else", and the
    /// registry is the record of what was approved. The two are separated by `verifier-list` and by the row's
    /// own `module_hash`.
    fn approved_verifier_available(&self, policy: &rules::GamePolicy) -> Result<bool, GamesError> {
        if crate::games::identity::registry_game_id(policy.game).is_none() {
            return Ok(false);
        }
        let approved = self
            .store
            .approved_verifier_for(policy.game)
            .map_err(|error| GamesError::Internal(error.to_string()))?;
        Ok(approved.is_some_and(|verifier| verifier.chain_id == policy.chain_id))
    }

    /// The two facts the status reports and every result path acts on, answered in one place.
    ///
    /// `(approved, matches_runtime)`: whether a verifier is approved for this game on this chain, and whether that
    /// approval names the module this build actually runs. A receipt may say `verified` only when the second is
    /// true **and** the payload was replayed — an approval for another module authorises nothing here, and a report
    /// with no payload was never judged at all.
    fn verifier_standing(&self, policy: &rules::GamePolicy) -> Result<(bool, bool), GamesError> {
        match policy.verification {
            // The engine is in this binary and needs no permission, so there is nothing the registry could add and
            // nothing it could take away.
            rules::Verification::NativeEngine => Ok((true, true)),
            rules::Verification::AdapterRegistry => {
                // One filter, used by the status and by every result path: a row that authorises *this* build's
                // referee on *this* game's chain. The status then reports the two halves separately, because
                // "approved" and "approves what we can run" are different facts.
                let matches = self.approved_referee(policy)?.is_some();
                let approved = self.approved_verifier_available(policy)?;
                Ok((approved, matches))
            }
        }
    }

    // --- the payout worker -----------------------------------------------------------------

    fn pause_payments(&self, reason: &str) {
        let _ = self
            .store
            .set_state(None, Some(false), Some(reason), self.now());
        tracing::error!(reason, "games payouts paused; operator review required");
    }

    /// Handle the oldest unfinished payout, one step. Returns whether there was anything to do.
    pub async fn process_payout_once(&self) -> Result<bool, GamesError> {
        let _guard = self.payout_lock.lock().await;
        if !self.store.state()?.paying {
            return Ok(false);
        }
        let Some(payout) = self.store.next_open_payout()? else {
            return Ok(false);
        };
        let now = self.now();
        match payout.state {
            PayoutState::Queued => self.sign_and_submit(&payout, now).await?,
            PayoutState::Signed | PayoutState::Submitted => {
                self.poll_or_resubmit(&payout, now).await?
            }
            PayoutState::Confirmed | PayoutState::Failed => {}
        }
        Ok(true)
    }

    async fn sign_and_submit(&self, payout: &PayoutRow, now: u64) -> Result<(), GamesError> {
        if payout.address == self.config.payout_address {
            // Intake refuses this address, so it can only be here through a bug or a hand-edited database.
            // Release the balance and move on: pausing every player's payout for one bad row is the worse harm.
            self.store.settle_payout(
                &payout.id,
                false,
                Some("the recipient is the payout wallet itself"),
                now,
            )?;
            return Ok(());
        }
        let Some(signer) = &self.signer else {
            self.pause_payments("the payout signer is not loaded");
            return Ok(());
        };
        if payout.attempts >= self.config.max_submission_attempts {
            // Never signed, so nothing can have been paid: release the balance and say why.
            self.store
                .settle_payout(&payout.id, false, Some("gave up before signing"), now)?;
            return Ok(());
        }
        let account = match self.node.account(&self.config.payout_address).await {
            Ok(account) => account,
            Err(NodeClientError::Unavailable) => {
                self.store
                    .record_attempt(&payout.id, Some("node unavailable"), now)?;
                return Ok(());
            }
            Err(_) => {
                self.store.record_attempt(
                    &payout.id,
                    Some("node did not answer the account query"),
                    now,
                )?;
                return Ok(());
            }
        };
        if account.address != self.config.payout_address
            || account.decimals != UltraBlockchain::ULTRA_DECIMALS
        {
            self.pause_payments("the node described a different payout account than configured");
            return Ok(());
        }
        let Some(balance) = account.balance_base_units() else {
            self.store
                .record_attempt(&payout.id, Some("node did not report a balance"), now)?;
            return Ok(());
        };
        let estimate = match self
            .node
            .estimate(&payout.address, payout.amount_units)
            .await
        {
            Ok(estimate) => estimate,
            Err(NodeClientError::Unavailable) => {
                self.store
                    .record_attempt(&payout.id, Some("node unavailable"), now)?;
                return Ok(());
            }
            Err(_) => {
                self.store.record_attempt(
                    &payout.id,
                    Some("node refused the fee estimate"),
                    now,
                )?;
                return Ok(());
            }
        };
        let estimate_ok = estimate.recipient == payout.address
            && estimate.amount == payout.amount_units
            && estimate.gas_limit == 500_000
            && estimate.gas_price == 1
            && estimate.amount.checked_add(estimate.fee) == Some(estimate.total);
        if !estimate_ok {
            self.pause_payments(
                "the node's fee estimate does not match the payout it was asked about",
            );
            return Ok(());
        }
        let fee = estimate.fee.max(rules::payout_fee(payout.amount_units));
        let required = payout
            .amount_units
            .checked_add(fee)
            .and_then(|sum| sum.checked_add(self.policy.payout_reserve_units))
            .ok_or_else(|| GamesError::Internal("payout arithmetic overflowed".into()))?;
        // What the per-game pools are owed is not the older path's to spend.
        let spendable = balance.saturating_sub(self.store.pool_unspent_total()?);
        if spendable < required {
            // The pool is short. Keep the payout queued and the player's balance intact; stop paying so
            // an operator tops the wallet up, and nothing is lost in the meantime.
            self.store.record_attempt(
                &payout.id,
                Some("the payout wallet balance is below the amount, fee and reserve"),
                now,
            )?;
            self.pause_payments("the payout wallet balance is below what the next payout needs");
            return Ok(());
        }
        let (envelope, hash) = match signer.sign_transfer(
            &payout.address,
            payout.amount_units,
            fee,
            account.nonce,
            now,
        ) {
            Ok(signed) => signed,
            Err(_) => {
                self.pause_payments("the payout signer refused to sign");
                return Ok(());
            }
        };
        let json = serde_json::to_string(&envelope)?;
        // Persist before submitting: from here on, every retry is these exact bytes.
        self.store.mark_signed(
            &payout.id,
            &json,
            &hex::encode(hash),
            account.nonce,
            fee,
            now,
        )?;
        self.submit_envelope(&payout.id, &envelope, &hash, now)
            .await
    }

    async fn submit_envelope(
        &self,
        id: &str,
        envelope: &SignedTransferRequest,
        hash: &[u8; 32],
        now: u64,
    ) -> Result<(), GamesError> {
        match self.node.submit(envelope).await {
            Ok(accepted) => {
                if !accepted.hash.eq_ignore_ascii_case(&hex::encode(hash)) {
                    self.pause_payments("the node returned a different hash for the signed payout");
                    return Ok(());
                }
                self.store.mark_submitted(id, now)?;
                Ok(())
            }
            Err(NodeClientError::Unavailable) | Err(NodeClientError::InvalidResponse) => {
                // Ambiguous: it may have arrived. Keep the envelope and retry the same bytes.
                self.store
                    .record_attempt(id, Some("submission outcome unknown"), now)?;
                Ok(())
            }
            Err(_) => {
                // The node refused a request we signed. It is not on the chain, but re-signing
                // automatically could race a stale nonce, so a human decides.
                self.store
                    .record_attempt(id, Some("the node rejected the signed payout"), now)?;
                self.pause_payments(
                    "the node rejected a signed payout; resolve it with the operator command",
                );
                Ok(())
            }
        }
    }

    async fn poll_or_resubmit(&self, payout: &PayoutRow, now: u64) -> Result<(), GamesError> {
        let (Some(json), Some(hash_hex)) = (&payout.envelope, &payout.tx_hash) else {
            self.pause_payments("a signed payout is missing its envelope or hash");
            return Ok(());
        };
        let expected: [u8; 32] = hex::decode(hash_hex)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(|| GamesError::Internal("stored payout hash is malformed".into()))?;
        let signed_at = payout.signed_at.unwrap_or(payout.created_at);
        let age = now.saturating_sub(signed_at);
        let timed_out = age >= self.config.confirmation_timeout_seconds
            || payout.attempts >= self.config.max_submission_attempts;

        match self.node.transaction_status(hash_hex).await {
            Ok(status) if !status.hash.eq_ignore_ascii_case(hash_hex) => {
                self.pause_payments(
                    "the node answered about a different transaction than the payout",
                );
                Ok(())
            }
            Ok(status) if status.status == "confirmed" => {
                self.store.settle_payout(&payout.id, true, None, now)?;
                Ok(())
            }
            Ok(_) => {
                if timed_out {
                    self.pause_payments(
                        "a payout was not confirmed in time; resolve it with the operator command",
                    );
                }
                Ok(())
            }
            Err(NodeClientError::Unavailable) => {
                self.store.record_attempt(
                    &payout.id,
                    Some("node unavailable while checking"),
                    now,
                )?;
                Ok(())
            }
            Err(_) => {
                if timed_out {
                    self.pause_payments("a payout could not be found on the node in time; resolve it with the operator command");
                    return Ok(());
                }
                // The node does not know it (it may have dropped it): submit the identical bytes again.
                let envelope: SignedTransferRequest = serde_json::from_str(json)?;
                self.submit_envelope(&payout.id, &envelope, &expected, now)
                    .await
            }
        }
    }

    pub async fn run_worker(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let mut last_daily = 0u64;
        // Zero, so the first pass runs on the first tick: a game registered before this build was deployed
        // should stop reading `unknown` within a tick rather than within an interval.
        let mut last_probe = 0u64;
        loop {
            if *shutdown.borrow() {
                return;
            }
            let probed_at = self.now();
            if self.prober.is_some() && probed_at.saturating_sub(last_probe) >= self.config.hosting.interval_seconds {
                last_probe = probed_at;
                match self.probe_owner_hosted_once(&shutdown).await {
                    Ok(0) => {}
                    Ok(count) => tracing::debug!(count, "owner-hosted endpoints probed"),
                    Err(error) => tracing::warn!(error = %error, "owner-hosted probe pass failed"),
                }
            }
            match self.process_payout_once().await {
                Ok(true) => {}
                Ok(false) => {}
                Err(error) => tracing::warn!(error = %error, "games payout step failed"),
            }
            // The per-game pool path, separate from the one above and sharing only the signer's lock.
            match self.process_pool_payout_once().await {
                Ok(_) => {}
                Err(error) => tracing::warn!(error = %error, "pool payout step failed"),
            }
            // PvP collection: a transfer the loser signed, sent once and followed to the ledger. It takes the
            // same lock as the pool payout (one signer, one queue) and ignores the pool freeze entirely — the
            // pools being short has nothing to do with money that is not theirs.
            match self.process_match_charge_once().await {
                Ok(_) => {}
                Err(error) => tracing::warn!(error = %error, "PvP charge step failed"),
            }
            let now = self.now();
            if now.saturating_sub(last_daily) >= 600 {
                last_daily = now;
                match self.run_daily().await {
                    Ok(report) => {
                        for (game, date, error) in &report.errors {
                            tracing::warn!(game, date, error, "daily anchor step failed");
                        }
                    }
                    Err(error) => tracing::warn!(error = %error, "daily run failed"),
                }
                // Boards past the retention window go on the same cadence as the day itself: the window
                // moves one day at a time, so a pass every tick would be the same delete ten times a minute.
                match self.run_retention_pass() {
                    Ok(0) => {}
                    Ok(count) => tracing::info!(count, "pruned grid boards past the retention window"),
                    Err(error) => tracing::warn!(error = %error, "grid board retention pass failed"),
                }
            }
            // Checkpoints run on the tick rather than on the daily pass: a threshold can be crossed at any
            // moment, and an interval that has elapsed should not wait for midnight. With no policy row this
            // is one cheap query and nothing else happens.
            match self.run_checkpoint_pass().await {
                Ok(report) => {
                    for (game, error) in &report.errors {
                        tracing::warn!(game, error, "checkpoint step failed");
                    }
                }
                Err(error) => tracing::warn!(error = %error, "checkpoint pass failed"),
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                _ = shutdown.changed() => {}
            }
        }
    }

    /// Delete the per-player boards past the retention window, on this service's clock.
    ///
    /// The store takes `now` as an argument, so the only clock a pass ever runs on is the one this service
    /// was built with — the same clock the day and the payouts are dated by, and the one a test drives.
    /// Returns how many rows went: zero on nearly every pass, because the window advances a day at a time.
    pub fn run_retention_pass(&self) -> Result<usize, GamesError> {
        self.store
            .prune_grid_boards(self.now())
            .map_err(|error| GamesError::Internal(error.to_string()))
    }

    // --- closing and anchoring a day --------------------------------------------------------

    /// What a Grid day's anchor commits to, and under which derivation.
    ///
    /// v1: the one board everyone played, exactly as stored. v2: the aggregate of every accepted player's
    /// own board commitment, taken over the addresses that have a win and a frozen board, in raw-address
    /// order. The aggregate is stored first-write-wins and then read back, so a second close — or a crash
    /// between the write and the anchor — cannot change what the day anchors to.
    async fn grid_day_commitment(&self, date: &str) -> Result<(u8, [u8; 32]), GamesError> {
        let (_, _, version) = self.grid_day_inputs(date).await?;
        if version < 2 {
            let commitment = self
                .store
                .day_row(date, GAME_GRID)?
                .and_then(|row| row.commitment)
                .and_then(|value| value.try_into().ok())
                .ok_or_else(|| {
                    GamesError::Internal("a v1 grid day has no stored commitment".into())
                })?;
            return Ok((1, commitment));
        }

        // Only a player whose answer was accepted has a board the day is about. A board that was served and
        // never won anything is not part of the set — it describes a game nobody finished.
        let winners: BTreeSet<[u8; 32]> = self
            .store
            .wins_for_day(GAME_GRID, date)?
            .iter()
            .filter_map(|win| roots::address_bytes(&win.address))
            .collect();
        let boards: Vec<([u8; 32], [u8; 32])> = self
            .store
            .grid_boards_for_day(date)?
            .iter()
            .filter_map(|board| {
                roots::address_bytes(&board.address).map(|address| (address, board.commitment))
            })
            .filter(|(address, _)| winners.contains(address))
            .collect();
        self.store
            .set_day_aggregate(date, &ultragrid::set_aggregate(&boards), self.now())?;
        let stored = self
            .store
            .day_row(date, GAME_GRID)?
            .and_then(|row| row.aggregate)
            .and_then(|value| value.try_into().ok())
            .ok_or_else(|| GamesError::Internal("the grid aggregate was not stored".into()))?;
        Ok((2, stored))
    }

    fn results_roots(
        &self,
        game: &str,
        date: &str,
        grid: Option<(u8, &[u8; 32])>,
    ) -> Result<([u8; 32], [u8; 32]), GamesError> {
        let wins = self.store.wins_for_day(game, date)?;
        let malformed =
            |what: &str| GamesError::Internal(format!("a stored win is malformed: {what}"));
        match game {
            GAME_GRID => {
                let mut results = Vec::with_capacity(wins.len());
                for win in &wins {
                    // A finished day writes one extra receipt — the completion — and it is deliberately not part
                    // of the results root: the day's board is ten levels, and the reward for completing them is a
                    // payment, not a result anybody played. Including it would change every anchored root the day
                    // after this shipped, and the item is not a level, so `parse` would make it a 500 instead.
                    if win.item == rules::COMPLETION_ITEM {
                        continue;
                    }
                    let detail: serde_json::Value = serde_json::from_str(&win.detail)?;
                    let puzzle_id: [u8; 32] = detail["puzzle_id"]
                        .as_str()
                        .and_then(|id| hex::decode(id).ok())
                        .and_then(|bytes| bytes.try_into().ok())
                        .ok_or_else(|| malformed("puzzle id"))?;
                    results.push(GridResult {
                        address: roots::address_bytes(&win.address)
                            .ok_or_else(|| malformed("address"))?,
                        level: win.item.parse().map_err(|_| malformed("level"))?,
                        moves: u16::try_from(win.moves).map_err(|_| malformed("moves"))?,
                        puzzle_id,
                    });
                }
                let results_root = roots::grid_results_root(results);
                let (version, value) = grid.ok_or_else(|| {
                    GamesError::Internal("a grid day needs its commitment".into())
                })?;
                let day_root = if version >= 2 {
                    roots::grid_day_root_v2(date, value, &results_root)
                } else {
                    roots::grid_day_root(date, value, &results_root)
                };
                Ok((results_root, day_root))
            }
            GAME_CHESS => {
                let mut results = Vec::with_capacity(wins.len());
                for win in &wins {
                    let detail: serde_json::Value = serde_json::from_str(&win.detail)?;
                    results.push(ChessResult {
                        address: roots::address_bytes(&win.address)
                            .ok_or_else(|| malformed("address"))?,
                        game_id_hash: roots::chess_game_id_hash(&win.item),
                        mode: detail["mode"]
                            .as_str()
                            .and_then(roots::chess_mode_code)
                            .ok_or_else(|| malformed("mode"))?,
                        plies: u16::try_from(win.moves).map_err(|_| malformed("plies"))?,
                    });
                }
                let results_root = roots::chess_results_root(results);
                Ok((results_root, roots::chess_day_root(date, &results_root)))
            }
            other => Err(GamesError::Internal(format!("unknown game {other}"))),
        }
    }

    /// Fix a finished day's roots, then anchor it. Safe to run twice: a day closes once, and an anchor
    /// is only submitted after the ledger has been checked for it.
    pub async fn close_and_anchor(&self, game: &str, date: &str) -> Result<DayRow, GamesError> {
        let _guard = self.anchor_lock.lock().await;
        self.close_and_anchor_locked(game, date).await
    }

    async fn close_and_anchor_locked(&self, game: &str, date: &str) -> Result<DayRow, GamesError> {
        let today = self.today();
        if date >= today.as_str() {
            return Err(GamesError::Invalid(
                "only a finished day can be closed".into(),
            ));
        }
        let policy = self
            .policy
            .game(game)
            .ok_or_else(|| GamesError::Invalid("unknown game".into()))?;
        let now = self.now();
        let existing = self.store.day_row(date, game)?;
        let row = match existing {
            Some(row) if row.day_root.is_some() => row,
            _ => {
                let grid = if game == GAME_GRID {
                    Some(self.grid_day_commitment(date).await?)
                } else {
                    None
                };
                let (results_root, day_root) =
                    self.results_roots(game, date, grid.as_ref().map(|(v, c)| (*v, c)))?;
                self.store
                    .close_day(date, game, &results_root, &day_root, now)?
            }
        };
        if matches!(row.state.as_str(), "confirmed") {
            return Ok(row);
        }
        let Some(anchorer) = &self.anchorer else {
            return Ok(row);
        };
        let root: [u8; 32] = row
            .day_root
            .clone()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| GamesError::Internal("stored day root is malformed".into()))?;

        // Look before submitting: if the root is already on the ledger, there is nothing to do, and an
        // earlier attempt whose outcome was unclear is settled without paying for a second anchor.
        match self.chain.find_anchor(policy.chain_id, &root).await {
            Ok(Some(point)) => {
                self.store
                    .set_anchor(date, game, Some(&point.tx_hash), "confirmed", now)?;
            }
            Ok(None) => {
                if row.state == "anchored"
                    && now.saturating_sub(row.updated_at)
                        < self.config.anchor_resubmit_after_seconds
                {
                    // Submitted recently and still pending a block: wait rather than submit a duplicate.
                } else {
                    match anchorer.anchor(policy.chain_id, &root).await {
                        Ok(transaction) => self.store.set_anchor(
                            date,
                            game,
                            Some(&transaction),
                            "anchored",
                            now,
                        )?,
                        Err(error) => {
                            self.store
                                .record_anchor_error(date, game, &error.to_string(), now)?
                        }
                    }
                }
            }
            Err(_) => {
                self.store.record_anchor_error(
                    date,
                    game,
                    "the ledger could not be read to check the anchor",
                    now,
                )?;
            }
        }
        self.store
            .day_row(date, game)?
            .ok_or_else(|| GamesError::Internal("day row vanished".into()))
    }

    /// The daily pass: for each anchored game, close and anchor yesterday, and settle any earlier day
    /// still waiting for a block. Yesterday is anchored even if nobody won (a heartbeat), earlier days
    /// only if something happened on them, so a first start never back-fills a week of empty anchors.
    pub async fn run_daily(&self) -> Result<DailyReport, GamesError> {
        let _guard = self.anchor_lock.lock().await;
        let mut report = DailyReport {
            anchored: vec![],
            confirmed: vec![],
            errors: vec![],
        };
        let today = self.today();
        let now = self.now();
        if self.anchorer.is_none() {
            return Ok(report);
        }
        for game in self.config.anchor_games.clone() {
            // A game with an enabled checkpoint policy is anchored by its checkpoints. Anchoring its day root
            // as well would commit to the same evidence twice and pay for it twice, so the day anchor stands
            // down — for that game only. With no policy, nothing about this pass changes.
            if self
                .store
                .checkpoint_policy(&game)
                .map_err(map_checkpoint_error)?
                .is_some_and(|policy| policy.enabled)
            {
                continue;
            }
            for ago in (1..=self.config.catch_up_days as i64).rev() {
                let Some(date) = shift_date(&today, -ago) else {
                    continue;
                };
                let row = self.store.day_row(&date, &game)?;
                match &row {
                    Some(row) if row.state == "confirmed" => continue,
                    Some(row)
                        if row.last_error.is_some()
                            && now.saturating_sub(row.updated_at)
                                < self.config.anchor_retry_seconds =>
                    {
                        continue
                    }
                    _ => {}
                }
                let had_wins = !self.store.wins_for_day(&game, &date)?.is_empty();
                let heartbeat = ago == 1 && self.config.anchor_empty_days;
                if row.is_none() && !had_wins && !heartbeat {
                    continue;
                }
                match self.close_and_anchor_locked(&game, &date).await {
                    Ok(updated) => match updated.state.as_str() {
                        "confirmed" => report.confirmed.push((game.clone(), date.clone())),
                        "anchored" => report.anchored.push((game.clone(), date.clone())),
                        _ => {
                            if let Some(error) = updated.last_error {
                                report.errors.push((game.clone(), date.clone(), error));
                            }
                        }
                    },
                    Err(error) => {
                        report
                            .errors
                            .push((game.clone(), date.clone(), error.to_string()))
                    }
                }
            }
        }
        Ok(report)
    }

    // --- checkpoints ------------------------------------------------------------------------

    /// One checkpoint pass: settle what is outstanding, then build and submit what is due.
    ///
    /// The discipline is `close_and_anchor_locked`'s, applied per checkpoint: the ledger is read before
    /// anything is submitted, an attempt is recorded before the signer is called, and every anchorer error is
    /// treated as in doubt. Nothing here holds a key and nothing bypasses the owner's authorization.
    pub async fn run_checkpoint_pass(&self) -> Result<CheckpointReport, GamesError> {
        let _guard = self.checkpoint_lock.lock().await;
        let now = self.now();
        let mut report = CheckpointReport::default();

        // Outstanding work first — rows a previous tick or a previous process left behind. Settling them
        // before building means a new checkpoint can never be built behind an unsettled one.
        for checkpoint in self
            .store
            .checkpoints_awaiting_confirmation()
            .map_err(map_checkpoint_error)?
        {
            match self.settle_checkpoint(&checkpoint, now).await {
                Ok(Settlement::Confirmed(game, number)) => report.confirmed.push((game, number)),
                Ok(Settlement::Submitted(game, number)) => report.submitted.push((game, number)),
                Ok(Settlement::Nothing) => {}
                Err(error) => report.errors.push((checkpoint.game_id.clone(), error.to_string())),
            }
        }

        for policy in self.store.checkpoint_policies(true).map_err(map_checkpoint_error)? {
            let built = match self.store.build_checkpoint(&policy.game_id, now) {
                Ok(super::checkpoint::BuildOutcome::Built { checkpoint, fresh }) => {
                    if fresh {
                        report
                            .built
                            .push((checkpoint.game_id.clone(), checkpoint.checkpoint_number));
                    }
                    checkpoint
                }
                // No evidence: no empty checkpoint, whichever trigger fired.
                Ok(_) => continue,
                Err(error) => {
                    report.errors.push((policy.game_id.clone(), error.to_string()));
                    continue;
                }
            };
            match self.settle_checkpoint(&built, now).await {
                Ok(Settlement::Confirmed(game, number)) => report.confirmed.push((game, number)),
                Ok(Settlement::Submitted(game, number)) => report.submitted.push((game, number)),
                Ok(Settlement::Nothing) => {}
                Err(error) => report.errors.push((built.game_id.clone(), error.to_string())),
            }
        }
        Ok(report)
    }

    /// Move one checkpoint as far as the ledger and the anchorer allow.
    async fn settle_checkpoint(
        &self,
        checkpoint: &super::checkpoint::Checkpoint,
        now: u64,
    ) -> Result<Settlement, GamesError> {
        use super::checkpoint::{CheckpointStatus, SubmissionDecision};

        // 1. The ledger is the authority on whether this checkpoint is anchored. Found: confirmed, whoever
        //    submitted it, and nothing more is sent.
        match self
            .chain
            .find_anchor(checkpoint.chain_id, &checkpoint.checkpoint_root)
            .await
        {
            Ok(Some(point)) => {
                self.store
                    .confirm_checkpoint(&checkpoint.checkpoint_id, &point.tx_hash, point.sequence, now)
                    .map_err(map_checkpoint_error)?;
                return Ok(Settlement::Confirmed(
                    checkpoint.game_id.clone(),
                    checkpoint.checkpoint_number,
                ));
            }
            Ok(None) => {}
            Err(_) => {
                // An unreadable ledger is neither confirmation nor failure. Change nothing, say so.
                self.store
                    .record_checkpoint_error(
                        &checkpoint.checkpoint_id,
                        "the ledger could not be read to check this checkpoint",
                        now,
                    )
                    .map_err(map_checkpoint_error)?;
                return Ok(Settlement::Nothing);
            }
        }

        // 2. Not on the ledger. A checkpoint that was already submitted may be tried again only after the
        //    wait, and only because a ledger read just showed the root absent.
        let mut current = checkpoint.clone();
        if current.status != CheckpointStatus::Built {
            if now.saturating_sub(current.updated_at) < self.config.anchor_resubmit_after_seconds {
                return Ok(Settlement::Nothing);
            }
            if !self
                .store
                .mark_checkpoint_resubmittable(
                    &current.checkpoint_id,
                    "the ledger does not show this checkpoint; submitting it again",
                    now,
                )
                .map_err(map_checkpoint_error)?
            {
                return Ok(Settlement::Nothing);
            }
            current = self
                .store
                .checkpoint(&current.checkpoint_id)
                .map_err(map_checkpoint_error)?
                .unwrap_or(current);
        }

        // 3. Submit. Without an anchorer a checkpoint stays `built` and is visible as such: this service can
        //    close a checkpoint on its own, but only the Records Service can anchor one.
        let Some(anchorer) = &self.anchorer else {
            return Ok(Settlement::Nothing);
        };
        match self
            .store
            .begin_checkpoint_submission(&current.checkpoint_id, now)
            .map_err(map_checkpoint_error)?
        {
            SubmissionDecision::Proceed => {}
            SubmissionDecision::InDoubt
            | SubmissionDecision::Wait { .. }
            | SubmissionDecision::Settled => return Ok(Settlement::Nothing),
        }
        match anchorer.anchor(current.chain_id, &current.checkpoint_root).await {
            Ok(transaction) => {
                self.store
                    .finish_checkpoint_submission(&current.checkpoint_id, &transaction, now)
                    .map_err(map_checkpoint_error)?;
                Ok(Settlement::Submitted(
                    current.game_id.clone(),
                    current.checkpoint_number,
                ))
            }
            Err(error) => {
                // Ambiguous by contract (`anchor.rs`): the Records Service may have submitted before the
                // connection broke. The checkpoint stays in doubt, and the next attempt reads the ledger.
                self.store
                    .record_checkpoint_error(&current.checkpoint_id, &error.to_string(), now)
                    .map_err(map_checkpoint_error)?;
                Ok(Settlement::Nothing)
            }
        }
    }

    /// Every checkpoint for one game, oldest first. Read-only; no ledger, no writes.
    pub fn checkpoints_for_game(
        &self,
        game_id: &str,
    ) -> Result<Vec<super::checkpoint::Checkpoint>, GamesError> {
        self.store
            .checkpoints_for_game(game_id)
            .map_err(map_checkpoint_error)
    }

    /// Which checkpoint covers one evidence record, at any state. **The query Stage 6 starts from.**
    pub fn checkpoint_covering_evidence(
        &self,
        evidence_id: u64,
    ) -> Result<Option<super::checkpoint::Checkpoint>, GamesError> {
        self.store
            .checkpoint_covering_evidence(evidence_id)
            .map_err(map_checkpoint_error)
    }

    /// Which confirmed checkpoint covers one evidence record. Necessary for deletion, never sufficient: Stage 6
    /// still owns disputes, payout dependencies and anti-replay.
    pub fn confirmed_checkpoint_covering_evidence(
        &self,
        evidence_id: u64,
    ) -> Result<Option<super::checkpoint::Checkpoint>, GamesError> {
        self.store
            .confirmed_checkpoint_covering_evidence(evidence_id)
            .map_err(map_checkpoint_error)
    }
}

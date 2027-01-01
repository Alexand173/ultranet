//! Match registration: the server-recognised game that a signed event is attached to.
//!
//! A signed event (`event.rs`) proves *who said the game is over*. It does not prove that the game exists:
//! the match id, the two addresses and the chain are all fields the client chooses. Without a registration
//! step a client could invent a match, name any address as the opponent, and have the service record a
//! resignation that never happened. This module is the missing half — the declaration, signed by the players
//! themselves, that a match exists — and the service refuses an event for a match nobody registered.
//!
//! # Two signatures, one message
//!
//! Registration is a signed statement, not a session: the same reason the events carry signatures instead of
//! a token. Its message is
//!
//! ```text
//! digest = SHA3-256(
//!     "UltraNet/game-match/v1"
//!   || u32le(len) || game_id       the registry game id: 32 lowercase hex characters
//!   || u32le(chain_id)
//!   || u32le(len) || match_id      16..64 of [a-z0-9_-]
//!   || u32le(len) || white         the white player's address, 64 lowercase hex
//!   || u32le(len) || black         the black player's address, 64 lowercase hex
//!   || u32le(len) || nonce         16..64 lowercase hex characters
//!   || u64le(timestamp)            seconds since the epoch
//! )
//! ```
//!
//! # The second declaration, when the mode is agreed
//!
//! A Classic match is the message above. A match that is not Classic has to say so **before the first move**, and
//! the statement has to be one both players signed — otherwise a player could join a game believing one ruleset and
//! settle it under another. So a declaration that names a mode uses its own domain and carries one more field:
//!
//! ```text
//! digest = SHA3-256(
//!     "UltraNet/game-match/v2"
//!   || u32le(len) || game_id
//!   || u32le(chain_id)
//!   || u32le(len) || match_id
//!   || u32le(len) || white
//!   || u32le(len) || black
//!   || u32le(len) || mode          "classic" or "anti"
//!   || u32le(len) || nonce
//!   || u64le(timestamp)
//! )
//! ```
//!
//! Two domains, not one domain with an optional tail: the shorter message stays exactly what it was, so every
//! signature a client has already been taught to build still verifies and still means Classic, and a v1 signature can
//! never be read as authorising a match whose mode it does not name. The `mode` field sits between `black` and
//! `nonce` because every other proof in this service groups the length-prefixed strings together and puts the
//! integers last.
//!
//! **A match between two wallets is not active until both have signed.** The creator signs first and the row
//! stays `pending`; the opponent signs the same match — their own nonce and timestamp, the same participants —
//! and the row becomes `active`. This is what makes an invented opponent impossible: naming an address the
//! creator does not control produces a match that can never be played, and therefore never settled.
//!
//! **A match against a machine is one signature, and says so.** One side may be [`NO_WALLET`], which is how a
//! game against a local computer is declared. No key hashes to that address, so there is no second party whose
//! consent could be forged and nothing to wait for: the match is active on creation. It grants the machine no
//! authority — a resignation *by* a machine is refused by `event.rs`, and a draw against one collects no second
//! signature — and it lets the player who is actually playing resign a game whose opponent is a program.
//!
//! # What a registration is not
//!
//! It is not a result, not a reward and not a claim that a game was played. It records who is playing, on which
//! chain, under which game, and it is the row an event is then checked against. Nothing here moves money, and
//! chess stays `record_only` whatever this table says.

use super::event::{self, EventProof};
use crate::QuantumKeyPair;
use sha3::{Digest, Sha3_256};
use thiserror::Error;

/// The domain separator. Changing it invalidates every registration a client has been taught to build.
pub const MATCH_DOMAIN: &str = "UltraNet/game-match/v1";
/// The domain of a declaration that names the ruleset it is played under.
///
/// Its own domain rather than a flag in the first one, because the first message has no room for a field: a
/// `v1` signature is a statement about a Classic match and nothing else, and a client that has not been taught the
/// mode cannot accidentally authorise one.
pub const MATCH_DOMAIN_V2: &str = "UltraNet/game-match/v2";
/// The address that means *this side has no wallet*: a computer opponent. No key hashes to it.
pub const NO_WALLET: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// The most hex a key or signature may be; the same ceiling `event.rs` and `verifier.rs` set.
const MAX_HEX_CHARS: usize = 16_384;

/// Where a match is in its life. The order is the rule: a match is declared, then played, then settled once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchState {
    /// Declared by one participant; the other has not signed yet.
    Pending,
    /// Both participants have signed (or one, against a machine). Events may be submitted.
    Active,
    /// Both stakes are held and a player has begun the game. The only state a staked match is played in, and the
    /// only way into it is [`start_digest`]'s signature plus two held stakes. A match against a machine never
    /// reaches it: there is nobody to stake against, and nothing to charge when the game ends.
    Playing,
    /// An event decided it. Nothing else may be recorded for it.
    Settled,
}

impl MatchState {
    pub fn code(self) -> &'static str {
        match self {
            MatchState::Pending => "pending",
            MatchState::Active => "active",
            MatchState::Playing => "playing",
            MatchState::Settled => "settled",
        }
    }

    pub fn parse(value: &str) -> Option<MatchState> {
        match value {
            "pending" => Some(MatchState::Pending),
            "active" => Some(MatchState::Active),
            "playing" => Some(MatchState::Playing),
            "settled" => Some(MatchState::Settled),
            _ => None,
        }
    }

    /// Whether an event may still be recorded for a match in this state.
    ///
    /// `Active` is included on purpose: a match against a machine is active from its declaration and never has a
    /// stake, so requiring `Playing` here would make a single-player resignation impossible to settle.
    pub fn may_settle(self) -> bool {
        matches!(self, MatchState::Active | MatchState::Playing)
    }
}

/// Which signature of the declaration this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchAction {
    /// The first participant declares the match.
    Create,
    /// The second participant accepts it. The message is the same; only the signer differs.
    Join,
}

impl MatchAction {
    pub fn parse(value: &str) -> Option<MatchAction> {
        match value {
            "create" => Some(MatchAction::Create),
            "join" => Some(MatchAction::Join),
            _ => None,
        }
    }
}

/// The ruleset a PvP match is agreed to be played under.
///
/// It is fixed by the declaration, before the first move, and the match row keeps it: the transcript, the referee's
/// variant and the receipt all read the mode from there rather than from a request that could disagree.
///
/// Random is deliberately absent. A Random game is played from a position the service issues to one wallet for one
/// day, and a match carries no start position — combining them would need a field this declaration does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PvpMode {
    Classic,
    Anti,
}

impl PvpMode {
    /// The word the row stores, the clients send, and the receipt reports.
    pub fn code(self) -> &'static str {
        match self {
            PvpMode::Classic => "classic",
            PvpMode::Anti => "anti",
        }
    }

    pub fn parse(value: &str) -> Option<PvpMode> {
        match value {
            "classic" => Some(PvpMode::Classic),
            "anti" => Some(PvpMode::Anti),
            _ => None,
        }
    }

    /// The variant byte a `result/v2` payload carries for this mode, in the referee's own numbering.
    ///
    /// Pinned against [`super::roots::chess_mode_code`] by a test, so the declaration's idea of "anti" and the
    /// payload's idea of "anti" can never be two different games.
    pub fn variant(self) -> u8 {
        match self {
            PvpMode::Classic => 0,
            PvpMode::Anti => 2,
        }
    }
}

/// The fields a registration signature covers, in the canonical order documented above.
///
/// `mode` is the whole difference between the two domains: `None` is the `v1` message, which is Classic by
/// definition, and `Some` is `v2`, which names the ruleset the match is played under.
#[derive(Clone, Debug)]
pub struct MatchFields<'a> {
    pub game_id: &'a str,
    pub chain_id: u32,
    pub match_id: &'a str,
    pub white: &'a str,
    pub black: &'a str,
    pub mode: Option<PvpMode>,
    pub nonce: &'a str,
    pub timestamp: u64,
}

/// A registration that verified: who proved it, and what state that puts the match in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedMatch {
    pub digest: [u8; 32],
    /// The address the signature proved — derived from the key, never claimed.
    pub signer: String,
    /// `Active` when the other side has no wallet, `Pending` when it must still sign.
    pub state: MatchState,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MatchError {
    #[error("the match declaration is not well formed: {0}")]
    Invalid(&'static str),
    #[error("the declaration's timestamp is outside the accepted window")]
    StaleTimestamp,
    #[error("a match declaration carries exactly one signature, and this one has {0}")]
    WrongSignatureCount(usize),
    #[error("the signature does not verify against the key it names")]
    BadProof,
    #[error("the signer is neither player of the match it declares")]
    NotAParticipant,
    #[error("both players of a match cannot be the same wallet")]
    SameWallet,
}

/// The bytes a participant signs, before hashing.
pub fn match_preimage(fields: &MatchFields<'_>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(256);
    match fields.mode {
        None => bytes.extend_from_slice(MATCH_DOMAIN.as_bytes()),
        Some(_) => bytes.extend_from_slice(MATCH_DOMAIN_V2.as_bytes()),
    }
    for part in [fields.game_id, fields.match_id] {
        // The game id and the match id are both length-prefixed, so the two cannot be re-split at the seam.
        bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
        bytes.extend_from_slice(part.as_bytes());
        if part == fields.game_id {
            bytes.extend_from_slice(&fields.chain_id.to_le_bytes());
        }
    }
    for part in [fields.white, fields.black] {
        bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    // Only the second domain has a mode: the first message is Classic by definition, and writing a mode there would
    // be a second spelling of the same statement.
    if let Some(mode) = fields.mode {
        let mode = mode.code();
        bytes.extend_from_slice(&(mode.len() as u32).to_le_bytes());
        bytes.extend_from_slice(mode.as_bytes());
    }
    bytes.extend_from_slice(&(fields.nonce.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.nonce.as_bytes());
    bytes.extend_from_slice(&fields.timestamp.to_le_bytes());
    bytes
}

/// The digest a wallet signs: SHA3-256 over [`match_preimage`], the shape every UltraNet signature has.
pub fn match_digest(fields: &MatchFields<'_>) -> [u8; 32] {
    Sha3_256::digest(match_preimage(fields)).into()
}

/// Whether `address` is one of the two players of a declaration.
// --- the PvP stake: a pre-signed transfer, bound to one match --------------------------------------
//
// A PvP win is paid out of the **loser's wallet**, not out of a pool, so the service cannot pay it the way it
// pays a pool reward: it holds no key that may move a player's money. What it holds instead is a transfer the
// payer signed in advance, and a binding that says exactly what that transfer is for:
//
// ```text
// digest = SHA3-256(
//     "UltraNet/match-stake/v1"
//   || u32le(len) || match_id      the match this transfer may be used for, and no other
//   || u32le(len) || payer         64 lowercase hex, the wallet the transfer spends from
//   || u32le(len) || payee         the only wallet it may be paid to: the opponent
//   || u64le(amount_units)         exactly 100, the same as a pool reward
//   || u32le(len) || nonce         the transfer's own service nonce, which the ledger accepts once
//   || u64le(expires_at)           after this the stake is dead and must not be sent
//   || envelope_hash[32]           SHA3-256 of the exact transfer bytes, so the fee cannot be raised
// )
// ```
//
// The transfer bytes travel beside this binding and are stored with it. The service verifies what it can prove
// — that the payer signed this exact match, opponent, amount, nonce and deadline — and stores the pair keyed by
// `(match_id, payer)`. Consuming it is `GamesStore::stake_charge`: one row per match, written before anything
// is submitted, so a finish can be charged once and a second submission finds the charge rather than a second
// transfer.

/// The domain separator for a stake binding. Changing it invalidates every stake a client has been taught to
/// build, which is the point of having one.
pub const STAKE_DOMAIN: &str = "UltraNet/match-stake/v1";
/// What a PvP win is worth: the same 100 base units every chess win is worth, in every mode.
pub const PVP_STAKE_UNITS: u64 = 100;

/// The fee floor for a stake of `amount_units`, asked of the node's own function instead of re-derived here.
///
/// `UltraBlockchain::minimum_transfer_fee` is what admits a transfer (`src/lib.rs`, "Fee is too low! Minimum: …"),
/// what `/api/transaction/estimate` quotes (`src/api.rs`), what the faucet checks, and what this platform asks for
/// its own payouts (`rules::payout_fee`). One formula, one answer, no second copy to drift from.
///
/// The async validator inlines its own `tx.amount / 100` (`src/async_validator.rs`), which is the same rule above
/// 100 base units and **looser below it** — it answers 0 where the node's own minimum is 1. The node's rule is the
/// stricter of the two, so a stake that clears it clears both, and the service can never hold a transfer the node
/// would refuse. `amount_units == 0` answers 0, which no stake can reach: the amount check refuses anything but
/// exactly [`PVP_STAKE_UNITS`] before the fee is read.
pub fn stake_fee_floor(amount_units: u64) -> u64 {
    crate::UltraBlockchain::minimum_transfer_fee(amount_units)
}
/// The longest a stake may stay claimable. An authority to take money that survives for a year is not a stake.
pub const MAX_STAKE_LIFETIME_SECONDS: u64 = 24 * 3_600;

/// What a stake commits to. Every field is in the digest, so none of them can be changed after signing.
pub struct StakeBinding<'a> {
    pub match_id: &'a str,
    pub payer: &'a str,
    pub payee: &'a str,
    pub amount_units: u64,
    pub nonce: &'a str,
    pub expires_at: u64,
    /// SHA3-256 of the exact bytes of the signed transfer the server will hold. The transfer's own fee is
    /// what the payer spends, so the binding has to cover the whole envelope: a server that swapped in a
    /// costlier transfer with the same recipient and amount would otherwise be spending the payer's money.
    pub envelope_hash: [u8; 32],
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StakeError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    Mismatch(&'static str),
    #[error("that stake has already been used")]
    AlreadyClaimed,
    #[error("that stake has expired")]
    Expired,
    #[error("{0}")]
    NotFound(&'static str),
    #[error("{0}")]
    Conflict(&'static str),
    #[error("{0}")]
    Store(String),
}

impl From<super::store::StoreError> for StakeError {
    fn from(error: super::store::StoreError) -> Self {
        StakeError::Store(error.to_string())
    }
}

pub fn stake_digest(binding: &StakeBinding<'_>) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(STAKE_DOMAIN.as_bytes());
    for text in [binding.match_id, binding.payer, binding.payee] {
        hasher.update((text.len() as u32).to_le_bytes());
        hasher.update(text.as_bytes());
    }
    hasher.update(binding.amount_units.to_le_bytes());
    hasher.update((binding.nonce.len() as u32).to_le_bytes());
    hasher.update(binding.nonce.as_bytes());
    hasher.update(binding.expires_at.to_le_bytes());
    hasher.update(binding.envelope_hash);
    hasher.finalize().into()
}

/// The rules a stake must satisfy before its signature is even looked at.
pub fn check_stake(binding: &StakeBinding<'_>, now: u64) -> Result<(), StakeError> {
    if !event::valid_match_id(binding.match_id) {
        return Err(StakeError::Invalid("match_id is not 16..64 of [a-z0-9_-]"));
    }
    if !event::valid_address(binding.payer) || !event::valid_address(binding.payee) {
        return Err(StakeError::Invalid("a stake address is not 64 lowercase hex characters"));
    }
    // A stake against a machine is not a stake: nobody's wallet may be charged for a game a program played.
    if binding.payer == binding.payee || binding.payee == NO_WALLET || binding.payer == NO_WALLET {
        return Err(StakeError::Invalid("the two sides of a stake must be different wallets"));
    }
    if binding.amount_units != PVP_STAKE_UNITS {
        return Err(StakeError::Mismatch("a PvP stake is exactly 100 base units"));
    }
    if !(16..=64).contains(&binding.nonce.len())
        || !binding
            .nonce
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(StakeError::Invalid("the nonce is not 16..64 lowercase hex characters"));
    }
    if binding.expires_at <= now {
        return Err(StakeError::Expired);
    }
    if binding.expires_at > now.saturating_add(MAX_STAKE_LIFETIME_SECONDS) {
        return Err(StakeError::Invalid("a stake may not outlive the next 24 hours"));
    }
    Ok(())
}

/// What a settled match claims from the stakes: one winner and one loser, both real wallets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StakeClaim {
    pub winner: String,
    pub loser: String,
}

/// Authenticate a stake: the shape first, then the payer's signature over exactly these fields.
pub fn verify_stake(
    binding: &StakeBinding<'_>,
    proof: &EventProof,
    now: u64,
) -> Result<(), StakeError> {
    check_stake(binding, now)?;
    if proof.public_key.is_empty()
        || proof.public_key.len() > MAX_HEX_CHARS
        || proof.signature.is_empty()
        || proof.signature.len() > MAX_HEX_CHARS
    {
        return Err(StakeError::Invalid("the stake carries no usable proof"));
    }
    let public_key = hex::decode(&proof.public_key)
        .map_err(|_| StakeError::Invalid("the public key is not hex"))?;
    let signature =
        hex::decode(&proof.signature).map_err(|_| StakeError::Invalid("the signature is not hex"))?;
    if !QuantumKeyPair::verify(&public_key, &stake_digest(binding), &signature) {
        return Err(StakeError::Invalid("the stake is not signed over these terms"));
    }
    // The signature must be the payer's own. A stake a bystander signed authorises nothing.
    if QuantumKeyPair::address_from_public_key(&public_key) != binding.payer {
        return Err(StakeError::Invalid("the stake is signed by somebody other than the payer"));
    }
    Ok(())
}

pub fn is_participant(fields: &MatchFields<'_>, address: &str) -> bool {
    address == fields.white || address == fields.black
}

/// Everything that can be refused without touching a signature.
pub fn check_shape(fields: &MatchFields<'_>) -> Result<(), MatchError> {
    if !super::identity::is_registry_game_id(fields.game_id) {
        return Err(MatchError::Invalid("game_id is not a registry game id"));
    }
    if fields.chain_id == 0 {
        return Err(MatchError::Invalid("chain_id is zero"));
    }
    if !event::valid_match_id(fields.match_id) {
        return Err(MatchError::Invalid("match_id is not 16..64 of [a-z0-9_-]"));
    }
    if !event::valid_address(fields.white) || !event::valid_address(fields.black) {
        return Err(MatchError::Invalid("a player address is not 64 lowercase hex characters"));
    }
    if fields.white == fields.black {
        return Err(MatchError::SameWallet);
    }
    if !(16..=64).contains(&fields.nonce.len())
        || !fields
            .nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(MatchError::Invalid("the nonce is not 16..64 lowercase hex characters"));
    }
    Ok(())
}

/// Authenticate one match declaration. Pure: the clock is an argument, so a test can place it anywhere.
///
/// Exactly one signature, and the signer must be one of the two players. The state the declaration puts the
/// match in follows from who the *other* player is: a wallet to be waited for, or no wallet at all.
pub fn verify(
    fields: &MatchFields<'_>,
    proofs: &[EventProof],
    now: u64,
) -> Result<VerifiedMatch, MatchError> {
    check_shape(fields)?;
    if fields.timestamp.abs_diff(now) > event::PROOF_WINDOW_SECONDS {
        return Err(MatchError::StaleTimestamp);
    }
    if proofs.len() != 1 {
        return Err(MatchError::WrongSignatureCount(proofs.len()));
    }
    let proof = &proofs[0];
    if proof.public_key.is_empty()
        || proof.public_key.len() > MAX_HEX_CHARS
        || proof.signature.is_empty()
        || proof.signature.len() > MAX_HEX_CHARS
    {
        return Err(MatchError::BadProof);
    }
    let digest = match_digest(fields);
    let public_key = hex::decode(&proof.public_key).map_err(|_| MatchError::BadProof)?;
    let signature = hex::decode(&proof.signature).map_err(|_| MatchError::BadProof)?;
    if !QuantumKeyPair::verify(&public_key, &digest, &signature) {
        return Err(MatchError::BadProof);
    }
    let signer = QuantumKeyPair::address_from_public_key(&public_key);
    if !is_participant(fields, &signer) {
        return Err(MatchError::NotAParticipant);
    }
    let opponent = if signer == fields.white { fields.black } else { fields.white };
    let state = if opponent == NO_WALLET {
        MatchState::Active
    } else {
        MatchState::Pending
    };
    Ok(VerifiedMatch { digest, signer, state })
}

/// The domain separator for beginning a staked game.
///
/// It is its own message for the same reason every other UltraNet signature has one: a signature that *starts* a
/// game must not be readable as one that *declares* it. The two cover different facts — a declaration names the
/// players, a start names the moment both stakes are in — and a shared domain would let whichever is shorter be
/// replayed as the other.
pub const START_DOMAIN: &str = "UltraNet/game-start/v1";

/// The fields a start signature covers, in the canonical order documented here.
///
/// ```text
/// digest = SHA3-256(
///     "UltraNet/game-start/v1"
///   || u32le(len) || game_id
///   || u32le(chain_id)
///   || u32le(len) || match_id
///   || u32le(len) || nonce
///   || u64le(timestamp)
/// )
/// ```
///
/// **No players are named, and that is deliberate.** Which wallets may start a given match is a fact about the
/// match row, not about the message: a message that carried the players could be signed by a stranger claiming a
/// participation it does not have, and the service would have to disagree with the message it just verified.
#[derive(Clone, Debug)]
pub struct StartFields<'a> {
    pub game_id: &'a str,
    pub chain_id: u32,
    pub match_id: &'a str,
    pub nonce: &'a str,
    pub timestamp: u64,
}

/// A start that verified: the digest it covered, and the address it proved.
///
/// The address is derived from the key, never claimed — and it is still the caller's business to check that it is
/// one of the match's two players.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedStart {
    pub digest: [u8; 32],
    pub signer: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StartError {
    #[error("the start is not well formed: {0}")]
    Invalid(&'static str),
    #[error("the start's timestamp is outside the accepted window")]
    StaleTimestamp,
    #[error("a start carries exactly one signature, and this one has {0}")]
    WrongSignatureCount(usize),
    #[error("the signature does not verify against the key it names")]
    BadProof,
}

/// The bytes a participant signs to begin a match, before hashing.
pub fn start_preimage(fields: &StartFields<'_>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(128);
    bytes.extend_from_slice(START_DOMAIN.as_bytes());
    // Length-prefixed, in the same shape as a declaration, so the id and the nonce cannot be re-split at a seam.
    // Written out rather than looped: a loop that inserts the chain after "the game id" would insert it twice if
    // the match id ever happened to be the game id, and the bytes are the contract.
    bytes.extend_from_slice(&(fields.game_id.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.game_id.as_bytes());
    bytes.extend_from_slice(&fields.chain_id.to_le_bytes());
    bytes.extend_from_slice(&(fields.match_id.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.match_id.as_bytes());
    bytes.extend_from_slice(&(fields.nonce.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.nonce.as_bytes());
    bytes.extend_from_slice(&fields.timestamp.to_le_bytes());
    bytes
}

/// The digest a wallet signs to begin a match.
pub fn start_digest(fields: &StartFields<'_>) -> [u8; 32] {
    Sha3_256::digest(start_preimage(fields)).into()
}

/// Everything about a start that can be refused without touching a signature.
pub fn check_start_shape(fields: &StartFields<'_>) -> Result<(), StartError> {
    if !super::identity::is_registry_game_id(fields.game_id) {
        return Err(StartError::Invalid("game_id is not a registry game id"));
    }
    if fields.chain_id == 0 {
        return Err(StartError::Invalid("chain_id is zero"));
    }
    if !event::valid_match_id(fields.match_id) {
        return Err(StartError::Invalid("match_id is not 16..64 of [a-z0-9_-]"));
    }
    if !(16..=64).contains(&fields.nonce.len())
        || !fields
            .nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(StartError::Invalid("the nonce is not 16..64 lowercase hex characters"));
    }
    Ok(())
}

/// Authenticate one participant's start. Pure: the clock is an argument.
///
/// Proving *who* signed is all this answers. Whether that wallet is allowed to start *this* match — that it is one
/// of the two players, that both stakes are held — is decided against the match row by the service, in one
/// transaction, because it is a fact that no message can carry.
pub fn verify_start(
    fields: &StartFields<'_>,
    proofs: &[EventProof],
    now: u64,
) -> Result<VerifiedStart, StartError> {
    check_start_shape(fields)?;
    if fields.timestamp.abs_diff(now) > event::PROOF_WINDOW_SECONDS {
        return Err(StartError::StaleTimestamp);
    }
    if proofs.len() != 1 {
        return Err(StartError::WrongSignatureCount(proofs.len()));
    }
    let proof = &proofs[0];
    if proof.public_key.is_empty()
        || proof.public_key.len() > MAX_HEX_CHARS
        || proof.signature.is_empty()
        || proof.signature.len() > MAX_HEX_CHARS
    {
        return Err(StartError::BadProof);
    }
    let digest = start_digest(fields);
    let public_key = hex::decode(&proof.public_key).map_err(|_| StartError::BadProof)?;
    let signature = hex::decode(&proof.signature).map_err(|_| StartError::BadProof)?;
    if !QuantumKeyPair::verify(&public_key, &digest, &signature) {
        return Err(StartError::BadProof);
    }
    let signer = QuantumKeyPair::address_from_public_key(&public_key);
    Ok(VerifiedStart { digest, signer })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "530bc94d06453de7d659cf0c5ca53487";
    const CHAIN: u32 = 3;
    const MATCH: &str = "9a1c4f70-2b3d-4e6a-8c15-7f0e3d2b1a90";
    const NONCE: &str = "0123456789abcdef";
    const NOW: u64 = 1_800_000_000;

    struct Pair {
        white: QuantumKeyPair,
        black: QuantumKeyPair,
        white_address: String,
        black_address: String,
    }

    fn pair() -> Pair {
        let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
        Pair {
            white_address: white.address(),
            black_address: black.address(),
            white,
            black,
        }
    }

    fn fields<'a>(pair: &'a Pair, black: &'a str) -> MatchFields<'a> {
        MatchFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            white: &pair.white_address,
            black,
            mode: None,
            nonce: NONCE,
            timestamp: NOW,
        }
    }

    fn proof(key: &QuantumKeyPair, fields: &MatchFields<'_>) -> EventProof {
        EventProof {
            public_key: hex::encode(&key.public_key),
            signature: hex::encode(key.sign(&match_digest(fields))),
        }
    }

    #[test]
    fn a_match_between_two_wallets_waits_for_the_second_signature() {
        let pair = pair();
        let declared = fields(&pair, &pair.black_address);
        let verified = verify(&declared, &[proof(&pair.white, &declared)], NOW).expect("white declared");
        assert_eq!(verified.state, MatchState::Pending, "black has not signed yet");
        assert_eq!(verified.signer, pair.white_address);
    }

    #[test]
    fn a_match_against_a_machine_is_active_at_once() {
        let pair = pair();
        let machine = fields(&pair, NO_WALLET);
        let verified = verify(&machine, &[proof(&pair.white, &machine)], NOW).expect("declared");
        assert_eq!(verified.state, MatchState::Active, "there is no second party to wait for");
    }

    #[test]
    fn either_player_may_be_the_one_who_declares() {
        let pair = pair();
        let declared = fields(&pair, &pair.black_address);
        // Black declares it: the message names the same two players, and black is one of them.
        let verified = verify(&declared, &[proof(&pair.black, &declared)], NOW).expect("black declared");
        assert_eq!(verified.signer, pair.black_address);
        assert_eq!(verified.state, MatchState::Pending, "white is still to sign");
    }

    /// The machine side is a participant, not a signer: a declaration naming it must be signed by the human
    /// on the other side, and nothing can sign *as* it. Here the human is black, and the match activates.
    #[test]
    fn a_human_may_declare_a_match_against_a_machine_from_either_colour() {
        let pair = pair();
        let machine = MatchFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            white: NO_WALLET,
            black: &pair.black_address,
            mode: None,
            nonce: NONCE,
            timestamp: NOW,
        };
        let verified = verify(&machine, &[proof(&pair.black, &machine)], NOW).expect("black declared");
        assert_eq!(verified.state, MatchState::Active);
        assert_eq!(verified.signer, pair.black_address);
    }

    #[test]
    fn a_stranger_cannot_declare_a_match_between_two_other_wallets() {
        let pair = pair();
        let stranger = QuantumKeyPair::generate();
        let declared = fields(&pair, &pair.black_address);
        assert_eq!(
            verify(&declared, &[proof(&stranger, &declared)], NOW),
            Err(MatchError::NotAParticipant),
            "registering a match is a statement by its players, not about them"
        );
    }

    #[test]
    fn a_declaration_carries_exactly_one_signature() {
        let pair = pair();
        let declared = fields(&pair, &pair.black_address);
        let both = [proof(&pair.white, &declared), proof(&pair.black, &declared)];
        assert_eq!(verify(&declared, &both, NOW), Err(MatchError::WrongSignatureCount(2)));
        assert_eq!(verify(&declared, &[], NOW), Err(MatchError::WrongSignatureCount(0)));
    }

    /// A stake is bound to all six fields, so the payer's signature cannot be moved to a different match, a
    /// different opponent, a different amount, a different nonce or a later deadline.
    #[test]
    fn a_stake_is_bound_to_its_match_opponent_amount_nonce_and_deadline() {
        fn stake<'a>(
            payer: &'a str,
            payee: &'a str,
            match_id: &'a str,
            nonce: &'a str,
            amount: u64,
            expires: u64,
        ) -> StakeBinding<'a> {
            StakeBinding {
                match_id,
                payer,
                payee,
                amount_units: amount,
                nonce,
                expires_at: expires,
                // A stand-in envelope commitment: the digest covers it, which is what this test is about.
                envelope_hash: [0x5a; 32],
            }
        }
        let payer = QuantumKeyPair::generate();
        let payee = QuantumKeyPair::generate();
        let bystander = QuantumKeyPair::generate();
        let (payer_address, payee_address) = (payer.address(), payee.address());
        let signed = stake(&payer_address, &payee_address, MATCH, NONCE, PVP_STAKE_UNITS, NOW + 3_600);
        let proof = |key: &QuantumKeyPair, binding: &StakeBinding<'_>| EventProof {
            public_key: hex::encode(&key.public_key),
            signature: hex::encode(key.sign(&stake_digest(binding))),
        };
        let proof_of_payer = proof(&payer, &signed);
        assert_eq!(verify_stake(&signed, &proof_of_payer, NOW), Ok(()), "the stake as signed");

        // Every field, changed on its own, carrying the signature that was made for the original.
        let another_match = stake(&payer_address, &payee_address, "9a1c4f70-2b3d-4e6a-8c15-7f0e3d2b1a91", NONCE, PVP_STAKE_UNITS, NOW + 3_600);
        assert!(verify_stake(&another_match, &proof_of_payer, NOW).is_err(), "a stake for another match");
        let another_nonce = stake(&payer_address, &payee_address, MATCH, "fedcba9876543210", PVP_STAKE_UNITS, NOW + 3_600);
        assert!(verify_stake(&another_nonce, &proof_of_payer, NOW).is_err(), "a stake with another nonce");
        let later = stake(&payer_address, &payee_address, MATCH, NONCE, PVP_STAKE_UNITS, NOW + 7_200);
        assert!(verify_stake(&later, &proof_of_payer, NOW).is_err(), "a stake given a longer life");
        let smaller = stake(&payer_address, &payee_address, MATCH, NONCE, 50, NOW + 3_600);
        assert_eq!(
            verify_stake(&smaller, &proof_of_payer, NOW),
            Err(StakeError::Mismatch("a PvP stake is exactly 100 base units")),
            "an amount other than 100"
        );

        // A stake names one opponent: paying a third wallet is not the same statement.
        let other_payee_address = QuantumKeyPair::generate().address();
        let elsewhere = stake(&payer_address, &other_payee_address, MATCH, NONCE, PVP_STAKE_UNITS, NOW + 3_600);
        assert!(verify_stake(&elsewhere, &proof_of_payer, NOW).is_err(), "a stake paid to somebody else");

        // And only the payer may sign it: anybody can sign these bytes, but only the payer's key makes it a
        // stake — the signer's address is derived from the key, not taken from the message.
        assert_eq!(
            verify_stake(&signed, &proof(&bystander, &signed), NOW),
            Err(StakeError::Invalid("the stake is signed by somebody other than the payer"))
        );

        // A stake past its deadline is dead, and one that would outlive the day is refused outright.
        assert_eq!(verify_stake(&signed, &proof_of_payer, NOW + 3_600), Err(StakeError::Expired));
        let too_long = stake(&payer_address, &payee_address, MATCH, NONCE, PVP_STAKE_UNITS, NOW + MAX_STAKE_LIFETIME_SECONDS + 1);
        assert_eq!(
            verify_stake(&too_long, &proof(&payer, &too_long), NOW),
            Err(StakeError::Invalid("a stake may not outlive the next 24 hours"))
        );
        // A wallet cannot stake against itself, and a machine has no wallet to charge.
        let itself = stake(&payer_address, &payer_address, MATCH, NONCE, PVP_STAKE_UNITS, NOW + 3_600);
        assert!(verify_stake(&itself, &proof_of_payer, NOW).is_err(), "a stake against itself");
        let machine = stake(&payer_address, NO_WALLET, MATCH, NONCE, PVP_STAKE_UNITS, NOW + 3_600);
        assert!(verify_stake(&machine, &proof_of_payer, NOW).is_err(), "a stake against a machine");
    }

    #[test]
    fn a_signature_over_a_different_match_does_not_transfer() {
        let pair = pair();
        let declared = fields(&pair, &pair.black_address);
        let signed = proof(&pair.white, &declared);
        let other = MatchFields { match_id: "0000000000000000", ..declared.clone() };
        assert_eq!(verify(&other, &[signed], NOW), Err(MatchError::BadProof));
    }

    #[test]
    fn a_declaration_outside_the_window_is_stale() {
        let pair = pair();
        let declared = fields(&pair, &pair.black_address);
        let signed = proof(&pair.white, &declared);
        assert_eq!(
            verify(&declared, &[signed], NOW + event::PROOF_WINDOW_SECONDS + 1),
            Err(MatchError::StaleTimestamp)
        );
    }

    #[test]
    fn a_wallet_cannot_play_itself() {
        let pair = pair();
        let itself = MatchFields {
            black: &pair.white_address,
            ..fields(&pair, &pair.black_address)
        };
        assert_eq!(check_shape(&itself), Err(MatchError::SameWallet));
    }

    /// The stake digest and the envelope's own bytes, pinned so `website/src/lib/match-stake.ts` can be compared
    /// rather than trusted.
    ///
    /// The transfer's fee is 10 — ten times what the node answers for 100 units, `max(1, amount / 100)` — and that
    /// is deliberate: a payer may choose any fee at or above the floor, and this vector's job is to fix bytes across
    /// three implementations, not to describe a node. What the node actually answers lives in the device fakes,
    /// which use 1.
    ///
    /// Both values were recomputed by an independent implementation (Python) from the layout documented above
    /// and from the field order `serde_json` writes, and this test is what makes them the server's answer: if the
    /// layout here changed, the Web client would build a stake the service refuses, and this fails first.
    #[test]
    fn the_canonical_stake_and_envelope_bytes_are_pinned_for_the_clients() {
        use crate::faucet::models::SignedTransferRequest;

        // The bytes a payer hashes and the service holds: the JSON text, with the field order and compact
        // spacing `serde_json` writes and `JSON.stringify` reproduces.
        let transfer = SignedTransferRequest {
            sender: "1".repeat(64),
            sender_public_key: vec![17, 17, 17],
            recipient: "2".repeat(64),
            amount: PVP_STAKE_UNITS,
            fee: 10,
            nonce: 7,
            timestamp: 1_800_000_000,
            nullifier: vec![34, 34],
            gas_limit: 100_000,
            gas_price: 1,
            signature: vec![51, 51, 51, 51],
            chain_id: 0,
            version: 1,
        };
        let envelope = serde_json::to_vec(&transfer).expect("a transfer serialises");
        assert_eq!(
            String::from_utf8(envelope.clone()).expect("JSON is UTF-8"),
            r#"{"sender":"1111111111111111111111111111111111111111111111111111111111111111","sender_public_key":[17,17,17],"recipient":"2222222222222222222222222222222222222222222222222222222222222222","amount":100,"fee":10,"nonce":7,"timestamp":1800000000,"nullifier":[34,34],"gas_limit":100000,"gas_price":1,"signature":[51,51,51,51],"chain_id":0,"version":1}"#,
        );
        let envelope_hash: [u8; 32] = Sha3_256::digest(&envelope).into();
        assert_eq!(
            hex::encode(envelope_hash),
            "aa9a50356d35e58947e230d77468e5cdc1435a57015a270a3e7797cadd80a4ce",
        );

        // The stake binds the envelope by that hash, which is the whole point: these are the real bytes of a
        // real transfer, not a stand-in.
        let binding = StakeBinding {
            match_id: "abcdef0123456789",
            payer: &"1".repeat(64),
            payee: &"2".repeat(64),
            amount_units: PVP_STAKE_UNITS,
            nonce: "abcdef0123456789",
            expires_at: 1_800_000_000,
            envelope_hash,
        };
        assert_eq!(
            hex::encode(stake_digest(&binding)),
            "d5d9c6c397ebddf5d28f55ead675a40d5a673225a3da914a36abede9a4597638",
        );
    }

    /// The declaration that names a ruleset, pinned for the clients.
    ///
    /// The two digests below are asserted by `website/src/lib/match-signing.test.ts` as well, so the TypeScript
    /// builder, the Kotlin one and this function cannot drift apart: a field in the wrong place hashes nowhere and the
    /// service answers "the event proof did not verify", which names no byte.
    #[test]
    fn a_declaration_that_names_its_ruleset_is_pinned_for_the_clients() {
        let white = "1".repeat(64);
        let black = "2".repeat(64);
        let terms = |mode| MatchFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: "abcdef0123456789",
            white: &white,
            black: &black,
            mode,
            nonce: "abcdef0123456789",
            timestamp: 1_800_000_000,
        };
        for (mode, expected) in [
            (PvpMode::Classic, "2fb172e9026c42f7fe632b79f9964d3f09082b825a7b42306f1eee12185b06ff"),
            (PvpMode::Anti, "d8749af1885cbf82585081108cdff5ba0c623692665f75bf292f2711d6b7ed88"),
        ] {
            let fields = terms(Some(mode));
            assert_eq!(hex::encode(match_digest(&fields)), expected, "{mode:?}");
            // The domain is the second one, and the ruleset sits between the players and the nonce.
            let preimage = match_preimage(&fields);
            assert!(preimage.starts_with(MATCH_DOMAIN_V2.as_bytes()), "{mode:?}");
            let at = preimage
                .windows(4 + mode.code().len())
                .position(|window| window == [&(mode.code().len() as u32).to_le_bytes()[..], mode.code().as_bytes()].concat())
                .expect("the mode is written length-prefixed");
            assert!(at > MATCH_DOMAIN_V2.len() + 4 + 32, "after the game id");
            assert!(at < preimage.len() - 8, "before the timestamp");
        }
        // And the two declarations are different statements: the shorter one is Classic by definition, so it can never
        // be read as agreement to another ruleset.
        let classic_digest = match_digest(&terms(None));
        assert_ne!(classic_digest, match_digest(&terms(Some(PvpMode::Classic))));
        assert_ne!(classic_digest, match_digest(&terms(Some(PvpMode::Anti))));
        // A `classic` that names itself is not the same message as one that says nothing — but it is the same ruleset,
        // and the service reads both as Classic.
        assert_ne!(
            match_digest(&terms(Some(PvpMode::Classic))),
            match_digest(&terms(Some(PvpMode::Anti)))
        );
    }

    #[test]
    fn the_canonical_bytes_are_pinned_for_the_clients() {
        // Byte for byte, so the Kotlin implementation can be compared rather than trusted. Nothing here is
        // random: the addresses are the same constants the app's test uses.
        let white = "1".repeat(64);
        let black = "2".repeat(64);
        let fields = MatchFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: "abcdef0123456789",
            white: &white,
            black: &black,
            mode: None,
            nonce: "abcdef0123456789",
            timestamp: 1_800_000_000,
        };
        let preimage = match_preimage(&fields);
        // 22 (domain) + 4+32 (game) + 4 (chain) + 4+16 (match) + 4+64 (white) + 4+64 (black) + 4+16 (nonce) + 8.
        assert_eq!(preimage.len(), 22 + 36 + 4 + 20 + 68 + 68 + 20 + 8);
        assert_eq!(hex::encode(&preimage[..22]), hex::encode(MATCH_DOMAIN.as_bytes()));
        // Recomputed by an independent implementation (Python) from the layout above, not by this code.
        assert_eq!(
            hex::encode(match_digest(&fields)),
            "2d27831ccd70c076d28e1afc3258389e4cb37f325a9eef2dd21ab6fcc99fd0f3",
        );
    }

    // --- beginning a staked match -------------------------------------------------------------------------

    fn start() -> StartFields<'static> {
        StartFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            nonce: NONCE,
            timestamp: NOW,
        }
    }

    fn start_proof(key: &QuantumKeyPair, fields: &StartFields<'_>) -> EventProof {
        EventProof {
            public_key: hex::encode(&key.public_key),
            signature: hex::encode(key.sign(&start_digest(fields))),
        }
    }

    #[test]
    fn a_start_that_verifies_names_the_wallet_that_signed_it() {
        let pair = pair();
        let fields = start();
        let verified = verify_start(&fields, &[start_proof(&pair.white, &fields)], NOW).expect("signed");
        assert_eq!(
            pair.white_address, verified.signer,
            "the signer is derived from the key, never claimed"
        );
        assert_eq!(start_digest(&fields), verified.digest);
        // Either player may begin it: the message does not choose who is allowed, the match row does.
        let by_black = verify_start(&fields, &[start_proof(&pair.black, &fields)], NOW).expect("signed");
        assert_eq!(pair.black_address, by_black.signer);
    }

    #[test]
    fn a_start_carries_exactly_one_signature() {
        let pair = pair();
        let fields = start();
        let both = [start_proof(&pair.white, &fields), start_proof(&pair.black, &fields)];
        assert_eq!(verify_start(&fields, &both, NOW), Err(StartError::WrongSignatureCount(2)));
        assert_eq!(verify_start(&fields, &[], NOW), Err(StartError::WrongSignatureCount(0)));
    }

    /// The two messages cover different facts, so a signature over one is worth nothing over the other. This is
    /// the property a shared domain would quietly destroy.
    #[test]
    fn a_start_signature_is_not_a_declaration_signature() {
        let pair = pair();
        let begins = start();
        let declares = fields(&pair, &pair.black_address);
        let declared = match_digest(&declares);
        // Sign the start, present it as a declaration: refused.
        let borrowed = EventProof {
            public_key: hex::encode(&pair.white.public_key),
            signature: hex::encode(pair.white.sign(&start_digest(&begins))),
        };
        assert_ne!(start_digest(&begins), declared, "the digests differ by domain alone");
        assert_eq!(verify(&declares, &[borrowed], NOW), Err(MatchError::BadProof));
        // And the other way round.
        let quote = proof(&pair.white, &declares);
        assert_eq!(verify_start(&begins, &[quote], NOW), Err(StartError::BadProof));
    }

    #[test]
    fn a_start_outside_the_window_is_stale() {
        let pair = pair();
        let fields = start();
        let signed = start_proof(&pair.white, &fields);
        assert_eq!(
            verify_start(&fields, &[signed], NOW + event::PROOF_WINDOW_SECONDS + 1),
            Err(StartError::StaleTimestamp)
        );
    }

    #[test]
    fn a_start_over_a_different_match_does_not_transfer() {
        let pair = pair();
        let fields = start();
        let signed = start_proof(&pair.white, &fields);
        let other = StartFields { match_id: "0000000000000000", ..fields.clone() };
        assert_eq!(verify_start(&other, &[signed], NOW), Err(StartError::BadProof));
    }

    #[test]
    fn the_start_bytes_are_pinned_for_the_clients() {
        let fields = StartFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: "abcdef0123456789",
            nonce: "abcdef0123456789",
            timestamp: 1_800_000_000,
        };
        let preimage = start_preimage(&fields);
        // 22 (domain) + 4+32 (game) + 4 (chain) + 4+16 (match) + 4+16 (nonce) + 8.
        assert_eq!(preimage.len(), 22 + 36 + 4 + 20 + 20 + 8);
        assert_eq!(hex::encode(&preimage[..22]), hex::encode(START_DOMAIN.as_bytes()));
        // Recomputed by an independent implementation (Python), not by this code.
        assert_eq!(
            hex::encode(start_digest(&fields)),
            "c3fd3fe9092fe0027aaecee660c3f0497b13d5ecfdfdae0d7bcef7cddb701501",
        );
    }
}

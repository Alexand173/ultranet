//! Signed game events: a resignation and a mutually agreed draw, authenticated by the players' wallets.
//!
//! Some results are not on the board. A player resigns a position that is not yet lost; two players agree a
//! draw in a position that is not yet drawn. The board cannot say either, so these two facts have to come
//! from the players — and "come from the players" means *signed*, by the same Dilithium5 wallets everything
//! else in UltraNet is signed by, over one canonical message both sides can build identically.
//!
//! **Why this is here and not in the referee.** A `result/v1` payload is 4,096 bytes; a Dilithium5 public
//! key is 2,592 and a signature 4,627, so a draw — two keys and two signatures — is about 14 KB, three
//! times the whole adapter input. It is not a matter of taste: the referee cannot be handed the material,
//! and the fuel budget would not survive verifying two Dilithium signatures inside a 5,000,000-unit run
//! either. So the referee keeps judging the *board*, and this module authenticates the *event*, using the
//! node's existing verification primitive (`crate::QuantumKeyPair::verify`) and the same encoding
//! conventions as `verifier.rs`, `catalog.rs` and `ownership.rs`. Nothing about trust moved anywhere: the
//! service only ever *checks* these signatures, and the bytes it checked are stored, so anyone can check
//! them again.
//!
//! # The canonical message
//!
//! ```text
//! digest = SHA3-256(
//!     "UltraNet/game-event/v1"
//!   || u32le(len) || kind                     "resign" | "draw_agreed" | "result"
//!   || u32le(len) || game_id                  the registry game id, 32 hex characters
//!   || u32le(chain_id)
//!   || u32le(len) || match_id                 this game, 16..64 of [a-z0-9_-]
//!   || state_commitment                       (32 raw bytes, see below)
//!   || u32le(len) || white                    the white player's address, 64 hex characters
//!   || u32le(len) || black                    the black player's address, 64 hex characters
//!   || u8(side)                               0 white, 1 black — "resign" and "result"; absent for a draw
//!   || u32le(len) || nonce                    (16..64 lowercase hex characters)
//!   || u64le(timestamp))
//! ```
//!
//! The wallet signs this 32-byte digest, which is what every UltraNet signature signs. Every variable-length
//! field carries its own length and every integer has one fixed width, so no two field assignments can
//! produce the same bytes — the same rule `verifier.rs` states for its own domain.
//!
//! **The draw message carries no signer.** Both players must sign *the same bytes*, so the message names
//! both of them and each signature is checked against one of the two names. A message that named its own
//! signer would be a different message for each of them, and two players agreeing would be two unrelated
//! signatures that happened to look adjacent.
//!
//! **The resignation message names the side, not the signer.** The side is what the game needs to know; the
//! signer is established by the cryptography, not by a claim: the signature must verify against the address
//! the message names for that side, so a client cannot submit a resignation on its opponent's behalf.
//!
//! **A result names the side that reports it, and nothing about the outcome.** The board decides whether the
//! game was won, lost or drawn; an event that also carried an outcome would be a second, unverified claim
//! about the same fact. It carries the same `side` byte as a resignation, for the same reason: the reporter
//! is part of the bytes it signed, so a signature cannot be moved from one participant to the other.
//!
//! # The state commitment
//!
//! ```text
//! state_commitment = SHA3-256(
//!     "UltraNet/game-state/v1"
//!   || u32le(len) || game_id
//!   || u32le(chain_id)
//!   || u32le(len) || match_id
//!   || u32le(len) || payload)                 the exact result/v1 bytes the referee is given
//! ```
//!
//! This is what binds an event to a position: the service recomputes it from the payload it received and
//! refuses an event whose commitment is anything else, so a signature cannot be lifted onto a different
//! move history.
//!
//! # A side with no wallet
//!
//! A player address may be all zeros, which means *this side has no wallet* — a computer opponent. It is a
//! forty-character format-valid address that no key can hash to, so the rule enforces itself: a resignation
//! naming the zero address as the **resigning** side can never be signed by anybody and is refused with
//! `WrongSigner`, and a draw agreement naming it can never collect two signatures. Naming the opponent as
//! zeros therefore lets one player resign a game against a machine without inventing a wallet for it, and
//! grants nobody anything.
//!
//! # Replay
//!
//! Three independent locks, in the order they are cheap: the timestamp must be within
//! [`PROOF_WINDOW_SECONDS`] of the service's clock; the digest is stored with a `UNIQUE` constraint, so the
//! same event cannot be recorded twice; and `(game, match_id)` is unique, so a *different* event for a match
//! that already has one is refused too. A resignation re-signed with a fresh nonce is therefore still one
//! resignation.

use crate::games::identity::is_registry_game_id;
use crate::QuantumKeyPair;
use sha3::{Digest, Sha3_256};

/// The domain separator. Changing it invalidates every event a client has been taught to build.
pub const EVENT_DOMAIN: &str = "UltraNet/game-event/v1";
/// The domain separator for the commitment an event is bound to.
pub const STATE_DOMAIN: &str = "UltraNet/game-state/v1";
/// An event older or newer than this, against the service's clock, is refused — the same window every
/// other signed proof on this service uses.
pub const PROOF_WINDOW_SECONDS: u64 = 300;
/// The most hex a key or signature may be; the same ceiling `verifier.rs` sets.
const MAX_HEX_CHARS: usize = 16_384;

/// Which event this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// One player resigns.
    Resign,
    /// Both players agree a draw.
    DrawAgreed,
    /// One player reports the finished game. The board, not the message, says who won.
    Result,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Resign => "resign",
            EventKind::DrawAgreed => "draw_agreed",
            EventKind::Result => "result",
        }
    }

    pub fn parse(value: &str) -> Option<EventKind> {
        match value {
            "resign" => Some(EventKind::Resign),
            "draw_agreed" => Some(EventKind::DrawAgreed),
            "result" => Some(EventKind::Result),
            _ => None,
        }
    }

    /// How many signatures this event needs, and from whom: the one player who is acting, or both players.
    pub fn signatures(self) -> usize {
        match self {
            EventKind::Resign | EventKind::Result => 1,
            EventKind::DrawAgreed => 2,
        }
    }

    /// Whether the message carries the `side` byte: the side that resigns, or the side that reports.
    ///
    /// A draw carries none, because both players sign the same bytes whatever colour they play.
    pub fn carries_side(self) -> bool {
        match self {
            EventKind::Resign | EventKind::Result => true,
            EventKind::DrawAgreed => false,
        }
    }
}

/// What the event decides once it has been authenticated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventOutcome {
    WhiteWins,
    BlackWins,
    Draw,
}

impl EventOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            EventOutcome::WhiteWins => "white_wins",
            EventOutcome::BlackWins => "black_wins",
            EventOutcome::Draw => "draw",
        }
    }
}

/// The fields an event signature covers, in the canonical order documented above.
#[derive(Clone, Debug)]
pub struct EventFields<'a> {
    pub kind: EventKind,
    pub game_id: &'a str,
    pub chain_id: u32,
    pub match_id: &'a str,
    pub state_commitment: [u8; 32],
    pub white: &'a str,
    pub black: &'a str,
    /// The side that resigns: 0 white, 1 black. Ignored — and required to be 0 — for a draw.
    pub side: u8,
    pub nonce: &'a str,
    pub timestamp: u64,
}

/// One signature and the key that made it.
///
/// There is deliberately **no address field**: an address a client supplies is a claim, and this module
/// derives the address from the public key instead. The two are the same thing only when the client is
/// honest, and the point of a proof is not to assume that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventProof {
    pub public_key: String,
    pub signature: String,
}

/// An event that verified: what it decides, who proved it, and the digest that was proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedEvent {
    pub digest: [u8; 32],
    /// What this event decides, when the message itself decides it. `None` for a `result`: an authenticated
    /// report says who reported the game, and the board says how it ended.
    pub outcome: Option<EventOutcome>,
    /// The addresses the signatures proved, in the order the proofs were given — derived, never claimed.
    pub signers: Vec<String>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EventError {
    #[error("the event is not well formed: {0}")]
    Invalid(&'static str),
    #[error("the event's timestamp is outside the accepted window")]
    StaleTimestamp,
    #[error("the event's nonce is not 16 to 64 lowercase hex characters")]
    BadNonce,
    #[error("the event needs {expected} signature(s) and got {found}")]
    WrongSignatureCount { expected: usize, found: usize },
    #[error("a signature does not verify against the key it names")]
    BadProof,
    #[error("the resigning wallet is not the player it claims to be")]
    WrongSigner,
    #[error("the signatures must be one from each player, and from two different wallets")]
    SignersNotThePlayers,
}

fn lp(hasher: &mut Sha3_256, part: &str) {
    hasher.update((part.len() as u32).to_le_bytes());
    hasher.update(part.as_bytes());
}

/// The bytes both players sign, before hashing. Public so a client implementation can be compared with it
/// byte for byte, which is the only way "the same message" can be checked rather than asserted.
pub fn event_preimage(fields: &EventFields<'_>) -> Vec<u8> {
    let mut hasher_bytes = Vec::with_capacity(256);
    hasher_bytes.extend_from_slice(EVENT_DOMAIN.as_bytes());
    for part in [fields.kind.as_str(), fields.game_id] {
        hasher_bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
        hasher_bytes.extend_from_slice(part.as_bytes());
    }
    hasher_bytes.extend_from_slice(&fields.chain_id.to_le_bytes());
    hasher_bytes.extend_from_slice(&(fields.match_id.len() as u32).to_le_bytes());
    hasher_bytes.extend_from_slice(fields.match_id.as_bytes());
    hasher_bytes.extend_from_slice(&fields.state_commitment);
    for part in [fields.white, fields.black] {
        hasher_bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
        hasher_bytes.extend_from_slice(part.as_bytes());
    }
    if fields.kind.carries_side() {
        hasher_bytes.push(fields.side);
    }
    hasher_bytes.extend_from_slice(&(fields.nonce.len() as u32).to_le_bytes());
    hasher_bytes.extend_from_slice(fields.nonce.as_bytes());
    hasher_bytes.extend_from_slice(&fields.timestamp.to_le_bytes());
    hasher_bytes
}

/// The digest a wallet signs: SHA3-256 over [`event_preimage`], the same shape every other UltraNet
/// signature has.
pub fn event_digest(fields: &EventFields<'_>) -> [u8; 32] {
    Sha3_256::digest(event_preimage(fields)).into()
}

/// The commitment that binds an event to one position: the exact `result/v1` payload the referee will replay.
pub fn state_commitment(game_id: &str, chain_id: u32, match_id: &str, payload: &[u8]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(STATE_DOMAIN.as_bytes());
    lp(&mut hasher, game_id);
    hasher.update(chain_id.to_le_bytes());
    lp(&mut hasher, match_id);
    hasher.update((payload.len() as u32).to_le_bytes());
    hasher.update(payload);
    hasher.finalize().into()
}

/// A match id is the same shape as a game id: 16 to 64 characters of `[a-z0-9_-]`.
pub fn valid_match_id(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// A player address is 64 lowercase hex characters.
pub fn valid_address(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_nonce(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Everything that can be refused without a signature. Called first, so a malformed event never reaches the
/// expensive part.
pub fn check_shape(fields: &EventFields<'_>) -> Result<(), EventError> {
    if !is_registry_game_id(fields.game_id) {
        return Err(EventError::Invalid("game_id is not a registry game id"));
    }
    if fields.chain_id == 0 {
        return Err(EventError::Invalid("chain_id is zero"));
    }
    if !valid_match_id(fields.match_id) {
        return Err(EventError::Invalid("match_id is not 16..64 of [a-z0-9_-]"));
    }
    if !valid_address(fields.white) || !valid_address(fields.black) {
        return Err(EventError::Invalid("a player address is not 64 lowercase hex characters"));
    }
    if fields.white == fields.black {
        return Err(EventError::Invalid("the two players are the same address"));
    }
    match fields.kind {
        // Resign and result both name the side that acts, so the byte must be one of the two.
        EventKind::Resign | EventKind::Result if fields.side > 1 => {
            return Err(EventError::Invalid("the side is neither white nor black"))
        }
        // A draw message has no side: two players signing it must sign the same bytes whatever they play.
        EventKind::DrawAgreed if fields.side != 0 => {
            return Err(EventError::Invalid("a draw agreement carries no side"))
        }
        _ => {}
    }
    if !valid_nonce(fields.nonce) {
        return Err(EventError::BadNonce);
    }
    Ok(())
}

/// Verify one signature against `digest` and answer the address it proved.
fn address_of(proof: &EventProof, digest: &[u8; 32]) -> Result<String, EventError> {
    if proof.public_key.is_empty()
        || proof.public_key.len() > MAX_HEX_CHARS
        || proof.signature.is_empty()
        || proof.signature.len() > MAX_HEX_CHARS
    {
        return Err(EventError::BadProof);
    }
    let public_key = hex::decode(&proof.public_key).map_err(|_| EventError::BadProof)?;
    let signature = hex::decode(&proof.signature).map_err(|_| EventError::BadProof)?;
    if !QuantumKeyPair::verify(&public_key, digest, &signature) {
        return Err(EventError::BadProof);
    }
    Ok(QuantumKeyPair::address_from_public_key(&public_key))
}

/// Authenticate one event. Pure: the clock is an argument, so a test can place it anywhere.
///
/// A resignation needs exactly one signature and it must be the address the message names for the
/// resigning side. A draw needs exactly two, one from each named player, over the same digest. Anything
/// else is refused, and every refusal is the same shape of answer: which rule failed, never which byte.
pub fn verify(
    fields: &EventFields<'_>,
    proofs: &[EventProof],
    now: u64,
) -> Result<VerifiedEvent, EventError> {
    check_shape(fields)?;
    if fields.timestamp.abs_diff(now) > PROOF_WINDOW_SECONDS {
        return Err(EventError::StaleTimestamp);
    }
    if proofs.len() != fields.kind.signatures() {
        return Err(EventError::WrongSignatureCount {
            expected: fields.kind.signatures(),
            found: proofs.len(),
        });
    }
    let digest = event_digest(fields);
    match fields.kind {
        EventKind::Resign => {
            let resigned_by = address_of(&proofs[0], &digest)?;
            let resigner = if fields.side == 0 { fields.white } else { fields.black };
            if resigned_by != resigner {
                return Err(EventError::WrongSigner);
            }
            let outcome = if fields.side == 0 { EventOutcome::BlackWins } else { EventOutcome::WhiteWins };
            Ok(VerifiedEvent { digest, outcome: Some(outcome), signers: vec![resigned_by] })
        }
        // The bytes name the side that reports; the signature must be that side's, for the same reason a
        // resignation must be. The outcome is not in this message at all.
        EventKind::Result => {
            let reported_by = address_of(&proofs[0], &digest)?;
            let reporter = if fields.side == 0 { fields.white } else { fields.black };
            if reported_by != reporter {
                return Err(EventError::WrongSigner);
            }
            Ok(VerifiedEvent { digest, outcome: None, signers: vec![reported_by] })
        }
        EventKind::DrawAgreed => {
            let first = address_of(&proofs[0], &digest)?;
            let second = address_of(&proofs[1], &digest)?;
            if first == second {
                return Err(EventError::SignersNotThePlayers);
            }
            // One each: the pair must be exactly the two players, in either order. A third wallet is not a
            // player, and one player signing twice is not an agreement.
            for address in [fields.white, fields.black] {
                if address != first && address != second {
                    return Err(EventError::SignersNotThePlayers);
                }
            }
            Ok(VerifiedEvent {
                digest,
                outcome: Some(EventOutcome::Draw),
                signers: vec![first, second],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "530bc94d06453de7d659cf0c5ca53487";
    const CHAIN: u32 = 3;
    const MATCH: &str = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44";
    const NONCE: &str = "0123456789abcdef";
    const NOW: u64 = 1_800_000_000;

    fn address_of_key(key: &QuantumKeyPair) -> String {
        key.address()
    }

    fn proof(key: &QuantumKeyPair, fields: &EventFields<'_>) -> EventProof {
        EventProof {
            public_key: hex::encode(&key.public_key),
            signature: hex::encode(key.sign(&event_digest(fields))),
        }
    }

    /// A payload the referee would judge: white plays e2e4, black replies e7e5, and the game stops there.
    fn payload() -> Vec<u8> {
        let mut out = vec![1u8, 2];
        out.extend_from_slice(&CHAIN.to_le_bytes());
        out.extend_from_slice(&20_000u32.to_le_bytes());
        out.push(0); // player is white
        out.push(0); // standard start
        out.push(0); // claimed: unfinished
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&[12, 28, 0]); // e2e4
        out.extend_from_slice(&[52, 36, 0]); // e7e5
        out
    }

    struct Pair {
        white: QuantumKeyPair,
        black: QuantumKeyPair,
        white_address: String,
        black_address: String,
        commitment: [u8; 32],
    }

    fn pair() -> Pair {
        let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
        Pair {
            white_address: address_of_key(&white),
            black_address: address_of_key(&black),
            commitment: state_commitment(GAME, CHAIN, MATCH, &payload()),
            white,
            black,
        }
    }

    fn resign<'a>(pair: &'a Pair, side: u8, commitment: [u8; 32]) -> EventFields<'a> {
        EventFields {
            kind: EventKind::Resign,
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            state_commitment: commitment,
            white: &pair.white_address,
            black: &pair.black_address,
            side,
            nonce: NONCE,
            timestamp: NOW,
        }
    }

    fn result<'a>(pair: &'a Pair, side: u8, commitment: [u8; 32]) -> EventFields<'a> {
        EventFields {
            kind: EventKind::Result,
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            state_commitment: commitment,
            white: &pair.white_address,
            black: &pair.black_address,
            side,
            nonce: NONCE,
            timestamp: NOW,
        }
    }

    fn draw<'a>(pair: &'a Pair, commitment: [u8; 32]) -> EventFields<'a> {
        EventFields {
            kind: EventKind::DrawAgreed,
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            state_commitment: commitment,
            white: &pair.white_address,
            black: &pair.black_address,
            side: 0,
            nonce: NONCE,
            timestamp: NOW,
        }
    }

    #[test]
    fn a_valid_resignation_by_white_is_a_win_for_black() {
        let pair = pair();
        let fields = resign(&pair, 0, pair.commitment);
        let verified = verify(&fields, &[proof(&pair.white, &fields)], NOW).expect("white resigned");
        assert_eq!(
            verified.outcome,
            Some(EventOutcome::BlackWins),
            "white resigned, so black won"
        );
        assert_eq!(verified.signers, vec![pair.white_address.clone()]);
        assert_eq!(verified.digest, event_digest(&fields));
    }

    #[test]
    fn a_valid_resignation_by_black_is_a_win_for_white() {
        let pair = pair();
        let fields = resign(&pair, 1, pair.commitment);
        let verified = verify(&fields, &[proof(&pair.black, &fields)], NOW).expect("black resigned");
        assert_eq!(
            verified.outcome,
            Some(EventOutcome::WhiteWins),
            "black resigned, so white won"
        );
        assert_eq!(verified.signers, vec![pair.black_address.clone()]);
    }

    #[test]
    fn a_resignation_signed_by_the_wrong_wallet_is_refused() {
        let pair = pair();
        let stranger = QuantumKeyPair::generate();
        let fields = resign(&pair, 1, pair.commitment);
        // The stranger signs correctly, and is still not the player black claims to be.
        assert_eq!(
            verify(&fields, &[proof(&stranger, &fields)], NOW).unwrap_err(),
            EventError::WrongSigner
        );
        // And the opponent's signature is not a resignation by black.
        assert_eq!(
            verify(&fields, &[proof(&pair.white, &fields)], NOW).unwrap_err(),
            EventError::WrongSigner
        );
    }

    #[test]
    fn a_resignation_bound_to_another_match_is_a_different_message() {
        let pair = pair();
        let fields = resign(&pair, 1, pair.commitment);
        let signature = proof(&pair.black, &fields);
        let mut moved = resign(&pair, 1, pair.commitment);
        moved.match_id = "99999999-0000-0000-0000-000000000000";
        // The digest changes with the match, so the signature that was valid for one match is not valid
        // for another.
        assert_ne!(event_digest(&fields), event_digest(&moved));
        assert_eq!(verify(&moved, &[signature], NOW).unwrap_err(), EventError::BadProof);
    }

    #[test]
    fn a_resignation_bound_to_another_position_is_a_different_message() {
        let pair = pair();
        let fields = resign(&pair, 1, pair.commitment);
        let signature = proof(&pair.black, &fields);
        let other_commitment = state_commitment(GAME, CHAIN, MATCH, b"a different game");
        assert_ne!(pair.commitment, other_commitment);
        let mut moved = resign(&pair, 1, pair.commitment);
        moved.state_commitment = other_commitment;
        assert_eq!(verify(&moved, &[signature], NOW).unwrap_err(), EventError::BadProof);
    }

    /// A game against a machine: the opponent has no wallet, and only the human's signature can exist.
    #[test]
    fn a_side_with_no_wallet_can_be_resigned_by_the_side_that_has_one_but_not_the_other_way_round() {
        let pair = pair();
        let mut fields = resign(&pair, 0, pair.commitment);
        fields.black = "0000000000000000000000000000000000000000000000000000000000000000";
        // The human (white) resigns: one real signature, and it is the one the message asks for.
        let verified = verify(&fields, &[proof(&pair.white, &fields)], NOW).expect("white resigned");
        assert_eq!(
            verified.outcome,
            Some(EventOutcome::BlackWins),
            "black won, though black has no wallet"
        );
        // Nobody can resign *for* the machine: the resigning side's address is the zero address, and no key
        // hashes to it.
        let mut machine_resigns = fields.clone();
        machine_resigns.side = 1;
        // White signs *that* message — a real signature from a real wallet over the bytes that name the
        // machine as the resigner — and it is refused because white is not the side that is resigning.
        assert_eq!(
            verify(&machine_resigns, &[proof(&pair.white, &machine_resigns)], NOW).unwrap_err(),
            EventError::WrongSigner
        );
        // And two players agreeing needs two wallets, so a draw against a machine is not expressible.
        let mut drawn = fields.clone();
        drawn.kind = EventKind::DrawAgreed;
        drawn.side = 0;
        assert_eq!(
            verify(&drawn, &[proof(&pair.white, &drawn)], NOW).unwrap_err(),
            EventError::WrongSignatureCount { expected: 2, found: 1 }
        );
    }

    #[test]
    fn a_valid_agreed_draw_needs_one_signature_from_each_player() {
        let pair = pair();
        let fields = draw(&pair, pair.commitment);
        let both = [proof(&pair.black, &fields), proof(&pair.white, &fields)];
        let verified = verify(&fields, &both, NOW).expect("both agreed");
        assert_eq!(verified.outcome, Some(EventOutcome::Draw));
        assert_eq!(verified.signers.len(), 2, "two wallets proved it");
        assert!(verified.signers.contains(&pair.white_address));
        assert!(verified.signers.contains(&pair.black_address));
    }

    #[test]
    fn one_signature_is_not_an_agreed_draw() {
        let pair = pair();
        let fields = draw(&pair, pair.commitment);
        assert_eq!(
            verify(&fields, &[proof(&pair.white, &fields)], NOW).unwrap_err(),
            EventError::WrongSignatureCount { expected: 2, found: 1 }
        );
        assert_eq!(verify(&fields, &[], NOW).unwrap_err(), EventError::WrongSignatureCount { expected: 2, found: 0 });
        // And three signatures are not an agreement either: a third wallet is not a player.
        let stranger = QuantumKeyPair::generate();
        let three = [proof(&pair.white, &fields), proof(&pair.black, &fields), proof(&stranger, &fields)];
        assert_eq!(verify(&fields, &three, NOW).unwrap_err(), EventError::WrongSignatureCount { expected: 2, found: 3 });
    }

    #[test]
    fn two_signatures_over_different_messages_are_not_an_agreement() {
        let pair = pair();
        let fields = draw(&pair, pair.commitment);
        let white = proof(&pair.white, &fields);
        // The opponent signed a message with a different nonce: it verifies against its own bytes, and is
        // not a signature over this event.
        let mut elsewhere = draw(&pair, pair.commitment);
        elsewhere.nonce = "fedcba9876543210";
        let black = proof(&pair.black, &elsewhere);
        assert_eq!(verify(&fields, &[white, black], NOW).unwrap_err(), EventError::BadProof);
    }

    #[test]
    fn a_tampered_signature_from_either_player_is_refused() {
        let pair = pair();
        let fields = draw(&pair, pair.commitment);
        let (white, black) = (proof(&pair.white, &fields), proof(&pair.black, &fields));
        for which in [0usize, 1] {
            let mut broken = [white.clone(), black.clone()];
            let hex = &mut broken[which].signature;
            // Flip the last nibble: still well-formed hex, no longer a signature over anything.
            let last = hex.pop().expect("a signature is not empty");
            hex.push(if last == 'f' { '0' } else { 'f' });
            assert_eq!(verify(&fields, &broken, NOW).unwrap_err(), EventError::BadProof, "proof {which}");
        }
        // A key that is not a key, and a signature that is not hex.
        let mut bad_key = [white.clone(), black.clone()];
        bad_key[0].public_key = "zz".into();
        assert_eq!(verify(&fields, &bad_key, NOW).unwrap_err(), EventError::BadProof);
    }

    #[test]
    fn the_same_wallet_twice_is_not_two_players() {
        let pair = pair();
        let fields = draw(&pair, pair.commitment);
        let twice = [proof(&pair.white, &fields), proof(&pair.white, &fields)];
        assert_eq!(verify(&fields, &twice, NOW).unwrap_err(), EventError::SignersNotThePlayers);
        // A stranger twice is not the pair either.
        let stranger = QuantumKeyPair::generate();
        let outsiders = [proof(&stranger, &fields), proof(&pair.white, &fields)];
        assert_eq!(verify(&fields, &outsiders, NOW).unwrap_err(), EventError::SignersNotThePlayers);
    }

    #[test]
    fn a_result_is_reported_by_the_side_it_names_and_carries_no_outcome() {
        let pair = pair();
        let fields = result(&pair, 1, pair.commitment);
        let verified = verify(&fields, &[proof(&pair.black, &fields)], NOW).expect("black reported");
        assert_eq!(verified.outcome, None, "the board decides, not the message");
        assert_eq!(verified.signers, vec![pair.black_address.clone()]);
        // The reporter is part of the bytes: the opponent's signature is not a report by black.
        assert_eq!(
            verify(&fields, &[proof(&pair.white, &fields)], NOW).unwrap_err(),
            EventError::WrongSigner
        );
        // Two signatures are not one report, and neither is none.
        let both = [proof(&pair.white, &fields), proof(&pair.black, &fields)];
        assert_eq!(
            verify(&fields, &both, NOW).unwrap_err(),
            EventError::WrongSignatureCount { expected: 1, found: 2 }
        );
        assert_eq!(
            verify(&fields, &[], NOW).unwrap_err(),
            EventError::WrongSignatureCount { expected: 1, found: 0 }
        );
    }

    #[test]
    fn a_result_and_a_resignation_over_the_same_fields_are_different_messages() {
        // Both kind names are six characters, so the two preimages are the same length and differ only in
        // the domain-separated kind bytes — which is exactly the collision a section separator prevents.
        let pair = pair();
        let resigned = resign(&pair, 1, pair.commitment);
        let reported = result(&pair, 1, pair.commitment);
        assert_eq!(EventKind::Resign.as_str().len(), EventKind::Result.as_str().len());
        assert_eq!(event_preimage(&resigned).len(), event_preimage(&reported).len());
        assert_ne!(event_digest(&resigned), event_digest(&reported));
        // And a signature over the resignation is not a signature over the report.
        let signature = proof(&pair.black, &resigned);
        assert_eq!(verify(&reported, &[signature], NOW).unwrap_err(), EventError::BadProof);
    }

    #[test]
    fn the_kind_table_is_the_one_the_service_and_its_clients_use() {
        assert_eq!(EventKind::parse("resign"), Some(EventKind::Resign));
        assert_eq!(EventKind::parse("draw_agreed"), Some(EventKind::DrawAgreed));
        assert_eq!(EventKind::parse("result"), Some(EventKind::Result));
        assert_eq!(EventKind::parse("Result"), None, "the kind is lowercase");
        assert_eq!(EventKind::Resign.signatures(), 1);
        assert_eq!(EventKind::Result.signatures(), 1);
        assert_eq!(EventKind::DrawAgreed.signatures(), 2);
        assert!(EventKind::Resign.carries_side());
        assert!(EventKind::Result.carries_side());
        assert!(!EventKind::DrawAgreed.carries_side());
    }

    #[test]
    fn an_event_outside_the_window_is_refused_before_any_signature_work() {
        let pair = pair();
        let fields = draw(&pair, pair.commitment);
        let both = [proof(&pair.white, &fields), proof(&pair.black, &fields)];
        assert_eq!(
            verify(&fields, &both, NOW + PROOF_WINDOW_SECONDS).expect("at the edge").outcome,
            Some(EventOutcome::Draw)
        );
        assert_eq!(verify(&fields, &both, NOW + PROOF_WINDOW_SECONDS + 1).unwrap_err(), EventError::StaleTimestamp);
        assert_eq!(verify(&fields, &both, NOW - PROOF_WINDOW_SECONDS - 1).unwrap_err(), EventError::StaleTimestamp);
    }

    #[test]
    fn malformed_and_non_canonical_messages_are_refused() {
        let pair = pair();
        let good = resign(&pair, 1, pair.commitment);
        let signature = proof(&pair.black, &good);

        // A nonce that is not 16..64 lowercase hex.
        for nonce in ["", "0123", "0123456789ABCDEF", "0123456789abcdeg", &"0".repeat(65)] {
            let mut fields = resign(&pair, 1, pair.commitment);
            fields.nonce = nonce;
            assert_eq!(verify(&fields, &[signature.clone()], NOW).unwrap_err(), EventError::BadNonce, "{nonce}");
        }
        // A match id that is not 16..64 of [a-z0-9_-].
        for match_id in ["", "short", "UPPER-CASE-WITH-LENGTH", &"x".repeat(65)] {
            let mut fields = resign(&pair, 1, pair.commitment);
            fields.match_id = match_id;
            assert!(matches!(verify(&fields, &[signature.clone()], NOW), Err(EventError::Invalid(_))), "{match_id}");
        }
        // A game id that is not a registry game id; a zero chain; the same address twice; a bad side.
        let mut wrong_game = resign(&pair, 1, pair.commitment);
        wrong_game.game_id = "not-a-registry-id";
        assert!(matches!(check_shape(&wrong_game), Err(EventError::Invalid(_))));
        let mut zero_chain = resign(&pair, 1, pair.commitment);
        zero_chain.chain_id = 0;
        assert!(matches!(check_shape(&zero_chain), Err(EventError::Invalid(_))));
        let mut same = resign(&pair, 1, pair.commitment);
        same.black = same.white;
        assert!(matches!(check_shape(&same), Err(EventError::Invalid(_))));
        let bad_side = resign(&pair, 2, pair.commitment);
        assert!(matches!(check_shape(&bad_side), Err(EventError::Invalid(_))));
        // A draw message with a side is not the draw message: the byte is not in its encoding at all.
        let mut draw_with_side = draw(&pair, pair.commitment);
        draw_with_side.side = 1;
        assert!(matches!(check_shape(&draw_with_side), Err(EventError::Invalid(_))));
    }

    /// The bytes are the contract with every client. Changing the encoding changes this hex, and a change
    /// that is not deliberate cannot pass unnoticed — the Android client pins the same bytes.
    #[test]
    fn the_canonical_bytes_are_pinned_for_the_clients() {
        let (white, black) = ("aa".repeat(32), "bb".repeat(32));
        let fields = EventFields {
            kind: EventKind::Resign,
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            state_commitment: [0x11; 32],
            white: &white,
            black: &black,
            side: 1,
            nonce: NONCE,
            timestamp: 1_800_000_000,
        };
        // A complete, valid event: the pinned bytes are one a client can actually produce and sign.
        assert!(check_shape(&fields).is_ok());
        let preimage = event_preimage(&fields);
        assert_eq!(hex::encode(&preimage), PREIMAGE_HEX);
        assert_eq!(hex::encode(event_digest(&fields)), DIGEST_HEX);
        // The draw message has no side byte at all — and its kind name is five characters longer, which is
        // the only other difference in length. That is the whole of what separates the two messages.
        let drawn = EventFields { kind: EventKind::DrawAgreed, side: 0, ..fields.clone() };
        let kind_growth = EventKind::DrawAgreed.as_str().len() - EventKind::Resign.as_str().len();
        assert_eq!(event_preimage(&drawn).len(), preimage.len() + kind_growth - 1);
    }

    const PREIMAGE_HEX: &str = "556c7472614e65742f67616d652d6576656e742f76310600000072657369676e200000003533306263393464303634353364653764363539636630633563613533343837030000002400000033663262366331652d386134642d346331652d396637612d30643565326236633161343411111111111111111111111111111111111111111111111111111111111111114000000061616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161400000006262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626201100000003031323334353637383961626364656600d2496b00000000";
    const DIGEST_HEX: &str = "ba8b688cfb5b3bdda69a675fe4bbea6d7107f23bb1137f48c2c1dbe365d7f936";

    #[test]
    fn the_state_commitment_binds_the_payload_and_nothing_else_does() {
        let one = state_commitment(GAME, CHAIN, MATCH, &payload());
        assert_eq!(one, state_commitment(GAME, CHAIN, MATCH, &payload()), "deterministic");
        assert_ne!(one, state_commitment(GAME, CHAIN, MATCH, b"another payload"));
        assert_ne!(one, state_commitment(GAME, CHAIN, "another-match-id-0000", &payload()));
        assert_ne!(one, state_commitment(GAME, 1, MATCH, &payload()));
        // A length prefix keeps two payloads from colliding by concatenation.
        assert_ne!(
            state_commitment(GAME, CHAIN, MATCH, b"ab"),
            state_commitment(GAME, CHAIN, MATCH, b"a")
        );
    }
}

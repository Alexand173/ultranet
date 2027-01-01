//! The move a PvP player sends during a game: one signed ply, and the position the board starts from.
//!
//! # Why a signature per ply
//!
//! A PvP game is played through the service, and the service holds both stakes. A move that anyone could invent
//! would be a game anyone could write, so each ply carries its mover's signature over the ply it *is*: the match,
//! the number of the ply, and the move in UCI. The message names no players, for the same reason the start message
//! does not — whose turn it is follows from the transcript, and a message that claimed a colour could be signed by
//! the wrong side of the board.
//!
//! ```text
//! digest = SHA3-256(
//!     "UltraNet/game-move/v1"
//!   || u32le(len) || game_id
//!   || u32le(chain_id)
//!   || u32le(len) || match_id
//!   || u32le(ply)            1 for White's first move
//!   || u32le(len) || move    UCI, lowercase, `e2e4` or `e7e8q`
//!   || u32le(len) || nonce
//!   || u64le(timestamp)
//! )
//! ```
//!
//! # What this module does not do
//!
//! It does not decide whether the move is legal. Under the accepted C2.3 decision the transcript is stored as it
//! arrives and proved by replay when it is read — so a stored ply is a *claim* until the referee has replayed the
//! game, and nothing here turns a claim into a board.

use super::event::{self, EventProof};
use crate::QuantumKeyPair;
use sha3::{Digest, Sha3_256};

/// The domain separator for one ply of a PvP game.
pub const MOVE_DOMAIN: &str = "UltraNet/game-move/v1";
/// The ruleset a match carries unless it declares another one.
///
/// A match row now names its mode ([`super::matches::PvpMode`]), so this is the default rather than the only
/// possibility: a declaration that names nothing is Classic, and its transcript is a `result/v1`, which is the
/// payload's own way of saying the same thing.
pub const PVP_MODE_NAME: &str = "classic";
/// The position every PvP match starts from. Pinned against [`crate::chess::Position::start`] by a test, so the two
/// cannot drift.
pub const PVP_START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/// The most plies a transcript may hold. The referee's own ceiling is the same order; this one exists so a request
/// cannot ask the service to replay a game longer than a game.
pub const MAX_MOVE_PLIES: u32 = 512;

/// `result/v1`'s fixed header: version, game, chain `u32`, day `u32`, side, flags, claimed, move count `u16`.
pub const RESULT_V1_HEADER: usize = 15;
/// `result/v2`'s fixed header: the v1 fields plus the variant byte, which sits at offset 11.
pub const RESULT_V2_HEADER: usize = 16;
/// The version byte of a `result/v2` payload.
pub const RESULT_V2: u8 = 2;
/// The game byte Ultra Chess carries in every payload.
pub const RESULT_GAME_CHESS: u8 = 2;
/// The claim a transcript is put to the referee with: **none**.
///
/// A `result/v1` payload always carries a claim, and the honest one here is "this game is not over". The referee is
/// asked about the *position*, not about the claim — a claim that does not hold is `claim_matches: false` rather
/// than an error — and a legal unfinished transcript comes back `cancelled`, which is exactly "replayed, no result
/// yet". Measured: claim 0 and claim 1 both replay; 0 is the true one.
pub const CLAIM_UNFINISHED: u8 = 0;
/// The day written into a transcript's payload. The referee does not read it — the field exists so a Random game can
/// be bound to the day the service issued its start — but it is a day rather than zero, because the payload is a
/// real payload and every field in it is spelled as one.
pub const TRANSCRIPT_DAY: u32 = 1;
/// The side the transcript is read from. The payload names one player; a transcript names the game, so it is read
/// from White's side, which is also the side that plays the first ply.
pub const READING_SIDE: u8 = 0;

/// The name of a transcript: SHA3-256 over the exact `result/v1` the referee reads for it.
///
/// One definition, called by the read that reports it and by the settlement that records it, so the two can never
/// disagree about what a transcript is called. It is *not* the hash of a finished result's payload — that payload
/// carries the claimed result and therefore different bytes — which is why the binding compares plies and lets this
/// be a reported name rather than a claimed one.
pub fn transcript_digest(
    chain_id: u32,
    mode: super::matches::PvpMode,
    moves: &[String],
) -> Result<[u8; 32], MoveError> {
    use sha3::Digest;
    Ok(Sha3_256::digest(replay_payload(chain_id, mode, moves)?).into())
}

/// One UCI move as the referee's three bytes: origin, destination, and a promotion code (`q`0 `r`1 `b`2 `n`3).
///
/// A move that promotes nothing carries **0**, not 255: in a payload the byte is read only when a pawn reaches the
/// last rank, so 0 there is "nothing to say" — and `ff`, which the moves-root hash uses for the same idea, is not a
/// byte the referee accepts in a payload.
///
/// The squares are `file + 8 × rank` with both counted from zero, which is the referee's own numbering — `e2` is
/// 12 and `e4` is 28, the numbers the pinned vectors in `src/chess` use.
pub fn uci_bytes(mv: &str) -> Option<[u8; 3]> {
    let bytes = mv.as_bytes();
    if !is_uci(mv) {
        return None;
    }
    let square = |file: u8, rank: u8| (file - b'a') + 8 * (rank - b'1');
    let promotion = match bytes.get(4) {
        None => 0,
        Some(b'q') => 0,
        Some(b'r') => 1,
        Some(b'b') => 2,
        Some(b'n') => 3,
        Some(_) => return None,
    };
    Some([
        square(bytes[0], bytes[1]),
        square(bytes[2], bytes[3]),
        promotion,
    ])
}

/// The payload bytes a transcript is given to the referee as.
///
/// The service owns no native referee — judging is the shipped module's job, and this is the only way to ask it
/// "what is this game so far": a payload that claims nothing. `claimed` is `unfinished`, so the referee's own answer
/// is the one that counts and no claim of ours is compared with anything.
///
/// **The version follows the match's mode.** A Classic match is given `result/v1`, byte for byte as before, and every
/// digest already stored for one keeps its meaning. Any other mode is given `result/v2` with its variant byte set,
/// because a `v1` payload carries no variant and the referee would judge the game under the standard rules — it would
/// accept a bonus move, and an Anti-Chess game is exactly a game where one is not allowed. The referee module reads
/// the variant from the payload, so nothing in the module changes for this.
///
/// `day` is written as the transcript's own constant. A Random game's payload carries the day because the service
/// binds the start it issued to it; a PvP transcript starts from the standard position, and the referee does not read
/// the field.
pub fn replay_payload(
    chain_id: u32,
    mode: super::matches::PvpMode,
    moves: &[String],
) -> Result<Vec<u8>, MoveError> {
    if moves.len() > MAX_MOVE_PLIES as usize {
        return Err(MoveError::Invalid("the transcript is longer than a game"));
    }
    let count = u16::try_from(moves.len()).map_err(|_| MoveError::Invalid("more plies than a payload can count"))?;
    let header = match mode {
        super::matches::PvpMode::Classic => RESULT_V1_HEADER,
        super::matches::PvpMode::Anti => RESULT_V2_HEADER,
    };
    let mut bytes = Vec::with_capacity(header + count as usize * 3);
    bytes.push(match mode {
        super::matches::PvpMode::Classic => 1, // `result/v1`
        super::matches::PvpMode::Anti => RESULT_V2,
    });
    bytes.push(RESULT_GAME_CHESS);
    bytes.extend_from_slice(&chain_id.to_le_bytes());
    bytes.extend_from_slice(&TRANSCRIPT_DAY.to_le_bytes()); // not read: a transcript has no day
    bytes.push(READING_SIDE);
    // The variant byte exists only in `result/v2`, and it is what makes the referee apply the mode's rules.
    if mode != super::matches::PvpMode::Classic {
        bytes.push(mode.variant());
    }
    bytes.push(0); // flags: no FEN, no agreed draw
    bytes.push(CLAIM_UNFINISHED);
    bytes.extend_from_slice(&count.to_le_bytes());
    // No player bytes: the player is not in a `result/v1` payload. The service hands it to the module as the frame
    // (`abi ‖ player[32] ‖ u32le(len) ‖ payload`), which is why `run_once` takes it beside the payload.
    for play in moves {
        let encoded = uci_bytes(play)
            .ok_or(MoveError::Invalid("a stored ply is not UCI, so the transcript cannot be read"))?;
        bytes.extend_from_slice(&encoded);
    }
    Ok(bytes)
}
/// The longest UCI text accepted: `e7e8q`.
const MAX_UCI_CHARS: usize = 5;
/// The most hex a key or signature may be; the same ceiling `event.rs` and `matches.rs` set.
const MAX_HEX_CHARS: usize = 16_384;

/// Why a ply was refused before anybody replayed it.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MoveError {
    #[error("the move is not well formed: {0}")]
    Invalid(&'static str),
    #[error("the move's timestamp is outside the accepted window")]
    StaleTimestamp,
    #[error("a move carries exactly one signature, and this one has {0}")]
    WrongSignatureCount(usize),
    #[error("the signature does not verify against the key it names")]
    BadProof,
}

/// Which player moves at a ply, counting White's first move as 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mover {
    White,
    Black,
}

impl Mover {
    /// The word the answer carries, and the word a client switches on.
    pub fn name(self) -> &'static str {
        match self {
            Mover::White => "white",
            Mover::Black => "black",
        }
    }
}

/// The side that plays ply `ply`.
pub fn mover_of(ply: u32) -> Mover {
    if ply % 2 == 1 {
        Mover::White
    } else {
        Mover::Black
    }
}

/// Whether `text` is a UCI move: `e2e4`, or `e7e8q` with a promotion piece.
pub fn is_uci(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 4 || bytes.len() > MAX_UCI_CHARS {
        return false;
    }
    let file = |b: u8| (b'a'..=b'h').contains(&b);
    let rank = |b: u8| (b'1'..=b'8').contains(&b);
    if !file(bytes[0]) || !rank(bytes[1]) || !file(bytes[2]) || !rank(bytes[3]) {
        return false;
    }
    match bytes.get(4) {
        None => true,
        Some(piece) => matches!(piece, b'q' | b'r' | b'b' | b'n'),
    }
}

/// The fields a move signature covers, in the canonical order documented above.
#[derive(Clone, Debug)]
pub struct MoveFields<'a> {
    pub game_id: &'a str,
    pub chain_id: u32,
    pub match_id: &'a str,
    pub ply: u32,
    pub mv: &'a str,
    pub nonce: &'a str,
    pub timestamp: u64,
}

/// A ply that verified: the digest it covered, and the address it proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedMove {
    pub digest: [u8; 32],
    pub signer: String,
}

/// The bytes a player signs for one ply, before hashing.
pub fn move_preimage(fields: &MoveFields<'_>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(160);
    bytes.extend_from_slice(MOVE_DOMAIN.as_bytes());
    bytes.extend_from_slice(&(fields.game_id.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.game_id.as_bytes());
    bytes.extend_from_slice(&fields.chain_id.to_le_bytes());
    bytes.extend_from_slice(&(fields.match_id.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.match_id.as_bytes());
    bytes.extend_from_slice(&fields.ply.to_le_bytes());
    bytes.extend_from_slice(&(fields.mv.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.mv.as_bytes());
    bytes.extend_from_slice(&(fields.nonce.len() as u32).to_le_bytes());
    bytes.extend_from_slice(fields.nonce.as_bytes());
    bytes.extend_from_slice(&fields.timestamp.to_le_bytes());
    bytes
}

/// The digest a player signs for one ply.
pub fn move_digest(fields: &MoveFields<'_>) -> [u8; 32] {
    Sha3_256::digest(move_preimage(fields)).into()
}

/// Everything about a ply that can be refused without touching a signature.
pub fn check_move_shape(fields: &MoveFields<'_>) -> Result<(), MoveError> {
    if !super::identity::is_registry_game_id(fields.game_id) {
        return Err(MoveError::Invalid("game_id is not a registry game id"));
    }
    if fields.chain_id == 0 {
        return Err(MoveError::Invalid("chain_id is zero"));
    }
    if !event::valid_match_id(fields.match_id) {
        return Err(MoveError::Invalid("match_id is not 16..64 of [a-z0-9_-]"));
    }
    if fields.ply == 0 || fields.ply > MAX_MOVE_PLIES {
        return Err(MoveError::Invalid("ply is outside 1..=512"));
    }
    if !is_uci(fields.mv) {
        return Err(MoveError::Invalid("the move is not UCI: e2e4, or e7e8q"));
    }
    if !(16..=64).contains(&fields.nonce.len())
        || !fields
            .nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(MoveError::Invalid("the nonce is not 16..64 lowercase hex characters"));
    }
    Ok(())
}

/// Authenticate one ply. Pure: the clock is an argument.
///
/// Proving *who* signed is all this answers. Whether that wallet is playing, whose move this ply is, and whether it
/// is the next ply at all are facts about the match and the transcript, and the service reads them there.
pub fn verify_move(
    fields: &MoveFields<'_>,
    proofs: &[EventProof],
    now: u64,
) -> Result<VerifiedMove, MoveError> {
    check_move_shape(fields)?;
    if fields.timestamp.abs_diff(now) > event::PROOF_WINDOW_SECONDS {
        return Err(MoveError::StaleTimestamp);
    }
    if proofs.len() != 1 {
        return Err(MoveError::WrongSignatureCount(proofs.len()));
    }
    let proof = &proofs[0];
    if proof.public_key.is_empty()
        || proof.public_key.len() > MAX_HEX_CHARS
        || proof.signature.is_empty()
        || proof.signature.len() > MAX_HEX_CHARS
    {
        return Err(MoveError::BadProof);
    }
    let digest = move_digest(fields);
    let public_key = hex::decode(&proof.public_key).map_err(|_| MoveError::BadProof)?;
    let signature = hex::decode(&proof.signature).map_err(|_| MoveError::BadProof)?;
    if !QuantumKeyPair::verify(&public_key, &digest, &signature) {
        return Err(MoveError::BadProof);
    }
    Ok(VerifiedMove {
        digest,
        signer: QuantumKeyPair::address_from_public_key(&public_key),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "530bc94d06453de7d659cf0c5ca53487";
    const CHAIN: u32 = 3;
    const MATCH: &str = "abcdef0123456789";
    const NONCE: &str = "abcdef0123456789";
    const NOW: u64 = 1_800_000_000;

    fn fields<'a>(mv: &'a str, ply: u32) -> MoveFields<'a> {
        MoveFields {
            game_id: GAME,
            chain_id: CHAIN,
            match_id: MATCH,
            ply,
            mv,
            nonce: NONCE,
            timestamp: NOW,
        }
    }

    fn proof(key: &QuantumKeyPair, fields: &MoveFields<'_>) -> EventProof {
        EventProof {
            public_key: hex::encode(&key.public_key),
            signature: hex::encode(key.sign(&move_digest(fields))),
        }
    }

    /// The board starts where the referee says it starts, and the rules are the referee's Classic. Both are written
    /// here as text and pinned against the referee itself, which is compiled in a test build only — the service
    /// judges a game through its module, never through a native replay.
    #[test]
    fn the_pvp_start_and_rules_are_the_referees_own() {
        assert_eq!(crate::chess::Position::start().to_fen(), PVP_START_FEN);
        assert_eq!(
            crate::chess::Mode::from_name(PVP_MODE_NAME),
            Some(crate::chess::Mode::Classic)
        );
    }

    #[test]
    fn white_moves_on_the_odd_plies_and_black_on_the_even_ones() {
        assert_eq!(mover_of(1), Mover::White);
        assert_eq!(mover_of(2), Mover::Black);
        assert_eq!(mover_of(3), Mover::White);
    }

    #[test]
    fn a_uci_move_becomes_the_referees_three_bytes() {
        assert_eq!(uci_bytes("e2e4"), Some([12, 28, 0]));
        assert_eq!(uci_bytes("e7e8q"), Some([52, 60, 0]));
        assert_eq!(uci_bytes("e7e8n"), Some([52, 60, 3]));
        assert_eq!(uci_bytes("e2e9"), None);
    }

    /// The bytes the service hands the referee: a `result/v1` payload from White's side, with no start FEN because
    /// v1 Classic means the standard position.
    #[test]
    fn the_replay_payload_is_a_result_v1_for_the_transcript() {
        let payload = replay_payload(3, super::super::matches::PvpMode::Classic, &["e2e4".to_string(), "e7e5".to_string()])
            .expect("built");
        assert_eq!(payload.len(), RESULT_V1_HEADER + 6);
        assert_eq!((payload[0], payload[1]), (1, RESULT_GAME_CHESS));
        assert_eq!(u32::from_le_bytes([payload[2], payload[3], payload[4], payload[5]]), 3);
        assert_eq!(payload[10], READING_SIDE);
        assert_eq!(payload[11], 0, "no FEN flag and no agreed draw");
        assert_eq!(payload[12], CLAIM_UNFINISHED);
        assert_eq!(u16::from_le_bytes([payload[13], payload[14]]), 2);
        assert_eq!(&payload[15..], &[12, 28, 0, 52, 36, 0]);
    }

    /// An Anti-Chess transcript is a `result/v2` with the variant where the referee reads it, and nothing else about
    /// the payload moves. Without the variant byte the referee would judge the game as Classic, where a bonus move is
    /// legal — which is the one move an Anti game refuses.
    #[test]
    fn an_anti_transcript_is_a_result_v2_that_names_its_variant() {
        use super::super::matches::PvpMode;
        let moves = ["e2e4".to_string(), "e7e5".to_string()];
        let anti = replay_payload(3, PvpMode::Anti, &moves).expect("built");
        let classic = replay_payload(3, PvpMode::Classic, &moves).expect("built");
        assert_eq!(anti.len(), RESULT_V2_HEADER + 6);
        assert_eq!((anti[0], anti[1]), (RESULT_V2, RESULT_GAME_CHESS));
        assert_eq!(anti[10], READING_SIDE);
        assert_eq!(anti[11], PvpMode::Anti.variant(), "the variant the referee judges with");
        assert_eq!(anti[12], 0, "no FEN flag and no agreed draw");
        assert_eq!(anti[13], CLAIM_UNFINISHED);
        assert_eq!(u16::from_le_bytes([anti[14], anti[15]]), 2);
        assert_eq!(&anti[16..], &[12, 28, 0, 52, 36, 0], "the same plies, after a longer header");
        // The classic payload is untouched by this: one byte of version and no variant.
        assert_eq!(classic[0], 1);
        assert_eq!(&classic[15..], &anti[16..]);
        // And the two are different transcripts, so a digest cannot be reused across the modes.
        assert_ne!(
            transcript_digest(3, PvpMode::Anti, &moves).unwrap(),
            transcript_digest(3, PvpMode::Classic, &moves).unwrap()
        );
    }

    /// The declaration's variant and the payload's variant are one numbering, not two that happen to agree today.
    #[test]
    fn the_modes_variant_is_the_rules_engines_own_code() {
        use super::super::matches::PvpMode;
        assert_eq!(
            super::super::roots::chess_mode_code(PvpMode::Classic.code()),
            Some(PvpMode::Classic.variant())
        );
        assert_eq!(
            super::super::roots::chess_mode_code(PvpMode::Anti.code()),
            Some(PvpMode::Anti.variant())
        );
        assert_eq!(
            crate::chess::Mode::from_name(PvpMode::Anti.code()),
            Some(crate::chess::Mode::AntiChess),
            "the referee knows the word the declaration stores"
        );
    }

    #[test]
    fn uci_is_four_characters_and_an_optional_promotion() {
        for good in ["e2e4", "a1h8", "e7e8q", "b7b8n"] {
            assert!(is_uci(good), "{good} is UCI");
        }
        for bad in ["", "e2", "e2e", "e2e4k", "E2E4", "e9e4", "e2e4 ", "i2i3"] {
            assert!(!is_uci(bad), "{bad:?} is not UCI");
        }
    }

    #[test]
    fn a_move_that_verifies_names_the_wallet_that_signed_it() {
        let key = QuantumKeyPair::generate();
        let fields = fields("e2e4", 1);
        let verified = verify_move(&fields, &[proof(&key, &fields)], NOW).expect("signed");
        assert_eq!(key.address(), verified.signer);
        assert_eq!(move_digest(&fields), verified.digest);
    }

    #[test]
    fn a_move_carries_exactly_one_signature_and_goes_stale() {
        let key = QuantumKeyPair::generate();
        let fields = fields("e2e4", 1);
        assert_eq!(verify_move(&fields, &[], NOW), Err(MoveError::WrongSignatureCount(0)));
        let signed = proof(&key, &fields);
        assert_eq!(
            verify_move(&fields, &[signed], NOW + event::PROOF_WINDOW_SECONDS + 1),
            Err(MoveError::StaleTimestamp)
        );
    }

    /// The ply is inside the message, so the same move at another ply is another signature — and the same ply with a
    /// different move is too.
    #[test]
    fn the_ply_and_the_move_are_both_covered() {
        let key = QuantumKeyPair::generate();
        let first = fields("e2e4", 1);
        let signed = proof(&key, &first);
        assert_eq!(verify_move(&fields("e2e4", 2), &[signed.clone()], NOW), Err(MoveError::BadProof));
        assert_eq!(verify_move(&fields("d2d4", 1), &[signed], NOW), Err(MoveError::BadProof));
    }

    #[test]
    fn a_ply_of_zero_or_past_the_ceiling_is_not_a_ply() {
        let key = QuantumKeyPair::generate();
        let zero = fields("e2e4", 0);
        assert_eq!(
            verify_move(&zero, &[proof(&key, &zero)], NOW),
            Err(MoveError::Invalid("ply is outside 1..=512"))
        );
        let far = fields("e2e4", MAX_MOVE_PLIES + 1);
        assert!(matches!(
            verify_move(&far, &[proof(&key, &far)], NOW),
            Err(MoveError::Invalid(_))
        ));
    }

    #[test]
    fn the_move_bytes_are_pinned_for_the_clients() {
        let preimage = move_preimage(&fields("e7e8q", 1));
        // 21 (domain) + 4+32 (game) + 4 (chain) + 4+16 (match) + 4 (ply) + 4+5 (move) + 4+16 (nonce) + 8.
        assert_eq!(preimage.len(), 21 + 36 + 4 + 20 + 4 + 9 + 20 + 8);
        assert_eq!(hex::encode(&preimage[..21]), hex::encode(MOVE_DOMAIN.as_bytes()));
        // Recomputed by an independent implementation (Python), not by this code.
        assert_eq!(
            hex::encode(move_digest(&fields("e7e8q", 1))),
            "dba049575fa739a58f9892af287ec56f38fd96e47cd3c96b7e647337aa8384b2",
        );
    }
}

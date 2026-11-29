//! The chess half of the adapter: which, today, is a refusal and nothing else.
//!
//! No chess rule lives in this file. It does not validate a move, generate legal moves, detect mate,
//! stalemate, a draw or a repetition, and it does not read a single field of the payload. Every request —
//! a legal game, an illegal one, an empty body, a body that is not a game at all — gets the same verdict:
//! the ABI's `invalid` outcome, score 0, and a digest that commits to the exact bytes that were refused.
//!
//! That is deliberate, and it is the whole of this module's behaviour. A referee that answered anything
//! else would be asserting a judgement it cannot support, and a judgement is the one thing this task must
//! not fake: chess results are reported by the phone and nothing on the service has judged one, so a module
//! that returned `win` for some bytes would be the beginning of paying for an unverified claim.
//!
//! Where the rules will go: in this file, behind the same [`refuse`] signature, returning a real outcome
//! once each rule has a vector that a reviewer can execute. The ABI in `lib.rs` does not change when that
//! happens — which is the point of keeping the two apart.

use sha3::{Digest, Sha3_256};

/// The ABI's `invalid` outcome code. A result with this outcome does not count and is worth nothing.
pub const OUTCOME_INVALID: u8 = 0;
/// A refusal is worth zero: the ABI's score field carries how much an outcome is worth, and an outcome that
/// does not count is worth nothing.
pub const REFUSAL_SCORE: u32 = 0;
/// The domain tag on the refusal digest. Chess has its own, so a refusal can never be mistaken for a Grid
/// refusal or for a plain hash of the request — the same separation Grid's module uses, with its own tag.
pub const REFUSAL_DOMAIN: &[u8] = b"UltraChess/refused/v1";

/// The 38-byte verdict's fields, before `lib.rs` lays them out.
pub struct Refusal {
    pub outcome: u8,
    pub score: u32,
    pub digest: [u8; 32],
}

/// Judge one request. Every request is refused, and the answer says so in the ABI's own terms.
///
/// Bounded by the input length and allocation-free: one SHA3-256 pass over at most 4,200 bytes. Nothing here
/// can loop on a length taken from the request, so no request can make the run cost more than another.
pub fn refuse(input: &[u8]) -> Refusal {
    let mut hasher = Sha3_256::new();
    hasher.update(REFUSAL_DOMAIN);
    hasher.update(input);
    Refusal {
        outcome: OUTCOME_INVALID,
        score: REFUSAL_SCORE,
        digest: hasher.finalize().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refusal_says_invalid_and_is_worth_nothing() {
        for input in [&b""[..], &[1u8][..], &[0xff; 4_200][..]] {
            let refusal = refuse(input);
            assert_eq!(refusal.outcome, 0, "the ABI's `invalid`");
            assert_eq!(refusal.score, 0, "an invalid result is worth nothing");
            assert_ne!(refusal.outcome, 1, "never a win");
            assert_ne!(refusal.outcome, 2, "never a loss");
            assert_ne!(refusal.outcome, 3, "never a tie or a draw");
        }
    }

    #[test]
    fn the_digest_is_deterministic_domain_separated_and_bound_to_the_bytes() {
        let input = b"a reported chess result";
        let once = refuse(input).digest;
        assert_eq!(once, refuse(input).digest, "same bytes, same refusal");
        assert_ne!(once, refuse(b"a reported chess resulT").digest, "one byte changed");
        let bare: [u8; 32] = Sha3_256::digest(input).into();
        assert_ne!(once, bare, "the domain tag is part of what is hashed");
        // Pinned so a future edit to the tag is a deliberate, visible change: an operator comparing two
        // refusals in different logs depends on this value meaning one thing.
        let mut hasher = Sha3_256::new();
        hasher.update(b"UltraChess/refused/v1");
        hasher.update(b"");
        let empty: [u8; 32] = hasher.finalize().into();
        assert_eq!(refuse(b"").digest, empty);
    }
}

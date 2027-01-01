//! A game's identity as the verifier registry knows it, and the one place the two identities meet.
//!
//! A game has two names and they are not interchangeable:
//!
//! * the **internal game id** — `"grid"`, `"chess"`, or the 32-hex id of a catalog game. It names the game in
//!   `wins.game`, in every checkpoint root and in every day root. Changing it would change evidence identity,
//!   checkpoint identity and the public identity of the game, so it never changes;
//! * the **registry game id** — what `verifier_registry.game_id` requires: 32 hexadecimal characters
//!   (`validate_submission`, `verifier.rs`). A module is submitted, reviewed and approved against it, and —
//!   once the grid producer exists — a result will be bound to the module that judged it through it.
//!
//! The built-in games are catalogued in code (`rules.rs`), not in `platform_games`, and their internal ids are
//! far too short for the registry. This module is the explicit, frozen mapping between the two, so that a
//! submission, an approval lookup and — when it is implemented — the grid producer all name the same game.
//! Without it `approved_verifier_for("grid")` can only ever answer "none", because no valid registry row can
//! carry a four-character id.
//!
//! Three properties are deliberate:
//!
//! * **The mapping is explicit, never a fallback.** `"grid"` is never used as a registry id. It is four
//!   characters and the registry requires 32; an id that is not mapped here resolves to `None` and the caller
//!   fails closed rather than inventing one.
//! * **The value is derived, not random.** It is the first 16 bytes of a domain-separated SHA3-256 of the
//!   internal name, so it is reproducible by anyone and pinned by a test. A value generated at runtime would
//!   differ per deployment and make the registry history unreadable.
//! * **It is not a display name.** Nothing here is derived from what a game is called in the UI; the catalog's
//!   `name` is a label, and a label is not an identity.
//!
//! Chess is mapped as well. Its results are reported by the phone and nothing here has judged one, but that is
//! a fact about approvals rather than about identity: a referee has to be submitted before it can be reviewed,
//! and until this mapping existed chess could not even have one proposed. The mapping grants nothing —
//! `approved_verifier_for("chess")` answers none until an operator approves a module, which is what keeps chess
//! `record_only`.
//!
//! **Why the mapping lives in code rather than in `platform_games`.** The catalog's identity column is
//! `game_id` itself — there is no alias column, and adding one is a migration that would change a live table.
//! Built-in games are already catalogued in `rules.rs` rather than in the database, so their identity is
//! defined in code too, and this constant is that definition. A catalog-stored alias remains possible later,
//! but it needs its own approved migration; this module would then read it instead of the constant, and the
//! constant would remain the pinned default.

use super::rules::{GAME_CHESS, GAME_GRID};

/// The domain separator of the registry-identity derivation. Distinct from every other domain in the
/// service, so this digest can never collide with a checkpoint, verifier, catalog or address digest.
pub const REGISTRY_GAME_ID_DOMAIN: &str = "UltraNet/registry-game-id/v1";

/// Grid's canonical registry identity: the first 16 bytes of
/// `SHA3-256("UltraNet/registry-game-id/v1" ‖ "grid")`, hex-encoded.
///
/// 32 characters is the registry's own format and 128 bits is what that format allows. The derivation is
/// pinned by `the_grid_registry_id_is_the_documented_derivation`: editing the constant to a different value
/// fails the test rather than silently re-pointing an approval.
pub const GRID_REGISTRY_ID: &str = "7a358592d71c98b2d4682f4fda79ebbe";

/// Chess's canonical registry identity: the first 16 bytes of
/// `SHA3-256("UltraNet/registry-game-id/v1" ‖ "chess")`, hex-encoded.
///
/// Chess is on AppChain 3, and its results are reported by the phone, so nothing on this service has judged
/// one. That is a fact about *approvals*, not about identity: a referee has to be submitted, reviewed and
/// approved before it can judge anything, and a game with no registry identity could not have one submitted
/// at all. This constant makes chess representable; it grants nothing. `approved_verifier_for("chess")` still
/// answers none until an operator approves a module, which is what keeps chess `record_only`.
///
/// The derivation is the same recipe as Grid's, is not a display name, and is pinned by
/// `the_chess_registry_id_is_the_documented_derivation` so an edit fails a test rather than silently
/// re-pointing an approval.
pub const CHESS_REGISTRY_ID: &str = "530bc94d06453de7d659cf0c5ca53487";

/// The listing the owner registered for Ultra Chess, before the link to its runtime existed.
///
/// Named here so the one link the service will make is a pair of constants rather than a caller's strings: the
/// runtime takes this listing and no other, and a request naming anything else is refused.
pub const CHESS_LISTING_ID: &str = "3ad5f0381149fa50cf608fa87c4e5b48";

/// The listing UltraGrid was published under. Like chess's, it names a catalog entry, not a runtime: the game is
/// `GAME_GRID` and it executes as `GRID_REGISTRY_ID`. It lives here — not only in the browser — so the service, and
/// not a frontend constant, is what tells a public page which runtime it is describing.
pub const GRID_LISTING_ID: &str = "b32ac38661adf4ef7ed5c39213a03af1";

/// The noun a player is told one eligible result is, per game.
///
/// It lives here, not in a client, because both clients describe the same approved policy: the website used to
/// keep its own listing-id-to-label table and the phone would have needed a second copy of it. One table in the
/// service means the sentence a player reads cannot depend on which client they opened.
pub const GRID_UNIT_LABEL: &str = "a completed 10-board set";
/// Chess pays per win, so the sentence already says "an eligible win": repeating "an eligible result" in the
/// parenthesis would say it twice. This names what makes the win eligible instead.
pub const CHESS_UNIT_LABEL: &str = "a win judged by the approved referee";

/// The runtime a public catalog listing actually executes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListingRuntime {
    /// The service's internal name: `GAME_GRID` or `GAME_CHESS`.
    pub internal: &'static str,
    /// The registry id the runtime row, the pool, the reward policy and the judge are all filed under.
    pub registry_id: &'static str,
    /// `native` for a game this service judges itself, `adapter` for one judged by an approved module. It is the
    /// same value `ensure_builtin_games` writes into the runtime row, so the two cannot disagree.
    pub verification: &'static str,
    /// What one eligible result is called for this game; see [`GRID_UNIT_LABEL`].
    pub unit: &'static str,
}

/// The runtime behind a published listing, or `None` for an ordinary catalog game.
///
/// Nothing is inferred: an id that is not in this table is a game this deployment does not run, and its page must
/// fall back to what its own row declares. Matching on a name, a chain or a slug would let a rename or a second row
/// on the same chain claim a runtime it does not have.
pub fn listing_runtime(listing_id: &str) -> Option<ListingRuntime> {
    match listing_id {
        GRID_LISTING_ID => Some(ListingRuntime {
            internal: GAME_GRID,
            registry_id: GRID_REGISTRY_ID,
            verification: "native",
            unit: GRID_UNIT_LABEL,
        }),
        CHESS_LISTING_ID => Some(ListingRuntime {
            internal: GAME_CHESS,
            registry_id: CHESS_REGISTRY_ID,
            verification: "adapter",
            unit: CHESS_UNIT_LABEL,
        }),
        _ => None,
    }
}

/// Whether `id` is a catalog listing rather than the runtime it executes on.
///
/// A listing is a shopfront: a price model, a validation scheme, and the runtime those belong to. A verifier
/// judges a runtime, so an approval filed against a listing is a row that `Verifier::authorises` can never
/// accept — it compares the id exactly — and the game it appears to cover pays nothing. Submission asks this
/// first, so the mistake is answered where it is made instead of silently costing every later result.
pub fn is_listing_id(id: &str) -> bool {
    listing_runtime(id).is_some()
}

/// The verifier-registry identity of `game`, or `None` when this game may not have one.
///
/// Accepts an internal game id (`"grid"`) and returns the canonical registry id; accepts a canonical id and
/// returns it unchanged, so a catalog game's own 32-hex id is its registry id. Anything else — including the
/// short id of a game with no registry identity — returns `None`, which is how every caller fails closed.
pub fn registry_game_id(game: &str) -> Option<&str> {
    match game {
        GAME_GRID => Some(GRID_REGISTRY_ID),
        // Chess has an identity so that a referee can be submitted for it through the same registry as every
        // other game. It has no *approved* verifier, so it authorises nothing and stays `record_only`; the
        // identity is what makes "submitted, awaiting review" a state chess can be in at all.
        GAME_CHESS => Some(CHESS_REGISTRY_ID),
        // A catalog game's own id is already its registry id; it is returned as it stands, never re-derived.
        other if is_registry_game_id(other) => Some(other),
        _ => None,
    }
}

/// Whether `id` has the exact shape the registry demands: 32 lowercase hexadecimal characters.
///
/// Lowercase only, because the registry's ids are produced by `hex::encode` and an uppercase variant would be
/// a second name for the same bytes — the ambiguity this module exists to prevent.
pub fn is_registry_game_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The domain separator of the owner's signature over an identity link. Its own action, so a link cannot be
/// made by re-signing a catalogue change and a catalogue change cannot be made by re-signing a link.
pub const IDENTITY_DOMAIN: &str = "UltraNet/game-identity/v1";

/// The one table where an owner's listing and the built-in runtime it belongs to are joined.
///
/// **One row, two ids, no rewriting.** The owner's listing keeps its id, its name, its `token_model` and its
/// audit history; the built-in row keeps its derived identity and the module identity in `adapter_ref`.
/// Nothing is moved or deleted, and the signed `game_id` inside an existing verifier submission stays exactly
/// as it was signed — the link is what lets a lookup find it, not a rewrite of what was submitted.
///
/// A step, not a row: this migration creates the table and nothing else. The link itself is written by the
/// chain owner's signature (`identity_digest`), so the first row has an author on record.
pub(super) const IDENTITY_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS game_identities (
    listing_id TEXT PRIMARY KEY CHECK (length(listing_id) = 32),
    runtime_id TEXT NOT NULL UNIQUE CHECK (length(runtime_id) = 32),
    chain_id   INTEGER NOT NULL CHECK (chain_id > 0),
    created_at INTEGER NOT NULL,
    created_by TEXT NOT NULL CHECK (length(created_by) = 64),
    note       TEXT,
    CHECK (listing_id <> runtime_id)
);
";

/// Both names one game answers to.
///
/// `runtime` is the identity the verifier registry, the referee and every reservation compare against;
/// `listing` is present only when the owner registered the game separately from the built-in row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityGroup {
    pub runtime: String,
    pub listing: Option<String>,
}

/// Resolve any name a game is asked about by into that one group.
///
/// This is the single place the two identities meet, so no caller special-cases a listing:
///
/// * `"chess"` → the canonical runtime id, plus the link's listing when one exists;
/// * a link's **runtime** id → the same group;
/// * a link's **listing** id → the group, with the runtime id the caller must actually use;
/// * any other 32-hex id → itself, unchanged (an ordinary catalog game);
/// * anything else → itself, because an id that is not understood must never be replaced by an invented one.
pub fn group_of(id: &str, links: &[(String, String)]) -> IdentityGroup {
    let canonical = match registry_game_id(id) {
        Some(canonical) => canonical.to_string(),
        None => return IdentityGroup { runtime: id.to_string(), listing: None },
    };
    for (listing, runtime) in links {
        if listing == id || runtime == id || runtime == &canonical {
            return IdentityGroup { runtime: runtime.clone(), listing: Some(listing.clone()) };
        }
    }
    IdentityGroup { runtime: canonical, listing: None }
}

/// The digest an owner signs to link a listing to its runtime.
///
/// Order, exactly as the code writes it: domain, `lp(listing_id)`, `lp(runtime_id)`, `lp(nonce)`,
/// `u32le(chain_id)`, `u64le(timestamp)`. The three length-prefixed strings are grouped together and the two
/// integers follow, because that is how every other proof in this service is laid out — an independent signer
/// reads this list, so it has to be the list the code writes.
///
/// Deterministic, so the same fields always produce the same 32 bytes and a signer can be checked line by line.
pub fn identity_digest(
    listing: &str,
    runtime: &str,
    chain_id: u32,
    nonce: &str,
    timestamp: u64,
) -> [u8; 32] {
    use sha3::{Digest, Sha3_256};
    let mut hasher = Sha3_256::new();
    hasher.update(IDENTITY_DOMAIN.as_bytes());
    for part in [listing, runtime, nonce] {
        hasher.update((part.len() as u32).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hasher.update(chain_id.to_le_bytes());
    hasher.update(timestamp.to_le_bytes());
    hasher.finalize().into()
}

#[cfg(test)]
mod tests {
    use sha3::{Digest, Sha3_256};

    use super::*;

    #[test]
    fn the_grid_registry_id_is_the_documented_derivation() {
        // Reproducible by anyone with the documented recipe: no randomness, no per-deployment value.
        let mut hasher = Sha3_256::new();
        hasher.update(REGISTRY_GAME_ID_DOMAIN.as_bytes());
        hasher.update(GAME_GRID.as_bytes());
        let digest = hasher.finalize();
        assert_eq!(hex::encode(&digest[..16]), GRID_REGISTRY_ID);
    }

    #[test]
    fn the_grid_registry_id_is_32_lowercase_hex_characters() {
        assert_eq!(GRID_REGISTRY_ID.len(), 32);
        assert!(is_registry_game_id(GRID_REGISTRY_ID));
    }

    #[test]
    fn the_short_game_id_is_never_used_as_a_registry_id() {
        // The whole point of the mapping: the internal id is not a valid registry id, and the resolver does
        // not hand it back as one.
        assert!(!is_registry_game_id(GAME_GRID));
        assert_eq!(registry_game_id(GAME_GRID), Some(GRID_REGISTRY_ID));
        assert_ne!(registry_game_id(GAME_GRID), Some(GAME_GRID));
    }

    #[test]
    fn a_catalog_game_id_is_its_own_registry_id() {
        let catalog = "0123456789abcdef0123456789abcdef";
        assert_eq!(registry_game_id(catalog), Some(catalog));
    }

    #[test]
    fn a_selector_that_is_neither_a_name_nor_an_id_resolves_to_nothing() {
        // `catalog-history --game` fails on a typo instead of searching for it as an id. Uppercase hex is a
        // second name for the same bytes, so it is not accepted as one either.
        assert_eq!(registry_game_id("nonsense"), None);
        assert_eq!(registry_game_id(""), None);
        assert_eq!(registry_game_id("0123456789ABCDEF0123456789ABCDEF"), None);
    }

    #[test]
    fn the_chess_registry_id_is_the_documented_derivation() {
        let mut hasher = Sha3_256::new();
        hasher.update(REGISTRY_GAME_ID_DOMAIN.as_bytes());
        hasher.update(GAME_CHESS.as_bytes());
        let digest = hasher.finalize();
        assert_eq!(hex::encode(&digest[..16]), CHESS_REGISTRY_ID);
    }

    #[test]
    fn chess_resolves_to_its_canonical_registry_identity() {
        // Chess has an identity so a referee can be submitted for it. That is representation, not approval:
        // nothing here authorises a result, and `approved_verifier_for("chess")` still answers none.
        assert_eq!(registry_game_id(GAME_CHESS), Some(CHESS_REGISTRY_ID));
        assert!(is_registry_game_id(CHESS_REGISTRY_ID));
        assert_ne!(registry_game_id(GAME_CHESS), Some(GAME_CHESS));
    }

    #[test]
    fn the_two_built_in_identities_cannot_collide() {
        // Distinct names, distinct digests. An approval for one game must never be found under the other's
        // id, which is the failure that would let a Grid module authorise chess results.
        assert_ne!(GRID_REGISTRY_ID, CHESS_REGISTRY_ID);
        assert_ne!(registry_game_id(GAME_GRID), registry_game_id(GAME_CHESS));
        for (internal, canonical) in [(GAME_GRID, GRID_REGISTRY_ID), (GAME_CHESS, CHESS_REGISTRY_ID)] {
            // Stable: the same question twice, and the two spellings of one game, all give one answer. The
            // canonical id resolves to itself, so a row can never be addressed two ways.
            assert_eq!(registry_game_id(internal), registry_game_id(internal));
            assert_eq!(registry_game_id(canonical), Some(canonical));
            assert_eq!(registry_game_id(internal), registry_game_id(canonical));
        }
    }

    #[test]
    fn an_unknown_short_id_resolves_to_nothing_rather_than_to_itself() {
        assert_eq!(registry_game_id("gridtwo"), None);
        assert_eq!(registry_game_id(""), None);
        assert_eq!(registry_game_id("GRID"), None);
        // A near miss of a mapped game is not a match: the mapping is exact, never a prefix or a case fold.
        assert_eq!(registry_game_id("chess2"), None);
        assert_eq!(registry_game_id("Chess"), None);
        assert_eq!(registry_game_id("chess "), None);
        assert_eq!(registry_game_id(" chess"), None);
    }

    #[test]
    fn an_uppercase_or_wrong_length_id_is_not_a_registry_id() {
        assert!(!is_registry_game_id("0123456789ABCDEF0123456789abcdef"));
        assert!(!is_registry_game_id("0123456789abcdef0123456789abcde"));
        assert!(!is_registry_game_id("0123456789abcdef0123456789abcdef0"));
        assert!(!is_registry_game_id("0x3456789abcdef0123456789abcdef0"));
    }
}

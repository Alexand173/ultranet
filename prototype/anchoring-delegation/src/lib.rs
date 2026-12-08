//! The admission rule delegation *would* have, executed — and nothing else.
//!
//! This is the isolated prototype `docs/runbooks/anchoring-delegation-protocol-change.md` calls for. It
//! touches no consensus path: it is a separate crate, not a member of the node build, with no dependency on
//! `UltraNet` and no I/O. Its only job is to make §2.1 of that document runnable, so the rule can be read,
//! argued with and tested before an operator is asked to approve an L1 change.
//!
//! What it is not: a transaction type, a storage schema, a migration, a key, a credential, or a switch. It
//! cannot admit anything, because nothing calls it. Implementing this rule in the node is the separately
//! approved change, and it is not made here.

/// The only scope bit this design defines: authority to submit `AppChainAnchor`.
pub const SCOPE_ANCHOR: u8 = 0b0000_0001;
/// Reserved bits. A record carrying one is refused rather than read optimistically, so a later scope cannot
/// be granted by a signer that predates it.
const SCOPE_DEFINED: u8 = SCOPE_ANCHOR;
/// The longest delegation the design allows: 90 days.
pub const MAX_DELEGATION_HORIZON: u64 = 90 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delegation {
    pub chain_id: u32,
    pub delegate: [u8; 32],
    pub scope: u8,
    pub expires_at: u64,
    /// The chain's delegation nonce at the moment this record was granted. It is bumped by every grant and
    /// revocation, so a record can be identified exactly rather than by (chain, delegate) alone.
    pub nonce: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The sender is neither the owner nor a delegate of this chain.
    NotAuthorised,
    /// A delegation exists and names the anchor scope, but its time has passed.
    Expired,
    /// A delegation exists without the anchor bit: it may be for something else, and is not authority here.
    ScopeDoesNotCoverAnchoring,
    /// The only record for this (chain, delegate) names an older delegation than the chain's current nonce,
    /// which means it was replaced or revoked. Replaying it is refused.
    Superseded,
    /// The request carried a scope bit this design does not define.
    UndefinedScope,
    /// Only the owner grants or revokes; a delegate attempting to do either is refused, which is what keeps
    /// authority from growing on its own.
    OnlyTheOwnerMayGrant,
    /// A horizon beyond the design's ceiling. A delegation with no expiry is not expressible.
    HorizonTooLong,
}

/// One chain's ledger, as far as this rule is concerned: an owner, a delegation nonce, and the records.
#[derive(Clone, Debug)]
pub struct Chain {
    pub chain_id: u32,
    pub owner: [u8; 32],
    pub delegation_nonce: u64,
    /// Live records only. A revoked record is removed, and the nonce bump is what makes its absence exact.
    delegations: Vec<Delegation>,
}

impl Chain {
    pub fn new(chain_id: u32, owner: [u8; 32]) -> Chain {
        Chain {
            chain_id,
            owner,
            delegation_nonce: 0,
            delegations: Vec::new(),
        }
    }

    /// §2.1 — may `sender` submit an anchor for this chain at `now`?
    pub fn admit_anchor(&self, sender: &[u8; 32], now: u64) -> Result<(), Refusal> {
        // The owner is admitted first and unconditionally, exactly as `src/lib.rs:2473` does today. Nothing
        // in this change narrows what an owner may do.
        if sender == &self.owner {
            return Ok(());
        }
        let record = self
            .delegations
            .iter()
            .find(|record| &record.delegate == sender)
            .ok_or(Refusal::NotAuthorised)?;
        if record.scope & !SCOPE_DEFINED != 0 {
            return Err(Refusal::UndefinedScope);
        }
        if record.scope & SCOPE_ANCHOR == 0 {
            return Err(Refusal::ScopeDoesNotCoverAnchoring);
        }
        // A record granted under a nonce the chain has since moved past is a record that was replaced or
        // revoked; keeping it in the list is a bug this rule refuses to honour.
        if record.nonce != self.delegation_nonce {
            return Err(Refusal::Superseded);
        }
        if now > record.expires_at {
            return Err(Refusal::Expired);
        }
        Ok(())
    }

    /// Grant authority. Owner only, anchor scope only, bounded horizon. Returns the new nonce.
    pub fn delegate(
        &mut self,
        sender: &[u8; 32],
        delegate: [u8; 32],
        expires_at: u64,
        now: u64,
    ) -> Result<u64, Refusal> {
        if sender != &self.owner {
            return Err(Refusal::OnlyTheOwnerMayGrant);
        }
        if expires_at.saturating_sub(now) > MAX_DELEGATION_HORIZON || expires_at <= now {
            return Err(Refusal::HorizonTooLong);
        }
        self.delegation_nonce += 1;
        self.delegations.push(Delegation {
            chain_id: self.chain_id,
            delegate,
            scope: SCOPE_ANCHOR,
            expires_at,
            nonce: self.delegation_nonce,
        });
        Ok(self.delegation_nonce)
    }

    /// Revoke. Owner only. Idempotent by design: an operator retrying a lost transaction must not fail twice.
    pub fn revoke(&mut self, sender: &[u8; 32], delegate: &[u8; 32]) -> Result<u64, Refusal> {
        if sender != &self.owner {
            return Err(Refusal::OnlyTheOwnerMayGrant);
        }
        self.delegations.retain(|record| &record.delegate != delegate);
        self.delegation_nonce += 1;
        Ok(self.delegation_nonce)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: [u8; 32] = [0x11; 32];
    const DELEGATE: [u8; 32] = [0x22; 32];
    const STRANGER: [u8; 32] = [0x33; 32];
    const NOW: u64 = 1_800_000_000;

    fn chain() -> Chain {
        Chain::new(3, OWNER)
    }

    #[test]
    fn the_owner_anchors_exactly_as_they_do_today() {
        assert_eq!(chain().admit_anchor(&OWNER, NOW), Ok(()));
    }

    #[test]
    fn a_live_anchor_scoped_delegation_is_admitted() {
        let mut chain = chain();
        chain.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        assert_eq!(chain.admit_anchor(&DELEGATE, NOW + 60), Ok(()));
    }

    #[test]
    fn nothing_else_is_admitted() {
        let mut chain = chain();
        // No record at all.
        assert_eq!(chain.admit_anchor(&STRANGER, NOW), Err(Refusal::NotAuthorised));
        chain.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        // A record exists, but for somebody else.
        assert_eq!(chain.admit_anchor(&STRANGER, NOW), Err(Refusal::NotAuthorised));
    }

    #[test]
    fn an_expired_delegation_admits_nothing_even_one_second_late() {
        let mut chain = chain();
        let expiry = NOW + 3_600;
        chain.delegate(&OWNER, DELEGATE, expiry, NOW).unwrap();
        assert_eq!(chain.admit_anchor(&DELEGATE, expiry), Ok(()), "at the expiry second it still holds");
        assert_eq!(
            chain.admit_anchor(&DELEGATE, expiry + 1),
            Err(Refusal::Expired),
            "one second later it does not"
        );
    }

    #[test]
    fn a_revocation_takes_effect_for_every_later_anchor() {
        let mut chain = chain();
        chain.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        assert_eq!(chain.admit_anchor(&DELEGATE, NOW), Ok(()));
        chain.revoke(&OWNER, &DELEGATE).unwrap();
        assert_eq!(chain.admit_anchor(&DELEGATE, NOW + 1), Err(Refusal::NotAuthorised));
        // The owner is unaffected — a revocation is about the delegate, not the chain.
        assert_eq!(chain.admit_anchor(&OWNER, NOW + 1), Ok(()));
        // And revoking twice is a no-op that still returns the current nonce, so a retry is safe.
        assert_eq!(chain.revoke(&OWNER, &DELEGATE), Ok(chain.delegation_nonce));
    }

    /// The property that keeps authority from growing: a delegate cannot mint or extend authority, for itself
    /// or anyone else.
    #[test]
    fn a_delegate_cannot_grant_or_revoke() {
        let mut chain = chain();
        chain.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        assert_eq!(
            chain.delegate(&DELEGATE, STRANGER, NOW + 3_600, NOW),
            Err(Refusal::OnlyTheOwnerMayGrant)
        );
        assert_eq!(
            chain.revoke(&DELEGATE, &OWNER),
            Err(Refusal::OnlyTheOwnerMayGrant)
        );
        // Authority is exactly what it was.
        assert_eq!(chain.admit_anchor(&STRANGER, NOW), Err(Refusal::NotAuthorised));
    }

    #[test]
    fn scope_is_enforced_and_undefined_bits_are_refused() {
        let mut chain = chain();
        chain.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        // A record with no bits at all is a record for nothing, and is not authority to anchor. It is the
        // only representable form of "exists, but not for anchoring": every other bit is reserved, so anything
        // else is the next case rather than this one.
        chain.delegations[0].scope = 0;
        assert_eq!(
            chain.admit_anchor(&DELEGATE, NOW),
            Err(Refusal::ScopeDoesNotCoverAnchoring)
        );
        // A bit this design does not define is refused rather than read optimistically.
        chain.delegations[0].scope = SCOPE_ANCHOR | 0b0000_0100;
        assert_eq!(chain.admit_anchor(&DELEGATE, NOW), Err(Refusal::UndefinedScope));
    }

    #[test]
    fn a_record_from_a_superseded_nonce_is_not_authority() {
        let mut chain = chain();
        chain.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        // Revoke and re-grant: the old record's nonce no longer matches the chain's.
        chain.revoke(&OWNER, &DELEGATE).unwrap();
        chain.delegate(&OWNER, DELEGATE, NOW + 7_200, NOW).unwrap();
        let stale = Delegation {
            chain_id: 3,
            delegate: DELEGATE,
            scope: SCOPE_ANCHOR,
            expires_at: NOW + 3_600,
            nonce: 1,
        };
        chain.delegations.insert(0, stale);
        assert_eq!(chain.admit_anchor(&DELEGATE, NOW), Err(Refusal::Superseded));
    }

    #[test]
    fn no_delegation_may_outlive_the_horizon() {
        let mut chain = chain();
        assert_eq!(
            chain.delegate(&OWNER, DELEGATE, NOW + MAX_DELEGATION_HORIZON + 1, NOW),
            Err(Refusal::HorizonTooLong)
        );
        // And no expiry at all is not expressible: `expires_at <= now` is refused rather than read as forever.
        assert_eq!(
            chain.delegate(&OWNER, DELEGATE, NOW, NOW),
            Err(Refusal::HorizonTooLong)
        );
        assert_eq!(chain.delegations.len(), 0, "a refused grant records nothing");
    }

    #[test]
    fn one_chains_delegation_is_not_anothers() {
        let mut three = chain();
        let four = Chain::new(4, OWNER);
        three.delegate(&OWNER, DELEGATE, NOW + 3_600, NOW).unwrap();
        assert_eq!(three.admit_anchor(&DELEGATE, NOW), Ok(()));
        assert_eq!(four.admit_anchor(&DELEGATE, NOW), Err(Refusal::NotAuthorised));
    }
}

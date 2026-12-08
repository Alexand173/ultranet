//! Who may authorise an anchor transaction.
//!
//! Today the answer is exactly one thing: the AppChain's **owner**, signing with the owner's own key.
//! `src/lib.rs:2469` admits an `AppChainAnchor` only when `chain.owner == tx.sender`, and there is no
//! delegation record in the node database and no second signer anywhere in this service.
//!
//! A limited, owner-authorised, revocable delegation is **designed and not implemented**. The exact L1
//! change it would need — two new transaction types, the admission site they would touch, scope, expiry,
//! nonce, revocation, and the node migration that would own the table — is written down in
//! `docs/runbooks/anchoring-delegation-protocol-change.md`. Nothing in this programme implements it, and
//! nothing here may be described as delegation being available.
//!
//! This seam exists so that no code downstream can quietly assume delegation exists. It resolves to
//! [`AnchoringAuthority::owner_only`], accepts exactly the owner's own authority, and refuses a delegation
//! request **with a reason** rather than falling back to the owner's key. A fallback is the failure mode
//! worth designing against: it would make "the delegate could not sign" indistinguishable from "the owner
//! signed", which is the one thing a delegation design must never allow.
//!
//! Deliberately absent: any stored delegate credential, any expiry arithmetic, any scope check for a
//! delegation. Those are not "half-built" here — a half-checked delegation is worse than none, because it
//! looks like authority. The refusal is total until the L1 capability exists.

/// What is being presented as authority to anchor.
///
/// [`Authority::Delegate`] is representable so the refusal can be tested and so a caller can state what it
/// wants; representable is not the same as accepted, and nothing in this module accepts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Authority {
    /// The chain's owner, signing with the owner's own key.
    Owner { address: String },
    /// A delegate acting for the owner. Designed in the runbook, not accepted here.
    Delegate { address: String, expires_at: u64 },
}

/// Why an authority was refused. Each variant is a statement a caller can act on, not a generic denial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorityRefusal {
    /// Delegation is designed and not implemented. The service holds no delegate credential and L1 admits
    /// the owner alone, so there is nothing to check a delegate against.
    DelegationUnavailable,
    /// An owner authority was presented for an address that is not this chain's owner.
    NotTheOwner { expected: String, presented: String },
}

impl std::fmt::Display for AuthorityRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthorityRefusal::DelegationUnavailable => write!(
                formatter,
                "anchoring delegation is designed but not implemented: L1 admits only the AppChain owner, \
                 and this service holds no delegate credential"
            ),
            AuthorityRefusal::NotTheOwner { expected, presented } => write!(
                formatter,
                "the anchor authority presented ({presented}) is not the owner of this AppChain ({expected})"
            ),
        }
    }
}

/// The authority an accepted anchor is made under. A marker rather than a boolean, so the only value in
/// existence is "the owner signed".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authorised {
    Owner,
}

/// The seam. One chain's owner today; nothing else, by construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchoringAuthority {
    owner: String,
}

impl AnchoringAuthority {
    /// The only constructor: an owner address, validated the same way the rest of the service validates one.
    pub fn owner_only(owner: impl Into<String>) -> Result<Self, AuthorityRefusal> {
        let owner = owner.into();
        if !crate::UltraBlockchain::is_valid_address(&owner) {
            // A malformed owner is not a refusal about delegation; it is a configuration mistake that must
            // not resolve to "probably fine".
            return Err(AuthorityRefusal::NotTheOwner {
                expected: "a 64-character lowercase hex address".into(),
                presented: owner,
            });
        }
        Ok(AnchoringAuthority { owner })
    }

    /// The owner this service may sign as.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// Whether this authority may submit an anchor, and why not when it may not.
    ///
    /// An owner must be named exactly; a delegation is refused whatever it says, including a delegation that
    /// names the owner as its delegate. That last case is the one a careless implementation gets wrong by
    /// comparing addresses first and asking what kind of authority it is second.
    pub fn authorise(&self, authority: &Authority) -> Result<Authorised, AuthorityRefusal> {
        match authority {
            Authority::Owner { address } if address == &self.owner => Ok(Authorised::Owner),
            Authority::Owner { address } => Err(AuthorityRefusal::NotTheOwner {
                expected: self.owner.clone(),
                presented: address.clone(),
            }),
            Authority::Delegate { .. } => Err(AuthorityRefusal::DelegationUnavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: &str = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
    const OTHER: &str = "3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c";

    fn seam() -> AnchoringAuthority {
        AnchoringAuthority::owner_only(OWNER).unwrap()
    }

    #[test]
    fn the_owner_is_the_only_authority_this_service_has() {
        assert_eq!(seam().owner(), OWNER);
        assert_eq!(
            seam().authorise(&Authority::Owner {
                address: OWNER.into()
            }),
            Ok(Authorised::Owner)
        );
        // Another wallet is not the owner, and the refusal names both addresses so an operator can see the
        // misconfiguration rather than guess at it.
        assert_eq!(
            seam().authorise(&Authority::Owner {
                address: OTHER.into()
            }),
            Err(AuthorityRefusal::NotTheOwner {
                expected: OWNER.into(),
                presented: OTHER.into(),
            })
        );
    }

    /// The property this seam exists for: a delegation request is refused, and refusing it does not consult
    /// the owner's key as a fallback.
    #[test]
    fn a_delegation_is_refused_and_never_answered_by_the_owners_key() {
        let refusal = seam().authorise(&Authority::Delegate {
            address: OTHER.into(),
            expires_at: u64::MAX,
        });
        assert_eq!(refusal, Err(AuthorityRefusal::DelegationUnavailable));
        // Even a delegation that names the owner as the delegate: the kind of authority decides first.
        assert_eq!(
            seam().authorise(&Authority::Delegate {
                address: OWNER.into(),
                expires_at: u64::MAX,
            }),
            Err(AuthorityRefusal::DelegationUnavailable)
        );
        // And an already-expired delegation is refused for the same reason, not for "expiry": there is no
        // expiry arithmetic to be half-right about while the capability does not exist.
        assert_eq!(
            seam().authorise(&Authority::Delegate {
                address: OWNER.into(),
                expires_at: 0,
            }),
            Err(AuthorityRefusal::DelegationUnavailable)
        );
    }

    /// A malformed owner address is refused at construction, so no anchor path can be built around a
    /// credential that could never have been the owner.
    #[test]
    fn an_owner_address_that_could_not_be_one_is_refused_at_construction() {
        assert!(AnchoringAuthority::owner_only(OWNER).is_ok());
        for bad in [OWNER.to_uppercase(), OWNER[..63].to_string(), "0x0".to_string(), String::new()] {
            assert!(
                matches!(
                    AnchoringAuthority::owner_only(bad.clone()),
                    Err(AuthorityRefusal::NotTheOwner { .. })
                ),
                "{bad} must not become an owner"
            );
        }
    }

    /// The refusal explains itself in this service's words, without a key, a token or a hex blob of either.
    #[test]
    fn the_refusal_says_what_is_unavailable() {
        let message = AuthorityRefusal::DelegationUnavailable.to_string();
        assert!(message.contains("not implemented"), "{message}");
        assert!(message.contains("owner"), "{message}");
        assert!(!message.contains(OWNER), "{message}");
    }
}

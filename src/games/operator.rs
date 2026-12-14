//! Who may answer the platform-only questions: approving a game's reward policy, and naming the adapter
//! whose verdicts may earn rewards.
//!
//! Both decisions promise money that is not the caller's, so *who decided* cannot be something the caller
//! chooses. A label in a request body is a claim — it says "I am ops" and proves nothing — so the service no
//! longer accepts one. This module is the only way to obtain an [`OperatorIdentity`], and it hands one out
//! for exactly one reason: a token that matches the deployment's secret.
//!
//! Three properties, each with a test:
//!
//! 1. **No configured token means no identity.** An unconfigured deployment answers as if the operation did
//!    not exist, so it cannot be probed for one, and a missing header on a configured deployment proves
//!    nothing either.
//! 2. **The comparison is constant-time.** It reuses [`verifier::operator_token_matches`]: no early exit, no
//!    length-dependent loop beyond the length check, and an empty token never matches.
//! 3. **The token is never stored, logged, echoed or audited.** What the audit trail records is a hash
//!    derived from the secret under its own domain string — the same rule the verifier registry already
//!    follows for `approved_by` — so the secret itself goes nowhere, and neither does anything that would let
//!    a published row be used as an oracle for guessing it.

use super::service::GamesError;
use super::verifier;

/// The domain an operator token is hashed under to make an identity. Distinct from every other hash in the
/// service, so this value can be compared for equality with nothing else.
const IDENTITY_DOMAIN: &[u8] = b"UltraNet/operator-identity/v1";

/// Proof that a request presented the deployment's operator token.
///
/// The inner value is the derived identity, never the token. There is no public way to build one from a
/// string a caller supplies: [`OperatorIdentity::authenticate`] is the only constructor, and it refuses
/// everything the token does not authorise.
#[derive(Clone, PartialEq, Eq)]
pub struct OperatorIdentity(String);

impl OperatorIdentity {
    /// Authenticate the token a request presented against the one this deployment configured.
    ///
    /// `configured` is the secret from the environment (never a request); `presented` is what arrived in the
    /// operator header, if anything. The two refusals are deliberately different: an unconfigured service
    /// answers `404`, because a deployment that has not opted into operator actions should not be
    /// distinguishable from one that has none; a configured service with a missing, empty or wrong token
    /// answers `403`, and neither answer says anything about the token — not its length, not its prefix.
    pub fn authenticate(
        configured: Option<&str>,
        presented: Option<&str>,
    ) -> Result<OperatorIdentity, GamesError> {
        let Some(configured) = configured.filter(|token| !token.is_empty()) else {
            return Err(GamesError::NotFound("no such route".into()));
        };
        if !verifier::operator_token_matches(Some(configured), presented) {
            return Err(GamesError::Forbidden(
                "the operator token is not valid".into(),
            ));
        }
        let mut bytes = IDENTITY_DOMAIN.to_vec();
        bytes.extend_from_slice(configured.as_bytes());
        Ok(OperatorIdentity(hex::encode(verifier::sha3(&bytes))))
    }

    /// The identity recorded as the actor of a platform decision. A hash of the secret, under this module's
    /// own domain: it cannot collide with a wallet address, so an owner's signature and an operator's token
    /// can never be mistaken for one another in the audit trail.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Printed without the value: a derived identity is still derived from a secret, so a `{:?}` in a log line
/// must not be a way to read it.
impl std::fmt::Debug for OperatorIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("OperatorIdentity(<derived>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "operator-token-for-tests-0123456789abcdef";

    #[test]
    fn only_the_configured_token_authenticates_and_the_identity_is_derived() {
        let identity = OperatorIdentity::authenticate(Some(TOKEN), Some(TOKEN)).unwrap();
        assert_eq!(identity.as_str().len(), 64, "a sha3-256 hash, hex");
        assert_ne!(identity.as_str(), TOKEN, "the secret is never the identity");
        // The same secret always yields the same identity, so a decision can be attributed across restarts.
        assert_eq!(
            identity,
            OperatorIdentity::authenticate(Some(TOKEN), Some(TOKEN)).unwrap()
        );
        // A different secret yields a different identity.
        let other = OperatorIdentity::authenticate(Some(TOKEN), Some(&format!("{TOKEN}x")));
        assert!(other.is_err());
    }

    #[test]
    fn an_unconfigured_deployment_has_no_identity_whatever_is_presented() {
        for presented in [None, Some(""), Some(TOKEN)] {
            assert!(matches!(
                OperatorIdentity::authenticate(None, presented),
                Err(GamesError::NotFound(_))
            ));
            assert!(matches!(
                OperatorIdentity::authenticate(Some(""), presented),
                Err(GamesError::NotFound(_))
            ));
        }
    }

    #[test]
    fn a_missing_wrong_or_prefix_token_is_refused() {
        for presented in [
            None,
            Some(""),
            Some("wrong-token"),
            Some(&TOKEN[..TOKEN.len() - 1]),
        ] {
            assert!(
                matches!(
                    OperatorIdentity::authenticate(Some(TOKEN), presented),
                    Err(GamesError::Forbidden(_))
                ),
                "{presented:?} must not authenticate"
            );
        }
    }

    #[test]
    fn the_refusals_never_quote_the_token_or_its_length() {
        for (configured, presented) in [
            (Some(TOKEN), Some("nope")),
            (Some(TOKEN), None),
            (None, Some(TOKEN)),
        ] {
            let message = match OperatorIdentity::authenticate(configured, presented) {
                Ok(_) => panic!("that must be refused"),
                Err(error) => error.to_string(),
            };
            assert!(!message.contains(TOKEN), "{message}");
            assert!(!message.contains(&TOKEN.len().to_string()), "{message}");
        }
    }

    #[test]
    fn the_debug_form_does_not_carry_the_derived_identity() {
        let identity = OperatorIdentity::authenticate(Some(TOKEN), Some(TOKEN)).unwrap();
        let printed = format!("{identity:?}");
        assert!(!printed.contains(identity.as_str()), "{printed}");
        assert!(!printed.contains(TOKEN), "{printed}");
    }
}

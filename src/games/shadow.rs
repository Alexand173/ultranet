//! The two-key gate that decides whether UltraGrid shadow execution may run.
//!
//! Shadow execution is a *second* judgement: the shipped verifier runs beside the built-in one and its answer
//! is compared, while the built-in answer remains the one players are paid on. Because it is a second opinion
//! on money-adjacent data, it must be impossible to switch on by accident. Two independent keys are required:
//!
//! * **the build-time key** — [`GAMES_GRID_SHADOW_CAPABLE`], a constant. Turning it on is a reviewed source
//!   change and a new binary; no environment variable can do it, and a deployment that ships `false` can never
//!   execute a shadow judgement no matter what the environment says;
//! * **the runtime key** — `GAMES_GRID_SHADOW`, read through the games configuration at startup only.
//!
//! Neither key activates anything. Together they only make shadow *eligible for consideration*, and eligibility
//! is still not activation: an approved verifier must exist for the canonical Grid identity, the approved
//! module hash must be the hash of the exact bytes this binary would execute, the adapter ABI must be one this
//! host speaks, the approved limits must be within what the host enforces, and a producer must exist to do the
//! work. Today the producer does not exist, so the honest effective state is
//! [`ShadowReason::ProducerNotImplemented`] even when every other check passes.
//!
//! Three values are kept apart on purpose — `requested`, `capable`, `active` — with a stable [`ShadowReason`]
//! beside them, because "the operator asked" and "this binary can" and "it is running" are three different
//! facts and a single boolean would lose two of them.
//!
//! Everything here fails closed. Any error, any absence, any ambiguity leaves `active` false. There is no
//! branch in which the configuration alone switches shadow on.

use crate::games::adapter::{AdapterError, AdapterModule, RuntimeLimits, ABI_VERSION};
use crate::games::identity::GRID_REGISTRY_ID;
use crate::games::store::GamesStore;
use crate::games::verifier::{Limits, Verifier, VerifierStatus};

/// The build-time key. `false` means this binary cannot execute a shadow judgement at all.
///
/// Flipping this constant is a deliberate, reviewed change (a test pins the value, so the flip cannot be
/// accidental or silent) and it produces a different binary. It is a capability, not an approval: a capable
/// binary still refuses to run anything without the runtime request, an approved verifier, a matching module
/// hash and a producer.
pub const GAMES_GRID_SHADOW_CAPABLE: bool = false;

/// Whether a producer exists that could execute a shadow judgement.
///
/// The B1 producer is not implemented, so this is `false` and the gate reports
/// [`ShadowReason::ProducerNotImplemented`] rather than claiming an activation that could not happen. When the
/// producer lands, flipping this constant is the last of the two build-time facts, and it is pinned by a test
/// for the same reason as [`GAMES_GRID_SHADOW_CAPABLE`].
pub const PRODUCER_PRESENT: bool = false;

/// Why shadow execution is not active — or [`ShadowReason::Active`] when it is.
///
/// The codes are stable strings because they end up in a log line an operator greps and in a runbook row; a
/// renumbered enum would make yesterday's journal unreadable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowReason {
    /// The runtime key is off. Nothing was consulted.
    NotRequested,
    /// The runtime key is on but this binary was not built with the capability. Nothing was consulted.
    NotCapable,
    /// Every other prerequisite passed, but no producer exists to execute anything.
    ProducerNotImplemented,
    /// No verifier is approved for the canonical Grid identity.
    ApprovedVerifierMissing,
    /// The only verifier for the canonical Grid identity was revoked.
    ApprovedVerifierRevoked,
    /// The approved module hash is not the hash of the bytes this binary would execute.
    ModuleHashMismatch,
    /// The approved verifier speaks an adapter ABI this host does not run.
    AbiIncompatible,
    /// The approved limits exceed what this host enforces.
    LimitsIncompatible,
    /// The verifier registry could not be read, so nothing could be authorised.
    RegistryUnavailable,
    /// The shipped module compiled or ran in a way the host cannot accept.
    ModuleUnusable,
    /// The approved verifier is marked compromised.
    ///
    /// Reserved: no verifier state marks compromise today, so nothing constructs this yet. It is defined so
    /// that the day a compromise marker exists, the gate has a name for it instead of borrowing a nearby one.
    ModuleCompromised,
    /// Shadow execution is active.
    Active,
}

impl ShadowReason {
    /// The stable code that appears in logs.
    pub fn code(self) -> &'static str {
        match self {
            ShadowReason::NotRequested => "not_requested",
            ShadowReason::NotCapable => "not_capable",
            ShadowReason::ProducerNotImplemented => "producer_not_implemented",
            ShadowReason::ApprovedVerifierMissing => "approved_verifier_missing",
            ShadowReason::ApprovedVerifierRevoked => "approved_verifier_revoked",
            ShadowReason::ModuleHashMismatch => "module_hash_mismatch",
            ShadowReason::AbiIncompatible => "abi_incompatible",
            ShadowReason::LimitsIncompatible => "limits_incompatible",
            ShadowReason::RegistryUnavailable => "registry_unavailable",
            ShadowReason::ModuleUnusable => "module_unusable",
            ShadowReason::ModuleCompromised => "module_compromised",
            ShadowReason::Active => "active",
        }
    }

    /// Whether this reason must be reported at error level and never quietly downgraded.
    ///
    /// A hash mismatch or an unusable module means the approved bytes are not the bytes on disk, which is the
    /// one class of failure that should never be mistaken for an ordinary "not ready yet".
    pub fn is_critical(self) -> bool {
        matches!(
            self,
            ShadowReason::ModuleHashMismatch
                | ShadowReason::ModuleCompromised
                | ShadowReason::ModuleUnusable
        )
    }

    /// One sentence for the log line, in the operator's terms rather than the code's.
    pub fn sentence(self) -> &'static str {
        match self {
            ShadowReason::NotRequested => "shadow execution was not requested",
            ShadowReason::NotCapable => "this binary was not built with shadow capability",
            ShadowReason::ProducerNotImplemented => {
                "no producer exists, so no shadow judgement can be executed"
            }
            ShadowReason::ApprovedVerifierMissing => {
                "no verifier is approved for the canonical Grid identity"
            }
            ShadowReason::ApprovedVerifierRevoked => {
                "the only verifier for the canonical Grid identity was revoked"
            }
            ShadowReason::ModuleHashMismatch => {
                "the approved module hash is not the hash of the bytes this binary would execute"
            }
            ShadowReason::AbiIncompatible => {
                "the approved verifier speaks an adapter ABI this host does not run"
            }
            ShadowReason::LimitsIncompatible => {
                "the approved limits exceed what this host enforces"
            }
            ShadowReason::RegistryUnavailable => "the verifier registry could not be read",
            ShadowReason::ModuleUnusable => {
                "the shipped module compiled or ran in a way the host cannot accept"
            }
            ShadowReason::ModuleCompromised => "the approved verifier is marked compromised",
            ShadowReason::Active => "shadow execution is active",
        }
    }
}

/// The verifier the gate is talking about, reduced to what an operator needs to identify it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifierRef {
    pub verifier_id: String,
    pub version: u32,
    pub module_hash: [u8; 32],
}

impl From<&Verifier> for VerifierRef {
    fn from(verifier: &Verifier) -> VerifierRef {
        VerifierRef {
            verifier_id: verifier.verifier_id.clone(),
            version: verifier.version,
            module_hash: verifier.module_hash,
        }
    }
}

/// The gate's answer: three separate facts and the reason behind them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadowGate {
    /// What the configuration asked for.
    pub requested: bool,
    /// Whether this binary was built with the capability.
    pub capable: bool,
    /// Whether a producer exists.
    pub producer_present: bool,
    /// Whether shadow execution may actually run. False unless every prerequisite holds.
    pub active: bool,
    pub reason: ShadowReason,
    /// The verifier the decision was made about, when one was found.
    pub verifier: Option<VerifierRef>,
    /// A non-sensitive explanation for a critical refusal, e.g. why the module could not be used.
    pub detail: Option<String>,
}

impl ShadowGate {
    /// Whether the operator should be told anything at startup.
    pub fn worth_reporting(&self) -> bool {
        self.requested
    }
}

/// What the outside world says, gathered by the caller so that [`decide`] stays pure.
#[derive(Clone, Debug)]
pub enum ShadowFacts {
    /// Neither key was on, so the registry was deliberately not consulted. Reading it would be work with no
    /// possible effect, and a deployment that never asked should not touch the registry at startup.
    NotConsulted,
    /// The registry, the module or the store could not be read.
    Unavailable,
    /// No approved row. `any_revoked` separates "nobody approved it" from "we revoked it", which are different
    /// operator problems and therefore different reasons.
    Absent { any_revoked: bool },
    /// An approved row, plus the identity of the bytes this binary would actually execute.
    Approved {
        verifier: Verifier,
        compiled_hash: [u8; 32],
        module_abi: Option<u8>,
    },
    /// The shipped module could not be compiled or probed.
    ModuleUnusable(String),
}

/// Decide the effective state. No I/O, no wasm, no store: every branch is reachable from a test.
pub fn decide(
    requested: bool,
    capable: bool,
    producer_present: bool,
    facts: ShadowFacts,
) -> ShadowGate {
    let base = |reason, verifier, detail| ShadowGate {
        requested,
        capable,
        producer_present,
        active: matches!(reason, ShadowReason::Active),
        reason,
        verifier,
        detail,
    };

    // The two keys, in the order that avoids work: a request nobody can satisfy is answered without reading
    // anything, and a capable binary nobody asked is answered without reading anything either.
    if !requested {
        return base(ShadowReason::NotRequested, None, None);
    }
    if !capable {
        return base(ShadowReason::NotCapable, None, None);
    }

    match facts {
        // Reaching here without consulting the registry would be a defect in the caller; fail closed rather
        // than invent an absence that looks like an answer.
        ShadowFacts::NotConsulted => base(ShadowReason::RegistryUnavailable, None, None),
        ShadowFacts::Unavailable => base(ShadowReason::RegistryUnavailable, None, None),
        ShadowFacts::Absent { any_revoked } => base(
            if any_revoked {
                ShadowReason::ApprovedVerifierRevoked
            } else {
                ShadowReason::ApprovedVerifierMissing
            },
            None,
            None,
        ),
        ShadowFacts::ModuleUnusable(detail) => {
            base(ShadowReason::ModuleUnusable, None, Some(detail))
        }
        ShadowFacts::Approved {
            verifier,
            compiled_hash,
            module_abi,
        } => {
            let reference = VerifierRef::from(&verifier);
            // Defensive: `approved_verifier_for` only answers approved rows, but the decision must not depend
            // on that having been true a moment ago.
            if verifier.status != VerifierStatus::Approved {
                return base(ShadowReason::ApprovedVerifierRevoked, Some(reference), None);
            }
            // An id that is not the canonical one is ambiguity, not a match: refuse rather than compare
            // a hash for a game we were not asked about.
            if verifier.game_id != GRID_REGISTRY_ID {
                return base(ShadowReason::RegistryUnavailable, Some(reference), None);
            }
            if !verifier.authorises(GRID_REGISTRY_ID, &compiled_hash, verifier.version) {
                return base(
                    ShadowReason::ModuleHashMismatch,
                    Some(reference),
                    Some(format!(
                        "approved {} but this binary would execute {}",
                        hex::encode(verifier.module_hash),
                        hex::encode(compiled_hash)
                    )),
                );
            }
            if verifier.abi_version != u32::from(ABI_VERSION) {
                return base(
                    ShadowReason::AbiIncompatible,
                    Some(reference),
                    Some(format!(
                        "the registry says adapter ABI {}, this host runs {}",
                        verifier.abi_version, ABI_VERSION
                    )),
                );
            }
            // The module's own declaration, observed by a probe run rather than assumed from the registry.
            match module_abi {
                Some(observed) if observed == ABI_VERSION => {}
                other => {
                    return base(
                        ShadowReason::AbiIncompatible,
                        Some(reference),
                        Some(format!(
                            "the module declares adapter ABI {}, this host runs {}",
                            other.map_or_else(
                                || "nothing readable".to_string(),
                                |abi| abi.to_string()
                            ),
                            ABI_VERSION
                        )),
                    );
                }
            }
            if !limits_fit_host(&verifier.limits, &RuntimeLimits::default()) {
                return base(ShadowReason::LimitsIncompatible, Some(reference), None);
            }
            // Every verifier-side check passed. Only the producer is left, and today it does not exist, so the
            // honest answer is still "not active".
            if !producer_present {
                return base(ShadowReason::ProducerNotImplemented, Some(reference), None);
            }
            base(ShadowReason::Active, Some(reference), None)
        }
    }
}

/// Whether an approved set of limits is within what this host enforces.
///
/// A limit the host cannot enforce is not a limit: running a module under weaker bounds than an operator
/// approved would make the approval a fiction. Every dimension is compared against the host ceiling and the
/// answer is false if any one is beyond it.
///
/// `max_run_ms` is deliberately absent from the comparison: nothing in this service enforces wall-clock time
/// today, so an approved value cannot be honoured or exceeded — fuel is the real bound. Ignoring it here keeps
/// the gate from implying a protection that does not exist.
pub fn limits_fit_host(approved: &Limits, host: &RuntimeLimits) -> bool {
    approved.fuel >= 1
        && approved.fuel <= host.fuel_per_run
        && approved.memory_pages >= 1
        && approved.memory_pages <= host.max_memory_pages
        && approved.max_input_bytes >= 1
        && usize::try_from(approved.max_input_bytes)
            .is_ok_and(|bytes| bytes <= host.max_payload_bytes)
}

/// Read the facts the decision needs: the approved verifier, and the identity of the bytes this binary would
/// execute. Compilation happens once, here, so that the hash compared is the hash of what would run.
pub fn registry_facts(store: &GamesStore) -> ShadowFacts {
    let approved = match store.approved_verifier_for(GRID_REGISTRY_ID) {
        Ok(approved) => approved,
        Err(_) => return ShadowFacts::Unavailable,
    };
    let Some(verifier) = approved else {
        // Only now is it worth a second read, and only to tell revoked from never-approved.
        return match store.verifier_versions(GRID_REGISTRY_ID) {
            Ok(versions) => ShadowFacts::Absent {
                any_revoked: versions
                    .iter()
                    .any(|version| version.status == VerifierStatus::Revoked),
            },
            Err(_) => ShadowFacts::Unavailable,
        };
    };

    let host = RuntimeLimits::default();
    let module = match AdapterModule::compile(crate::games::adapters::GRID_VERIFIER, host) {
        Ok(module) => module,
        Err(error) => return ShadowFacts::ModuleUnusable(error.to_string()),
    };
    // Observe the module's own ABI instead of trusting the registry's claim about it. `run_once` asks the
    // module for `adapter_abi_version` before it judges anything, so an empty payload is a sufficient probe:
    // a module speaking another ABI fails here, and one speaking ours answers "invalid", which is correct.
    let module_abi = match module.run_once(&[0u8; 32], &[]) {
        Ok(_) => Some(ABI_VERSION),
        Err(AdapterError::AbiVersion { found }) => u8::try_from(found).ok(),
        Err(error) => return ShadowFacts::ModuleUnusable(error.to_string()),
    };

    ShadowFacts::Approved {
        verifier,
        compiled_hash: module.hash(),
        module_abi,
    }
}

/// The gate for a startup, given the runtime request. The capability is this binary's constant.
pub fn gate(store: &GamesStore, requested: bool) -> ShadowGate {
    let capable = GAMES_GRID_SHADOW_CAPABLE;
    let facts = if capable && requested {
        registry_facts(store)
    } else {
        // Neither key is on, so the registry is not read: a deployment that never asked should do no work and
        // learn nothing it cannot use.
        ShadowFacts::NotConsulted
    };
    decide(requested, capable, PRODUCER_PRESENT, facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::verifier::VerifierClass;

    const SHIPPED: [u8; 32] = [0x11u8; 32];

    fn host_limits() -> Limits {
        Limits {
            fuel: 5_000_000,
            memory_pages: 16,
            max_input_bytes: 4_096,
            max_run_ms: 2_000,
        }
    }

    fn verifier(hash: [u8; 32]) -> Verifier {
        Verifier {
            verifier_id: "0".repeat(64),
            game_id: GRID_REGISTRY_ID.to_string(),
            chain_id: 1,
            version: 1,
            module_hash: hash,
            abi_version: u32::from(ABI_VERSION),
            class: VerifierClass::Replay,
            input_schema: "result/v1".into(),
            output_schema: "judgement/v1".into(),
            limits: host_limits(),
            status: VerifierStatus::Approved,
            submitted_by: "a".repeat(64),
            approved_by: Some("b".repeat(64)),
            approved_at: Some(1_764_000_000),
            revoked_at: None,
            revoked_reason: None,
            test_vectors_hash: [0u8; 32],
        }
    }

    fn approved(verifier: Verifier) -> ShadowFacts {
        ShadowFacts::Approved {
            verifier,
            compiled_hash: SHIPPED,
            module_abi: Some(ABI_VERSION),
        }
    }

    /// Both constants must stay false until their own reviewed change flips them, and the pin is the second
    /// lock: an accidental flip fails a test as well as changing a binary.
    #[test]
    fn the_two_build_time_keys_default_to_false() {
        assert!(
            !GAMES_GRID_SHADOW_CAPABLE,
            "shadow capability must stay off until a reviewed change turns it on"
        );
        assert!(
            !PRODUCER_PRESENT,
            "no producer exists; claiming one would make the gate report an activation it cannot perform"
        );
    }

    #[test]
    fn a_request_this_binary_cannot_satisfy_is_not_capable() {
        let gate = decide(true, false, true, ShadowFacts::NotConsulted);
        assert!(!gate.active);
        assert!(gate.requested);
        assert!(!gate.capable);
        assert_eq!(gate.reason, ShadowReason::NotCapable);
        assert_eq!(gate.reason.code(), "not_capable");
    }

    #[test]
    fn a_capable_binary_nobody_asked_is_not_requested() {
        let gate = decide(false, true, true, ShadowFacts::NotConsulted);
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::NotRequested);
    }

    #[test]
    fn neither_key_is_not_requested() {
        let gate = decide(false, false, true, ShadowFacts::NotConsulted);
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::NotRequested);
    }

    #[test]
    fn both_keys_without_an_approval_are_missing_a_verifier() {
        let gate = decide(true, true, true, ShadowFacts::Absent { any_revoked: false });
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::ApprovedVerifierMissing);
        assert!(gate.verifier.is_none());
    }

    #[test]
    fn a_revoked_approval_reads_as_revoked_not_missing() {
        let gate = decide(true, true, true, ShadowFacts::Absent { any_revoked: true });
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::ApprovedVerifierRevoked);
    }

    #[test]
    fn an_approval_for_other_bytes_is_a_critical_refusal() {
        let gate = decide(true, true, true, approved(verifier([0x22u8; 32])));
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::ModuleHashMismatch);
        assert!(gate.reason.is_critical());
        // The detail names both hashes, so an operator can see which copy is on disk.
        let detail = gate.detail.expect("a hash mismatch must explain itself");
        assert!(detail.contains(&hex::encode([0x22u8; 32])));
        assert!(detail.contains(&hex::encode(SHIPPED)));
    }

    #[test]
    fn an_incompatible_registry_abi_is_refused() {
        let mut row = verifier(SHIPPED);
        row.abi_version = u32::from(ABI_VERSION) + 1;
        let gate = decide(true, true, true, approved(row));
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::AbiIncompatible);
    }

    #[test]
    fn an_incompatible_module_abi_is_refused_even_when_the_registry_claims_ours() {
        // The registry says ABI 1; the module itself could not say anything the host understands.
        let facts = ShadowFacts::Approved {
            verifier: verifier(SHIPPED),
            compiled_hash: SHIPPED,
            module_abi: None,
        };
        let gate = decide(true, true, true, facts);
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::AbiIncompatible);
    }

    #[test]
    fn limits_beyond_the_host_are_refused() {
        let mut row = verifier(SHIPPED);
        row.limits.fuel = RuntimeLimits::default().fuel_per_run + 1;
        let gate = decide(true, true, true, approved(row));
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::LimitsIncompatible);

        let mut pages = verifier(SHIPPED);
        pages.limits.memory_pages = RuntimeLimits::default().max_memory_pages + 1;
        assert_eq!(
            decide(true, true, true, approved(pages)).reason,
            ShadowReason::LimitsIncompatible
        );

        let mut payload = verifier(SHIPPED);
        payload.limits.max_input_bytes = 4_097;
        assert_eq!(
            decide(true, true, true, approved(payload)).reason,
            ShadowReason::LimitsIncompatible
        );
    }

    #[test]
    fn limits_within_the_host_are_accepted() {
        let row = verifier(SHIPPED);
        assert!(limits_fit_host(&row.limits, &RuntimeLimits::default()));
        // A tighter limit is always acceptable: an operator may narrow, never widen.
        let mut tighter = row.limits;
        tighter.fuel = 1_000;
        tighter.memory_pages = 1;
        tighter.max_input_bytes = 1;
        assert!(limits_fit_host(&tighter, &RuntimeLimits::default()));
    }

    #[test]
    fn every_verifier_check_passing_still_waits_for_the_producer() {
        let gate = decide(true, true, false, approved(verifier(SHIPPED)));
        assert!(!gate.active, "a missing producer must not read as active");
        assert_eq!(gate.reason, ShadowReason::ProducerNotImplemented);
        assert_eq!(gate.reason.code(), "producer_not_implemented");
        // The verifier is still identified: the operator can see what *would* judge.
        assert_eq!(gate.verifier.expect("a verifier was found").version, 1);
    }

    #[test]
    fn every_prerequisite_together_is_the_only_path_to_active() {
        // Proves the gate is not simply hard-wired to false: with a producer, everything else in place does
        // reach `active`. Nothing in the shipped binary can be in this state, because `PRODUCER_PRESENT` is
        // false and a test pins it.
        let gate = decide(true, true, true, approved(verifier(SHIPPED)));
        assert!(gate.active);
        assert_eq!(gate.reason, ShadowReason::Active);
    }

    #[test]
    fn an_unreadable_registry_fails_closed() {
        for facts in [
            ShadowFacts::Unavailable,
            ShadowFacts::NotConsulted,
            ShadowFacts::ModuleUnusable("the module is not valid under the adapter rules".into()),
        ] {
            let gate = decide(true, true, true, facts);
            assert!(!gate.active, "an unknown must never activate shadow");
            assert!(matches!(
                gate.reason,
                ShadowReason::RegistryUnavailable | ShadowReason::ModuleUnusable
            ));
        }
        assert!(ShadowReason::ModuleUnusable.is_critical());
    }

    #[test]
    fn a_non_canonical_game_id_is_ambiguity_and_fails_closed() {
        let mut row = verifier(SHIPPED);
        row.game_id = "0123456789abcdef0123456789abcdef".into();
        let gate = decide(true, true, true, approved(row));
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::RegistryUnavailable);
    }

    #[test]
    fn a_row_that_is_no_longer_approved_is_reported_as_revoked() {
        let mut row = verifier(SHIPPED);
        row.status = VerifierStatus::Revoked;
        let gate = decide(true, true, true, approved(row));
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::ApprovedVerifierRevoked);
    }

    #[test]
    fn no_blocking_reason_ever_reports_active_or_hides_its_code() {
        // The whole matrix of refusals, in one place: if a future edit makes any of these active, this fails.
        let mut revoked = verifier(SHIPPED);
        revoked.status = VerifierStatus::Revoked;
        let mut wide = verifier(SHIPPED);
        wide.limits.fuel = RuntimeLimits::default().fuel_per_run + 1;
        let cases = [
            (false, false, ShadowFacts::NotConsulted),
            (false, true, ShadowFacts::NotConsulted),
            (true, true, ShadowFacts::NotConsulted),
            (true, true, ShadowFacts::Unavailable),
            (true, true, ShadowFacts::Absent { any_revoked: false }),
            (true, true, ShadowFacts::Absent { any_revoked: true }),
            (true, true, ShadowFacts::ModuleUnusable("no".into())),
            (true, true, approved(verifier([0x33u8; 32]))),
            (true, true, approved(wide)),
            (true, true, approved(revoked)),
            // Capable and requested, every verifier check passing, producer absent: still not active.
            (true, true, approved(verifier(SHIPPED))),
        ];
        for (requested, capable, facts) in cases {
            let gate = decide(requested, capable, false, facts);
            assert!(!gate.active, "{} must not activate", gate.reason.code());
            assert_ne!(gate.reason, ShadowReason::Active);
            assert!(!gate.reason.code().is_empty());
            assert!(!gate.reason.sentence().is_empty());
        }
    }
}

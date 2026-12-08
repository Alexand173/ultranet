//! Executing a verifier's published vectors, so an approval is evidence rather than a claim.
//!
//! `adapter.rs` runs one module on one input and trusts nothing it says. `verifier.rs` records which module
//! an operator approved. What neither could answer is the question an approval actually asks: *does this
//! module produce the outputs it published, on the inputs it published, under the limits it published?* A
//! hash is not evidence — it commits to bytes without running them — so the registry stores the bytes
//! alongside the hashes and this file executes every one of them before a row may become `approved`.
//!
//! The rules, each of which fails closed:
//!
//! * **The bytes must be the registered bytes.** The host recomputes SHA3-256 over the module and refuses
//!   unless it equals the hash in the row. Approval already checks this; checking it again here means the
//!   runner cannot be used to execute something the registry does not name.
//! * **The approved limits must be limits this host can enforce.** Fuel and memory pages are passed to the
//!   runtime, which charges and caps them; a limit wider than the host ceiling is refused rather than
//!   quietly narrowed, because an approval that claims a bound the host does not apply is a fiction.
//! * **Every vector's bytes must hash to the hashes that were signed.** The submission signature covers the
//!   hashes only — that is what makes the whole payload signable at all — so the bytes are bound to the
//!   signature by re-deriving those hashes here, at approval, and not only at submission.
//! * **Every vector must execute, and its output must be byte-for-byte the expected output.** Not the
//!   outcome code, not the score: all 38 bytes, because a module that changes its digest between the
//!   published expectation and the run is telling two different stories.
//! * **Two runs must agree.** A verifier is a replay judge; one that answers differently on two fresh
//!   instances of the same input is unusable whatever its vectors say, and the second run is the cheapest
//!   way to find out.
//!
//! **What is not enforced: `max_run_ms`.** Nothing in this service bounds wall-clock time — fuel is the real
//! bound, and a module that fits its fuel budget finishes. The value is recorded because an operator
//! approved it and a future host may enforce it, but no code path here refuses a run for taking too long,
//! and none claims to. Saying otherwise would be the sort of protection that exists only in a document.
//!
//! Nothing here is specific to one game: a vector is bytes, an expectation is bytes, and the module is
//! whatever was registered for that game's chain.

use super::adapter::{AdapterError, AdapterModule, RuntimeLimits, ABI_VERSION, OUTPUT_BYTES};
use super::shadow::limits_fit_host;
use super::verifier::{sha3, TestVector, Verifier};

/// The `why` a vector or a module was refused. Every value is a closed-set sentence written here, never a
/// runtime's own error text: the caller reads these, and an error string from a runtime is both unbounded and
/// the kind of detail that turns a 400 into a 500 by accident.
pub type Why = &'static str;

/// Why one vector could not be executed as published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerError {
    /// The module is larger than this host loads.
    ModuleTooLarge,
    /// An approved limit is wider than this host enforces.
    LimitsBeyondHost,
    /// The bytes are not the bytes the registry names.
    ModuleHashMismatch,
    /// The registry names an adapter ABI this host does not implement.
    AbiNotSupported,
    /// The module cannot be loaded under the adapter rules: invalid bytes, an import, a missing or mistyped
    /// export, or a memory declaration outside the approved limit.
    ModuleNotRunnable(Why),
    /// A vector was published without the bytes it names, or those bytes do not hash to what was signed.
    VectorNotExecutable { name: String, why: Why },
    /// A vector executed and produced bytes other than the ones published for it.
    OutputMismatch { name: String },
    /// Two runs of one vector disagreed on the output or on the fuel they used.
    Nondeterministic { name: String },
    /// The module trapped, ran out of fuel, refused the input, or produced a malformed output.
    RunFailed { name: String, why: Why },
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunnerError::ModuleTooLarge => {
                write!(formatter, "the module is larger than this host loads")
            }
            RunnerError::LimitsBeyondHost => write!(
                formatter,
                "the approved fuel, memory or input limit is wider than this host enforces"
            ),
            RunnerError::ModuleHashMismatch => write!(
                formatter,
                "the bytes offered for approval are not the bytes the registry names"
            ),
            RunnerError::AbiNotSupported => write!(
                formatter,
                "the registered adapter ABI is not one this host implements, so its vectors cannot be run"
            ),
            RunnerError::ModuleNotRunnable(why) => {
                write!(formatter, "the module was not loaded: {why}")
            }
            RunnerError::VectorNotExecutable { name, why } => {
                write!(formatter, "the test vector `{name}` cannot be executed: {why}")
            }
            RunnerError::OutputMismatch { name } => write!(
                formatter,
                "the test vector `{name}` did not produce the output published for it"
            ),
            RunnerError::Nondeterministic { name } => write!(
                formatter,
                "the test vector `{name}` produced two different answers on two runs, so the module is not \
                 a deterministic judge"
            ),
            RunnerError::RunFailed { name, why } => {
                write!(formatter, "the test vector `{name}` did not complete: {why}")
            }
        }
    }
}

impl std::error::Error for RunnerError {}

/// One vector that ran, and what it cost. Returned as evidence: an approval that cannot say what it ran is
/// only a little better than one that ran nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorRun {
    pub name: String,
    pub fuel_used: u64,
}

/// The runtime's refusals, as sentences an operator can act on.
///
/// Deliberately total over [`AdapterError`]: a variant added to the runtime later fails to compile here
/// rather than reaching a caller as an unexplained string.
fn adapter_reason(error: &AdapterError) -> Why {
    match error {
        AdapterError::ModuleTooLarge { .. } => "the module is larger than this host loads",
        AdapterError::Invalid(_) => "the module is not valid WebAssembly under the adapter rules",
        AdapterError::ForbiddenImport(_) => {
            "the module imports a host function, which an adapter may not do"
        }
        AdapterError::MissingExport(_) | AdapterError::BadExportType(_) => {
            "the module does not export the adapter interface with the right types"
        }
        AdapterError::MemoryDeclaration(_) => {
            "the module's memory declaration is outside the approved limit"
        }
        AdapterError::AbiVersion { .. } => "the module speaks an adapter ABI this host does not run",
        AdapterError::InputTooLarge => "the input is larger than the approved limit",
        AdapterError::Instantiate(_) => "the module could not be started",
        AdapterError::OutOfFuel => "the module ran out of the approved fuel",
        AdapterError::Trap(_) => "the module trapped",
        AdapterError::GuestRefused(_) => "the module refused the input",
        AdapterError::BadOutput(_) => {
            "the module produced an output that is not 38 bytes of the adapter ABI"
        }
        AdapterError::Nondeterministic => "two runs of the same input disagreed",
    }
}

/// Split a published vector input into the player and the game's own payload.
///
/// The layout is the adapter ABI's input region exactly — `u8 abi_version || 32-byte player || u32le
/// payload_len || payload` — so a vector is the bytes the module is handed and not a description of them.
/// `pub(crate)` because submission validation uses the same rule: a malformed vector is refused when it is
/// submitted, before an owner signs for it, rather than at approval when the operator has already acted.
pub(crate) fn split_input(input: &[u8]) -> Result<([u8; 32], &[u8]), Why> {
    if input.len() < 37 {
        return Err("the input is shorter than the adapter's input header");
    }
    if input[0] != ABI_VERSION {
        return Err("the input names an adapter ABI this host does not run");
    }
    let mut player = [0u8; 32];
    player.copy_from_slice(&input[1..33]);
    let declared = u32::from_le_bytes([input[33], input[34], input[35], input[36]]);
    let payload = &input[37..];
    if declared as usize != payload.len() {
        return Err("the input's payload length does not match the bytes that follow it");
    }
    Ok((player, payload))
}

/// The host limits a run is given: the approved ones, narrowed to what this host can actually enforce.
fn run_limits(verifier: &Verifier) -> Result<RuntimeLimits, RunnerError> {
    let host = RuntimeLimits::default();
    if !limits_fit_host(&verifier.limits, &host) {
        return Err(RunnerError::LimitsBeyondHost);
    }
    Ok(RuntimeLimits {
        fuel_per_run: verifier.limits.fuel,
        max_memory_pages: verifier.limits.memory_pages,
        // The payload region is the module's own capacity, capped by the approved input bound and by the
        // host. Taking the smaller of the two is the only reading in which neither limit is a fiction.
        max_payload_bytes: host
            .max_payload_bytes
            .min(verifier.limits.max_input_bytes as usize),
        ..host
    })
}

/// Execute every published vector of `verifier` against `module_bytes`.
///
/// Fails closed on anything: a module that is not the registered bytes, a vector without bytes, bytes that
/// do not hash to what was signed, a trap, a fuel or memory refusal, a malformed output, a mismatch of one
/// byte, or two runs that disagree. On success the caller has, for every vector, an output that was produced
/// by the registered module on the registered input under the registered limits.
pub fn run_vectors(
    module_bytes: &[u8],
    verifier: &Verifier,
    vectors: &[TestVector],
) -> Result<Vec<VectorRun>, RunnerError> {
    if verifier.abi_version != u32::from(ABI_VERSION) {
        return Err(RunnerError::AbiNotSupported);
    }
    let limits = run_limits(verifier)?;
    if sha3(module_bytes) != verifier.module_hash {
        return Err(RunnerError::ModuleHashMismatch);
    }
    let module = AdapterModule::compile(module_bytes, limits).map_err(|error| match error {
        AdapterError::ModuleTooLarge { .. } => RunnerError::ModuleTooLarge,
        other => RunnerError::ModuleNotRunnable(adapter_reason(&other)),
    })?;
    // The compile hashed the bytes itself. Comparing again is what makes the hash a property of the module
    // that will run rather than of the slice that was handed in.
    if module.hash() != verifier.module_hash {
        return Err(RunnerError::ModuleHashMismatch);
    }

    let mut runs = Vec::with_capacity(vectors.len());
    for vector in vectors {
        runs.push(run_one(&module, verifier, vector)?);
    }
    Ok(runs)
}

fn run_one(
    module: &AdapterModule,
    verifier: &Verifier,
    vector: &TestVector,
) -> Result<VectorRun, RunnerError> {
    let name = || vector.name.clone();
    let input = vector.input.as_deref().ok_or(RunnerError::VectorNotExecutable {
        name: name(),
        why: "it was published without its input bytes, so there is nothing to execute",
    })?;
    if sha3(input) != vector.input_hash {
        return Err(RunnerError::VectorNotExecutable {
            name: name(),
            why: "its input bytes do not hash to the input hash that was signed",
        });
    }
    let expected =
        vector
            .expected_output
            .as_deref()
            .ok_or(RunnerError::VectorNotExecutable {
                name: name(),
                why: "it was published without its expected output, so there is nothing to compare",
            })?;
    if sha3(expected) != vector.expected_output_hash {
        return Err(RunnerError::VectorNotExecutable {
            name: name(),
            why: "its expected output does not hash to the output hash that was signed",
        });
    }
    if expected.len() != OUTPUT_BYTES {
        return Err(RunnerError::VectorNotExecutable {
            name: name(),
            why: "its expected output is not 38 bytes of the adapter ABI",
        });
    }
    if input.len() > verifier.limits.max_input_bytes as usize {
        return Err(RunnerError::VectorNotExecutable {
            name: name(),
            why: "its input is larger than the approved input bound",
        });
    }
    let (player, payload) = split_input(input).map_err(|why| RunnerError::VectorNotExecutable {
        name: name(),
        why,
    })?;

    let first = module
        .run_once(&player, payload)
        .map_err(|error| RunnerError::RunFailed {
            name: name(),
            why: adapter_reason(&error),
        })?;
    if first.raw_output != expected {
        return Err(RunnerError::OutputMismatch { name: name() });
    }
    // A second fresh instance, under the same fuel. The output is already known to be the published one, so
    // what this adds is the property an approval is really about: the same input gives the same answer twice.
    let second = module
        .run_once(&player, payload)
        .map_err(|error| RunnerError::RunFailed {
            name: name(),
            why: adapter_reason(&error),
        })?;
    if first.raw_output != second.raw_output || first.fuel_used != second.fuel_used {
        return Err(RunnerError::Nondeterministic { name: name() });
    }
    Ok(VectorRun { name: name(), fuel_used: first.fuel_used })
}

#[cfg(test)]
mod tests {
    use super::super::testkit;
    use super::*;
    use crate::games::verifier::{Limits, VerifierClass, VerifierStatus};

    fn limits() -> Limits {
        Limits { fuel: 5_000_000, memory_pages: 16, max_input_bytes: 4_096, max_run_ms: 2_000 }
    }

    /// A row as approval would see it, for the bytes it is about to run.
    fn verifier(module: &[u8], limits: Limits) -> Verifier {
        Verifier {
            verifier_id: "0".repeat(32),
            game_id: "0123456789abcdef0123456789abcdef".into(),
            chain_id: 1,
            version: 1,
            module_hash: sha3(module),
            abi_version: u32::from(ABI_VERSION),
            class: VerifierClass::Replay,
            input_schema: "result/v1".into(),
            output_schema: "judgement/v1".into(),
            limits,
            status: VerifierStatus::Submitted,
            submitted_by: "a".repeat(64),
            approved_by: None,
            approved_at: None,
            revoked_at: None,
            revoked_reason: None,
            test_vectors_hash: [0u8; 32],
        }
    }

    #[test]
    fn a_runnable_module_with_its_published_vectors_passes_and_says_what_it_ran() {
        let module = testkit::judge_module();
        let vectors = testkit::vectors();
        let runs = run_vectors(&module, &verifier(&module, limits()), &vectors).unwrap();
        assert_eq!(runs.len(), 2, "every published vector was executed");
        assert_eq!(runs[0].name, "a-empty");
        assert_eq!(runs[1].name, "b-win");
        assert!(runs.iter().all(|run| run.fuel_used > 0), "a run that cost nothing did not happen");
        // The expectation really is the module's own output, not something the runner invented: an
        // independent run of the same bytes on the same input produces exactly those 38 bytes.
        let compiled = AdapterModule::compile(&module, RuntimeLimits::default()).unwrap();
        let record = compiled.run_once(&testkit::PLAYER, &[1]).unwrap();
        assert_eq!(record.raw_output, testkit::expected_output(&testkit::PLAYER, &[1]));
    }

    #[test]
    fn bytes_that_are_not_the_registered_bytes_are_refused_before_anything_runs() {
        let module = testkit::judge_module();
        let mut other = module.clone();
        other.push(0);
        assert_eq!(
            run_vectors(&other, &verifier(&module, limits()), &testkit::vectors()),
            Err(RunnerError::ModuleHashMismatch)
        );
    }

    #[test]
    fn a_module_that_is_not_wasm_is_refused_as_not_runnable() {
        let broken = b"not wasm at all".to_vec();
        let error = run_vectors(&broken, &verifier(&broken, limits()), &testkit::vectors()).unwrap_err();
        assert_eq!(
            error,
            RunnerError::ModuleNotRunnable("the module is not valid WebAssembly under the adapter rules")
        );
        assert!(!error.to_string().is_empty());
    }

    #[test]
    fn a_vector_without_its_bytes_cannot_be_executed() {
        let module = testkit::judge_module();
        let mut vectors = testkit::vectors();
        vectors[0].input = None;
        match run_vectors(&module, &verifier(&module, limits()), &vectors) {
            Err(RunnerError::VectorNotExecutable { name, why }) => {
                assert_eq!(name, "a-empty");
                assert!(why.contains("nothing to execute"), "{why}");
            }
            other => panic!("a vector without bytes must be refused, got {other:?}"),
        }
    }

    #[test]
    fn input_bytes_that_do_not_hash_to_the_signed_hash_are_refused() {
        let module = testkit::judge_module();
        let mut vectors = testkit::vectors();
        // One byte changed, the published hash left alone: exactly the shape of a row edited out of band.
        vectors[1].input.as_mut().unwrap()[37] = 2;
        match run_vectors(&module, &verifier(&module, limits()), &vectors) {
            Err(RunnerError::VectorNotExecutable { name, why }) => {
                assert_eq!(name, "b-win");
                assert!(why.contains("do not hash"), "{why}");
            }
            other => panic!("altered input bytes must be refused, got {other:?}"),
        }
    }

    #[test]
    fn an_expected_output_that_does_not_hash_to_the_signed_hash_is_refused() {
        let module = testkit::judge_module();
        let mut vectors = testkit::vectors();
        vectors[0].expected_output.as_mut().unwrap()[1] = 3;
        assert!(matches!(
            run_vectors(&module, &verifier(&module, limits()), &vectors),
            Err(RunnerError::VectorNotExecutable { .. })
        ));
    }

    #[test]
    fn an_output_that_differs_from_the_published_one_is_a_mismatch_not_a_pass() {
        let module = testkit::judge_module();
        let mut vectors = testkit::vectors();
        // Bytes and hash changed together, so the vector is internally consistent and only the run can
        // tell that the module does not produce it. This is the case a commitment alone would wave through.
        let mut other = testkit::expected_output(&testkit::PLAYER, &[1]);
        other[2] = 8;
        vectors[1].expected_output = Some(other.clone());
        vectors[1].expected_output_hash = sha3(&other);
        match run_vectors(&module, &verifier(&module, limits()), &vectors) {
            Err(RunnerError::OutputMismatch { name }) => assert_eq!(name, "b-win"),
            other => panic!("a different output must be a mismatch, got {other:?}"),
        }
    }

    #[test]
    fn a_module_that_traps_fails_the_vector_it_traps_on() {
        let module = testkit::trap_module();
        let error = run_vectors(&module, &verifier(&module, limits()), &testkit::vectors()).unwrap_err();
        assert_eq!(error, RunnerError::RunFailed { name: "a-empty".into(), why: "the module trapped" });
    }

    #[test]
    fn a_module_that_never_finishes_runs_out_of_fuel_and_never_hangs() {
        let module = testkit::spin_module();
        let error = run_vectors(&module, &verifier(&module, limits()), &testkit::vectors()).unwrap_err();
        assert_eq!(
            error,
            RunnerError::RunFailed {
                name: "a-empty".into(),
                why: "the module ran out of the approved fuel",
            }
        );
    }

    #[test]
    fn an_output_of_the_wrong_length_is_refused_by_the_runtime_not_the_runner() {
        let module = testkit::short_output_module();
        let error = run_vectors(&module, &verifier(&module, limits()), &testkit::vectors()).unwrap_err();
        assert_eq!(
            error,
            RunnerError::RunFailed {
                name: "a-empty".into(),
                why: "the module produced an output that is not 38 bytes of the adapter ABI",
            }
        );
    }

    /// A module whose exports are well typed but whose `adapter_abi_version` answers 2. It loads; only running
    /// it says which ABI it speaks, so the refusal has to come from the run and must not be a mismatch of some
    /// other kind.
    #[test]
    fn a_module_that_answers_with_another_abi_is_refused_when_it_runs() {
        let module = testkit::future_abi_module();
        let error = run_vectors(&module, &verifier(&module, limits()), &testkit::vectors()).unwrap_err();
        assert_eq!(
            error,
            RunnerError::RunFailed {
                name: "a-empty".into(),
                why: "the module speaks an adapter ABI this host does not run",
            }
        );
    }

    #[test]
    fn a_memory_declaration_beyond_the_approved_pages_is_refused_at_load() {
        let module = testkit::wide_memory_module();
        let error = run_vectors(&module, &verifier(&module, limits()), &testkit::vectors()).unwrap_err();
        assert_eq!(
            error,
            RunnerError::ModuleNotRunnable("the module's memory declaration is outside the approved limit")
        );
    }

    #[test]
    fn limits_the_host_cannot_enforce_are_refused_rather_than_narrowed() {
        let module = testkit::judge_module();
        let roomy = Limits { fuel: RuntimeLimits::default().fuel_per_run + 1, ..limits() };
        assert_eq!(
            run_vectors(&module, &verifier(&module, roomy), &testkit::vectors()),
            Err(RunnerError::LimitsBeyondHost)
        );
        let pages = Limits { memory_pages: RuntimeLimits::default().max_memory_pages + 1, ..limits() };
        assert_eq!(
            run_vectors(&module, &verifier(&module, pages), &testkit::vectors()),
            Err(RunnerError::LimitsBeyondHost)
        );
    }

    #[test]
    fn an_abi_this_host_does_not_run_is_refused_before_the_module_is_loaded() {
        let module = testkit::judge_module();
        let mut row = verifier(&module, limits());
        row.abi_version = 2;
        assert_eq!(
            run_vectors(&module, &row, &testkit::vectors()),
            Err(RunnerError::AbiNotSupported)
        );
    }
}

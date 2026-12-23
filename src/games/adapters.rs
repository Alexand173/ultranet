//! The adapter modules the platform builds, as bytes.
//!
//! Each is built from source in `adapters/` by `scripts/build-adapters.sh` and committed here. For the
//! Grid module these are the bytes the service installs with `ultranet-games adapter-register --module`.
//! The service never trusts them because they are in the repository: it recomputes the SHA3-256 of
//! whatever it is given, stores it under that hash, and plays only against the hash an operator approved.
//! A test pins each module's hash, so a changed module cannot slip in unnoticed.
//!
//! The chess module is the exception, and the difference is the point: it is built and executed, and
//! nothing installs it. No registry row names it and no operator has approved it, so it runs only where
//! its verdict can refuse and cannot authorise money — `Service::board_verdict`, which judges a reported
//! chess win against the payload the phone sent. Its tests assert behaviour against vectors an independent
//! reference produced.
//!
//! The module's byte identity is pinned by the shipped-module test, for reproducibility. That pin is a
//! statement about bytes and nothing else: it does not imply operator approval or registration, and both
//! remain separate steps that have not happened for this module. Pinning it is what lets a rebuild that
//! changes the bytes be caught, instead of drifting in silence while nobody is looking.

use sha3::{Digest, Sha3_256};

/// UltraGrid's verifier: regenerates the day's puzzle from the chain, the date and the anchor root, then
/// replays the answer on it. Source: `adapters/grid-verifier`, which includes `src/ultragrid/mod.rs`.
pub const GRID_VERIFIER: &[u8] = include_bytes!("adapters/grid-verifier.wasm");

/// Ultra Chess's referee. Source: `adapters/chess-referee`; format in
/// `docs/ULTRACHESS_REFEREE_SPEC_V1.md`.
///
/// It replays a move list and reads the result off the final position — mate, stalemate, dead material,
/// repetition, the fifty- and seventy-five-move rules, or a recorded agreement — and refuses a request
/// whose moves are not legal. It is deliberately not registered: the service has no row for it. The
/// service executes it in `board_verdict`, where a verdict can refuse a chess win and cannot pay one.
pub const CHESS_REFEREE: &[u8] = include_bytes!("adapters/chess-referee.wasm");

/// The ABI version each module declares, passed to `--adapter-version`.
pub const GRID_ADAPTER_VERSION: u32 = 1;

/// The domain a native engine's identity is derived under. Versioned separately from the module schema,
/// because what it names is an engine compiled into the service, not bytes an operator approved.
pub const GRID_ENGINE_DOMAIN: &str = "UltraGrid/native-engine/v1";

/// Which revision of Grid's judging rules this build carries, and the only thing above the domain that the
/// engine's identity is derived from.
///
/// Bumped whenever `src/ultragrid` changes what it accepts or refuses — a new rule, a different tie-break, a
/// changed par. The package version is deliberately *not* the input: it moves for release notes and dependency
/// bumps, so keying the identity on it would either record a rules change that did not happen or, worse, miss
/// one that did and leave two different judges holding the same identity in the pool ledger.
pub const GRID_ENGINE_REVISION: u32 = 1;

/// The SHA3-256 of a module's bytes: the identity the registry records and the pool pins in `adapter_ref`.
pub fn module_hash(module: &[u8]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(module);
    let mut out = [0u8; 32];
    out.copy_from_slice(&hasher.finalize());
    out
}

/// The identity a native (in-service) judge presents where an adapter would present its module hash.
///
/// It is `SHA3-256(domain ‖ u32le(revision))`: the domain says which judge, the revision says which rules. A
/// reservation keeps this value beside its evidence, so the ledger can say which engine judged a win, and a
/// change to the rules that changes the identity is a change someone has to look at rather than a silent drift.
pub fn native_engine_ref(domain: &str, revision: u32) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    hasher.update(domain.as_bytes());
    hasher.update(revision.to_le_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(&hasher.finalize());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::adapter::{compare_runs, AdapterModule, Outcome, RuntimeLimits, ABI_VERSION, OUTPUT_BYTES};
    use crate::games::chess_vectors::{Vector, VECTORS};
    use crate::games::runner::{run_vectors, RunnerError};
    use crate::games::testkit;
    use crate::games::verifier::{Limits, TestVector, Verifier, VerifierClass, VerifierStatus};
    use sha3::{Digest, Sha3_256};

    const PLAYER: [u8; 32] = [0x2bu8; 32];

    fn sha3(bytes: &[u8]) -> [u8; 32] {
        Sha3_256::digest(bytes).into()
    }

    /// The engine's identity is its rules, not its release: a packaging bump must not move it, and a rules bump
    /// must. If the package version were the input, a release that changed nothing about judging would still
    /// claim a new judge in the pool ledger.
    #[test]
    fn the_native_engine_identity_tracks_the_revision_and_not_the_package_version() {
        let identity = native_engine_ref(GRID_ENGINE_DOMAIN, GRID_ENGINE_REVISION);
        assert_eq!(
            identity,
            native_engine_ref(GRID_ENGINE_DOMAIN, GRID_ENGINE_REVISION),
            "the same build is the same judge"
        );
        assert_ne!(
            identity,
            native_engine_ref(GRID_ENGINE_DOMAIN, GRID_ENGINE_REVISION + 1),
            "a change to the rules is a different judge"
        );
        assert_ne!(
            identity,
            native_engine_ref("UltraChess/native-engine/v1", GRID_ENGINE_REVISION),
            "two engines on one revision are still two judges"
        );
        // The revision is in the preimage, so the domain alone is not an identity.
        let mut domain_only = Sha3_256::new();
        domain_only.update(GRID_ENGINE_DOMAIN.as_bytes());
        assert_ne!(identity, <[u8; 32]>::from(domain_only.finalize()));
    }

    fn module() -> AdapterModule {
        AdapterModule::compile(CHESS_REFEREE, RuntimeLimits::default())
            .expect("the chess referee is a module the production runtime accepts")
    }

    fn verifier_row() -> Verifier {
        let host = RuntimeLimits::default();
        Verifier {
            verifier_id: "0".repeat(32),
            game_id: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
            chain_id: 3,
            version: 1,
            module_hash: sha3(CHESS_REFEREE),
            abi_version: u32::from(ABI_VERSION),
            class: VerifierClass::Replay,
            // The payload this referee reads. `result/v1` remains defined and remains what the first referee
            // was approved for; the second one reads the version that can name a ruleset.
            input_schema: "result/v2".into(),
            output_schema: "judgement/v1".into(),
            limits: Limits {
                fuel: host.fuel_per_run,
                memory_pages: host.max_memory_pages,
                max_input_bytes: host.max_payload_bytes as u32,
                max_run_ms: 2_000,
            },
            status: VerifierStatus::Submitted,
            submitted_by: "a".repeat(64),
            approved_by: None,
            approved_at: None,
            revoked_at: None,
            revoked_reason: None,
            test_vectors_hash: [0u8; 32],
        }
    }

    /// The canonical vectors, generated by `scripts/chess-vectors.py` from an independent reference.
    ///
    /// Each one carries the exact ABI frame, the exact 38 bytes expected, and SHA3-256 of both, computed
    /// by the generator. This test re-derives the hashes from the bytes (so a vector edited out of band
    /// fails before anything runs), then executes every vector through the production runner — which
    /// compiles the module, checks its identity, refuses any vector whose bytes do not hash to what was
    /// signed, runs each one twice on fresh instances, and compares all 38 bytes and the fuel of both
    /// runs. Nothing here is measured from the module to decide what the module should say.
    #[test]
    fn the_canonical_chess_vectors_match_the_module_byte_for_byte() {
        assert!(!VECTORS.is_empty(), "the vector file is generated; run scripts/chess-vectors.py");
        // The file records which independent reference decided the expectations.
        assert!(
            crate::games::chess_vectors::REFERENCE.starts_with("python-chess "),
            "the vectors must name the reference they came from"
        );
        let mut vectors = Vec::with_capacity(VECTORS.len());
        let mut expected_outcomes = Vec::with_capacity(VECTORS.len());
        for vector in VECTORS {
            let Vector { name, note, outcome, input, expected_output, input_hash, expected_output_hash } = vector;
            let input = hex::decode(input).expect("the vector's input is hex");
            let expected = hex::decode(expected_output).expect("the vector's expected output is hex");
            // Re-derive both hashes from the bytes rather than trusting the file's copy of them.
            assert_eq!(hex::encode(sha3(&input)), *input_hash, "`{name}`: input bytes were altered");
            assert_eq!(hex::encode(sha3(&expected)), *expected_output_hash, "`{name}`: expected bytes were altered");
            assert_eq!(expected.len(), OUTPUT_BYTES, "`{name}`: a verdict is 38 bytes");
            assert_eq!(expected[0], ABI_VERSION, "`{name}`: the verdict's ABI byte");
            assert_eq!(expected[1], *outcome, "`{name}` ({note}): the outcome the reference found");
            expected_outcomes.push(*outcome);
            vectors.push(TestVector {
                name: (*name).into(),
                input_hash: sha3(&input),
                expected_output_hash: sha3(&expected),
                input: Some(input),
                expected_output: Some(expected),
            });
        }

        let runs = run_vectors(CHESS_REFEREE, &verifier_row(), &vectors)
            .expect("every canonical vector must reproduce through the production runner");
        assert_eq!(runs.len(), vectors.len(), "every vector ran");
        for (run, outcome) in runs.iter().zip(&expected_outcomes) {
            // Two fresh executions, byte-identical, for the same fuel — that is what `run_vectors`
            // requires before it returns at all. What is asserted here is that the run happened and cost
            // something, and that the verdict it produced is the one the reference named.
            assert!(run.fuel_used > 0, "`{}`: a run that cost nothing did not happen", run.name);
            assert!(
                run.fuel_used < RuntimeLimits::default().fuel_per_run,
                "`{}`: used its whole fuel budget",
                run.name
            );
            eprintln!("  vector {:<40} outcome {} fuel {}", run.name, outcome, run.fuel_used);
        }
        // The set really does cover the outcomes it claims to: mate from both sides, a draw by each rule
        // that has one, and a refusal.
        for outcome in [0u8, 1, 2, 3, 4] {
            assert!(
                expected_outcomes.contains(&outcome),
                "the vector set has no outcome {outcome} in it"
            );
        }
    }

    /// A request the referee cannot read is refused — with the ABI's own `invalid` outcome and the
    /// refusal digest — rather than being judged as a loss or a draw.
    #[test]
    fn a_request_the_referee_cannot_read_is_refused_not_judged() {
        let module = module();
        // Not a payload at all, a payload of the wrong game, and a payload shorter than its own header.
        let cases: [(&str, Vec<u8>); 3] = [
            ("nothing but a frame", Vec::new()),
            ("another game's payload", vec![1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            ("a truncated payload", vec![1, 2]),
        ];
        for (what, payload) in cases {
            let record = module.run_once(&PLAYER, &payload).expect("the module answers");
            assert_eq!(record.output.outcome, Outcome::Invalid, "{what}");
            assert_eq!(record.output.score, 0, "{what}: a refusal is worth nothing");
            // The refusal digest is over the whole frame, not just the payload.
            let mut hasher = Sha3_256::new();
            hasher.update(b"UltraChess/refused/v1");
            hasher.update(testkit::input(&PLAYER, &payload));
            let expected: [u8; 32] = hasher.finalize().into();
            assert_eq!(record.output.result_digest, expected, "{what}: the documented refusal digest");
            for claimed in [Outcome::Win, Outcome::Loss, Outcome::Tie, Outcome::Cancelled] {
                assert_ne!(record.output.outcome, claimed, "{what}: a refusal is not {claimed:?}");
            }
        }
    }

    /// The property an approval depends on: two fresh instances give the same answer and the same work.
    #[test]
    fn the_same_request_gets_the_same_verdict_on_two_fresh_executions() {
        let module = module();
        let payload = crate::games::chess_vectors::VECTORS
            .iter()
            .find(|vector| vector.name == "fools-mate/white-is-mated")
            .map(|vector| hex::decode(vector.input).expect("hex"))
            .expect("the fool's mate vector exists");
        let trimmed = &payload[37..]; // the runner splits the frame itself
        let first = module.run_once(&PLAYER, trimmed).expect("the referee answers");
        let second = module.run_once(&PLAYER, trimmed).expect("the referee answers");
        assert_eq!(compare_runs(&first, &second), Ok(()), "same request, same verdict, same fuel");
        assert_eq!(first.output.outcome, Outcome::Loss);
        let validated = module.validate_result(&PLAYER, trimmed).expect("two agreeing runs");
        assert_eq!(validated.output, first.output);
        assert_eq!(validated.module_hash, module.hash());
    }

    /// A submitter can publish any expectation; the runner refuses the ones the module does not produce.
    #[test]
    fn a_published_result_the_game_did_not_play_is_a_mismatch() {
        let row = verifier_row();
        let vector = VECTORS
            .iter()
            .find(|vector| vector.name == "fools-mate/white-is-mated")
            .expect("the fool's mate vector exists");
        let input = hex::decode(vector.input).expect("hex");
        let mut lying = vec![TestVector {
            name: "fools-mate/published-as-a-win".into(),
            input_hash: sha3(&input),
            expected_output_hash: [0u8; 32],
            input: Some(input),
            expected_output: None,
        }];
        // The same frame, published as a win: outcome byte 1, some score, a digest over that verdict.
        let mut fabricated = vec![0u8; OUTPUT_BYTES];
        fabricated[0] = ABI_VERSION;
        fabricated[1] = Outcome::Win as u8;
        fabricated[2..6].copy_from_slice(&4u32.to_le_bytes());
        fabricated[6..38].copy_from_slice(&sha3(b"a win nobody played"));
        lying[0].expected_output_hash = sha3(&fabricated);
        lying[0].expected_output = Some(fabricated);
        assert_eq!(
            run_vectors(CHESS_REFEREE, &row, &lying).map(|runs| runs.len()),
            Err(RunnerError::OutputMismatch { name: "fools-mate/published-as-a-win".into() }),
            "a published win must not survive the run"
        );
    }

    /// The payload the phone builds for a reported win, replayed on the referee the service runs.
    ///
    /// The bytes are the game the app encodes when it sees this win — scholar's mate, the app as White,
    /// AppChain #3, day 20,700 — written out from `docs/ULTRACHESS_REFEREE_SPEC_V1.md` §2 by a separate
    /// implementation before either side ran. The app pins the same literal in `ChessResignationTest`, so a
    /// change to either encoder fails here rather than in a player's receipt.
    #[test]
    fn the_payload_the_phone_builds_for_a_win_is_a_win_the_referee_reads() {
        /// version 1, game 2, chain 3, day 20,700, white, standard start, a claimed win, seven plies:
        /// 1.e4 e5 2.Qh5 Nc6 3.Bc4 Nf6 4.Qxf7#.
        const PHONE_WIN: &str =
            "010203000000dc50000000000107000c1c00342400032700392a00051a003e2d00273500";
        let payload = hex::decode(PHONE_WIN).expect("the pinned payload is hex");
        let module = module();
        let record = module.run_once(&PLAYER, &payload).expect("the referee answers");
        assert_eq!(record.output.outcome, Outcome::Win, "the win the phone reported");
        assert_eq!(record.output.score, 7, "seven plies replayed, as the payload declares");
        // The property the service's judgement rests on: two fresh instances, one verdict.
        let again = module.run_once(&PLAYER, &payload).expect("the referee answers");
        assert_eq!(compare_runs(&record, &again), Ok(()), "same bytes, same verdict, same fuel");
    }

    /// The module's own declarations, checked the way the host checks them at load.
    #[test]
    fn the_chess_referee_stays_inside_the_runtime_limits() {
        let host = RuntimeLimits::default();
        assert!(CHESS_REFEREE.len() <= host.max_module_bytes, "the module fits the host's load limit");
        // Loads under the production limits, which includes the memory declaration being within the
        // host's ceiling.
        assert!(AdapterModule::compile(CHESS_REFEREE, host.clone()).is_ok());
        // And the declaration really is bounded at that ceiling rather than conveniently absent: a host
        // with one page refuses it, so the compile above was a check and not a formality.
        let tiny = RuntimeLimits { max_memory_pages: 1, ..host.clone() };
        assert!(
            AdapterModule::compile(CHESS_REFEREE, tiny).is_err(),
            "the module declares more than one page, as its build sets"
        );
        // The input bound is the host's, enforced before anything runs.
        let module = module();
        let over = vec![0u8; host.max_payload_bytes + 1];
        assert_eq!(
            module.run_once(&PLAYER, &over).unwrap_err(),
            crate::games::adapter::AdapterError::InputTooLarge
        );
        assert!(module.run_once(&PLAYER, &vec![0u8; host.max_payload_bytes]).is_ok());
    }
}

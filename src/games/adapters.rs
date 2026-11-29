//! The adapter modules the platform builds, as bytes.
//!
//! Each is built from source in `adapters/` by `scripts/build-adapters.sh` and committed here. For the
//! Grid module these are the bytes the service installs with `ultranet-games adapter-register --module`.
//! The service never trusts them because they are in the repository: it recomputes the SHA3-256 of
//! whatever it is given, stores it under that hash, and plays only against the hash an operator approved.
//! A test pins the Grid hash, so a changed module cannot slip in unnoticed.
//!
//! The chess module is the exception, and the difference is the point: it is built and executed, and
//! nothing installs it. No registry row names it, no operator has approved it and no code path runs it.
//! Its test asserts behaviour — that it refuses — rather than identity, because identity matters for a
//! module somebody approves and nobody has approved this one.

/// UltraGrid's verifier: regenerates the day's puzzle from the chain, the date and the anchor root, then
/// replays the answer on it. Source: `adapters/grid-verifier`, which includes `src/ultragrid/mod.rs`.
pub const GRID_VERIFIER: &[u8] = include_bytes!("adapters/grid-verifier.wasm");

/// Ultra Chess's referee. Source: `adapters/chess-referee`.
///
/// It refuses every request (see the crate's `lib.rs`): no chess rule is implemented, so it returns the
/// ABI's `invalid` outcome for every input rather than judging one. It exists so that a chess referee can
/// be built, loaded and shown to refuse on this platform, and it is deliberately not registered: the
/// service has no row for it, and nothing but the tests below executes it.
pub const CHESS_REFEREE: &[u8] = include_bytes!("adapters/chess-referee.wasm");

/// The ABI version each module declares, passed to `--adapter-version`.
pub const GRID_ADAPTER_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::adapter::{AdapterModule, Outcome, RuntimeLimits, ABI_VERSION, OUTPUT_BYTES};
    use crate::games::runner::{run_vectors, RunnerError};
    use crate::games::testkit;
    use crate::games::verifier::{Limits, TestVector, Verifier, VerifierClass, VerifierStatus};
    use sha3::{Digest, Sha3_256};

    const PLAYER: [u8; 32] = [0x2bu8; 32];

    fn sha3(bytes: &[u8]) -> [u8; 32] {
        Sha3_256::digest(bytes).into()
    }

    fn module() -> AdapterModule {
        AdapterModule::compile(CHESS_REFEREE, RuntimeLimits::default())
            .expect("the chess referee is a module the production runtime accepts")
    }

    /// A representative chess result: version, game, chain, three moves and a trailing status byte.
    ///
    /// No chess payload is defined yet, and the module parses none of this — the bytes are here so the
    /// test offers something shaped like a game rather than zeros, and so a future format has a body to
    /// replace. Nothing in the assertions below depends on their meaning.
    fn chess_result() -> Vec<u8> {
        let mut payload = vec![1u8, 2u8];
        payload.extend_from_slice(&3u32.to_le_bytes()); // AppChain 3
        for (from, to, promotion) in [(12u8, 28u8, 0u8), (52u8, 36u8, 0u8), (11u8, 27u8, 0u8)] {
            payload.extend_from_slice(&[from, to, promotion]);
        }
        payload.push(0);
        payload
    }

    /// The 38 bytes the ABI fixes for a refusal, built from the documented recipe in the crate's
    /// `referee.rs` rather than measured from the module: `abi(1) ‖ invalid(0) ‖ u32le(0) ‖ sha3(tag ‖
    /// input)`. Computing it here is what makes the comparison a check rather than a tautology.
    fn refused(input: &[u8]) -> Vec<u8> {
        let mut hasher = Sha3_256::new();
        hasher.update(b"UltraChess/refused/v1");
        hasher.update(input);
        let digest: [u8; 32] = hasher.finalize().into();
        let mut out = vec![0u8; OUTPUT_BYTES];
        out[0] = ABI_VERSION;
        out[1] = Outcome::Invalid as u8;
        out[2..6].copy_from_slice(&0u32.to_le_bytes());
        out[6..38].copy_from_slice(&digest);
        out
    }

    /// The bytes the host writes for one payload: the ABI's input region exactly.
    fn frame(payload: &[u8]) -> Vec<u8> {
        testkit::input(&PLAYER, payload)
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
            input_schema: "result/v1".into(),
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

    /// Every shape a request can arrive in, executed by the real runtime on the real module.
    #[test]
    fn the_chess_referee_refuses_every_request_through_the_production_runtime() {
        let module = module();
        assert_eq!(module.hash(), sha3(CHESS_REFEREE), "these are the bytes in the repository");
        assert!(
            CHESS_REFEREE.len() <= RuntimeLimits::default().max_module_bytes,
            "the module fits the host's load limit"
        );

        let cases: [(&str, Vec<u8>); 4] = [
            ("no payload at all", Vec::new()),
            ("a single byte", vec![1]),
            ("a reported result", chess_result()),
            ("the largest payload the host may pass", vec![0xaa; 4_096]),
        ];
        for (what, payload) in cases {
            let input = frame(&payload);
            let record = module.run_once(&PLAYER, &payload).unwrap_or_else(|error| {
                panic!("{what}: the referee must answer a request it can read, got {error}")
            });
            assert_eq!(record.raw_output.len(), OUTPUT_BYTES, "{what}: a full verdict");
            assert_eq!(record.raw_output, refused(&input), "{what}: the documented refusal bytes");
            assert_eq!(record.output.outcome, Outcome::Invalid, "{what}: `invalid` is the verdict");
            assert_eq!(record.output.score, 0, "{what}: a refusal is worth nothing");
            // The ABI's other codes, one by one: a refusal must never be read as any of them.
            for claimed in [Outcome::Win, Outcome::Loss, Outcome::Tie, Outcome::Cancelled] {
                assert_ne!(record.output.outcome, claimed, "{what}: a refusal is not {claimed:?}");
            }
            // Bounded: the run cost something and finished inside its budget, so no request can turn
            // into an unbounded loop.
            assert!(record.fuel_used > 0, "{what}: a run that cost nothing did not happen");
            assert!(
                record.fuel_used < RuntimeLimits::default().fuel_per_run,
                "{what}: the refusal used its whole fuel budget"
            );
        }
    }

    /// The property an approval depends on: two fresh instances give the same answer, byte for byte,
    /// and the same work — which is what `validate_result` refuses to return unless it holds.
    #[test]
    fn a_refusal_is_identical_on_two_fresh_executions() {
        let module = module();
        let first = module.run_once(&PLAYER, &chess_result()).expect("the referee answers");
        let second = module.run_once(&PLAYER, &chess_result()).expect("the referee answers");
        assert_eq!(first, second, "same request, same refusal, same fuel");
        let validated = module.validate_result(&PLAYER, &chess_result()).expect("two agreeing runs");
        assert_eq!(validated.output.outcome, Outcome::Invalid);
        assert_eq!(validated.output, first.output, "the validated verdict is the one the run gave");
        assert_eq!(validated.fuel_used, first.fuel_used, "by the same work");
        assert_eq!(
            validated.module_hash,
            module.hash(),
            "and it carries the identity of the bytes that produced it"
        );
    }

    /// The refusal is a publishable expectation, and a win is not. This is the claim that matters: an
    /// approval executes every vector and compares all 38 bytes, so if a submitter publishes "win" for
    /// this module the runner refuses it — the module cannot be passed off as one that judged anything.
    #[test]
    fn the_runner_reads_the_refusal_as_a_refusal_and_refuses_a_published_win() {
        let row = verifier_row();
        let vectors = testkit::vectors_from_module(
            CHESS_REFEREE,
            &[("refusal/a-result", &chess_result()), ("refusal/empty", &[])],
        );
        for vector in &vectors {
            let expected = vector.expected_output.as_deref().expect("the fixture publishes its bytes");
            assert_eq!(expected[1], Outcome::Invalid as u8, "the published outcome is `invalid`");
            assert_ne!(expected[1], Outcome::Win as u8, "and never a win");
        }
        let runs = run_vectors(CHESS_REFEREE, &row, &vectors).expect("the refusal is reproducible");
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].name, "refusal/a-result");
        assert!(runs.iter().all(|run| run.fuel_used > 0));

        // Now the same module, with the same request, published as a win. The runner must report a
        // mismatch rather than accept it: the output is compared as bytes, not as a claim.
        let mut lying: Vec<TestVector> = vectors.clone();
        let mut win = refused(&frame(&chess_result()));
        win[1] = Outcome::Win as u8;
        win[2..6].copy_from_slice(&9u32.to_le_bytes());
        lying[0].expected_output_hash = sha3(&win);
        lying[0].expected_output = Some(win);
        assert_eq!(
            run_vectors(CHESS_REFEREE, &row, &lying).map(|runs| runs.len()),
            Err(RunnerError::OutputMismatch { name: "refusal/a-result".into() }),
            "a published win must not survive the run"
        );
    }

    /// The module's own declarations, checked the way the host checks them at load.
    #[test]
    fn the_chess_referee_stays_inside_the_runtime_limits() {
        let host = RuntimeLimits::default();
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

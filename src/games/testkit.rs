//! Test-only fixtures: real, executable adapters and the vectors that describe them.
//!
//! These exist because a fake module cannot be approved any more: approval executes every published vector,
//! so a fixture has to be a module the production runtime loads and runs. Building them from WebAssembly text
//! keeps them readable and reproducible — `wat` is a dev-dependency, so none of this reaches the binary — and
//! the modules are the smallest complete adapters rather than copies of the shipped Grid judge.
//!
//! The judge below derives its whole output from its input: the outcome is the payload's first byte (clamped
//! to the ABI's five outcome codes), the score is a constant, and the digest is the player's address. That
//! makes an expectation hand-computable — [`expected_output`] mirrors the module by construction — and it
//! makes a wrong-vector test meaningful, because the bytes it withholds or alters are read by the module.
//!
//! Two modules that must differ in identity but not in behaviour (version 1 against version 2) differ only in
//! a custom section carrying a canary string. Wasmi ignores custom sections, so the behaviour is identical
//! and the hash is not, which is exactly the fact those tests are about — and the canary keeps the existing
//! "module bytes never reach a client" assertions meaningful.

use super::adapter::{AdapterModule, RuntimeLimits, ABI_VERSION, OUTPUT_BYTES};
use super::verifier::{sha3, TestVector};

/// The player every fixture vector is for.
pub const PLAYER: [u8; 32] = [7u8; 32];

/// The score the judge writes, so an expectation is a constant and not a computation.
const SCORE: u32 = 7;

/// A complete adapter: reads the outcome from the payload's first byte and writes all 38 output bytes.
const JUDGE: &str = r#"
(module
  (memory (export "memory") 1 2)
  (func (export "adapter_abi_version") (result i32) i32.const 1)
  (func (export "input_buffer") (result i32) i32.const 1024)
  (func (export "input_capacity") (result i32) i32.const 4200)
  (func (export "output_buffer") (result i32) i32.const 8192)
  (func (export "adapter_run") (param $len i32) (result i32)
    (local $plen i32) (local $code i32) (local $i i32)
    ;; input region: [1024] abi, [1025..1057] player, [1057..1061] u32le payload length, [1061..] payload
    (local.set $plen (i32.load (i32.const 1057)))
    (local.set $code (i32.const 0))
    (if (i32.gt_u (local.get $plen) (i32.const 0))
      (then
        (local.set $code (i32.load8_u (i32.const 1061)))
        (if (i32.gt_u (local.get $code) (i32.const 4))
          (then (local.set $code (i32.const 0))))))
    ;; output region: [8192] abi, [8193] outcome, [8194..8198] u32le score, [8198..8230] digest
    (i32.store8 (i32.const 8192) (i32.const 1))
    (i32.store8 (i32.const 8193) (local.get $code))
    (i32.store (i32.const 8194) (i32.const 7))
    (block $done (loop $copy
      (br_if $done (i32.ge_u (local.get $i) (i32.const 32)))
      (i32.store8 (i32.add (i32.const 8198) (local.get $i))
                  (i32.load8_u (i32.add (i32.const 1025) (local.get $i))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $copy)))
    (i32.const 38)))
"#;

/// The same module with `body` as `adapter_run`, for the ways a run can fail.
fn adapter(body: &str) -> String {
    format!(
        r#"(module
          (memory (export "memory") 1 2)
          (func (export "adapter_abi_version") (result i32) i32.const 1)
          (func (export "input_buffer") (result i32) i32.const 1024)
          (func (export "input_capacity") (result i32) i32.const 4200)
          (func (export "output_buffer") (result i32) i32.const 8192)
          (func (export "adapter_run") (param $len i32) (result i32) {body}))"#
    )
}

/// A well-formed custom section, so a byte difference can be carried inside a module that still validates.
fn with_custom_section(mut module: Vec<u8>, name: &str, payload: &[u8]) -> Vec<u8> {
    fn leb(value: usize, out: &mut Vec<u8>) {
        let mut value = value;
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return;
            }
            out.push(byte | 0x80);
        }
    }
    let mut body = Vec::new();
    leb(name.len(), &mut body);
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(payload);
    module.push(0x00);
    let mut size = Vec::new();
    leb(body.len(), &mut size);
    module.extend_from_slice(&size);
    module.extend_from_slice(&body);
    module
}

fn compiled(wat: &str, canary: &str) -> Vec<u8> {
    let bytes = ::wat::parse_str(wat).expect("the fixture module is valid WebAssembly text");
    with_custom_section(bytes, "canary", canary.as_bytes())
}

/// The adapter every positive test approves.
pub fn judge_module() -> Vec<u8> {
    compiled(JUDGE, "module-bytes-canary-never-public")
}

/// A different module with identical behaviour: same judge, different bytes, different hash.
pub fn second_judge_module() -> Vec<u8> {
    compiled(JUDGE, "second-version-canary-never-public")
}

/// A judge that hashes correctly, loads correctly and answers *differently* to [`judge_module`]: the score it
/// writes is 9 instead of 7. This is the shape an approval has to refuse on evidence rather than on identity.
pub fn other_score_module() -> Vec<u8> {
    compiled(
        &JUDGE.replace("(i32.const 7)", "(i32.const 9)"),
        "other-score-canary-never-public",
    )
}

/// Declares adapter ABI 2. The exports are well typed and the module loads, so only running it reveals that
/// this host does not speak its ABI — which is exactly the refusal a future ABI must get rather than a guess.
pub fn future_abi_module() -> Vec<u8> {
    compiled(
        &JUDGE.replace(
            r#"(func (export "adapter_abi_version") (result i32) i32.const 1)"#,
            r#"(func (export "adapter_abi_version") (result i32) i32.const 2)"#,
        ),
        "future-abi-canary-never-public",
    )
}

/// Runs and traps before producing anything.
pub fn trap_module() -> Vec<u8> {
    compiled(&adapter("unreachable"), "trap-canary-never-public")
}

/// Never finishes on its own: only the fuel budget stops it.
pub fn spin_module() -> Vec<u8> {
    compiled(&adapter("(loop $l (br $l)) i32.const 38"), "spin-canary-never-public")
}

/// Returns a length that is not the ABI's 38 bytes.
pub fn short_output_module() -> Vec<u8> {
    compiled(&adapter("i32.const 7"), "short-canary-never-public")
}

/// Declares more memory than the approved page limit, which the runtime refuses at load.
pub fn wide_memory_module() -> Vec<u8> {
    compiled(
        &adapter("i32.const 38").replace(
            r#"(memory (export "memory") 1 2)"#,
            r#"(memory (export "memory") 1 64)"#,
        ),
        "wide-canary-never-public",
    )
}

/// The bytes the host writes into the module for one vector: the adapter's input region exactly.
pub fn input(player: &[u8; 32], payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(37 + payload.len());
    bytes.push(ABI_VERSION);
    bytes.extend_from_slice(player);
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

/// What [`judge_module`] produces for this input, mirrored deliberately rather than measured, so a test that
/// expects a mismatch cannot pass by measuring the same run twice.
pub fn expected_output(player: &[u8; 32], payload: &[u8]) -> Vec<u8> {
    let mut output = vec![0u8; OUTPUT_BYTES];
    output[0] = ABI_VERSION;
    output[1] = payload.first().copied().filter(|code| *code <= 4).unwrap_or(0);
    output[2..6].copy_from_slice(&SCORE.to_le_bytes());
    output[6..38].copy_from_slice(player);
    output
}

/// One vector for the player above, with the bytes it names.
pub fn vector(name: &str, payload: &[u8]) -> TestVector {
    let input = input(&PLAYER, payload);
    let expected = expected_output(&PLAYER, payload);
    TestVector {
        name: name.into(),
        input_hash: sha3(&input),
        expected_output_hash: sha3(&expected),
        input: Some(input),
        expected_output: Some(expected),
    }
}

/// One vector, for the many tests whose subject is not the vector count.
pub fn one_vector() -> Vec<TestVector> {
    vec![vector("a-win", &[1])]
}

/// Two vectors, in ascending name order, covering a refusal and a win: the shape of an honest submission.
pub fn vectors() -> Vec<TestVector> {
    vec![vector("a-empty", &[]), vector("b-win", &[1])]
}

/// Vectors for an arbitrary module, produced by running it — what an honest submitter publishes.
///
/// Used where the subject is a module this file did not write (the shipped Grid judge, or a second fixture
/// with different bytes). It is deliberately measured rather than mirrored: the point of those tests is the
/// registry's plumbing, and their expectations have to be what the module actually does.
pub fn vectors_from_module(module: &[u8], cases: &[(&str, &[u8])]) -> Vec<TestVector> {
    let limits = RuntimeLimits::default();
    let compiled = AdapterModule::compile(module, limits).expect("the fixture module is an adapter");
    cases
        .iter()
        .map(|(name, payload)| {
            let input = input(&PLAYER, payload);
            let record = compiled.run_once(&PLAYER, payload).expect("the fixture module runs");
            TestVector {
                name: (*name).into(),
                input_hash: sha3(&input),
                expected_output_hash: sha3(&record.raw_output),
                input: Some(input),
                expected_output: Some(record.raw_output),
            }
        })
        .collect()
}

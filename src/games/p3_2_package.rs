//! The P3.2 submission package, checked against the sources it claims to derive from.
//!
//! The generator (`scripts/p32-chess-package.py`) renders the package from `src/games/chess_vectors.rs`. These
//! tests are the other implementation, and they take **no expected value from the package itself**:
//!
//! * the chain comes from the frames, at the offset the ABI puts it at;
//! * the version comes from the registry's own validator, which is asked what it accepts, plus one: the first
//!   version belongs to the referee that shipped first, and a second judge for the same game is the next one;
//! * the class comes from `VerifierClass`, and the schema names from the shipped referee's declaration in
//!   `adapters.rs`, cross-checked against the spec's payload section;
//! * the limits come from `RuntimeLimits::default()` and the in-tree row's own run-time budget;
//! * the vectors come from `chess_vectors`, and the module from `adapters::CHESS_REFEREE`.
//!
//! That matters because a generator and a manifest can agree with each other about a wrong value. Each
//! negative test below edits **both** of them consistently and requires the check to fail anyway: the point is
//! that the package is not its own source of truth.
//!
//! Nothing in this module executes the module to decide what it should answer.

use std::collections::{BTreeMap, BTreeSet};

use crate::games::adapter::{AdapterModule, RuntimeLimits, ABI_VERSION, OUTPUT_BYTES};
use crate::games::adapters::CHESS_REFEREE;
use crate::games::chess_vectors::VECTORS;
use crate::games::identity::CHESS_REGISTRY_ID;
use crate::games::verifier::{
    self, Limits, SignedSubmission, Submission, TestVector, VerifierClass, ACTION_SUBMIT,
};
use serde_json::Value;

/// The committed package, exactly as the generator wrote it.
const BODY: &str = include_str!("../../deploy/games-gate2/p3-2/submission-body.json");
const MANIFEST: &str = include_str!("../../deploy/games-gate2/p3-2/manifest.json");
/// The report an operator reads, so its figures cannot drift from the package it describes.
const EVIDENCE: &str = include_str!("../../deploy/games-gate2/p3-2/P3-2-EVIDENCE.md");
/// The route's own body struct, which the package must match field for field and in order.
const API: &str = include_str!("api.rs");
/// The document the chess payload and the referee's contract are defined by.
///
/// The second document, because this package registers the second referee. `result/v1` keeps its meaning and
/// its own specification; the payload this submission reads is `result/v2`, and the spec that defines it is
/// the one that has to name it.
const SPEC: &str = include_str!("../../docs/ULTRACHESS_REFEREE_SPEC_V2.md");
/// This module's shipped verifier declarations. The chess row there describes the referee's ABI contract.
const ADAPTERS: &str = include_str!("adapters.rs");

// --- what the sources say -----------------------------------------------------------------------

/// The chain one frame names: the payload is `version(1) game(1) chain(u32le) day(u32le) …` and the frame
/// prefixes `u8 abi ‖ player[32] ‖ u32le(len)`, so the chain sits at frame offset 39.
fn frame_chain(input: &[u8]) -> Result<u32, String> {
    let bytes = input.get(39..43).ok_or_else(|| {
        format!("a frame of {} bytes cannot carry the chain id the ABI puts at offset 39", input.len())
    })?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// The one chain every published vector names — read from the frames, not from any summary of them.
fn chain_from_vectors() -> u32 {
    let chains: BTreeSet<u32> = VECTORS
        .iter()
        .map(|vector| {
            let input = hex::decode(vector.input).expect("the vector's input is hex");
            frame_chain(&input).unwrap_or_else(|why| panic!("`{}`: {why}", vector.name))
        })
        .collect();
    assert_eq!(chains.len(), 1, "the vectors name more than one chain: {chains:?}");
    *chains.iter().next().expect("a chain")
}

/// The tree's vectors, in the order the registry requires: ascending name.
fn tree_vectors() -> Vec<TestVector> {
    let mut vectors: Vec<TestVector> = VECTORS
        .iter()
        .map(|vector| TestVector {
            name: vector.name.to_string(),
            input_hash: verifier::sha3(&hex::decode(vector.input).expect("hex")),
            expected_output_hash: verifier::sha3(&hex::decode(vector.expected_output).expect("hex")),
            input: Some(hex::decode(vector.input).expect("hex")),
            expected_output: Some(hex::decode(vector.expected_output).expect("hex")),
        })
        .collect();
    vectors.sort_by(|left, right| left.name.cmp(&right.name));
    vectors
}

/// A submission the registry's validator will look at, for probing what it accepts.
fn probe_submission(version: u32) -> Submission {
    let (input_schema, output_schema) = declared_schemas().expect("the shipped schemas are declared");
    Submission {
        game_id: CHESS_REGISTRY_ID.to_string(),
        chain_id: chain_from_vectors(),
        version,
        module_hash: verifier::sha3(CHESS_REFEREE),
        abi_version: u32::from(ABI_VERSION),
        class: VerifierClass::Replay,
        input_schema,
        output_schema,
        limits: declared_limits().expect("the shipped limits are declared"),
        submitted_by: "a".repeat(64),
        vectors: tree_vectors(),
    }
}

/// The lowest version the registry accepts, established by asking `validate_submission` rather than by
/// quoting a number: the version below it must be refused for that reason, and it must be accepted.
fn registry_first_version() -> u32 {
    let version = (0..=8)
        .find(|version| verifier::validate_submission(&probe_submission(*version)).is_ok())
        .expect("the registry accepts some version");
    assert_eq!(version, 1, "a verifier version starts at one");
    assert_eq!(
        verifier::validate_submission(&probe_submission(version - 1)),
        Err(verifier::VerifierError::Invalid("a verifier version starts at 1".into())),
        "the version below the first must be refused for that reason"
    );
    version
}

/// The version this package declares: the second judge for the same game.
///
/// Asked of the registry rather than quoted, and then plus one. Version 1 is the referee that went in first,
/// already submitted and approved, and the registry refuses a second row under a version it already holds
/// (`UNIQUE(game_id, version)`). So a new module for chess is the *next* version, never a re-use of the one
/// that is already there — a re-use would silently change how games approved under it are read.
///
/// The `+ 1` is a bump and not a search: if a third version is ever needed, this function and the generator
/// move together, on purpose, and both are checked below.
fn declared_version() -> u32 {
    registry_first_version() + 1
}

/// The class the referee plays. `VerifierClass::Replay` is defined as "replay an initial state and ordered
/// actions; derive the result", which is what replaying a move list from a FEN is.
fn replay_class() -> &'static str {
    VerifierClass::Replay.as_str()
}

/// The init of an error: what was being read, and why it could not be.
fn missing(what: &str, needle: &str) -> String {
    format!("{what}: `{needle}` is not declared in the source")
}

/// The first string literal after `needle`, which must appear exactly once in `source`.
fn quoted_once(source: &str, needle: &str, what: &str) -> Result<String, String> {
    let mut starts = source.match_indices(needle);
    let (at, _) = starts.next().ok_or_else(|| missing(what, needle))?;
    if starts.next().is_some() {
        return Err(format!("{what}: `{needle}` appears more than once, so which one is meant is unclear"));
    }
    let rest = &source[at + needle.len()..];
    let open = rest.find('"').ok_or_else(|| format!("{what}: no string literal follows `{needle}`"))?;
    let tail = &rest[open + 1..];
    let close = tail.find('"').ok_or_else(|| format!("{what}: the literal after `{needle}` is unterminated"))?;
    Ok(tail[..close].to_string())
}

/// The first integer after `needle`, with `_` separators allowed, which must appear exactly once.
fn integer_once(source: &str, needle: &str, what: &str) -> Result<u64, String> {
    let mut starts = source.match_indices(needle);
    let (at, _) = starts.next().ok_or_else(|| missing(what, needle))?;
    if starts.next().is_some() {
        return Err(format!("{what}: `{needle}` appears more than once, so which one is meant is unclear"));
    }
    let digits: String = source[at + needle.len()..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '_')
        .filter(|c| c.is_ascii_digit())
        .collect();
    digits.parse().map_err(|_| format!("{what}: no integer follows `{needle}`"))
}

/// The schema names the shipped referee is declared with, from `adapters.rs`, with the input name checked
/// against the spec's own payload section — two definitions, neither of them the package.
fn declared_schemas() -> Result<(String, String), String> {
    let input = quoted_once(ADAPTERS, "input_schema:", "the chess verifier row's input schema")?;
    let output = quoted_once(ADAPTERS, "output_schema:", "the chess verifier row's output schema")?;
    if !SPEC.contains(&format!("`{input}`")) {
        return Err(format!("the spec does not name the payload `{input}` the chess verifier row declares"));
    }
    if input == output {
        return Err("a verifier cannot read and write the same schema name".into());
    }
    Ok((input, output))
}

/// The limits the shipped referee is declared with: the host's own ceilings, and the run-time budget the
/// in-tree row names — the only one of the four the host does not enforce itself.
fn declared_limits() -> Result<Limits, String> {
    let host = RuntimeLimits::default();
    Ok(Limits {
        fuel: host.fuel_per_run,
        memory_pages: host.max_memory_pages,
        max_input_bytes: u32::try_from(host.max_payload_bytes)
            .map_err(|_| "the host's payload bound does not fit a u32".to_string())?,
        max_run_ms: integer_once(ADAPTERS, "max_run_ms:", "the chess verifier row's run-time budget")?,
    })
}

// --- the package, read back ---------------------------------------------------------------------

fn body_value() -> Value {
    serde_json::from_str(BODY).expect("the submission body is JSON")
}

/// The committed body as text, with a checkout's line endings taken out of the comparison.
///
/// `BODY` is embedded with `include_str!`, so it is whatever the checkout put on disk. On Windows
/// `core.autocrlf` rewrites the LF the generator writes into CRLF, and this repository sets no `eol=lf`
/// attribute, so comparing generated text with `BODY` verbatim fails there while every field is identical.
/// Line endings are not part of the package — the generator, the signed bytes and the manifest digests all
/// speak LF — so the comparison is made on LF text. On a Linux checkout this is the identity.
fn committed_body() -> String {
    BODY.replace("\r\n", "\n")
}

fn manifest_value() -> Value {
    serde_json::from_str(MANIFEST).expect("the manifest is JSON")
}

fn hex_bytes(value: &Value, field: &str) -> Result<Vec<u8>, String> {
    let text = value[field].as_str().ok_or_else(|| format!("`{field}` is not a string"))?;
    hex::decode(text).map_err(|_| format!("`{field}` is not hex"))
}

fn digest(value: &Value, field: &str) -> Result<[u8; 32], String> {
    hex_bytes(value, field)?
        .try_into()
        .map_err(|_| format!("`{field}` is not 32 bytes"))
}

/// The vectors a package body publishes, in the order it publishes them.
fn package_vectors(body: &Value) -> Result<Vec<TestVector>, String> {
    let array = body["test_vectors"]
        .as_array()
        .ok_or_else(|| "`test_vectors` is not an array".to_string())?;
    array
        .iter()
        .map(|vector| {
            Ok(TestVector {
                name: vector["name"]
                    .as_str()
                    .ok_or_else(|| "a vector has no name".to_string())?
                    .to_string(),
                input_hash: digest(vector, "input_hash")?,
                expected_output_hash: digest(vector, "expected_output_hash")?,
                input: Some(hex_bytes(vector, "input")?),
                expected_output: Some(hex_bytes(vector, "expected_output")?),
            })
        })
        .collect()
}

fn require(condition: bool, message: impl FnOnce() -> String) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message())
    }
}

/// Every fact the package asserts, checked against the source that owns it.
///
/// The body and the manifest are checked against the tree independently of each other: an agreement between
/// them is not evidence, and the negative tests below rely on exactly that.
fn check_package(body: &Value, manifest: &Value) -> Result<(), String> {
    let module_hash = verifier::sha3(CHESS_REFEREE);
    let chain = chain_from_vectors();
    let version = declared_version();
    let (input_schema, output_schema) = declared_schemas()?;
    let limits = declared_limits()?;

    // The module the submission names is the one the service embeds.
    require(
        manifest["wasm"]["size"].as_u64() == Some(CHESS_REFEREE.len() as u64),
        || format!("the manifest's module size is not {}", CHESS_REFEREE.len()),
    )?;
    require(
        manifest["wasm"]["sha3_256"].as_str() == Some(hex::encode(module_hash).as_str()),
        || "the manifest's module identity is not sha3 of the embedded referee".to_string(),
    )?;

    // The fields a submitter chooses, each against the source that decides it.
    require(
        body["game_id"].as_str() == Some(CHESS_REGISTRY_ID),
        || format!("`game_id` is not chess's registry identity {CHESS_REGISTRY_ID}"),
    )?;
    require(
        body["chain_id"].as_u64() == Some(u64::from(chain)),
        || format!("`chain_id` is not the {chain} every published frame names"),
    )?;
    require(
        body["version"].as_u64() == Some(u64::from(version)),
        || format!("`version` is not {version}, the version after the registry's first"),
    )?;
    require(
        body["abi_version"].as_u64() == Some(u64::from(ABI_VERSION)),
        || format!("`abi_version` is not the adapter ABI {ABI_VERSION} the host runs"),
    )?;
    require(
        body["verifier_class"].as_str() == Some(replay_class()),
        || format!("`verifier_class` is not `{}`, the class the referee plays", replay_class()),
    )?;
    require(
        body["input_schema"].as_str() == Some(input_schema.as_str()),
        || format!("`input_schema` is not `{input_schema}`"),
    )?;
    require(
        body["output_schema"].as_str() == Some(output_schema.as_str()),
        || format!("`output_schema` is not `{output_schema}`"),
    )?;
    require(
        body["module_hash"].as_str() == Some(hex::encode(module_hash).as_str()),
        || "`module_hash` is not sha3 of the embedded referee".to_string(),
    )?;
    for (field, expected, actual) in [
        ("fuel", limits.fuel, body["fuel"].as_u64().unwrap_or(0)),
        ("memory_pages", u64::from(limits.memory_pages), body["memory_pages"].as_u64().unwrap_or(0)),
        (
            "max_input_bytes",
            u64::from(limits.max_input_bytes),
            body["max_input_bytes"].as_u64().unwrap_or(0),
        ),
        ("max_run_ms", limits.max_run_ms, body["max_run_ms"].as_u64().unwrap_or(0)),
    ] {
        require(actual == expected, || format!("`{field}` is {actual}, not the declared {expected}"))?;
    }
    require(
        limits.validate().is_ok(),
        || "the declared limits are outside the registry's own bounds".to_string(),
    )?;

    // The manifest's own summary of the submission has to agree with the body it describes.
    for field in [
        "game_id",
        "chain_id",
        "version",
        "module_hash",
        "abi_version",
        "verifier_class",
        "input_schema",
        "output_schema",
        "fuel",
        "memory_pages",
        "max_input_bytes",
        "max_run_ms",
    ] {
        require(
            manifest["submission"][field] == body[field],
            || format!("the manifest's `{field}` disagrees with the body's"),
        )?;
    }

    // The vectors, against the file that generated them.
    let vectors = package_vectors(body)?;
    let tree = tree_vectors();
    require(
        vectors.len() == tree.len(),
        || format!("the package publishes {} vectors; the tree has {}", vectors.len(), tree.len()),
    )?;
    let by_name: BTreeMap<&str, &TestVector> = tree.iter().map(|vector| (vector.name.as_str(), vector)).collect();
    let mut previous: Option<String> = None;
    for vector in &vectors {
        if let Some(previous) = previous.as_deref() {
            require(vector.name.as_str() > previous, || {
                format!("`{}` does not follow `{previous}`: the commitment is over this order", vector.name)
            })?;
        }
        previous = Some(vector.name.clone());
        let source = by_name
            .get(vector.name.as_str())
            .ok_or_else(|| format!("`{}` is not a vector in `chess_vectors.rs`", vector.name))?;
        require(
            vector.input.as_deref() == source.input.as_deref(),
            || format!("`{}` publishes input bytes the vector file does not carry", vector.name),
        )?;
        require(
            vector.expected_output.as_deref() == source.expected_output.as_deref(),
            || format!("`{}` publishes an expected output the vector file does not carry", vector.name),
        )?;
        // The service re-derives these, so a package that only restated its own hashes would be refused there.
        let input = vector.input.as_deref().unwrap_or_default();
        let expected = vector.expected_output.as_deref().unwrap_or_default();
        require(
            vector.input_hash == verifier::sha3(input),
            || format!("`{}`'s input does not hash to its own `input_hash`", vector.name),
        )?;
        require(
            vector.expected_output_hash == verifier::sha3(expected),
            || format!("`{}`'s expected output does not hash to its own `expected_output_hash`", vector.name),
        )?;
        require(
            expected.len() == OUTPUT_BYTES,
            || format!("`{}` publishes a verdict that is not {OUTPUT_BYTES} bytes", vector.name),
        )?;
        require(
            frame_chain(input) == Ok(chain),
            || format!("`{}` does not name the chain the submission declares", vector.name),
        )?;
    }

    // The commitment, over the body's own order.
    let commitment = hex::encode(verifier::vectors_hash(&vectors));
    require(
        manifest["submission"]["test_vectors_hash"].as_str() == Some(commitment.as_str()),
        || format!("the manifest's `test_vectors_hash` is not the body's {commitment}"),
    )?;

    // The manifest's audit view of each vector, against the bytes it is describing.
    let listed = manifest["vectors"]
        .as_array()
        .ok_or_else(|| "the manifest's `vectors` is not an array".to_string())?;
    require(
        listed.len() == vectors.len(),
        || format!("the manifest lists {} vectors for {} published", listed.len(), vectors.len()),
    )?;
    for (entry, vector) in listed.iter().zip(&vectors) {
        require(entry["id"].as_str() == Some(vector.name.as_str()), || {
            format!("the manifest's entry for `{}` names a different id", vector.name)
        })?;
        require(
            entry["input"]["sha3_256"].as_str() == Some(hex::encode(vector.input_hash).as_str()),
            || format!("the manifest's input digest for `{}` is not sha3 of its bytes", vector.name),
        )?;
        require(
            entry["input"]["bytes"].as_u64() == Some(vector.input.as_deref().unwrap_or_default().len() as u64),
            || format!("the manifest's input length for `{}` is wrong", vector.name),
        )?;
        require(
            entry["expected_output"]["sha3_256"].as_str() == Some(hex::encode(vector.expected_output_hash).as_str()),
            || format!("the manifest's output digest for `{}` is not sha3 of its bytes", vector.name),
        )?;
    }

    // The signature covers these fields, so the digest the generator documents has to be the service's own.
    let example = &manifest["submission"]["submit_digest_example"];
    let nonce = example["nonce"].as_str().ok_or_else(|| "the example has no nonce".to_string())?;
    let timestamp = example["timestamp"].as_u64().ok_or_else(|| "the example has no timestamp".to_string())?;
    let commitment_bytes: [u8; 32] = hex::decode(&commitment)
        .map_err(|_| "the commitment is not hex".to_string())?
        .try_into()
        .map_err(|_| "the commitment is not 32 bytes".to_string())?;
    let fields = SignedSubmission {
        action: ACTION_SUBMIT,
        game_id: CHESS_REGISTRY_ID,
        chain_id: chain,
        version,
        module_hash: &module_hash,
        abi_version: u32::from(ABI_VERSION),
        class: VerifierClass::Replay,
        input_schema: &input_schema,
        output_schema: &output_schema,
        limits,
        test_vectors_hash: &commitment_bytes,
        nonce,
        timestamp,
    };
    require(
        example["digest"].as_str() == Some(hex::encode(verifier::submit_digest(&fields)).as_str()),
        || "the documented signing digest is not `verifier::submit_digest` over these fields".to_string(),
    )?;

    // And the whole thing is a submission the registry's validator accepts.
    let mut submission = probe_submission(version);
    submission.vectors = vectors;
    verifier::validate_submission(&submission)
        .map_err(|error| format!("the registry refuses the package: {error}"))?;
    Ok(())
}

// --- the canonical rendering, written out by hand -------------------------------------------------

/// The canonical body text: `api::VerifierSubmitBody`'s fields, in its order, two-space indent, LF.
///
/// Written out rather than serialised, because the point is to compare two independent renderings of the
/// same submission byte for byte. Every value comes from a source, none from the manifest.
fn canonical_body(vectors: &[TestVector], module_hash: &[u8; 32]) -> String {
    fn string(value: &str) -> String {
        assert!(
            !value.chars().any(|c| c == '"' || c == '\\' || (c as u32) < 0x20),
            "a field the canonical writer does not escape: {value:?}"
        );
        format!("\"{value}\"")
    }
    let limits = declared_limits().expect("the shipped limits are declared");
    let (input_schema, output_schema) = declared_schemas().expect("the shipped schemas are declared");
    let mut text = String::new();
    text.push_str("{\n");
    text.push_str(&format!("  \"game_id\": {},\n", string(CHESS_REGISTRY_ID)));
    text.push_str(&format!("  \"chain_id\": {},\n", chain_from_vectors()));
    text.push_str(&format!("  \"version\": {},\n", declared_version()));
    text.push_str(&format!("  \"module_hash\": {},\n", string(&hex::encode(module_hash))));
    text.push_str(&format!("  \"abi_version\": {},\n", ABI_VERSION));
    text.push_str(&format!("  \"verifier_class\": {},\n", string(replay_class())));
    text.push_str(&format!("  \"input_schema\": {},\n", string(&input_schema)));
    text.push_str(&format!("  \"output_schema\": {},\n", string(&output_schema)));
    text.push_str(&format!("  \"fuel\": {},\n", limits.fuel));
    text.push_str(&format!("  \"memory_pages\": {},\n", limits.memory_pages));
    text.push_str(&format!("  \"max_input_bytes\": {},\n", limits.max_input_bytes));
    text.push_str(&format!("  \"max_run_ms\": {},\n", limits.max_run_ms));
    text.push_str("  \"test_vectors\": [\n");
    for (index, vector) in vectors.iter().enumerate() {
        text.push_str("    {\n");
        text.push_str(&format!("      \"name\": {},\n", string(&vector.name)));
        text.push_str(&format!("      \"input_hash\": {},\n", string(&hex::encode(vector.input_hash))));
        text.push_str(&format!(
            "      \"expected_output_hash\": {},\n",
            string(&hex::encode(vector.expected_output_hash))
        ));
        text.push_str(&format!(
            "      \"input\": {},\n",
            string(&hex::encode(vector.input.as_deref().expect("input bytes")))
        ));
        text.push_str(&format!(
            "      \"expected_output\": {}\n",
            string(&hex::encode(vector.expected_output.as_deref().expect("expected bytes")))
        ));
        text.push_str(if index + 1 == vectors.len() { "    }\n" } else { "    },\n" });
    }
    text.push_str("  ],\n");
    // Filled at signing time, and empty here so the package is not mistaken for a signed submission. The
    // order is the route's, which is the order the generator writes.
    text.push_str("  \"nonce\": \"\",\n");
    text.push_str("  \"timestamp\": 0,\n");
    text.push_str("  \"public_key\": \"\",\n");
    text.push_str("  \"signature\": \"\"\n");
    text.push_str("}\n");
    text
}

/// The keys of a JSON text at one indentation level, in the order the file writes them.
///
/// Read from the text rather than from a parsed value: `serde_json`'s default map sorts keys, so a parse would
/// report an order the file does not have and could not prove anything about what a signer reads.
fn keys_at_indent(text: &str, indent: usize) -> Vec<String> {
    let prefix = " ".repeat(indent);
    text.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix(&prefix)?.strip_prefix('"')?;
            let (name, _) = rest.split_once('"')?;
            Some(name.to_string())
        })
        .collect()
}

// --- the tests ----------------------------------------------------------------------------------

/// The package is what this tree generates: rebuilt here from the vectors and the sources, byte for byte —
/// with the checkout's line endings held apart, which `committed_body` explains.
#[test]
fn the_committed_body_is_what_the_tree_generates() {
    assert!(!VECTORS.is_empty(), "the vector file is generated; run scripts/chess-vectors.py");
    let rebuilt = canonical_body(&tree_vectors(), &verifier::sha3(CHESS_REFEREE));
    assert_eq!(
        rebuilt,
        committed_body(),
        "the committed package is not what this tree generates: run scripts/p32-chess-package.py"
    );
}

/// Every asserted fact, against the source that owns it — not against the manifest's opinion of it.
#[test]
fn the_package_matches_the_tree_the_spec_and_the_registrys_rules() {
    check_package(&body_value(), &manifest_value()).expect("the committed package is consistent with the tree");
}

/// A chain the frames do not name is refused even when the generator and the manifest agree on it.
#[test]
fn a_chain_the_frames_do_not_name_is_refused_even_when_the_package_agrees_with_itself() {
    let mut body = body_value();
    let mut manifest = manifest_value();
    body["chain_id"] = 4.into();
    manifest["submission"]["chain_id"] = 4.into();
    let error = check_package(&body, &manifest).expect_err("a self-consistent wrong chain must be refused");
    assert!(error.contains("chain_id"), "{error}");
}

/// The package declares the version after the registry's first, and neither a re-use nor a jump passes.
#[test]
fn the_package_declares_the_version_after_the_registrys_first() {
    let body = body_value();
    assert_eq!(
        body["version"].as_u64(),
        Some(u64::from(declared_version())),
        "the shipped package is not the version this module declares"
    );

    /// The committed package with one field changed in both artefacts, which is how a self-consistent wrong
    /// package is built: the negative tests below edit the body *and* the manifest, so agreement between the
    /// two cannot be what decides.
    fn with_version(version: u64) -> (Value, Value) {
        let mut body = body_value();
        let mut manifest = manifest_value();
        body["version"] = version.into();
        manifest["submission"]["version"] = version.into();
        (body, manifest)
    }

    // Version 1 is the referee that shipped first and is already approved; a second module may not take it.
    let (body, manifest) = with_version(1);
    let error = check_package(&body, &manifest).expect_err("version 1 is the first judge, not this one");
    assert!(error.contains("version"), "{error}");

    // Nor is a jump a bump: the next judge is the next number, not any later one.
    let jump = u64::from(declared_version()) + 1;
    let (body, manifest) = with_version(jump);
    let error = check_package(&body, &manifest).expect_err("a version nobody submitted yet is not this package");
    assert!(error.contains("version"), "{error}");
}

/// A class the referee does not play is refused: chess results are decided by replay, and nothing else.
#[test]
fn a_class_the_referee_does_not_play_is_refused() {
    let mut body = body_value();
    let mut manifest = manifest_value();
    body["verifier_class"] = "event_state".into();
    manifest["submission"]["verifier_class"] = "event_state".into();
    let error = check_package(&body, &manifest).expect_err("the referee is not an event-state verifier");
    assert!(error.contains("verifier_class"), "{error}");
}

/// A schema name neither the shipped row nor the spec uses is refused.
#[test]
fn a_schema_the_spec_does_not_name_is_refused() {
    let mut body = body_value();
    let mut manifest = manifest_value();
    // A payload version no document defines: `result/v1` and `result/v2` are both real, so neither can stand in
    // for "a name nobody uses".
    body["input_schema"] = "result/v9".into();
    manifest["submission"]["input_schema"] = "result/v9".into();
    let error = check_package(&body, &manifest).expect_err("no spec defines result/v9");
    assert!(error.contains("input_schema"), "{error}");
}

/// A module hash that is not sha3 of the embedded referee is refused — this is the self-approval shape.
#[test]
fn a_module_hash_that_is_not_the_referees_is_refused() {
    let mut body = body_value();
    let mut manifest = manifest_value();
    let wrong = hex::encode([0u8; 32]);
    body["module_hash"] = wrong.clone().into();
    manifest["submission"]["module_hash"] = wrong.into();
    let error = check_package(&body, &manifest).expect_err("approving a module the service does not run");
    assert!(error.contains("module_hash"), "{error}");
}

/// A commitment that no longer matches the vectors is refused: the manifest cannot outvote the body.
#[test]
fn a_commitment_that_does_not_match_the_vectors_is_refused() {
    let mut manifest = manifest_value();
    let mut flipped = manifest["submission"]["test_vectors_hash"]
        .as_str()
        .expect("a commitment")
        .to_string();
    let last = flipped.pop().expect("hex");
    flipped.push(if last == 'a' { 'b' } else { 'a' });
    manifest["submission"]["test_vectors_hash"] = flipped.into();
    let error = check_package(&body_value(), &manifest).expect_err("a commitment must match the vectors");
    assert!(error.contains("test_vectors_hash"), "{error}");
}

/// A vector the file does not carry is refused even when the package re-hashes it consistently throughout:
/// the anchor is `chess_vectors.rs`, not the package's own bookkeeping.
#[test]
fn a_vector_the_file_does_not_carry_is_refused_even_when_every_hash_agrees() {
    let mut body = body_value();
    let mut manifest = manifest_value();
    let mut fabricated = vec![0u8; OUTPUT_BYTES];
    fabricated[0] = ABI_VERSION;
    let hexed = hex::encode(&fabricated);
    let hashed = hex::encode(verifier::sha3(&fabricated));
    body["test_vectors"][0]["expected_output"] = hexed.clone().into();
    body["test_vectors"][0]["expected_output_hash"] = hashed.clone().into();
    manifest["vectors"][0]["expected_output"]["hex"] = hexed.into();
    manifest["vectors"][0]["expected_output"]["sha3_256"] = hashed.into();
    // And the commitment recomputed over the altered body, so nothing in the package disagrees with anything.
    let commitment = hex::encode(verifier::vectors_hash(&package_vectors(&body).expect("vectors")));
    manifest["submission"]["test_vectors_hash"] = commitment.into();
    let error = check_package(&body, &manifest).expect_err("a fabricated verdict is not the file's");
    assert!(error.contains("vector file"), "{error}");
}

/// The body is a submission the registry's own validator accepts, and its commitment is the one it computes.
#[test]
fn the_package_is_a_submission_the_registry_accepts() {
    let body = body_value();
    let mut submission = probe_submission(body["version"].as_u64().expect("version") as u32);
    submission.chain_id = body["chain_id"].as_u64().expect("chain") as u32;
    submission.module_hash = digest(&body, "module_hash").expect("module hash");
    submission.abi_version = body["abi_version"].as_u64().expect("abi") as u32;
    submission.class = VerifierClass::parse(body["verifier_class"].as_str().expect("class")).expect("a class");
    submission.input_schema = body["input_schema"].as_str().expect("input schema").to_string();
    submission.output_schema = body["output_schema"].as_str().expect("output schema").to_string();
    submission.limits = Limits {
        fuel: body["fuel"].as_u64().expect("fuel"),
        memory_pages: body["memory_pages"].as_u64().expect("pages") as u32,
        max_input_bytes: body["max_input_bytes"].as_u64().expect("input bound") as u32,
        max_run_ms: body["max_run_ms"].as_u64().expect("run budget"),
    };
    submission.vectors = package_vectors(&body).expect("vectors");
    verifier::validate_submission(&submission).expect("the package is a valid submission");
    assert_eq!(
        hex::encode(verifier::vectors_hash(&submission.vectors)),
        manifest_value()["submission"]["test_vectors_hash"],
        "the commitment an approval re-derives and the one the package publishes"
    );
    assert_eq!(submission.game_id, CHESS_REGISTRY_ID, "the registry identity of chess");
}

/// The module the package names is the module the service executes, under the limits it declares.
#[test]
fn the_package_names_the_module_the_service_runs() {
    assert_eq!(
        hex::encode(verifier::sha3(CHESS_REFEREE)),
        body_value()["module_hash"].as_str().expect("module hash"),
        "the submission names the embedded module"
    );
    let host = RuntimeLimits::default();
    let declared = declared_limits().expect("the shipped limits are declared");
    assert_eq!(declared.fuel, host.fuel_per_run);
    assert_eq!(declared.memory_pages, host.max_memory_pages);
    assert_eq!(declared.max_input_bytes as usize, host.max_payload_bytes);
    assert!(declared.validate().is_ok());
    // Loading is not executing; no vector is run here.
    AdapterModule::compile(CHESS_REFEREE, host).expect("the production runtime accepts the module the package names");
    let chain = body_value()["chain_id"].as_u64().expect("chain") as u32;
    for vector in package_vectors(&body_value()).expect("vectors") {
        let input = vector.input.as_deref().unwrap();
        let expected = vector.expected_output.as_deref().unwrap();
        assert_eq!(input[0], ABI_VERSION, "`{}`", vector.name);
        assert_eq!(expected[0], ABI_VERSION, "`{}`", vector.name);
        assert!(
            input.len() <= declared.max_input_bytes as usize,
            "`{}` fits the input bound this submission declares",
            vector.name
        );
        assert_eq!(
            frame_chain(input).expect("a chain"),
            chain,
            "`{}` names the chain the submission declares",
            vector.name
        );
    }
}

/// The body's fields are the route's fields, in the route's order — the package cannot be silently reshaped.
#[test]
fn the_body_matches_the_routes_own_structs() {
    fn fields(source: &str, name: &str) -> Vec<String> {
        let start = source
            .find(&format!("struct {name} {{"))
            .unwrap_or_else(|| panic!("{name} is declared in api.rs"));
        let block = &source[start..];
        let end = block.find("\n}").expect("the struct ends");
        block[..end]
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                // A field line is `name: Type,`; doc comments, attributes and the closing brace are not.
                if line.starts_with("//") || line.starts_with('#') || !line.ends_with(',') {
                    return None;
                }
                let (name, _) = line.split_once(':')?;
                let name = name.trim();
                let field = !name.is_empty()
                    && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
                field.then(|| name.to_string())
            })
            .collect()
    }
    assert_eq!(keys_at_indent(BODY, 2), fields(API, "VerifierSubmitBody"), "the body's field order");
    // The first vector object sits one level deeper: its keys are the `VerifierVectorBody` fields.
    let vector_fields = fields(API, "VerifierVectorBody");
    let vector: Vec<String> = keys_at_indent(BODY, 6);
    assert_eq!(vector.len(), vector_fields.len() * VECTORS.len(), "every vector publishes the same field set");
    for (index, chunk) in vector.chunks(vector_fields.len()).enumerate() {
        assert_eq!(chunk, vector_fields.as_slice(), "vector {index}'s field order");
    }
}

/// The package does not claim what it cannot support.
#[test]
fn the_package_states_its_provenance_and_claims_no_second_oracle() {
    let manifest = manifest_value();
    let provenance = &manifest["provenance"];
    assert_eq!(provenance["independent_oracles"].as_u64(), Some(1));
    assert_eq!(provenance["independently_verified_as_a_package"], Value::Bool(false));
    assert_eq!(manifest["source"]["expectations_generated_by_running_the_module"], Value::Bool(false));
    let no_oracle = manifest["vectors"]
        .as_array()
        .expect("vectors")
        .iter()
        .filter(|vector| vector["provenance"] == "frame-decoder-only")
        .count();
    assert_eq!(no_oracle, 2, "the two malformed vectors carry no adjudicator");
    // The report an operator reads quotes the package it describes.
    let commitment = manifest["submission"]["test_vectors_hash"].as_str().expect("hash");
    assert!(EVIDENCE.contains(commitment), "the evidence report must quote the package's `test_vectors_hash`");
    assert!(
        EVIDENCE.contains(&format!("{} vectors", VECTORS.len())),
        "the evidence report must state the vector count"
    );
    assert!(
        EVIDENCE.contains(&hex::encode(verifier::sha3(CHESS_REFEREE))),
        "the evidence report must quote the module's registry identity"
    );
}

/// The committed body as the store's own type, read field by field — the route does the same conversion from the
/// request body, so what the registry is asked to accept here is what it will be asked to accept there.
fn submission_from_body(body: &Value) -> Submission {
    fn digest(value: &Value) -> [u8; 32] {
        let bytes = hex::decode(value.as_str().expect("a hex digest")).expect("hex");
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        out
    }
    let integer = |key: &str| body[key].as_u64().unwrap_or_else(|| panic!("{key} is a number"));
    let text = |key: &str| body[key].as_str().unwrap_or_else(|| panic!("{key} is a string")).to_string();
    let vectors = body["test_vectors"]
        .as_array()
        .expect("the body carries vectors")
        .iter()
        .map(|vector| TestVector {
            name: vector["name"].as_str().expect("a name").to_string(),
            input_hash: digest(&vector["input_hash"]),
            expected_output_hash: digest(&vector["expected_output_hash"]),
            input: Some(hex::decode(vector["input"].as_str().expect("input hex")).expect("hex")),
            expected_output: Some(
                hex::decode(vector["expected_output"].as_str().expect("expected hex")).expect("hex"),
            ),
        })
        .collect();
    Submission {
        game_id: text("game_id"),
        chain_id: integer("chain_id") as u32,
        version: integer("version") as u32,
        module_hash: digest(&body["module_hash"]),
        abi_version: integer("abi_version") as u32,
        class: VerifierClass::Replay,
        input_schema: text("input_schema"),
        output_schema: text("output_schema"),
        limits: Limits {
            fuel: integer("fuel"),
            memory_pages: integer("memory_pages") as u32,
            max_input_bytes: integer("max_input_bytes") as u32,
            max_run_ms: integer("max_run_ms"),
        },
        submitted_by: "c".repeat(64),
        vectors,
    }
}

/// The package as the registry sees it: the second version for chess, and a row an operator can approve.
///
/// Two claims, and they are the two the phase turns on. The registry accepts these bytes under version 2 with
/// `result/v2` and all 24 vectors — which is the submission, minus the wallet signature the HTTP route adds on
/// top. And the approval is where the vectors are actually executed: the store runs them against the module
/// before the row changes, so an approval cannot bless a hash nobody ran.
#[test]
fn the_package_is_a_version_two_row_an_operator_can_approve() {
    use crate::games::store::GamesStore;
    use crate::games::verifier::VerifierStatus;

    const OPERATOR: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
    let submission = submission_from_body(&body_value());
    assert_eq!(submission.version, 2, "the package is the second judge, not the first");
    assert_eq!(submission.vectors.len(), VECTORS.len());

    let store = GamesStore::open(std::path::Path::new(":memory:")).expect("an in-memory registry");
    let submitted = store
        .verifier_submit(&submission, 1_766_400_000)
        .expect("the registry accepts the committed package");
    assert_eq!(submitted.status, VerifierStatus::Submitted);
    assert_eq!(submitted.input_schema, "result/v2");
    assert_eq!(submitted.module_hash, verifier::sha3(CHESS_REFEREE));
    assert_eq!(
        submitted.test_vectors_hash,
        verifier::vectors_hash(&submission.vectors),
        "the row commits to the vectors it stored"
    );

    // Nobody approves their own submission, however valid it is.
    assert_eq!(
        store.verifier_approve(
            &submitted.verifier_id,
            CHESS_REFEREE,
            &submission.submitted_by,
            1_766_400_100
        ),
        Err(verifier::VerifierError::SelfApproval)
    );

    // An operator does, and that call is where the 24 vectors run on the exact bytes being approved.
    let approved = store
        .verifier_approve(&submitted.verifier_id, CHESS_REFEREE, OPERATOR, 1_766_400_100)
        .expect("approval executes the vectors and records the row");
    assert_eq!(approved.status, VerifierStatus::Approved);
    assert_eq!(approved.approved_by.as_deref(), Some(OPERATOR));
    assert_eq!(approved.version, 2);
    let authorised = store
        .approved_verifier_for(CHESS_REGISTRY_ID)
        .expect("the lookup answers")
        .expect("an approved row authorises the game");
    assert_eq!(authorised.verifier_id, submitted.verifier_id);
}

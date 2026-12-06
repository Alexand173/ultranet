//! The P3.2 submission package, checked against the tree it was generated from.
//!
//! The generator (`scripts/p32-chess-package.py`) renders the package from `src/games/chess_vectors.rs`. These
//! tests are the other implementation: they rebuild the same bytes in Rust, so a package that drifted from the
//! vectors — or a vectors file edited after the package was built — fails here rather than in an operator's
//! submission. Nothing in this module executes the module for the purpose of deciding what it should answer;
//! `AdapterModule::compile` loads it under the host's limits and is never asked to run.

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

fn manifest() -> Value {
    serde_json::from_str(MANIFEST).expect("the manifest is JSON")
}

fn body() -> Value {
    serde_json::from_str(BODY).expect("the submission body is JSON")
}

fn hex_bytes(value: &Value, field: &str) -> Vec<u8> {
    hex::decode(value[field].as_str().expect("a hex field")).expect("valid hex")
}

fn hash(value: &Value, field: &str) -> [u8; 32] {
    hex_bytes(value, field).try_into().expect("a 32-byte digest")
}

fn limits() -> Limits {
    let manifest = manifest();
    let submission = &manifest["submission"];
    Limits {
        fuel: submission["fuel"].as_u64().expect("fuel"),
        memory_pages: submission["memory_pages"].as_u64().expect("memory pages") as u32,
        max_input_bytes: submission["max_input_bytes"].as_u64().expect("input bytes") as u32,
        max_run_ms: submission["max_run_ms"].as_u64().expect("run ms"),
    }
}

/// The vectors as the package lists them, in the package's order.
fn package_vectors() -> Vec<TestVector> {
    body()["test_vectors"]
        .as_array()
        .expect("an array of vectors")
        .iter()
        .map(|vector| TestVector {
            name: vector["name"].as_str().expect("a name").to_string(),
            input_hash: hash(vector, "input_hash"),
            expected_output_hash: hash(vector, "expected_output_hash"),
            input: Some(hex_bytes(vector, "input")),
            expected_output: Some(hex_bytes(vector, "expected_output")),
        })
        .collect()
}

/// The canonical body text: `api::VerifierSubmitBody`'s fields, in its order, two-space indent, LF.
///
/// Written out by hand rather than serialised, because the point is to compare two independent renderings of
/// the same submission byte for byte. A serialiser shared with the generator would compare it with itself.
fn canonical_body(vectors: &[TestVector], module_hash: &[u8; 32]) -> String {
    fn string(value: &str) -> String {
        assert!(
            !value.chars().any(|c| c == '"' || c == '\\' || (c as u32) < 0x20),
            "a field the canonical writer does not escape: {value:?}"
        );
        format!("\"{value}\"")
    }
    let mut text = String::new();
    text.push_str("{\n");
    text.push_str(&format!("  \"game_id\": {},\n", string(CHESS_REGISTRY_ID)));
    text.push_str(&format!("  \"chain_id\": {},\n", manifest()["submission"]["chain_id"]));
    text.push_str(&format!("  \"version\": {},\n", manifest()["submission"]["version"]));
    text.push_str(&format!("  \"module_hash\": {},\n", string(&hex::encode(module_hash))));
    text.push_str(&format!("  \"abi_version\": {},\n", ABI_VERSION));
    text.push_str(&format!(
        "  \"verifier_class\": {},\n",
        string(manifest()["submission"]["verifier_class"].as_str().expect("a class"))
    ));
    text.push_str(&format!(
        "  \"input_schema\": {},\n",
        string(manifest()["submission"]["input_schema"].as_str().expect("a schema"))
    ));
    text.push_str(&format!(
        "  \"output_schema\": {},\n",
        string(manifest()["submission"]["output_schema"].as_str().expect("a schema"))
    ));
    text.push_str(&format!("  \"fuel\": {},\n", limits().fuel));
    text.push_str(&format!("  \"memory_pages\": {},\n", limits().memory_pages));
    text.push_str(&format!("  \"max_input_bytes\": {},\n", limits().max_input_bytes));
    text.push_str(&format!("  \"max_run_ms\": {},\n", limits().max_run_ms));
    text.push_str("  \"test_vectors\": [\n");
    for (index, vector) in vectors.iter().enumerate() {
        text.push_str("    {\n");
        text.push_str(&format!("      \"name\": {},\n", string(&vector.name)));
        text.push_str(&format!(
            "      \"input_hash\": {},\n",
            string(&hex::encode(vector.input_hash))
        ));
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

/// The tree's vectors, in the order the registry requires: ascending name.
fn sorted_vectors() -> Vec<TestVector> {
    // Built from the vector file itself, not from the package.
    let mut out: Vec<TestVector> = VECTORS
        .iter()
        .map(|vector| TestVector {
            name: vector.name.to_string(),
            input_hash: verifier::sha3(&hex::decode(vector.input).expect("hex")),
            expected_output_hash: verifier::sha3(&hex::decode(vector.expected_output).expect("hex")),
            input: Some(hex::decode(vector.input).expect("hex")),
            expected_output: Some(hex::decode(vector.expected_output).expect("hex")),
        })
        .collect();
    out.sort_by(|left, right| left.name.cmp(&right.name));
    out
}

/// The package is what this tree generates: rebuilt here from the vectors, byte for byte.
#[test]
fn the_committed_body_is_what_the_tree_generates() {
    assert!(!VECTORS.is_empty(), "the vector file is generated; run scripts/chess-vectors.py");
    let rebuilt = canonical_body(&sorted_vectors(), &verifier::sha3(CHESS_REFEREE));
    assert_eq!(
        rebuilt, BODY,
        "the committed package is not what this tree generates: run scripts/p32-chess-package.py"
    );
}

/// The package's vectors are the tree's, in the one order an approval can re-derive.
#[test]
fn the_package_lists_every_vector_once_in_ascending_name_order() {
    let vectors = package_vectors();
    assert_eq!(vectors.len(), VECTORS.len(), "every vector is published");
    let names: Vec<&str> = vectors.iter().map(|vector| vector.name.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted, "ascending name order, as `validate_submission` requires");
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "no vector is published twice");
    // And each is the tree's own bytes: a vector edited in the file and not in the package fails here.
    for vector in &vectors {
        let source = VECTORS
            .iter()
            .find(|candidate| candidate.name == vector.name)
            .expect("the package publishes a vector the tree does not have");
        assert_eq!(hex::encode(vector.input.as_deref().unwrap()), source.input, "`{}`", vector.name);
        assert_eq!(
            hex::encode(vector.expected_output.as_deref().unwrap()),
            source.expected_output,
            "`{}`",
            vector.name
        );
        assert_eq!(vector.expected_output.as_deref().unwrap().len(), OUTPUT_BYTES);
    }
    // The manifest's audit view names the same set.
    let manifest = manifest();
    let listed = manifest["vectors"].as_array().expect("vectors");
    assert_eq!(listed.len(), vectors.len());
    for (entry, vector) in listed.iter().zip(&vectors) {
        assert_eq!(entry["id"], vector.name, "the stable id is the name the registry stores");
        assert_eq!(entry["name"], vector.name);
    }
}

/// The body is a submission the registry's own validator accepts — the same code `POST /verifiers` runs.
#[test]
fn the_package_is_a_submission_the_registry_accepts() {
    let vectors = package_vectors();
    let submission = Submission {
        game_id: body()["game_id"].as_str().expect("game id").to_string(),
        chain_id: body()["chain_id"].as_u64().expect("chain") as u32,
        version: body()["version"].as_u64().expect("version") as u32,
        module_hash: hash(&body(), "module_hash"),
        abi_version: body()["abi_version"].as_u64().expect("abi") as u32,
        class: VerifierClass::parse(body()["verifier_class"].as_str().expect("class"))
            .expect("a class the registry parses"),
        input_schema: body()["input_schema"].as_str().expect("input schema").to_string(),
        output_schema: body()["output_schema"].as_str().expect("output schema").to_string(),
        limits: limits(),
        // The route fills this from the signature; the validator only requires its shape.
        submitted_by: "a".repeat(64),
        vectors,
    };
    verifier::validate_submission(&submission).expect("the package is a valid submission");
    // The commitment an approval re-derives from the stored vectors is the one the manifest records.
    let commitment = hex::encode(verifier::vectors_hash(&submission.vectors));
    assert_eq!(commitment, manifest()["submission"]["test_vectors_hash"], "test_vectors_hash");
    assert_eq!(submission.game_id, CHESS_REGISTRY_ID, "the registry identity of chess");
}

/// The module the package names is the module the running service executes, under the declared limits.
#[test]
fn the_package_names_the_module_the_service_runs() {
    let manifest = manifest();
    let wasm = &manifest["wasm"];
    assert_eq!(wasm["size"].as_u64().expect("size"), CHESS_REFEREE.len() as u64);
    assert_eq!(
        wasm["sha3_256"].as_str().expect("sha3"),
        hex::encode(verifier::sha3(CHESS_REFEREE)),
        "the registry identity of the module"
    );
    assert_eq!(
        body()["module_hash"].as_str().expect("module hash"),
        wasm["sha3_256"].as_str().expect("sha3"),
        "the submission names the same bytes as the manifest"
    );
    // The declared limits are the host's own ceilings, not numbers a submitter chose to be generous with.
    let host = RuntimeLimits::default();
    let declared = limits();
    assert_eq!(declared.fuel, host.fuel_per_run);
    assert_eq!(declared.memory_pages, host.max_memory_pages);
    assert_eq!(declared.max_input_bytes as usize, host.max_payload_bytes);
    assert!(declared.validate().is_ok());
    // And the host loads it under exactly those limits: a declaration it would refuse is a package nobody
    // could approve. Loading is not executing; no vector is run here.
    AdapterModule::compile(CHESS_REFEREE, host)
        .expect("the production runtime accepts the module the package names");
    // Every published frame is an ABI frame the runner accepts, and every verdict is a refusal or a
    // verdict of the declared length and ABI byte.
    for vector in package_vectors() {
        let input = vector.input.as_deref().unwrap();
        let expected = vector.expected_output.as_deref().unwrap();
        assert_eq!(input[0], ABI_VERSION, "`{}`", vector.name);
        assert_eq!(expected[0], ABI_VERSION, "`{}`", vector.name);
        assert!(
            input.len() <= declared.max_input_bytes as usize,
            "`{}` fits the input bound this submission declares",
            vector.name
        );
    }
}

/// The keys of the committed body at one indentation level, in the order the file writes them.
///
/// Read from the text rather than from a parsed value: `serde_json`'s default map sorts keys, so a parse would
/// report an order the file does not have and could not prove anything about what a signer reads.
fn keys_at_indent(text: &str, indent: usize) -> Vec<String> {
    let prefix = " ".repeat(indent);
    text.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix(&prefix)?;
            // A key line is `"name": …`; a nested object or array element starts with a brace or a space.
            let rest = rest.strip_prefix('"')?;
            let (name, _) = rest.split_once('"')?;
            Some(name.to_string())
        })
        .collect()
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
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
                field.then(|| name.to_string())
            })
            .collect()
    }
    assert_eq!(
        keys_at_indent(BODY, 2),
        fields(API, "VerifierSubmitBody"),
        "the body's field order"
    );
    // The first vector object sits one level deeper: its keys are the `VerifierVectorBody` fields.
    let vector: Vec<String> = keys_at_indent(BODY, 6);
    assert_eq!(
        vector.len(),
        fields(API, "VerifierVectorBody").len() * VECTORS.len(),
        "every vector publishes the same field set"
    );
    for (index, chunk) in vector.chunks(fields(API, "VerifierVectorBody").len()).enumerate() {
        assert_eq!(
            chunk,
            fields(API, "VerifierVectorBody").as_slice(),
            "vector {index}'s field order"
        );
    }
}

/// The canonical digest the package documents is the digest the service checks a signature against.
#[test]
fn the_documented_signing_digest_is_the_services_own() {
    let manifest = manifest();
    let submission = &manifest["submission"];
    let example = &submission["submit_digest_example"];
    let nonce = example["nonce"].as_str().expect("a nonce").to_string();
    let timestamp = example["timestamp"].as_u64().expect("a timestamp");
    let commitment = hash(submission, "test_vectors_hash");
    let fields = SignedSubmission {
        action: ACTION_SUBMIT,
        game_id: submission["game_id"].as_str().expect("game id"),
        chain_id: submission["chain_id"].as_u64().expect("chain") as u32,
        version: submission["version"].as_u64().expect("version") as u32,
        module_hash: &hash(submission, "module_hash"),
        abi_version: submission["abi_version"].as_u64().expect("abi") as u32,
        class: VerifierClass::parse(submission["verifier_class"].as_str().expect("class")).expect("a class"),
        input_schema: submission["input_schema"].as_str().expect("input schema"),
        output_schema: submission["output_schema"].as_str().expect("output schema"),
        limits: limits(),
        test_vectors_hash: &commitment,
        nonce: &nonce,
        timestamp,
    };
    assert_eq!(
        hex::encode(verifier::submit_digest(&fields)),
        example["digest"].as_str().expect("a digest"),
        "the generator's canonical encoding agrees with `verifier::submit_digest`"
    );
}

/// The package does not claim what it cannot support.
#[test]
fn the_package_states_its_provenance_and_claims_no_second_oracle() {
    let manifest = manifest();
    let provenance = &manifest["provenance"];
    assert_eq!(provenance["independent_oracles"].as_u64(), Some(1));
    assert_eq!(provenance["independently_verified_as_a_package"], Value::Bool(false));
    assert_eq!(
        manifest["source"]["expectations_generated_by_running_the_module"],
        Value::Bool(false)
    );
    let no_oracle: Vec<&Value> = manifest["vectors"]
        .as_array()
        .expect("vectors")
        .iter()
        .filter(|vector| vector["provenance"] == "frame-decoder-only")
        .collect();
    assert_eq!(no_oracle.len(), 2, "the two malformed vectors carry no adjudicator");
    // The report an operator reads quotes the package it describes.
    let commitment = manifest["submission"]["test_vectors_hash"].as_str().expect("hash");
    assert!(
        EVIDENCE.contains(commitment),
        "the evidence report must quote the package's `test_vectors_hash`"
    );
    assert!(
        EVIDENCE.contains(&format!("{} vectors", VECTORS.len())),
        "the evidence report must state the vector count"
    );
    assert!(
        EVIDENCE.contains(&hex::encode(verifier::sha3(CHESS_REFEREE))),
        "the evidence report must quote the module's registry identity"
    );
}

#!/usr/bin/env python3
"""p32-chess-package.py — build the P3.2 chess verifier submission package.

The package is everything `POST /api/games/verifiers` needs, except the four fields only a wallet can
supply: `nonce`, `timestamp`, `public_key` and `signature`. It is built from `src/games/chess_vectors.rs`
and nothing else.

Two rules decide the shape of this script.

**It never runs the module.** An expectation measured from the module under test proves only that the
module agrees with itself. Every byte in this package is copied from the generated vector file, whose
expectations came from `python-chess` (`scripts/chess-vectors.py`). The module is not imported, compiled,
instantiated or executed anywhere below — there is no wasm runtime in this file at all.

**It is a pure function of the tree.** Two runs on the same commit produce byte-identical output, so the
committed package can be regenerated and compared. Nothing here reads a clock, a hostname, an environment
variable or a random number, and the provenance wording is a fixed classification rather than a measurement
of whatever happened to be installed.

Outputs, both rewritten on every run:

    deploy/games-gate2/p3-2/submission-body.json   the exact request body (minus the wallet's four fields)
    deploy/games-gate2/p3-2/manifest.json          the audit view: per-vector ids, bytes, hashes, provenance

Usage
    python3 scripts/p32-chess-package.py                 # build the package
    python3 scripts/p32-chess-package.py --check         # fail if the committed package is stale
    python3 scripts/p32-chess-package.py --digest NONCE TIMESTAMP
                                                         # print the digest an owner signs, for a live nonce

The `--digest` mode exists so a signer does not have to re-implement the canonical encoding, which is where
a submission package usually goes wrong: `verifier::submit_digest` is 14 length-prefixed fields and getting
one width or one order wrong produces a signature the service refuses with no clue why.
"""

import hashlib
import json
import pathlib
import re
import struct
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
VECTORS = ROOT / "src" / "games" / "chess_vectors.rs"
IDENTITY = ROOT / "src" / "games" / "identity.rs"
MODULE = ROOT / "src" / "games" / "adapters" / "chess-referee.wasm"
OUTPUT_DIR = ROOT / "deploy" / "games-gate2" / "p3-2"
BODY_OUT = OUTPUT_DIR / "submission-body.json"
MANIFEST_OUT = OUTPUT_DIR / "manifest.json"

# --- what is being submitted ---------------------------------------------------------------------

# `verifier::CLASS_REPLAY` — the referee replays the initial state and the ordered actions.
VERIFIER_CLASS = "replay"
# The version this package registers. Version 1 is the referee that shipped first and is already approved, and
# the registry refuses a second row under a version it holds, so the second judge for the same game is the next
# version. A bump here and in `p3_2_package::declared_version` is one change, made on purpose.
VERSION = 2
# `adapter::ABI_VERSION`. Every frame in the vector file begins with this byte; asserted below.
ABI_VERSION = 1
# `adapter::OUTPUT_BYTES` — the ABI's fixed verdict length.
OUTPUT_BYTES = 38

# The schema names the shipped referee is described by, the same pair the in-tree verifier row uses in
# `adapters.rs::tests::verifier_row`. They are names, not documents; the documents are
# `docs/ULTRACHESS_REFEREE_SPEC_V2.md` and the referee's own source. `result/v1` still exists and is still what
# the first referee was approved for; the payload this one reads is the version that can name a ruleset.
INPUT_SCHEMA = "result/v2"
OUTPUT_SCHEMA = "judgement/v1"

# `adapter::RuntimeLimits::default()`, which is what the approval run and the result hook both apply:
# fuel 5 000 000, 16 memory pages, 4 096 payload bytes. `max_run_ms` has no runtime default — the in-tree
# row names 2 000 ms, and `Limits::validate` allows 1..=10 000.
FUEL = 5_000_000
MEMORY_PAGES = 16
MAX_INPUT_BYTES = 4_096
MAX_RUN_MS = 2_000

# `verifier::MAX_TEST_VECTORS`, `verifier::MAX_VECTOR_BYTES`, `verifier::MAX_SCHEMA_CHARS` (which also
# bounds a vector name).
MAX_TEST_VECTORS = 64
MAX_VECTOR_BYTES = 1024 * 1024
MAX_NAME_CHARS = 64

# The example nonce and timestamp carried in the manifest so the canonical encoding can be checked against
# `verifier::submit_digest` without a live submission. A real submission replaces both; the example
# timestamp is 0 and would be refused by the five-minute freshness window, which is why it is an example.
EXAMPLE_NONCE = "00000000000000000000000000000000"
EXAMPLE_TIMESTAMP = 0

# Which reference decided each vector's expectation, by vector family. This is a fixed classification of the
# generator's scenarios (`scripts/chess-vectors.py`), not something measured here:
#
# * `chess-oracle` — `scenario()`: python-chess decided the outcome. For the two `illegal/*` vectors it
#   decided legality itself, by refusing a move outside `board.legal_moves`.
# * `anti-spec` — the five `anti/*` vectors: no third-party engine implements losing chess, so their
#   expectation comes from the rules of `docs/ULTRACHESS_REFEREE_SPEC_V2.md` §5 implemented in the generator
#   (`anti_adjudicate`). That is independent code, not an independent engine: it follows the same document the
#   Rust referee follows, so a misreading of §5 shared by both would pass.
# * `frame-decoder-only` — the two `malformed/*` vectors are built by hand in the generator and never reach
#   an adjudicator: their expectation is the spec's refusal for a frame that is not well formed, computed
#   by the generator's own encoder. There is no independent oracle behind them.
PROVENANCE = {
    "chess-oracle": {
        "decided_by": "python-chess 1.11.2, via scripts/chess-vectors.py",
        "independent_of_the_module": True,
        "independent_of_the_encoder": False,
        "note": (
            "the outcome comes from a rules engine the referee is not; the 38 encoded bytes (score, digest) "
            "come from the generator's encoder, written from docs/ULTRACHESS_REFEREE_SPEC_V1.md. One "
            "independent implementation stands behind it, not two"
        ),
    },
    "anti-spec": {
        "decided_by": "scripts/chess-vectors.py (`anti_adjudicate`), from docs/ULTRACHESS_REFEREE_SPEC_V2.md §5",
        "independent_of_the_module": True,
        "independent_of_the_encoder": False,
        "note": (
            "no third-party engine implements losing chess, so the verdict comes from the spec's rules "
            "re-implemented in the generator; it is independent of the referee and of its encoder, but not of "
            "the document both follow, so a shared misreading of §5 would not be caught here"
        ),
    },
    "frame-decoder-only": {
        "decided_by": "scripts/chess-vectors.py, from docs/ULTRACHESS_REFEREE_SPEC_V2.md §2",
        "independent_of_the_module": False,
        "independent_of_the_encoder": False,
        "note": (
            "no adjudicator is involved: the vector asserts that a frame the spec calls malformed is "
            "refused, and both the refusal and its digest are computed by the generator"
        ),
    },
}
FRAME_DECODER_ONLY = {"malformed/trailing-byte", "malformed/missing-promotion"}


def provenance_of(name: str) -> str:
    """Which reference decided this vector's expectation, by family rather than by guesswork."""
    if name in FRAME_DECODER_ONLY:
        return "frame-decoder-only"
    if name.startswith("anti/"):
        return "anti-spec"
    return "chess-oracle"

OUTCOME_NAMES = {0: "invalid", 1: "win", 2: "loss", 3: "tie", 4: "cancelled"}


def sha3(data: bytes) -> bytes:
    return hashlib.sha3_256(data).digest()


def sha256(data: bytes) -> bytes:
    return hashlib.sha256(data).digest()


# --- reading what the tree says -----------------------------------------------------------------


def parse_vectors() -> list[dict]:
    """The vectors, as the generated Rust file states them. No expectation is recomputed."""
    text = VECTORS.read_text()
    blocks = re.findall(r"    Vector \{(.*?)\n    \},", text, re.S)
    if not blocks:
        raise SystemExit(f"{VECTORS}: no `Vector {{ … }}` entries found")
    vectors = []
    for block in blocks:
        field = lambda name: re.search(rf'\b{name}: "(.*?)",', block)
        number = lambda name: re.search(rf"\b{name}: (\d+),", block)
        name, note = field("name"), field("note")
        outcome = number("outcome")
        parts = {
            "name": name.group(1) if name else None,
            "note": note.group(1) if note else "",
            "outcome": int(outcome.group(1)) if outcome else None,
            "input": bytes.fromhex(field("input").group(1)),
            "expected_output": bytes.fromhex(field("expected_output").group(1)),
            "input_hash": field("input_hash").group(1),
            "expected_output_hash": field("expected_output_hash").group(1),
        }
        if parts["name"] is None or parts["outcome"] is None:
            raise SystemExit(f"a vector block has no name or outcome:\n{block}")
        # The file's own hashes are the commitment's input, so they are checked before anything is built:
        # a vector edited out of band must fail here rather than travel into a package an operator signs.
        for byte_field, hash_field in (("input", "input_hash"), ("expected_output", "expected_output_hash")):
            computed = sha3(parts[byte_field]).hex()
            if computed != parts[hash_field]:
                raise SystemExit(
                    f"`{parts['name']}`: {byte_field} hashes to {computed}, not the file's {parts[hash_field]}"
                )
        vectors.append(parts)
    return vectors


def chess_registry_id() -> str:
    """`identity::CHESS_REGISTRY_ID`, read from the source so the package cannot name a stale id."""
    match = re.search(r'CHESS_REGISTRY_ID: &str = "([0-9a-f]{32})";', IDENTITY.read_text())
    if not match:
        raise SystemExit("identity.rs: CHESS_REGISTRY_ID not found")
    return match.group(1)


def chain_id_from_frames(vectors: list[dict]) -> int:
    """The chain every frame names, so the submission's `chain_id` is the vectors' own rather than a guess.

    The payload is `version(1) game(1) chain(u32le) day(u32le) …` and the frame prefixes 1 + 32 + 4 bytes, so
    the chain sits at frame offset 39.
    """
    chains = set()
    for vector in vectors:
        frame = vector["input"]
        if len(frame) < 45:
            raise SystemExit(f"`{vector['name']}`: a frame of {len(frame)} bytes cannot carry a payload")
        chains.add(struct.unpack_from("<I", frame, 39)[0])
    if len(chains) != 1:
        raise SystemExit(f"the vectors name more than one chain: {sorted(chains)}")
    return chains.pop()


# --- the commitment and the signed digest --------------------------------------------------------


def vectors_hash(vectors: list[dict]) -> bytes:
    """`verifier::vectors_hash`, byte for byte.

    SHA3-256 over the domain separator, then per vector in the order given:
    `u32le(len(name)) ‖ name ‖ sha3(input) ‖ sha3(expected_output)`.
    """
    hasher = hashlib.sha3_256()
    hasher.update(b"UltraNet/verifier-vectors/v1")
    for vector in vectors:
        name = vector["name"].encode()
        hasher.update(struct.pack("<I", len(name)))
        hasher.update(name)
        hasher.update(sha3(vector["input"]))
        hasher.update(sha3(vector["expected_output"]))
    return hasher.digest()


def submit_digest(fields: dict, nonce: str, timestamp: int) -> bytes:
    """`verifier::submit_digest`, in the documented order. One width per integer, one order, no JSON."""
    hasher = hashlib.sha3_256()

    def text(value: str) -> None:
        raw = value.encode()
        hasher.update(struct.pack("<I", len(raw)))
        hasher.update(raw)

    hasher.update(b"UltraNet/verifier-admin/v1")
    text("submit")
    text(fields["game_id"])
    hasher.update(struct.pack("<I", fields["chain_id"]))
    hasher.update(struct.pack("<I", fields["version"]))
    hasher.update(bytes.fromhex(fields["module_hash"]))
    hasher.update(struct.pack("<I", fields["abi_version"]))
    text(fields["verifier_class"])
    text(fields["input_schema"])
    text(fields["output_schema"])
    hasher.update(struct.pack("<Q", fields["fuel"]))
    hasher.update(struct.pack("<I", fields["memory_pages"]))
    hasher.update(struct.pack("<I", fields["max_input_bytes"]))
    hasher.update(struct.pack("<Q", fields["max_run_ms"]))
    hasher.update(bytes.fromhex(fields["test_vectors_hash"]))
    text(nonce)
    hasher.update(struct.pack("<Q", timestamp))
    return hasher.digest()


# --- the package ----------------------------------------------------------------------------------


def build() -> tuple[dict, dict]:
    vectors = parse_vectors()
    if len(vectors) > MAX_TEST_VECTORS:
        raise SystemExit(f"{len(vectors)} vectors; the registry accepts at most {MAX_TEST_VECTORS}")

    # The registry requires ascending name order: the commitment is over the order given, and the stored
    # rows read back in name order, so an approval can only re-derive a commitment computed this way.
    ordered = sorted(vectors, key=lambda vector: vector["name"])
    names = [vector["name"] for vector in ordered]
    if len(set(names)) != len(names):
        raise SystemExit("two vectors share a name")
    for vector in ordered:
        name = vector["name"]
        if len(name) > MAX_NAME_CHARS:
            raise SystemExit(f"`{name}`: a vector name is at most {MAX_NAME_CHARS} characters")
        if not re.fullmatch(r"[a-z0-9._/-]+", name):
            raise SystemExit(f"`{name}`: a vector name may only hold lowercase letters, digits, '.', '-', '_', '/'")
        if vector["outcome"] not in OUTCOME_NAMES:
            raise SystemExit(f"`{name}`: outcome {vector['outcome']} is not in the ABI")
        if vector["input"][0] != ABI_VERSION:
            raise SystemExit(f"`{name}`: the frame's ABI byte is {vector['input'][0]}, not {ABI_VERSION}")
        if len(vector["expected_output"]) != OUTPUT_BYTES:
            raise SystemExit(f"`{name}`: {len(vector['expected_output'])} expected bytes, not {OUTPUT_BYTES}")
        if vector["expected_output"][0] != ABI_VERSION:
            raise SystemExit(f"`{name}`: the verdict's ABI byte is not {ABI_VERSION}")
        if vector["expected_output"][1] != vector["outcome"]:
            raise SystemExit(f"`{name}`: the verdict's outcome byte is not the vector's outcome")

    module = MODULE.read_bytes()
    commitment = vectors_hash(ordered)
    total_vector_bytes = sum(len(v["input"]) + len(v["expected_output"]) for v in ordered)
    if total_vector_bytes > MAX_VECTOR_BYTES:
        raise SystemExit(f"{total_vector_bytes} vector bytes; the registry accepts at most {MAX_VECTOR_BYTES}")

    fields = {
        "game_id": chess_registry_id(),
        "chain_id": chain_id_from_frames(ordered),
        "version": VERSION,
        "module_hash": sha3(module).hex(),
        "abi_version": ABI_VERSION,
        "verifier_class": VERIFIER_CLASS,
        "input_schema": INPUT_SCHEMA,
        "output_schema": OUTPUT_SCHEMA,
        "fuel": FUEL,
        "memory_pages": MEMORY_PAGES,
        "max_input_bytes": MAX_INPUT_BYTES,
        "max_run_ms": MAX_RUN_MS,
    }

    # The request body, in `api::VerifierSubmitBody`'s field order — which is also the order below, so a
    # reader comparing the two does not have to reorder anything.
    body = {
        "game_id": fields["game_id"],
        "chain_id": fields["chain_id"],
        "version": fields["version"],
        "module_hash": fields["module_hash"],
        "abi_version": fields["abi_version"],
        "verifier_class": fields["verifier_class"],
        "input_schema": fields["input_schema"],
        "output_schema": fields["output_schema"],
        "fuel": fields["fuel"],
        "memory_pages": fields["memory_pages"],
        "max_input_bytes": fields["max_input_bytes"],
        "max_run_ms": fields["max_run_ms"],
        "test_vectors": [
            {
                "name": vector["name"],
                "input_hash": vector["input_hash"],
                "expected_output_hash": vector["expected_output_hash"],
                "input": vector["input"].hex(),
                "expected_output": vector["expected_output"].hex(),
            }
            for vector in ordered
        ],
        # Filled at signing time. They are not part of `test_vectors_hash`, so inserting them cannot change
        # what an approval later re-derives.
        "nonce": "",
        "timestamp": 0,
        "public_key": "",
        "signature": "",
    }
    body_text = json.dumps(body, indent=2, ensure_ascii=False) + "\n"

    example_digest = submit_digest({**fields, "test_vectors_hash": commitment.hex()}, EXAMPLE_NONCE, EXAMPLE_TIMESTAMP)

    manifest = {
        "package": "UltraNet P3.2 — chess verifier submission package",
        "format": "UltraNet/p3-2-vector-package/v1",
        "generated_by": "scripts/p32-chess-package.py",
        "source": {
            "vectors": "src/games/chess_vectors.rs (generated by scripts/chess-vectors.py)",
            "module": "src/games/adapters/chess-referee.wasm",
            "registry_identity": "src/games/identity.rs CHESS_REGISTRY_ID",
            "expectations_generated_by_running_the_module": False,
        },
        "wasm": {
            "path": "src/games/adapters/chess-referee.wasm",
            "size": len(module),
            "sha256": sha256(module).hex(),
            "sha3_256": fields["module_hash"],
            "sha3_256_is": "the registry's module identity — `verifier_approve` compares sha3 of the bytes "
                           "with the submitted `module_hash`",
            "sha256_is": "the file checksum; two different digests of the same bytes, not two versions",
            "embedded_in_the_service_binary": True,
            "embedded_as": "adapters::CHESS_REFEREE (include_bytes!), so the bytes an approval names are the "
                           "bytes the running service executes",
        },
        "abi": {
            "version": ABI_VERSION,
            "input_frame": "u8(abi=1) ‖ player[32] ‖ u32le(payload.len()) ‖ payload",
            "output_bytes": OUTPUT_BYTES,
            "output_layout": "u8(abi) ‖ u8(outcome) ‖ u32le(score) ‖ digest[32]",
            "outcomes": {str(code): name for code, name in sorted(OUTCOME_NAMES.items())},
            "refusal_digest": "sha3(\"UltraChess/refused/v1\" ‖ input_frame)",
            "verdict_digest": "sha3(\"UltraChess/result/v1\" ‖ input_frame ‖ outcome ‖ u32le(score))",
        },
        "submission": {
            **fields,
            "test_vectors_hash": commitment.hex(),
            "test_vectors_hash_encoding": (
                "SHA3-256 over \"UltraNet/verifier-vectors/v1\", then per vector in the order below: "
                "u32le(len(name)) ‖ name ‖ sha3(input) ‖ sha3(expected_output)"
            ),
            "ordering": "ascending name order (ASCII byte order), which `validate_submission` requires",
            "vector_count": len(ordered),
            "vector_bytes": total_vector_bytes,
            "limits_are": (
                "the three the host enforces are its own default ceilings (fuel, memory pages, payload "
                "bytes); max_run_ms is the in-tree row's value, because the host enforces no wall-clock "
                "limit. Declared so an approval states what it approved"
            ),
            "body": {
                "path": "deploy/games-gate2/p3-2/submission-body.json",
                "bytes": len(body_text.encode()),
                "sha256": sha256(body_text.encode()).hex(),
                "sha3_256": sha3(body_text.encode()).hex(),
                "canonical_encoding": "UTF-8, 2-space indent, keys in api::VerifierSubmitBody order, LF, one "
                                      "trailing newline — byte-identical on every run",
                "wallet_fields_left_empty": ["nonce", "timestamp", "public_key", "signature"],
            },
            "submit_digest_example": {
                "domain": "UltraNet/verifier-admin/v1",
                "nonce": EXAMPLE_NONCE,
                "timestamp": EXAMPLE_TIMESTAMP,
                "digest": example_digest.hex(),
                "note": "an example, not a valid submission: the service refuses a timestamp more than 300 s "
                        "from its clock. `--digest NONCE TIMESTAMP` prints the digest for a live nonce",
            },
        },
        "provenance": {
            "reference": "python-chess 1.11.2",
            "recorded_in": "src/games/chess_vectors.rs (REFERENCE) and scripts/chess-vectors.py",
            "re_derivable": "python3 scripts/chess-vectors.py --check",
            "independent_oracles": 1,
            "independently_verified_as_a_package": False,
            "why_not": (
                "one independent rules engine stands behind the classic and random vectors and it is the same "
                "engine that produced them; no third-party engine implements losing chess, so the five anti "
                "vectors are decided by the spec implemented in the generator rather than by an oracle, and the "
                "encoder that turns a verdict into 38 bytes exists once. The two malformed vectors have no "
                "adjudicator at all. This package reproduces that provenance, it does not add a second opinion"
            ),
            "classes": PROVENANCE,
        },
        "vectors": [
            {
                "id": vector["name"],
                "index": index,
                "name": vector["name"],
                "note": vector["note"],
                "outcome": vector["outcome"],
                "outcome_name": OUTCOME_NAMES[vector["outcome"]],
                "input": {
                    "hex": vector["input"].hex(),
                    "bytes": len(vector["input"]),
                    "sha256": sha256(vector["input"]).hex(),
                    "sha3_256": vector["input_hash"],
                },
                "expected_output": {
                    "hex": vector["expected_output"].hex(),
                    "bytes": len(vector["expected_output"]),
                    "sha256": sha256(vector["expected_output"]).hex(),
                    "sha3_256": vector["expected_output_hash"],
                },
                "provenance": provenance_of(vector["name"]),
            }
            for index, vector in enumerate(ordered, start=1)
        ],
    }
    manifest_text = json.dumps(manifest, indent=2, ensure_ascii=False) + "\n"
    return body_text, manifest_text


def main() -> int:
    body_text, manifest_text = build()
    if "--check" in sys.argv:
        stale = []
        for path, expected in ((BODY_OUT, body_text), (MANIFEST_OUT, manifest_text)):
            current = path.read_text() if path.exists() else ""
            if current != expected:
                stale.append(path.relative_to(ROOT))
        if stale:
            print(
                "the committed package is stale: "
                + ", ".join(str(path) for path in stale)
                + " — run python3 scripts/p32-chess-package.py",
                file=sys.stderr,
            )
            return 1
        print("the committed package matches the generator")
        return 0
    if "--digest" in sys.argv:
        index = sys.argv.index("--digest")
        try:
            nonce, timestamp = sys.argv[index + 1], int(sys.argv[index + 2])
        except (IndexError, ValueError):
            raise SystemExit("--digest needs a nonce and a timestamp: --digest NONCE TIMESTAMP")
        manifest = json.loads(manifest_text)
        submission = manifest["submission"]
        print(submit_digest(submission, nonce, timestamp).hex())
        return 0
    OUTPUT_DIR.mkdir(parents=True, exist_ok=True)
    BODY_OUT.write_text(body_text)
    MANIFEST_OUT.write_text(manifest_text)
    manifest = json.loads(manifest_text)
    submission = manifest["submission"]
    print(f"wrote {BODY_OUT.relative_to(ROOT)}: {submission['body']['bytes']} bytes, "
          f"sha256 {submission['body']['sha256']}")
    print(f"wrote {MANIFEST_OUT.relative_to(ROOT)}: {submission['vector_count']} vectors")
    print(f"  module    {manifest['wasm']['size']} bytes  sha256 {manifest['wasm']['sha256']}")
    print(f"            sha3 {manifest['wasm']['sha3_256']}")
    print(f"  vectors   {submission['test_vectors_hash']}  (test_vectors_hash)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

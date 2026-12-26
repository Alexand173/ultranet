# P3.2 — deterministic chess verifier test-vector package, version 2

**Status: `PACKAGE PREPARED — not submitted, not approved, not independently verified`**

This is a submission package, not a submission. It carries the module identity, the ABI, the declared limits and
all 24 canonical chess vectors, in the one order the registry accepts, with the bytes attached. It was built from
`src/games/chess_vectors.rs` and **never by running the referee**: an expectation measured from the module under
test proves only that the module agrees with itself.

## 0. Supersedes the 16-vector package

The previous revision of this file described the first submission package: **version 1**, sixteen vectors, module
`4d238586…` (40 597 bytes), commitment `ba17d9a6…`, `input_schema result/v1`. That package was never submitted and
never approved, and it no longer describes the tree: the referee now reads `result/v2`, the vector file carries 24
vectors, and the module is `3ab9b9de…`. Its facts are recorded here rather than deleted, because a reader who saw
the earlier revision must be able to tell which package this document is about.

## The one thing this package does not claim

**The expected outputs are not independently verified by two oracles.** For the seventeen classic and random
vectors one independent rules engine — `python-chess 1.11.2` — stands behind the expectation, and it is the same
engine that produced it. The five `anti/*` vectors are a different and weaker case: **no third-party engine
implements losing chess**, so their verdicts come from `docs/ULTRACHESS_REFEREE_SPEC_V2.md` §5 implemented in the
generator. The two `malformed/*` vectors have no adjudicator at all. See [§6](#6-what-the-expectations-rest-on-and-what-they-do-not).

## 1. What is being submitted

| Field | Value |
|---|---|
| `game_id` | `530bc94d06453de7d659cf0c5ca53487` — chess's registry identity (`identity::CHESS_REGISTRY_ID`) |
| `chain_id` | 3 — read from the vectors' own payloads, not assumed |
| `version` | **2** — version 1 is the referee that shipped first and is approved under its own row |
| `module_hash` | `3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c` |
| `abi_version` | 1 |
| `verifier_class` | `replay` |
| `input_schema` / `output_schema` | `result/v2` / `judgement/v1` |
| `fuel` | 5 000 000 |
| `memory_pages` | 16 |
| `max_input_bytes` | 4 096 |
| `max_run_ms` | 2 000 |

The version is not a preference. `verifier_registry` holds `UNIQUE(game_id, version)`, and a game is read under the
version it was judged by; re-using version 1 for different bytes would silently change how games approved under it
are read. `p3_2_package::declared_version()` asks the registry's own validator for the first version and adds one,
so a second judge is the next number and a jump is refused.

The three byte-sized limits are `adapter::RuntimeLimits::default()`, which is what the approval run and the result
hook actually apply; `max_run_ms` has no runtime default, so the package names the same 2 000 ms the in-tree
verifier row uses. Nothing here is more generous than what the host will enforce, so an approval cannot bless a
budget the service would refuse.

## 2. The module

| | |
|---|---|
| Path | `src/games/adapters/chess-referee.wasm` |
| Size | 41 785 bytes |
| SHA-256 (file checksum) | `1842582bd4f925d17c30b85f87c7ceb1b595219ceaf08dd2db82a521cffcb868` |
| SHA3-256 (**the registry identity**) | `3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c` |

Both digests are of the same 41 785 bytes. `verifier_approve` compares `sha3(module)` with the submitted
`module_hash`, so `3ab9b9de…` is the identity an approval names; `1842582b…` is the file checksum, and a different
algorithm is the only reason they differ.

The bytes are embedded in the service (`adapters::CHESS_REFEREE`, `include_bytes!`), so the module an approval would
name is the module the running binary executes. A package that named any other module would be approving a judge
the service cannot run, and `verifier_approve` would refuse it.

The module is **reproducible**: `ADAPTERS=chess-referee ./scripts/build-adapters.sh --verify` rebuilds it from
source and reports the same 41 785 bytes and the same `3ab9b9de…`, with no builder paths in the module. A rebuild is
therefore not an identity change, and a rebuild that produced a different hash would be a bug in the build.

## 3. The ABI, the two payload versions, and the runtime

```text
input  = u8(abi=1) ‖ player[32] ‖ u32le(payload.len()) ‖ payload
output = u8(abi) ‖ u8(outcome) ‖ u32le(score) ‖ digest[32]           (38 bytes)
outcome: 0 invalid · 1 win · 2 loss · 3 tie · 4 cancelled            (from the reporting player's side)
```

The payload the module reads is `result/v1` or `result/v2`, and the version changes both the header and the digest
domain — which is why this package declares `result/v2`:

| | `result/v1` | `result/v2` |
|---|---|---|
| header | 15 bytes | 16 bytes |
| ruleset byte | none | at offset 11: `0` classic, `1` random, `2` anti |
| `flags` | 11 | 12 |
| `move_count` | 13 | 14 |
| verdict digest domain | `UltraChess/result/v1` | `UltraChess/result/v2` |
| refusal digest domain | `UltraChess/refused/v1` | `UltraChess/refused/v1` |

Runtime ceilings the approval run applies: 262 144 module bytes, 16 memory pages, 5 000 000 fuel per run, 4 096
payload bytes, call depth 128. A submission may declare tighter limits; approval executes the published vectors
under the row's own values.

## 4. The 24 vectors

Stable id is the name: it is what `verifier_registry`/`verifier_test_vectors` store, what an approval lists, and
what the commitment hashes. `#` is the position in canonical order and carries no identity of its own. `fuel` is
what the module actually cost for that vector on the run recorded in [§6a](#6a-the-differential-check-run-after-the-package-was-built).

| # | id | outcome | in B | fuel | provenance |
|---|---|---|---|---|---|
| 1 | `anti/capture-taken` | cancelled | 62 | 238 680 | anti-spec |
| 2 | `anti/castling-refused` | invalid | 56 | 88 170 | anti-spec |
| 3 | `anti/legal-move` | cancelled | 56 | 181 281 | anti-spec |
| 4 | `anti/mandatory-capture-refused` | invalid | 62 | 216 564 | anti-spec |
| 5 | `anti/threefold` | tie | 77 | 505 164 | anti-spec |
| 6 | `castling/kingside` | cancelled | 73 | 266 443 | chess-oracle |
| 7 | `castling/long-castle-then-rook-to-the-eighth` | cancelled | 98 | 193 089 | chess-oracle |
| 8 | `castling/through-check` | invalid | 87 | 87 197 | chess-oracle |
| 9 | `checkmate/back-rank-rook` | win | 88 | 170 555 | chess-oracle |
| 10 | `draw-agreed/flag-and-claim` | tie | 58 | 178 241 | chess-oracle |
| 11 | `en-passant/capture-on-the-target` | cancelled | 89 | 148 109 | chess-oracle |
| 12 | `fifty-move/hundredth-quiet-ply` | tie | 87 | 147 746 | chess-oracle |
| 13 | `fools-mate/black-wins` | win | 64 | 267 991 | chess-oracle |
| 14 | `fools-mate/white-is-mated` | loss | 64 | 267 991 | chess-oracle |
| 15 | `illegal/black-moves-first` | invalid | 55 | 88 186 | chess-oracle |
| 16 | `illegal/pinned-knight` | invalid | 88 | 83 657 | chess-oracle |
| 17 | `long-game/one-hundred-and-twenty-plies` | cancelled | 412 | 2 217 897 | chess-oracle |
| 18 | `malformed/missing-promotion` | invalid | 86 | 79 402 | frame-decoder-only |
| 19 | `malformed/trailing-byte` | invalid | 56 | 49 751 | frame-decoder-only |
| 20 | `promotion/capture` | cancelled | 88 | 153 670 | chess-oracle |
| 21 | `promotion/queen-mates` | win | 86 | 145 582 | chess-oracle |
| 22 | `repetition/threefold-knight-shuffle` | tie | 76 | 273 622 | chess-oracle |
| 23 | `stalemate/cornered-king` | tie | 83 | 131 872 | chess-oracle |
| 24 | `unfinished/two-plies` | cancelled | 58 | 178 241 | chess-oracle |

Coverage is deliberate rather than incidental: mate read from each side (`#9`, `#13`, `#14`), a draw by each rule
that has one (`#10` agreement, `#12` fifty-move, `#22` repetition, `#23` stalemate), an undecided board (`#24`),
refusals for an illegal move and a malformed frame (`#8`, `#15`, `#16`, `#18`, `#19`), the special rules
(`#6`, `#7`, `#11`, `#20`, `#21`), one 120-ply game (`#17`) so the cost of a real game is recorded instead of
estimated, and — new in this version — five Anti-Chess vectors (`#1`–`#5`): a legal move, a capture taken, a
capture the ruleset refuses to let you skip, the castling the ruleset forbids, and the repetition draw.

Total published vector bytes: 3 021, inside the registry's 1 MiB budget and its 64-vector cap.

The hex bytes and the SHA3-256 of every vector are in [`manifest.json`](manifest.json); the SHA3 digests are the
ones the commitment is computed over, and they are checked against the vector file before the package is built, so
a vector edited out of band fails rather than travelling into a package an operator signs.

## 5. The commitment, and the bytes it commits to

```text
test_vectors_hash = 791eac811380dcead6316a9d12d330d887a37f669dba5b4968a1e1fb2b0abec7

SHA3-256 (
    "UltraNet/verifier-vectors/v1"
    ‖ for each vector in the order below:
        u32le(len(name)) ‖ name ‖ sha3(input) ‖ sha3(expected_output)
)
```

Order: **ascending name**, ASCII byte order (`anti/…` first, `unfinished/…` last). That is not a preference —
`validate_submission` refuses any other order, because the commitment is computed over the order given while the
stored rows read back in name order, so an approval could otherwise never re-derive what was signed.

The commitment covers `sha3(input)` and `sha3(expected_output)`, not the bytes: the bytes are bound to it by the
hashes, which `validate_submission` re-derives on submission and `verifier_approve` re-derives on approval. This is
why the package publishes both — a hash cannot be executed, and an approval has to run the bytes.

The four wallet fields — `nonce`, `timestamp`, `public_key`, `signature` — are empty in the body and are **not** part
of the commitment, so filling them cannot change what a later approval re-derives.

## 6. What the expectations rest on, and what they do not

`python-chess 1.11.2` is an independent rules engine: its own move generator, its own legality rules, its own
repetition history. `scripts/chess-vectors.py` replays each classic and random scenario on it, takes the verdict
from *it*, and encodes the 38 bytes from the specification — an encoder written from the document, not from the
Rust.

Losing chess is a different situation, and it is stated rather than smoothed over: **no third-party engine
implements it.** The five `anti/*` vectors are replayed by `anti_adjudicate` in the generator, an implementation of
`docs/ULTRACHESS_REFEREE_SPEC_V2.md` §5 — its own board, its own compulsory-capture filter, its own dead-position
predicate. That code is independent of the referee and of its encoder, but not of the document, so a misreading of
§5 shared by the generator and the Rust would pass both.

| Provenance class | Vectors | Decided by | Independent of the module | Independent of the encoder |
|---|---|---|---|---|
| `chess-oracle` | 17 | `python-chess 1.11.2` — including legality, in the two `illegal/*` cases, by refusing a move outside `legal_moves` | yes | no |
| `anti-spec` | 5 (`anti/*`) | `scripts/chess-vectors.py`, `anti_adjudicate`, from spec v2 §5 | yes | no |
| `frame-decoder-only` | 2 (`malformed/*`) | the generator, from the spec's §2 frame layout | no | no |

**Defects of this provenance, stated rather than papered over:**

1. **One independent implementation, not two.** For the classic and random vectors, `--check` proves the file is
   reproducible from `python-chess`; it does not corroborate it with a second engine. A defect shared by
   python-chess and the encoder would pass silently.
2. **The anti vectors have no engine behind them at all.** They rest on a spec implementation written by the same
   hand that wrote the referee's rules. What they catch is a divergence between two independent *writings* of the
   same document — which is what the Rust test compares — not a disagreement about what the document means.
3. **The encoder exists once.** The outcome comes from the reference, but the score, the verdict digest and the
   refusal digest are computed by one implementation. The Rust referee is the other implementation compared against
   it — a module-versus-oracle differential, not oracle-versus-oracle.
4. **The two `malformed/*` vectors have no oracle.** They assert that a frame the spec calls malformed is refused;
   the refusal and its digest are computed by the generator. Nothing independent says the frame is malformed — the
   spec does.
5. **The long game is seeded, not adjudicated.** `#17` exists to record cost; its verdict (`cancelled`, no terminal
   condition) follows from the same adjudication order as the others, but its 120 plies come from a seeded
   generator, so it repeats a generator, not a game anybody played.
6. **No module was run to build this package.** It was built from the vector file. The module was run *afterwards*,
   to check agreement — [§6a](#6a-the-differential-check-run-after-the-package-was-built) — and that run cannot be
   read as the package's source: it happened after the bytes were fixed, and it reproduces them rather than
   deciding them.

## 6a. The differential check run after the package was built

`cargo test --lib games::adapters` on 2026-12-23, after the package existed, executed all 24 published vectors
through the production runner on the production module. Every verdict matched the published 38 bytes, both runs of
each vector agreed, and the fuel each one cost is the `fuel` column in [§4](#4-the-24-vectors).

The declared 5 000 000 fuel is calibrated by that table: the most expensive request is the 120-ply v1 game at
2 217 897, so a budget set to the last game played would be a guess, and one set to the longest legal game is the
ceiling the host enforces. `a_published_result_the_game_did_not_play_is_a_mismatch` and
`the_same_request_gets_the_same_verdict_on_two_fresh_executions` also passed: a vector published as a win it did
not play is refused, and two fresh instances of the module agree byte for byte and in fuel.

What this proves: the module agrees with the package. What it does not prove: that the package is right — that is
the opposite direction, and it rests on the references described above.

One consequence of the fuel column is worth naming, because it is a fact about a rule and not about speed.
Anti-Chess costs about 63 000 fuel per ply, so the budget covers roughly 79 plies of a captureless anti game; the
fifty-move rule needs 100. A captureless anti game therefore reaches `OutOfFuel` before it reaches that draw, and
`OutOfFuel` is a **refusal**, not a draw. The rule stays in the read-off because it is the correct rule; see
`docs/ULTRACHESS_REFEREE_SPEC_V2.md` §9.

## 7. Determinism

Two consecutive generations in this working tree, the second after the first's output had been committed to disk:

```text
cmp submission-body.json   byte-identical
cmp manifest.json          byte-identical

submission-body.json   13 439 bytes
  sha256   b2922265dae3dd5bf24ca976862066f19460ccb840c81f4809bf79de9baa67b5
manifest.json          30 492 bytes
  sha256   da92db7ffbc10afe00d216d157272b989b93f89f030fc870fc714ab87850bc02

python3 scripts/p32-chess-package.py --check     # "the committed package matches the generator", exit 0
```

The generator is a pure function of the tree: no clock, no hostname, no environment variable, no randomness, and
nothing measured from the module. Provenance wording is a fixed classification, so a re-run on another day
produces the same bytes.

The canonical body encoding is fixed and checked from both sides: UTF-8, two-space indent, keys in
`api::VerifierSubmitBody` order, LF, one trailing newline. `src/games/p3_2_package.rs` rebuilds that text in Rust
from the vectors and compares it with the committed file byte for byte, so the package cannot drift from the tree
in either direction.

## 8. Signing, and why the package is unsigned

The submission is authorised by an owner-wallet signature over a canonical digest, not by this package:

```text
digest = SHA3-256 (
    "UltraNet/verifier-admin/v1" ‖ u32le(len("submit")) ‖ "submit"
    ‖ u32le(len(game_id)) ‖ game_id ‖ u32le(chain_id) ‖ u32le(version)
    ‖ module_hash[32] ‖ u32le(abi_version)
    ‖ u32le(len(class)) ‖ class ‖ u32le(len(input_schema)) ‖ input_schema
    ‖ u32le(len(output_schema)) ‖ output_schema
    ‖ u64le(fuel) ‖ u32le(memory_pages) ‖ u32le(max_input_bytes) ‖ u64le(max_run_ms)
    ‖ test_vectors_hash[32] ‖ u32le(len(nonce)) ‖ nonce ‖ u64le(timestamp)
)
```

`nonce` and `timestamp` are the only inputs the package cannot supply: the service refuses a timestamp more than
300 s from its clock, so a digest prepared in advance would be stale by the time it was signed. Everything else is
fixed and is what the signature binds.

```bash
# the digest an owner signs, for a live nonce and timestamp
python3 scripts/p32-chess-package.py --digest <32-hex nonce> <unix timestamp>

# for reference only: the digest of the example nonce/timestamp carried in the manifest
# nonce 00000000000000000000000000000000, timestamp 0
#   -> 82b26d65b07da2ab34054b30953df2d105e8677587513d539c0f27d57030a650
```

The example's encoding is checked against `verifier::submit_digest` in
`p3_2_package.rs::the_documented_signing_digest_is_the_services_own`, so the generator's canonical encoding and the
service's agree on all 14 fields. That matters because a signing package usually fails here: one wrong field width
or one wrong order produces a signature the service refuses with no clue why.

No signature exists, no submission was sent from this package, and none should be until a window is approved.

## 9. The two result flows, as this branch implements them

The distinction the documentation has to keep — recorded here against the code, not asserted:

| | Approved verifier | No approved verifier |
|---|---|---|
| Where decided | `service.rs::…` result arm, `approved_verifier_for(GAME_CHESS)` filtered by `authorises(CHESS_REGISTRY_ID, sha3(CHESS_REFEREE), version)` and `chain_id` | same lookup, answers none |
| `signed_events` | one row | one row |
| `wins` row | written `verified=0`, then `UPDATE wins SET verified = 1` inside the same transaction | written `verified=0`, never updated |
| `evidence` + verification binding | written via `record_verification_in`, `evidence_id` = the `wins` row the transaction just inserted, `verification_ref` recorded | **none** — `verification` is `None`, so no evidence row exists and no `verification_ref` names anything |
| Reward | the rules decide the amount and the caps; `pays` is the policy's own flag | `policy.chess.pays = false` for that one call: no second formula, no credit |
| Transaction | one: event, match, receipts, binding, credit — a refusal at any step leaves none of it | one: event, match, receipt, a credit of nothing |

The lookup is by **version**, so this package being version 2 does not change how a game approved under version 1
is read: each game is judged by the row that matches its version, and both rows can be approved at once.

## 10. What this package does not do

* No HTTP submission was made from this package; `POST /api/games/verifiers` was not called with these bytes.
* It does not register, approve or revoke anything. Registration and approval are two further operator actions,
  each with its own evidence: the approval executes the 24 vectors against the submitted bytes and refuses an
  approver who is the submitter.
* No Checkpoint, experiment or appchain credential touched.
* No schema, migration, payout, reward, fee, anchoring or runtime limit was changed. `result/v1` keeps its meaning
  exactly as `ULTRACHESS_REFEREE_SPEC_V1.md` defines it.
* No push and no deploy.

## 11. How to use it when a window exists

```bash
python3 scripts/chess-vectors.py --check           # the vectors are the generator's
python3 scripts/p32-chess-package.py --check       # the package is the vectors'
python3 scripts/p32-chess-package.py --digest <nonce> <timestamp>   # what the owner signs
# fill nonce, timestamp, public_key, signature into submission-body.json, then POST /api/games/verifiers
# approval is a separate operator action, and it executes all 24 vectors against the submitted bytes
```

# P3.2 — deterministic chess verifier test-vector package

**Status: `PACKAGE PREPARED — not submitted, not approved, not independently verified`**

This is a submission package, not a submission. It carries the module identity, the ABI, the declared limits and
all 16 canonical chess vectors, in the one order the registry accepts, with the bytes attached. It was built
from `src/games/chess_vectors.rs` and **never by running the referee**: an expectation measured from the module
under test proves only that the module agrees with itself.

## The one thing this package does not claim

**The expected outputs are not independently verified by two oracles.** One independent rules engine —
`python-chess 1.11.2` — stands behind the 15 adjudicated vectors, and it is the same engine that produced them.
The two `malformed/*` vectors have no adjudicator at all: their expectation is the spec's refusal, computed by
the generator's own encoder. See [§6](#6-what-the-expectations-rest-on-and-what-they-do-not).

## 1. What is being submitted

| Field | Value |
|---|---|
| `game_id` | `530bc94d06453de7d659cf0c5ca53487` — chess's registry identity (`identity::CHESS_REGISTRY_ID`) |
| `chain_id` | 3 — read from the vectors' own payloads, not assumed |
| `version` | 1 |
| `module_hash` | `4d2385867b14303a6c86400f6b9879c5a3c72fd970ff9812760ec91af28f929a` |
| `abi_version` | 1 |
| `verifier_class` | `replay` |
| `input_schema` / `output_schema` | `result/v1` / `judgement/v1` |
| `fuel` | 5 000 000 |
| `memory_pages` | 16 |
| `max_input_bytes` | 4 096 |
| `max_run_ms` | 2 000 |

The three byte-sized limits are `adapter::RuntimeLimits::default()`, which is what the approval run and the
result hook actually apply; `max_run_ms` has no runtime default, so the package names the same 2 000 ms the
in-tree verifier row uses. Nothing here is more generous than what the host will enforce, so an approval
cannot bless a budget the service would refuse.

## 2. The module

| | |
|---|---|
| Path | `src/games/adapters/chess-referee.wasm` |
| Size | 40 597 bytes |
| SHA-256 (file checksum) | `9ac5e69ec0ccd1712e6034c1dbfa02d7555b93391779d0209b4726d82cc131a5` |
| SHA3-256 (**the registry identity**) | `4d2385867b14303a6c86400f6b9879c5a3c72fd970ff9812760ec91af28f929a` |

Both digests are of the same 40 597 bytes. `verifier_approve` compares `sha3(module)` with the submitted
`module_hash`, so `4d238586…` is the identity an approval names; `9ac5e69e…` is the file checksum, and a
different algorithm is the only reason they differ.

The bytes are embedded in the service (`adapters::CHESS_REFEREE`, `include_bytes!`), so the module an approval
would name is the module the running binary executes. A package that named any other module would be approving
a judge the service cannot run, and `verifier_approve` would refuse it.

## 3. The ABI and the runtime

```text
input  = u8(abi=1) ‖ player[32] ‖ u32le(payload.len()) ‖ payload
output = u8(abi) ‖ u8(outcome) ‖ u32le(score) ‖ digest[32]           (38 bytes)
outcome: 0 invalid · 1 win · 2 loss · 3 tie · 4 cancelled            (from the reporting player's side)
refusal digest: sha3("UltraChess/refused/v1" ‖ input_frame)
verdict digest: sha3("UltraChess/result/v1" ‖ input_frame ‖ outcome ‖ u32le(score))
```

Runtime ceilings the approval run applies: 262 144 module bytes, 16 memory pages, 5 000 000 fuel per run,
4 096 payload bytes, call depth 128. A submission may declare tighter limits; approval executes the published
vectors under the row's own values.

## 4. The 17 vectors

Stable id is the name: it is what `verifier_registry`/`verifier_test_vectors` store, what an approval lists, and
what the commitment hashes. `#` is the position in canonical order and carries no identity of its own. The
canonical order is ascending ASCII over the names, and it is the order of `test_vectors` in the body, which
`validate_submission` refuses to accept in any other order.

`src/games/chess_vectors.rs`, by contrast, lists the same scenarios in the order the generator explains them —
mate, refusals, the special rules, the long game — so a vector's position in that file is not its `#`. Compare
the two by name, never by line.

| # | id | outcome | in B | SHA-256(input) | SHA-256(expected output) | provenance |
|---|---|---|---|---|---|---|
| 1 | `castling/long-castle-then-rook-to-the-eighth` | cancelled (4) | 98 | `92224725036ca7de50ac8ad109b54f263d5421fe4b1483982e8be96c459721e2` | `41cb11a94c7fc12299e667ea2121739e493400ba0e9d88f3857b006440dbea80` | chess-oracle |
| 2 | `checkmate/back-rank-rook` | win (1) | 88 | `6533cccfcd470b248fb9740768a32f661fa314f435dce645ef29a75232a77255` | `02af61d910525a697aece508a1cac8351498a6638f2f146ea9fbb6c0ca762f9d` | chess-oracle |
| 3 | `draw-agreed/flag-and-claim` | tie (3) | 58 | `215c9e567de7821bdea86d2f9ad69806e10f8efd707201eebe287e137b461eba` | `44e568e2b10f187e8ce3bd4e995b674668636c39b0a674beb5f1500776c99033` | chess-oracle |
| 4 | `en-passant/capture-on-the-target` | cancelled (4) | 89 | `f230e52e81a06f7622c2143e28997094bb3fd3ce673f48ccb60f1c2460646cd7` | `835b442f7bbaa801133fa74f39c50b7e6738709c864f7fa7a21cd6de2f07f359` | chess-oracle |
| 5 | `fifty-move/hundredth-quiet-ply` | tie (3) | 87 | `06a31d7dcbd6862d8ffad77d0e5028e9c99a4522a84c34f5f4f39605266680ec` | `2e75db70b7fc552f97db72e7052cc682c9d2d3173ffc91ef1cce5dcf64164ead` | chess-oracle |
| 6 | `fools-mate/black-wins` | win (1) | 64 | `b6949fd7dc51b6499630b302b79bf72231281ba8498b0992d196150c913eaf32` | `f7524730026b81226006a67db41f9a2b9f27d07e1483909c825add5407b0338d` | chess-oracle |
| 7 | `fools-mate/white-is-mated` | loss (2) | 64 | `b967afa946ff3f72e72aac70578f00613f7926505436b6536238c58d606552fb` | `6ee7ebd5d8ae321c23fe0de662775a90d85f25da4de5eae236000ab6a0f69755` | chess-oracle |
| 8 | `illegal/black-moves-first` | invalid (0) | 55 | `b55d1b6ee72322e3769f8223eb7d45e2a232eacafe5b1e187c825cbff2b2c54f` | `e150afa31ef2865066c966634dd25f0077cfaee42a60da82774e2c3c135afc17` | chess-oracle |
| 9 | `illegal/pinned-knight` | invalid (0) | 88 | `59c7c4fc6d952057f3e0e93962f5c921cfde4eb467898e81753ecc9c0ca3b8a0` | `9fff20b3dd81c436d17c79fc02b20c296771f628690b05a013c359b5c781660d` | chess-oracle |
| 10 | `long-game/one-hundred-and-twenty-plies` | cancelled (4) | 412 | `615489b2669730b81cef151eb1bacfaa9d92f19864761567b01ec9faa95042a4` | `b96948ded12b45013ea2007ba722bc355cba0fb8b44041a1af7b6c00638a1c82` | chess-oracle |
| 11 | `malformed/missing-promotion` | invalid (0) | 86 | `689c33fea041ae7d1dd60b1a587e02a6fcf7e6b073bfa45d66db9c93593f0588` | `83c1476906e62544ca6ad3b2d02255decc92d217951367995cb52f52f8062ee5` | frame-decoder-only |
| 12 | `malformed/trailing-byte` | invalid (0) | 56 | `c2946d6f63dac6a2bc7817a26f8c4b189e562c6b2d39e19fbf015b12b4759b69` | `5deab94c21af9abdd06f2dd64a57ec1aef6cd695ff88eec55bb5b9d7e5bfad98` | frame-decoder-only |
| 13 | `promotion/queen-mates` | win (1) | 86 | `bb163b667d54ee11ad82d7e077f2964e83f4501581ae4c29a107b5c50fa09385` | `f0e24b712f4a693200fcca99099c34fd0437b78d3c37a152b7acea08b44ffd8d` | chess-oracle |
| 14 | `random-start/scholars-mate-from-a-shuffled-back-rank` | win (1) | 127 | `d2fa0cc085cb4050ba4a6ab160b6b19c028a819c279777e908b905e080ecd3a9` | `97ea845ff2a999a4f102453bb5aee8ef0681b03ab1550e0e1943c8285299a214` | chess-oracle |
| 15 | `repetition/threefold-knight-shuffle` | tie (3) | 76 | `052dc9a6e4f17c390e71cf3357915d5fea8ad79fa1668aaf5867321f20d6c11d` | `06b92845ff20d76b53a5058076b29caf9f07b82dffc1c2ed4064ee0c32b9a06f` | chess-oracle |
| 16 | `stalemate/cornered-king` | tie (3) | 83 | `3521f9d4426d7eb5657be267dc7d6f083741c3b93b547e5918ec32e885da83b3` | `eedfadb43a69119dce0e3441a1cca71cd910e3385148ffd677878032e6ef8906` | chess-oracle |
| 17 | `unfinished/two-plies` | cancelled (4) | 58 | `1a006538625543de2942235acc8a267792077b882c2b5f3f48bbcd317193b4bf` | `a5cb3ac1fc2dc248de52a2fc8fe46dd6af3a8212d21b4bff058cece933003ac3` | chess-oracle |

Coverage is deliberate rather than incidental: mate read from each side (`#2`, `#6`, `#7`), a draw by each rule
that has one (`#3` agreement, `#5` fifty-move, `#15` repetition, `#16` stalemate), an undecided board (`#17`),
refusals for an illegal move and a malformed frame (`#8`, `#9`, `#11`, `#12`), the special rules (`#1` castling,
`#4` en passant, `#13` promotion), one shuffled Random start (`#14`, added 2026-12-13), and one 120-ply game
(`#10`) so the cost of a real game is recorded instead of estimated. Total published vector bytes: 2 321, well
inside the registry's 1 MiB budget and its 64-vector cap.

`#14` proves exactly what Random depends on and no more. The start is a position the phone's own generator can
emit — `Kb1`, `Ne1`, bishops `c1`/`f1` (opposite colours), castling rights `-`, sixteen pieces a side — and it is
reached through the mechanism Random uses, `FEN_START` on a `result/v1` payload that did not change. Its mate does
not depend on the shuffle, so the vector is about the referee reading a legal FEN start rather than about the
generator: the FEN is client-supplied, a player could offer any legal position, and that stays a separate problem.

The hex bytes and the SHA3-256 of every vector are in [`manifest.json`](manifest.json); the SHA3 digests are the
ones the commitment is computed over, and they are checked against the vector file before the package is built,
so a vector edited out of band fails rather than travelling into a package an operator signs.

## 5. The commitment, and the bytes it commits to

```text
test_vectors_hash = f13eae20f9de1224926107413a0678506fe0483cc0f9ac5356dc6609613b8035

SHA3-256 (
    "UltraNet/verifier-vectors/v1"
    ‖ for each vector in the order below:
        u32le(len(name)) ‖ name ‖ sha3(input) ‖ sha3(expected_output)
)
```

This commitment supersedes `ba17d9a6…`, which covered the first sixteen vectors and is the value
[`P3-VERIFIER-APPROVAL-REQUEST.md`](../P3-VERIFIER-APPROVAL-REQUEST.md) quotes. That request is a dated record of
a window that was never executed, and it is not rewritten in place; the value a signer must bind now is the one
above, over seventeen vectors. The module identity is unchanged, so only the commitment and the body moved.

Order: **ascending name**, ASCII byte order (`castling/…` first, `unfinished/…` last). That is not a preference —
`validate_submission` refuses any other order, because the commitment is computed over the order given while the
stored rows read back in name order, so an approval could otherwise never re-derive what was signed.

The commitment covers `sha3(input)` and `sha3(expected_output)`, not the bytes: the bytes are bound to it by the
hashes, which `validate_submission` re-derives on submission and `verifier_approve` re-derives on approval. This
is why the package publishes both — a hash cannot be executed, and an approval has to run the bytes.

The four wallet fields — `nonce`, `timestamp`, `public_key`, `signature` — are empty in the body and are **not**
part of the commitment, so filling them cannot change what a later approval re-derives.

## 6. What the expectations rest on, and what they do not

`python-chess 1.11.2` is an independent rules engine: its own move generator, its own legality rules, its own
repetition history. `scripts/chess-vectors.py` replays each scenario on it, takes the verdict from *it*, and
encodes the 38 bytes from `docs/ULTRACHESS_REFEREE_SPEC_V1.md` — an encoder written from the document, not from
the Rust.

Re-derived on 2026-12-06 in this working tree, and again on 2026-12-13 when `#14` was added:

```text
$ python3 scripts/chess-vectors.py --check
src/games/chess_vectors.rs matches the generator (17 vectors)   # exit 0, tree unmodified
```

| Provenance class | Vectors | Decided by | Independent of the module | Independent of the encoder |
|---|---|---|---|---|
| `chess-oracle` | 15 | `python-chess 1.11.2` — including legality, in the two `illegal/*` cases, by refusing a move outside `legal_moves` | yes | no |
| `frame-decoder-only` | 2 (`malformed/*`) | the generator, from the spec's §2 frame layout | no | no |

**Defects of this provenance, stated rather than papered over:**

1. **One independent implementation, not two.** The `--check` above proves the file is reproducible from
   `python-chess`; it does not corroborate it with a second, different engine. A defect shared by python-chess
   and the encoder would pass silently.
2. **The encoder exists once.** The outcome comes from python-chess, but the score, the verdict digest and the
   refusal digest are computed by one implementation. The Rust referee is the other implementation compared
   against it — which is a module-versus-oracle differential, not oracle-versus-oracle.
3. **The two `malformed/*` vectors have no oracle.** They assert that a frame the spec calls malformed is
   refused; the refusal and its digest are computed by the generator. Nothing independent says the frame is
   malformed — the spec does.
4. **The long game is seeded, not adjudicated.** `#10` exists to record cost; its verdict (`cancelled`, no
   terminal condition) follows from the same adjudication order as the others but its 120 plies come from a
   seeded generator, so it repeats a generator, not a game anybody played.
5. **No module was run to build this package.** It was built from the vector file, and the expectations in it
   predate the package by however long the vector file has existed. The module was run *afterwards*, to check
   agreement — [§6a](#6a-the-differential-check-run-after-the-package-was-built) — and that run cannot be read as
   the package's source: it happened after the bytes were fixed, and it reproduces them rather than deciding them.

## 6a. The differential check run after the package was built

`cargo test --lib games::adapters` on 2026-12-06, after the package existed, executed all 16 published vectors
through the production runner on the production module. Every verdict matched the published 38 bytes, both runs
of each vector agreed, and the fuel each one cost is recorded:

| vector | outcome | fuel | | vector | outcome | fuel |
|---|---|---|---|---|---|---|
| `castling/…rook-to-the-eighth` | cancelled | 206 580 | | `long-game/…twenty-plies` | cancelled | 2 211 511 |
| `checkmate/back-rank-rook` | win | 184 314 | | `malformed/missing-promotion` | invalid | 78 989 |
| `draw-agreed/flag-and-claim` | tie | 192 029 | | `malformed/trailing-byte` | invalid | 49 391 |
| `en-passant/capture-on-the-target` | cancelled | 161 964 | | `promotion/queen-mates` | win | 159 399 |
| `fifty-move/hundredth-quiet-ply` | tie | 161 607 | | `repetition/threefold-knight-shuffle` | tie | 286 414 |
| `fools-mate/black-wins` | win | 281 032 | | `stalemate/cornered-king` | tie | 145 855 |
| `fools-mate/white-is-mated` | loss | 281 032 | | `unfinished/two-plies` | cancelled | 192 029 |
| `illegal/black-moves-first` | invalid | 87 695 | | | | |
| `illegal/pinned-knight` | invalid | 83 216 | | | | |

`#14` was added after this run and is exercised by the same test, which is what keeps the package and the module
in one place; its fuel is not recorded here, because this table is a dated record of the 2026-12-06 run and not a
measurement taken now.

The declared 5 000 000 fuel is calibrated by the first column: the 120-ply game costs 2 211 511, so a budget set
to the last game played would be a guess, and one set to the longest legal game is the ceiling the host enforces.
`a_published_result_the_game_did_not_play_is_a_mismatch` also passed: a vector published as a win it did not play
is refused, which is the property an approval exercises on every submitted vector.

What this proves: the module agrees with the package. What it does not prove: that the package is right — that is
the opposite direction, and it rests on the single oracle described above.

## 7. Determinism

Two independent generations — different trees, different working directory, cleared environment, different
`TZ`, different `LC_ALL`, different `PYTHONHASHSEED`. Re-run on 2026-12-13 for the seventeen-vector package, and
the numbers below are that run's:

```text
generation 1  /tmp/…/p32    (repo worktree, default env, cwd = the tree)
generation 2  /tmp/…/gen2   (copied inputs, env -i, TZ=Pacific/Kiritimati, LC_ALL=C.UTF-8,
                             PYTHONHASHSEED=12345, cwd = /)

cmp submission-body.json   byte-identical
cmp manifest.json          byte-identical

submission-body.json  10 089 bytes
  sha256   4b9c584ce10cb370d481c05b8058716f557fd61cd1d52a7112463a13c53d9ceb   (both)
  sha3-256 9913a89c0fa178d55997efa7826aed9e992beee94f05fb1cf0251ed9a20c86fc   (both)

python3 scripts/p32-chess-package.py --check     # "the committed package matches the generator"
```

The generator is a pure function of the tree: no clock, no hostname, no environment variable, no randomness, and
nothing measured from the module. Provenance wording is a fixed classification, so a re-run on another day
produces the same bytes.

The canonical body encoding is fixed and checked from both sides: UTF-8, two-space indent, keys in
`api::VerifierSubmitBody` order, LF, one trailing newline. `src/games/p3_2_package.rs` rebuilds that text in Rust
from the vectors and compares it with the committed file byte for byte, so the package cannot drift from the
tree in either direction.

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
#   -> 136671f6a6e9432e6e2f32f495b17a512e7ff535a09032ed34df056ab49a2f63
```

The example's encoding is checked against `verifier::submit_digest` in
`p3_2_package.rs::the_documented_signing_digest_is_the_services_own`, so the generator's canonical encoding and
the service's agree on all 14 fields. That matters because a signing package usually fails here: one wrong field
width or one wrong order produces a signature the service refuses with no clue why.

No signature exists, no submission was sent, and none should be until a window is approved.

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

Production today is the right-hand column: no approved verifier, `record_only`, so a chess result is recorded and
anchored rather than paid, whatever this package makes possible later.

## 10. What this package does not do

* No HTTP submission was made; `POST /api/games/verifiers` was not called.
* No verifier was registered, approved or revoked; `verifier_registry` still has 0 rows.
* No Checkpoint, experiment or appchain credential touched.
* Likewise: no schema, migration, payout, reward, fee, anchoring or runtime limit was changed. Nothing in
  `src/games/adapter.rs`, `adapters.rs`, the referee, the ABI or any vector was edited.
* Later, on 2026-12-13: `#14` was added to the vector file and the package regenerated. No existing vector was
  edited — the regeneration's diff is nine added lines — and the referee, the ABI and the module bytes
  (`4d238586…`, 40 597 B) are untouched.
* No push and no deploy.

## 11. Correction to the readiness record

[`P3-READINESS.md`](../P3-READINESS.md) §3a and §4 said "17 vectors". The file contained **16** — 14 adjudicated
scenarios and 2 hand-built malformed frames — which is what `scripts/chess-vectors.py --check` also reported. The
readiness document is corrected; the vector file, whose contents are unchanged, is the authority.

Since 2026-12-13 the file contains **seventeen**: those sixteen plus
`random-start/scholars-mate-from-a-shuffled-back-rank`, so `--check` now reports 17, the `chess-oracle` class has
15 vectors and the published bytes total 2 321. The 2026-12-06 correction was accurate for the file as it stood
then and is left standing rather than rewritten.

## 12. How to use it when a window exists

```bash
python3 scripts/chess-vectors.py --check           # the vectors are the generator's
python3 scripts/p32-chess-package.py --check       # the package is the vectors'
python3 scripts/p32-chess-package.py --digest <nonce> <timestamp>   # what the owner signs
# fill nonce, timestamp, public_key, signature into submission-body.json, then POST /api/games/verifiers
# approval is a separate operator action, and it executes all 17 vectors against the submitted bytes
```
